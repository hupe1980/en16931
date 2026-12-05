//! The arithmetic the VAT-derivation rules share, written the way the
//! artefacts write it:
//!
//! ```xpath
//! round(abs(TaxableAmount) * (Percent div 100) * 10 * 10) div 100
//! ```
//!
//! guarded by `round(Percent) = 0` for the zero-rate branch. XPath's `round`
//! sends ties towards +∞, which no `rust_decimal::RoundingStrategy` matches:
//!
//! | | `round(0.5)` | `round(2.5)` | `round(-0.5)` |
//! |---|---|---|---|
//! | XPath `fn:round` | `1` | `3` | `0` |
//! | `Decimal::round` — banker's | `0` | `2` | `0` |
//! | half away from zero | `1` | `3` | `-1` |
//!
//! A 0.5 % VAT rate is the case that tells them apart.

use core::cmp::Ordering;

use rust_decimal::Decimal;

use crate::InvoiceAmount;

/// The ±1.00 the artefacts allow on `BR-CO-17` and the category `-08`/`-09`
/// rows. Not in EN 16931-1 §6.4.2, which states a plain equation.
pub(crate) const VAT_TOLERANCE: Decimal = Decimal::ONE;

/// `0.5`, as the constant `floor(x + 0.5)` needs.
const HALF: Decimal = Decimal::from_parts(5, 0, 0, false, 1);

/// XPath's `fn:round` — `floor(x + 0.5)`, ties towards +∞. Taken as
/// `floor(x)`, plus one when the fraction is at least a half: `x + 0.5`
/// itself would round when `x` has 28 places. Returns `x` unchanged if the
/// result overflows.
pub(crate) fn xpath_round(x: Decimal) -> Decimal {
    let floor = x.floor();
    if x - floor >= HALF {
        floor.checked_add(Decimal::ONE).unwrap_or(x)
    } else {
        floor
    }
}

/// Why a product or difference cannot be taken exactly.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Inexact {
    /// It exceeds `Decimal`'s range.
    Range,
    /// It is exact only with more than the 28 places a `Decimal` holds.
    Places,
}

impl Inexact {
    /// The advice for a finding that could not be checked for this reason.
    pub(crate) const fn hint(self) -> &'static str {
        match self {
            Self::Range => BEYOND_RANGE,
            Self::Places => BEYOND_PLACES,
        }
    }
}

/// Advice for a finding whose expected amount exceeds a `Decimal`'s range.
pub(crate) const BEYOND_RANGE: &str =
    "The expected amount exceeds the range of a decimal, so it cannot be checked.";

/// Advice for a finding whose expected amount is exact only with more places
/// than a `Decimal` holds.
const BEYOND_PLACES: &str = "The expected amount needs more than the 28 decimal places a \
     decimal holds, so it cannot be checked exactly.";

/// The artefacts' derived VAT amount: `round(|base| × rate ÷ 100 × 100) ÷ 100`.
///
/// Computed as the equivalent `round(|base| × rate) ÷ 100`. An error when the
/// product is not exact ([`exact_mul`]); callers report that group.
pub(crate) fn derived_vat(base: Decimal, rate: Decimal) -> Result<Decimal, Inexact> {
    exact_mul(base.abs(), rate).map(|product| xpath_round(product) / Decimal::ONE_HUNDRED)
}

/// `a × b` when a `Decimal` holds it exactly: an error when it overflows, or
/// when it needs more than 28 places, which `rust_decimal` would round without
/// saying so. For the rules that compare exactly or round to a cent; a rule
/// with a slack compares products instead ([`cmp_products`]).
///
/// Held to an independent 256-bit oracle by `arith_oracle`, with `exact_sub`.
pub(crate) fn exact_mul(a: Decimal, b: Decimal) -> Result<Decimal, Inexact> {
    // A zero factor gives an exact zero, whatever scale `rust_decimal` keeps.
    if a.is_zero() || b.is_zero() {
        return Ok(Decimal::ZERO);
    }
    let product = a.checked_mul(b).ok_or(Inexact::Range)?;
    // The exact product has the scale `a.scale() + b.scale()`. To hold it,
    // `rust_decimal` drops its lowest digits; the product is exact when each
    // of them is zero, that is when the mantissas have as many factors of 2
    // and of 5 between them.
    let dropped = (a.scale() + b.scale()).saturating_sub(product.scale());
    let (ma, mb) = (a.mantissa().unsigned_abs(), b.mantissa().unsigned_abs());
    let holds = |prime: u128| factors(ma, prime) + factors(mb, prime) >= dropped;
    if holds(2) && holds(5) {
        Ok(product)
    } else {
        Err(Inexact::Places)
    }
}

/// How often `prime` divides `m`, which is not zero.
fn factors(mut m: u128, prime: u128) -> u32 {
    let mut count = 0;
    while m.is_multiple_of(prime) {
        m /= prime;
        count += 1;
    }
    count
}

/// `a − b` when a `Decimal` holds it exactly, as [`exact_mul`].
pub(crate) fn exact_sub(a: Decimal, b: Decimal) -> Result<Decimal, Inexact> {
    let difference = a.checked_sub(b).ok_or(Inexact::Range)?;
    // The exact difference has the larger scale of the two; the digits
    // `rust_decimal` drops below the result's scale must all be zero.
    let scale = a.scale().max(b.scale());
    let dropped = scale.saturating_sub(difference.scale());
    let modulus = 10_i128.pow(dropped);
    // A value at `scale`, modulo `modulus`: its mantissa shifted to that scale.
    let rest = |d: Decimal| {
        let shift = scale - d.scale();
        if shift >= dropped {
            0
        } else {
            d.mantissa().rem_euclid(10_i128.pow(dropped - shift)) * 10_i128.pow(shift)
        }
    };
    if (rest(a) - rest(b)).rem_euclid(modulus) == 0 {
        Ok(difference)
    } else {
        Err(Inexact::Places)
    }
}

/// The exact sum of `amounts`. Each fits an `i64` of cents, so a `Decimal`
/// holds the sum of more amounts than a document can carry, where a sum of
/// [`InvoiceAmount`]s overflows and would leave its rule unchecked.
pub(crate) fn exact_sum(amounts: impl IntoIterator<Item = InvoiceAmount>) -> Decimal {
    amounts.into_iter().fold(Decimal::new(0, 2), |sum, amount| {
        sum + amount.into_decimal()
    })
}

/// `a × b` against `c × d`, exactly.
///
/// For the rules that compare within a slack: a quotient bounded by a slack is
/// a product compared with a product (`q × p ÷ b ≤ u` is `q × p ≤ u × b` for a
/// positive `b`), so no product is rounded and nothing overflows. Each product
/// is taken in 512 bits: two 96-bit mantissas and a scale difference of at most
/// 56 places (`10⁵⁶ < 2¹⁸⁷`) need 379.
///
/// Held to an independent 256-bit oracle by `arith_oracle`.
pub(crate) fn cmp_products(a: Decimal, b: Decimal, c: Decimal, d: Decimal) -> Ordering {
    let sign = |x: Decimal, y: Decimal| match (
        x.is_zero() || y.is_zero(),
        x.is_sign_negative() == y.is_sign_negative(),
    ) {
        (true, _) => 0,
        (false, true) => 1,
        (false, false) => -1,
    };
    let (left, right) = (sign(a, b), sign(c, d));
    if left != right || left == 0 {
        return left.cmp(&right);
    }
    let scale = (a.scale() + b.scale()).max(c.scale() + d.scale());
    let magnitudes = magnitude(a, b, scale).cmp(&magnitude(c, d, scale));
    if left > 0 {
        magnitudes
    } else {
        magnitudes.reverse()
    }
}

/// `|x × y|` as a 512-bit integer at `scale` places, most significant limb first.
fn magnitude(x: Decimal, y: Decimal, scale: u32) -> [u64; 8] {
    let limbs = |m: u128| [m as u64, (m >> 64) as u64];
    let (mx, my) = (
        limbs(x.mantissa().unsigned_abs()),
        limbs(y.mantissa().unsigned_abs()),
    );
    // Little-endian while computing.
    let mut n = [0_u64; 8];
    for (i, &u) in mx.iter().enumerate() {
        let mut carry = 0_u128;
        for (j, &v) in my.iter().enumerate() {
            let t = u128::from(n[i + j]) + u128::from(u) * u128::from(v) + carry;
            n[i + j] = t as u64;
            carry = t >> 64;
        }
        n[i + 2] = carry as u64;
    }
    let mut shift = scale - x.scale() - y.scale();
    while shift > 0 {
        let step = shift.min(19);
        let k = 10_u64.pow(step);
        let mut carry = 0_u128;
        for limb in &mut n {
            let t = u128::from(*limb) * u128::from(k) + carry;
            *limb = t as u64;
            carry = t >> 64;
        }
        debug_assert_eq!(carry, 0, "379 bits fit 512");
        shift -= step;
    }
    n.reverse();
    n
}

/// Whether a stated VAT amount is within the artefacts' ±1.00 of `expected`.
///
/// Strict, as the artefacts write it: a difference of exactly 1.00 fails.
pub(crate) fn within_vat_tolerance(stated: Decimal, expected: Decimal) -> bool {
    (stated - expected).abs() < VAT_TOLERANCE
}

#[cfg(test)]
mod tests {
    use rust_decimal::dec;

    use super::*;

    #[test]
    fn ties_go_towards_positive_infinity() {
        assert_eq!(xpath_round(dec!(0.5)), dec!(1));
        assert_eq!(xpath_round(dec!(2.5)), dec!(3));
        assert_eq!(xpath_round(dec!(-0.5)), dec!(0));
        assert_eq!(xpath_round(dec!(-1.5)), dec!(-1));
        assert_eq!(xpath_round(dec!(0.4)), dec!(0));
        assert_eq!(xpath_round(dec!(0.6)), dec!(1));
        assert_eq!(xpath_round(dec!(-0.6)), dec!(-1));
        assert_eq!(xpath_round(dec!(19)), dec!(19));
    }

    /// 1.01 × 1.4851485148514851485148514851 is just below 1.5; rounded to
    /// `Decimal`'s 28 places it would be 1.5 and round up to 0.02.
    #[test]
    fn a_product_beyond_decimal_precision_is_not_rounded_silently() {
        assert_eq!(
            derived_vat(dec!(1.01), dec!(1.4851485148514851485148514851)),
            Err(Inexact::Places)
        );
    }

    /// A zero factor or two equal values give an exact zero (CEN's
    /// `BIS_Billing_30-Telefoni.xml` has 693.8 × 0).
    #[test]
    fn zero_is_exact() {
        assert_eq!(exact_mul(dec!(693.8), dec!(0)), Ok(Decimal::ZERO));
        assert_eq!(exact_sub(dec!(1.50), dec!(1.5)), Ok(Decimal::ZERO));
    }

    #[test]
    fn a_rate_of_half_a_per_cent_is_not_a_zero_rate() {
        assert_ne!(xpath_round(dec!(0.5)), Decimal::ZERO);
        assert_eq!(derived_vat(dec!(1000.00), dec!(0.5)), Ok(dec!(5)));
    }

    #[test]
    fn the_derivation_is_taken_on_absolute_values() {
        assert_eq!(
            derived_vat(dec!(-1000.00), dec!(19)),
            derived_vat(dec!(1000.00), dec!(19))
        );
    }

    #[test]
    fn a_full_currency_unit_of_slack_excludes_its_own_boundary() {
        assert!(within_vat_tolerance(dec!(190.99), dec!(190.00)));
        assert!(!within_vat_tolerance(dec!(191.00), dec!(190.00)));
        assert!(!within_vat_tolerance(dec!(189.00), dec!(190.00)));
    }

    /// The exact product needs scale 30; `rust_decimal` drops its two trailing
    /// zeros, and nothing else.
    #[test]
    fn a_product_that_drops_only_zeros_is_exact() {
        assert_eq!(
            exact_mul(dec!(0.20), dec!(5.0000000000000000000000000005)),
            Ok(dec!(1.0000000000000000000000000001))
        );
        assert_eq!(
            derived_vat(dec!(0.20), dec!(5.0000000000000000000000000005)),
            Ok(dec!(0.01))
        );
    }

    /// The exact difference needs 29 digits at scale 28; `rust_decimal` drops
    /// its trailing zero, or rounds a digit that is not one.
    #[test]
    fn a_difference_that_drops_only_zeros_is_exact() {
        let gross = dec!(4.0000000000000000000000000005);
        assert_eq!(
            exact_sub(gross, -gross),
            Ok(dec!(8.000000000000000000000000001))
        );
        assert_eq!(
            exact_sub(gross, dec!(-4.0000000000000000000000000004)),
            Err(Inexact::Places)
        );
    }

    /// `x + 0.5` would round 7.4999…9 (28 nines after the point) to 8 before
    /// `floor`; XPath's `round` gives 7.
    #[test]
    fn rounding_half_up_rounds_once() {
        assert_eq!(xpath_round(dec!(7.4999999999999999999999999999)), dec!(7));
        assert_eq!(xpath_round(dec!(-7.5000000000000000000000000001)), dec!(-8));
        assert_eq!(
            derived_vat(dec!(1.00), dec!(7.4999999999999999999999999999)),
            Ok(dec!(0.07))
        );
    }

    /// Every everyday base and rate derives its tax; none is refused.
    #[test]
    fn every_everyday_rate_derives_a_tax() {
        let bases = [
            dec!(0.01),
            dec!(1.00),
            dec!(99.99),
            dec!(1234.56),
            dec!(-500.00),
            dec!(1000000.00),
        ];
        let rates = [
            dec!(0),
            dec!(0.5),
            dec!(2.75),
            dec!(3.8),
            dec!(5),
            dec!(7),
            dec!(7.7),
            dec!(10),
            dec!(16),
            dec!(19),
            dec!(20),
            dec!(21),
            dec!(25.5),
        ];
        for base in bases {
            for rate in rates {
                assert!(derived_vat(base, rate).is_ok(), "{base} × {rate} %");
            }
        }
    }

    /// Beyond the range is `Range`, beyond the places `Places`.
    #[test]
    fn the_reason_tells_range_from_places() {
        assert_eq!(exact_mul(Decimal::MAX, dec!(2)), Err(Inexact::Range));
        assert_eq!(exact_sub(Decimal::MAX, dec!(-1)), Err(Inexact::Range));
        assert_eq!(
            derived_vat(dec!(101.01), dec!(19.333333333333333333333333333)),
            Err(Inexact::Places)
        );
    }

    /// The mantissas multiply past 2^127, yet the product, 2^25 · 10^19,
    /// fits once its trailing zeros go; so does 2^90 · 5^38 = 2^52 · 10^38.
    #[test]
    fn a_product_past_2_pow_127_that_fits_is_exact() {
        let (a, b) = (dec!(30517578125000.000000000000), dec!(10995116277760));
        let product = dec!(335544320000000000000000000.00);
        assert_eq!(exact_mul(a, b), Ok(product));
        assert_eq!(exact_mul(-a, b), Ok(-product));
        assert_eq!(exact_mul(-a, -b), Ok(product));
        let (a, b) = (
            Decimal::from_i128_with_scale(1 << 90, 28),
            Decimal::from_i128_with_scale(5_i128.pow(38), 28),
        );
        assert_eq!(
            exact_mul(a, b),
            Ok(Decimal::from_i128_with_scale(1 << 52, 18))
        );
    }

    #[test]
    fn the_edges_of_the_range_and_the_places() {
        let tiny = Decimal::new(1, 28);
        assert_eq!(
            exact_mul(Decimal::new(0, 28), Decimal::MAX),
            Ok(Decimal::ZERO)
        );
        assert_eq!(exact_mul(Decimal::MAX, Decimal::ONE), Ok(Decimal::MAX));
        assert_eq!(exact_mul(Decimal::MIN, Decimal::ONE), Ok(Decimal::MIN));
        assert_eq!(exact_sub(Decimal::MAX, Decimal::ZERO), Ok(Decimal::MAX));
        assert_eq!(exact_mul(Decimal::MAX, dec!(2)), Err(Inexact::Range));
        assert_eq!(exact_mul(tiny, dec!(0.5)), Err(Inexact::Places));
        // A mantissa product past 2^128 (the one in [2^127, 2^128) is the
        // test above), exact once its zeros go, both signs.
        let (a, b) = (
            dec!(472236648286964521369600),
            dec!(40000.000000000000000000000),
        );
        let product = dec!(18889465931478580854784000000);
        assert_eq!(exact_mul(a, b), Ok(product));
        assert_eq!(exact_mul(a, -b), Ok(-product));
        // 2^90 aligned to scale 28 passes 2^127, and 2^90 − 0.5 fits at
        // scale 1; 2^95 − 0.5 would need 30 digits.
        let half = dec!(0.5000000000000000000000000000);
        for (m, want) in [
            (1_i128 << 90, Ok(dec!(1237940039285380274899124223.5))),
            (1_i128 << 95, Err(Inexact::Places)),
        ] {
            let big = Decimal::from_i128_with_scale(m, 0);
            assert_eq!(exact_sub(big, half), want);
            assert_eq!(exact_sub(-big, -half), want.map(|d| -d));
        }
    }
}
