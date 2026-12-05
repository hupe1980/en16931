//! An oracle for the rules' exact arithmetic, independent of it.
//!
//! The oracle takes the mathematical product or difference of two `Decimal`s
//! in 256-bit integers. It uses no `Decimal` arithmetic and nothing from
//! `arith`. Two mantissas below 2^96 multiply below 2^192, and a mantissa
//! aligned to scale 28 stays below 2^190. The oracle then fits the value the
//! way a `Decimal` must hold it: it drops trailing zeros only while the scale
//! is past 28 or the mantissa is 2^96 or more. It either gets a value, or it
//! knows why it cannot.
//!
//! The generators reach the class that random mantissas miss: products past
//! 2^127 that still fit once their zeros go. `PROPTEST_CASES` sets the case
//! count; the default is 10 000.

use std::cmp::Ordering;

use proptest::prelude::*;
use rust_decimal::Decimal;

use super::arith::{Inexact, cmp_products, exact_mul, exact_sub, exact_sum};
use crate::InvoiceAmount;

/// A magnitude below 2^256: four `u64` limbs, least significant first.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct Wide([u64; 4]);

impl Wide {
    #[allow(clippy::cast_possible_truncation)] // splitting into limbs
    const fn from_u128(v: u128) -> Self {
        Self([v as u64, (v >> 64) as u64, 0, 0])
    }

    /// The full product of two `u128`s.
    #[allow(clippy::cast_possible_truncation)] // splitting into limbs
    fn product(a: u128, b: u128) -> Self {
        let (a, b) = (Self::from_u128(a).0, Self::from_u128(b).0);
        let mut r = [0u64; 4];
        for i in 0..2 {
            let mut carry = 0u128;
            for j in 0..2 {
                let t = u128::from(r[i + j]) + u128::from(a[i]) * u128::from(b[j]) + carry;
                r[i + j] = t as u64;
                carry = t >> 64;
            }
            r[i + 2] = carry as u64;
        }
        Self(r)
    }

    #[allow(clippy::cast_possible_truncation)] // splitting into limbs
    fn times(self, k: u64) -> Self {
        let mut r = [0u64; 4];
        let mut carry = 0u128;
        for (out, limb) in r.iter_mut().zip(self.0) {
            let t = u128::from(limb) * u128::from(k) + carry;
            *out = t as u64;
            carry = t >> 64;
        }
        assert_eq!(carry, 0, "the oracle's magnitudes stay below 2^256");
        Self(r)
    }

    fn plus(self, other: Self) -> Self {
        let mut r = [0u64; 4];
        let mut carry = false;
        for (i, out) in r.iter_mut().enumerate() {
            let (s, c1) = self.0[i].overflowing_add(other.0[i]);
            let (s, c2) = s.overflowing_add(u64::from(carry));
            *out = s;
            carry = c1 || c2;
        }
        assert!(!carry, "the oracle's magnitudes stay below 2^256");
        Self(r)
    }

    /// `self − other`, for `self ≥ other`.
    fn minus(self, other: Self) -> Self {
        let mut r = [0u64; 4];
        let mut borrow = false;
        for (i, out) in r.iter_mut().enumerate() {
            let (d, b1) = self.0[i].overflowing_sub(other.0[i]);
            let (d, b2) = d.overflowing_sub(u64::from(borrow));
            *out = d;
            borrow = b1 || b2;
        }
        assert!(!borrow, "minus takes the larger first");
        Self(r)
    }

    /// The quotient and remainder of a division by 10.
    #[allow(clippy::cast_possible_truncation)] // a quotient digit fits a limb
    fn div10(self) -> (Self, u64) {
        let mut q = [0u64; 4];
        let mut rem = 0u128;
        for i in (0..4).rev() {
            let cur = (rem << 64) | u128::from(self.0[i]);
            q[i] = (cur / 10) as u64;
            rem = cur % 10;
        }
        (Self(q), rem as u64)
    }

    fn to_u128(self) -> Option<u128> {
        (self.0[2] == 0 && self.0[3] == 0)
            .then(|| u128::from(self.0[0]) | (u128::from(self.0[1]) << 64))
    }
}

impl Ord for Wide {
    fn cmp(&self, other: &Self) -> Ordering {
        self.0.iter().rev().cmp(other.0.iter().rev())
    }
}

impl PartialOrd for Wide {
    fn partial_cmp(&self, other: &Self) -> Option<Ordering> {
        Some(self.cmp(other))
    }
}

/// The mathematical value `±magnitude · 10^-scale`.
#[derive(Debug, Clone, Copy)]
struct Exact {
    negative: bool,
    magnitude: Wide,
    scale: u32,
}

/// A `Decimal`'s mantissa magnitude and sign.
fn parts(d: Decimal) -> (bool, Wide) {
    (
        d.mantissa() < 0,
        Wide::from_u128(d.mantissa().unsigned_abs()),
    )
}

impl Exact {
    fn product(a: Decimal, b: Decimal) -> Self {
        Self {
            negative: (a.mantissa() < 0) != (b.mantissa() < 0),
            magnitude: Wide::product(a.mantissa().unsigned_abs(), b.mantissa().unsigned_abs()),
            scale: a.scale() + b.scale(),
        }
    }

    fn difference(a: Decimal, b: Decimal) -> Self {
        let scale = a.scale().max(b.scale());
        let ((na, ma), (nb, mb)) = (parts(a), parts(b));
        let ma = scale_up(ma, scale - a.scale());
        let mb = scale_up(mb, scale - b.scale());
        // a − b = a + (−b).
        let nb = !nb;
        let (negative, magnitude) = if na == nb {
            (na, ma.plus(mb))
        } else if ma >= mb {
            (na, ma.minus(mb))
        } else {
            (nb, mb.minus(ma))
        };
        Self {
            negative,
            magnitude,
            scale,
        }
    }
}

fn scale_up(m: Wide, by: u32) -> Wide {
    (0..by).fold(m, |w, _| w.times(10))
}

/// What a `Decimal` can say about an exact value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expected {
    /// It holds the value exactly.
    Value(Decimal),
    /// The value is `Decimal::MAX + 1` or more in magnitude.
    Range,
    /// The value is within `±Decimal::MAX` but needs more digits.
    Places,
    /// Between `MAX` and `MAX + 1`: `Decimal` rounds it to `MAX`, so either.
    RangeOrPlaces,
}

/// 2^96, one past the largest mantissa.
const MANTISSA_LIMIT: Wide = Wide([0, 1 << 32, 0, 0]);

fn expect(e: Exact) -> Expected {
    let (mut m, mut s) = (e.magnitude, e.scale);
    while s > 0 && (s > 28 || m >= MANTISSA_LIMIT) {
        let (q, r) = m.div10();
        if r != 0 {
            break;
        }
        (m, s) = (q, s - 1);
    }
    if s <= 28 && m < MANTISSA_LIMIT {
        let v = i128::try_from(m.to_u128().expect("below 2^96")).expect("below 2^96");
        return Expected::Value(Decimal::from_i128_with_scale(
            if e.negative { -v } else { v },
            s,
        ));
    }
    // The integer part, and whether anything follows the point.
    let (mut whole, mut fraction) = (e.magnitude, false);
    for _ in 0..e.scale {
        let (q, r) = whole.div10();
        fraction |= r != 0;
        whole = q;
    }
    let max = MANTISSA_LIMIT.minus(Wide::from_u128(1));
    match whole.cmp(&max) {
        Ordering::Less => Expected::Places,
        Ordering::Equal if !fraction => Expected::Places,
        Ordering::Equal => Expected::RangeOrPlaces,
        Ordering::Greater => Expected::Range,
    }
}

fn agrees(got: Result<Decimal, Inexact>, want: Expected) -> bool {
    match (got, want) {
        (Ok(d), Expected::Value(v)) => d == v,
        (Err(Inexact::Range), Expected::Range | Expected::RangeOrPlaces)
        | (Err(Inexact::Places), Expected::Places | Expected::RangeOrPlaces) => true,
        _ => false,
    }
}

/// Decimals that reach every class: everyday, full 96-bit, mantissas made of
/// 2s and 5s (whose products carry the trailing zeros that let a product past
/// 2^127 fit), and the fixed points.
fn any_decimal() -> impl Strategy<Value = Decimal> {
    prop_oneof![
        (any::<i64>(), 0u32..=28).prop_map(|(m, s)| Decimal::new(m, s)),
        (
            any::<u32>(),
            any::<u32>(),
            any::<u32>(),
            any::<bool>(),
            0u32..=28
        )
            .prop_map(|(lo, mid, hi, neg, s)| Decimal::from_parts(lo, mid, hi, neg, s)),
        (0u32..=41, 0u32..=95, 0u32..=28, any::<bool>()).prop_map(|(p5, p2, s, neg)| {
            let five = 5u128.pow(p5);
            let room = 96 - (128 - five.leading_zeros());
            let m = i128::try_from(five << (p2 % (room + 1))).expect("below 2^96");
            Decimal::from_i128_with_scale(if neg { -m } else { m }, s)
        }),
        prop::sample::select(vec![
            Decimal::ZERO,
            Decimal::new(0, 2),
            Decimal::new(0, 28),
            Decimal::ONE,
            Decimal::new(1, 28),
            Decimal::new(-1, 28),
            Decimal::MAX,
            Decimal::MIN,
        ]),
    ]
}

/// An exact value as its sign and decimal digits: the integer part without
/// leading zeros, the fraction without trailing zeros. `None` for zero.
fn digits(e: Exact) -> Option<(bool, String, String)> {
    let (mut m, mut text) = (e.magnitude, String::new());
    while m != Wide::from_u128(0) {
        let (q, r) = m.div10();
        text.insert(0, char::from(b'0' + u8::try_from(r).expect("a digit")));
        m = q;
    }
    if text.is_empty() {
        return None;
    }
    let point = usize::try_from(e.scale).expect("small");
    let text = format!("{}{text}", "0".repeat(point.saturating_sub(text.len())));
    let (whole, fraction) = text.split_at(text.len() - point);
    Some((
        e.negative,
        whole.trim_start_matches('0').to_owned(),
        fraction.trim_end_matches('0').to_owned(),
    ))
}

/// `a × b` against `c × d`, by comparing the products' decimal digits.
fn oracle_cmp(a: Decimal, b: Decimal, c: Decimal, d: Decimal) -> Ordering {
    let magnitude = |(_, w, f): &(bool, String, String)| (w.len(), w.clone(), f.clone());
    match (digits(Exact::product(a, b)), digits(Exact::product(c, d))) {
        (None, None) => Ordering::Equal,
        (None, Some((n, ..))) => {
            if n {
                Ordering::Greater
            } else {
                Ordering::Less
            }
        }
        (Some((n, ..)), None) => {
            if n {
                Ordering::Less
            } else {
                Ordering::Greater
            }
        }
        (Some(x), Some(y)) => match (x.0, y.0) {
            (true, false) => Ordering::Less,
            (false, true) => Ordering::Greater,
            (false, false) => magnitude(&x).cmp(&magnitude(&y)),
            (true, true) => magnitude(&y).cmp(&magnitude(&x)),
        },
    }
}

/// Two products that are equal or nearly so, which independent draws never
/// are: the factors swapped, a factor of ten moved between them across scales,
/// both factors padded with zeros to scale 28 (products up to 56 places apart),
/// or one factor nudged by its last place.
fn product_pairs() -> impl Strategy<Value = (Decimal, Decimal, Decimal, Decimal)> {
    let rescaled = |d: Decimal, by: i32| {
        let s = i64::from(d.scale()) + i64::from(by);
        u32::try_from(s)
            .ok()
            .filter(|&s| s <= 28)
            .map(|s| Decimal::from_i128_with_scale(d.mantissa(), s))
    };
    // `d` with zeros appended up to scale 28, as far as the mantissa allows.
    let padded = |d: Decimal| {
        let mut p = d;
        while p.scale() < 28 {
            match p
                .mantissa()
                .checked_mul(10)
                .filter(|m| m.unsigned_abs() < 1 << 96)
            {
                Some(m) => p = Decimal::from_i128_with_scale(m, p.scale() + 1),
                None => break,
            }
        }
        p
    };
    let nudged = |d: Decimal, up: bool| {
        let ulp = Decimal::from_i128_with_scale(1, d.scale());
        if up {
            d.checked_add(ulp)
        } else {
            d.checked_sub(ulp)
        }
        .unwrap_or(d)
    };
    (
        any_decimal(),
        any_decimal(),
        any_decimal(),
        any_decimal(),
        0u8..6,
        any::<bool>(),
    )
        .prop_map(move |(a, b, c, d, how, up)| match how {
            0 => (a, b, c, d),
            1 => (a, b, b, a),
            2 => match (rescaled(a, -1), rescaled(b, 1)) {
                (Some(c), Some(d)) => (a, b, c, d),
                _ => (a, b, b, a),
            },
            3 => (a, b, a, nudged(b, up)),
            4 => (a, b, padded(a), padded(b)),
            _ => (a, b, padded(a), nudged(padded(b), up)),
        })
}

fn config() -> ProptestConfig {
    let cases = std::env::var("PROPTEST_CASES")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(10_000);
    ProptestConfig {
        cases,
        ..ProptestConfig::default()
    }
}

proptest! {
    #![proptest_config(config())]

    #[test]
    fn exact_mul_is_the_oracles(a in any_decimal(), b in any_decimal()) {
        let (got, want) = (exact_mul(a, b), expect(Exact::product(a, b)));
        prop_assert!(agrees(got, want), "{a} × {b}: {got:?}, oracle {want:?}");
    }

    #[test]
    fn exact_sub_is_the_oracles(a in any_decimal(), b in any_decimal()) {
        let (got, want) = (exact_sub(a, b), expect(Exact::difference(a, b)));
        prop_assert!(agrees(got, want), "{a} − {b}: {got:?}, oracle {want:?}");
    }

    #[test]
    fn cmp_products_is_the_oracles((a, b, c, d) in product_pairs()) {
        let (got, want) = (cmp_products(a, b, c, d), oracle_cmp(a, b, c, d));
        prop_assert_eq!(got, want, "{} × {} against {} × {}", a, b, c, d);
    }

    #[test]
    fn exact_sum_is_the_sum_of_cents(cents in prop::collection::vec(any::<i64>(), 0..=64)) {
        let want: i128 = cents.iter().map(|&c| i128::from(c)).sum();
        let got = exact_sum(cents.iter().map(|&c| InvoiceAmount::from_minor_units(c)));
        prop_assert_eq!(got, Decimal::from_i128_with_scale(want, 2));
    }
}

/// Dropped digits that cancel across two scales: each operand alone has a
/// non-zero digit below the result's last place (`.5`, `.50`), and their sum
/// does not. The random generators rarely build such a pair, so a check of each
/// operand on its own would survive them.
#[test]
fn dropped_digits_that_cancel_across_scales_are_exact() {
    let a: Decimal = "7900000000000000000000000000.5".parse().expect("a");
    let b: Decimal = "-40000000000000000000000000.50".parse().expect("b");
    let want: Decimal = "7940000000000000000000000001".parse().expect("sum");
    assert_eq!(expect(Exact::difference(a, b)), Expected::Value(want));
    assert_eq!(exact_sub(a, b), Ok(want));
    // The same digits without the cancelling partner are owed a refusal.
    let c: Decimal = "-40000000000000000000000000.40".parse().expect("c");
    assert_eq!(exact_sub(a, c), Err(Inexact::Places));
}

/// The oracle on values checked by hand.
#[test]
fn the_oracle_fits_and_classifies() {
    let max = Wide::from_u128((1 << 96) - 1);
    let exact = |m: Wide, scale: u32| Exact {
        negative: false,
        magnitude: m,
        scale,
    };
    assert_eq!(expect(exact(max, 0)), Expected::Value(Decimal::MAX));
    // MAX + 0.5, MAX + 1.
    assert_eq!(
        expect(exact(max.times(10).plus(Wide::from_u128(5)), 1)),
        Expected::RangeOrPlaces
    );
    assert_eq!(
        expect(exact(max.plus(Wide::from_u128(1)), 0)),
        Expected::Range
    );
    // 1e-29 needs a 29th place.
    assert_eq!(expect(exact(Wide::from_u128(1), 29)), Expected::Places);
    // 11 · 10^28 at scale 28 is 11, once its zeros go.
    assert_eq!(
        expect(exact(scale_up(Wide::from_u128(11), 28), 28)),
        Expected::Value(Decimal::from(11))
    );
    // 2^25 · 10^19, a product past 2^127 that fits.
    assert_eq!(
        expect(Exact::product(
            Decimal::from_i128_with_scale(30_517_578_125_000_000_000_000_000, 12),
            Decimal::from(10_995_116_277_760_i64),
        )),
        Expected::Value(Decimal::from_i128_with_scale(
            33_554_432 * 10_i128.pow(19),
            0
        ))
    );
    assert_eq!(scale_up(Wide::from_u128(1), 2), Wide::from_u128(100));
    // Negative zero is zero.
    assert_eq!(
        expect(Exact::difference(Decimal::new(-0, 3), Decimal::ZERO)),
        Expected::Value(Decimal::ZERO)
    );
}
