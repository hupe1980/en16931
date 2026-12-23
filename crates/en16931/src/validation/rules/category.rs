//! The nine VAT category families — `BR-S-*`, `BR-Z-*`, `BR-E-*`, `BR-AE-*`,
//! `BR-IC-*`, `BR-G-*`, `BR-O-*`, `BR-IG-*`, `BR-IP-*` — plus `BR-B-*`.
//!
//! EN 16931-1 §6.4.3 writes nine parallel tables with the same ten rows. Here
//! each row is one checker parameterised by a [`CategoryProfile`], and a macro
//! emits a [`crate::validation::Rule`] per category under its real id:
//!
//! | Row | Taxed (`S`, `L`, `M`) | Zero-tax (`Z`, `E`, `AE`, `K`, `G`, `O`) |
//! |---|---|---|
//! | `-01` groups | at least one (may repeat per rate) | exactly one |
//! | `-05/06/07` rate | `S` > 0; `L`/`M` ≥ 0 | `= 0`, except `O`: absent |
//! | `-08` base | grouped by (category, rate) | grouped by category alone |
//! | `-09` tax | `= base × rate`, ±1.00 | `= 0`, exact |
//! | `-10` reason | forbidden | required |

use rust_decimal::Decimal;

use crate::bt::{Group, Path};
use crate::invoice::{Invoice, VatBreakdown, terms as bt};
use crate::validation::{Findings, Rule, RuleId, Severity, Source};
use crate::{Percentage, VatCategory};

use super::arith::{derived_vat, exact_sum, within_vat_tolerance};

/// How many BG-23 groups a category may occupy — the `-01` row.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Groups {
    /// *"shall contain … at least one"* — the category may appear at several rates.
    AtLeastOne,
    /// *"shall contain … exactly one"* — the category has a single rate, zero.
    ExactlyOne,
}

/// What the `-05` / `-06` / `-07` rows require of a rate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateRule {
    /// `BR-S-05`: *"shall be greater than zero"*.
    Positive,
    /// `BR-Z-05` and friends: *"shall be 0 (zero)"*.
    Zero,
    /// `BR-IG-05` / `BR-IP-05`: *"shall be 0 (zero) or greater than zero"*.
    ZeroOrPositive,
    /// `BR-O-05`: *"shall not contain"* a rate at all — absent, not zero.
    Absent,
}

/// What the `-09` row requires of the tax amount.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TaxRule {
    /// *"shall equal 0 (zero)"*, exactly.
    Zero,
    /// *"shall equal the taxable amount multiplied by the rate"*, ±1.00.
    Derived,
}

/// One row of §6.4.3 — everything that differs between the nine tables.
#[derive(Debug, Clone, Copy)]
pub struct CategoryProfile {
    /// Which category.
    pub category: VatCategory,
    /// `-01`.
    pub groups: Groups,
    /// `-05` / `-06` / `-07`.
    pub rate: RateRule,
    /// `-09`.
    pub tax: TaxRule,
}

impl CategoryProfile {
    /// Whether `-08` groups by `(category, rate)` rather than by category alone
    /// (true where `-01` says *"at least one"*). [`crate::reconcile`](mod@crate::reconcile)
    /// groups BG-23 the same way.
    #[must_use]
    pub const fn grouped_by_rate(self) -> bool {
        matches!(self.groups, Groups::AtLeastOne)
    }
}

/// The nine tables, as data (also used by the reconciler).
#[must_use]
pub const fn profile(category: VatCategory) -> CategoryProfile {
    use RateRule::{Absent, Positive, Zero as RZero, ZeroOrPositive};
    use TaxRule::{Derived, Zero as TZero};
    use VatCategory::*;
    let (groups, rate, tax) = match category {
        Standard => (Groups::AtLeastOne, Positive, Derived),
        CanaryIslands | CeutaMelilla => (Groups::AtLeastOne, ZeroOrPositive, Derived),
        ZeroRated | Exempt | ReverseCharge | IntraCommunity | Export => {
            (Groups::ExactlyOne, RZero, TZero)
        }
        OutOfScope => (Groups::ExactlyOne, Absent, TZero),
        // Never consulted: `B` has only `BR-B-01`/`-02`, no rate or tax rule.
        SplitPayment => (Groups::AtLeastOne, ZeroOrPositive, Derived),
    };
    CategoryProfile {
        category,
        groups,
        rate,
        tax,
    }
}

// ── Shared checkers, one per row ──────────────────────────────────────────────

/// Every `(category, rate)` a line, allowance or charge uses.
fn used_in_content(inv: &Invoice, cat: VatCategory) -> Vec<Option<Percentage>> {
    let mut v: Vec<_> = inv
        .lines
        .iter()
        .map(|l| &l.vat)
        .chain(inv.allowances.iter().map(|a| &a.vat))
        .chain(inv.charges.iter().map(|c| &c.vat))
        .filter(|v| v.semantics() == Some(cat))
        .map(|v| v.rate)
        .collect();
    v.sort();
    v.dedup();
    v
}

/// `-01` — the breakdown must contain the right number of groups for a category
/// that appears in the content, and none for one that does not.
///
/// The rule's text asks only the first; the second is what CEN's assertion adds,
/// for the taxed categories in UBL and for the others in CII ([`Binding`]).
///
/// [`Binding`]: crate::validation::Binding
pub fn check_groups(inv: &Invoice, p: CategoryProfile, f: &mut Findings<'_>) {
    let groups = inv
        .vat_breakdown
        .iter()
        .filter(|e| e.semantics() == Some(p.category))
        .count();
    let unused = groups > 0 && used_in_content(inv, p.category).is_empty();
    let taxed = p.grouped_by_rate();
    if unused {
        let forbidden = if taxed {
            f.binding().ubl()
        } else {
            f.binding().cii()
        };
        if forbidden {
            f.arithmetic(
                Path::group(Group::VatBreakdown),
                "no group, as no line, allowance or charge has this category",
                groups,
            );
            return;
        }
    } else if groups == 0 && used_in_content(inv, p.category).is_empty() {
        return;
    }
    let ok = match p.groups {
        Groups::AtLeastOne => groups >= 1,
        Groups::ExactlyOne => groups == 1,
    };
    if !ok {
        f.arithmetic(
            Path::group(Group::VatBreakdown),
            match p.groups {
                Groups::AtLeastOne => "at least one group",
                Groups::ExactlyOne => "exactly one group",
            },
            groups,
        );
    }
}

/// Which of a line, an allowance or a charge a row governs; each has its own
/// rule id.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RateContext {
    /// `-05` — BT-152 on an invoice line.
    Line,
    /// `-06` — BT-96 on a document level allowance.
    Allowance,
    /// `-07` — BT-103 on a document level charge.
    Charge,
}

/// `-05` / `-06` / `-07` — the rate, in one of the three contexts.
pub fn check_rate(inv: &Invoice, p: CategoryProfile, ctx: RateContext, f: &mut Findings<'_>) {
    let ok = |rate: Option<Percentage>| match p.rate {
        RateRule::Positive => rate.is_some_and(Percentage::is_positive),
        RateRule::Zero => rate.is_some_and(Percentage::is_zero),
        RateRule::ZeroOrPositive => rate.is_some_and(|r| !r.is_negative()),
        // "shall not contain" — absent, which is not the same as zero.
        RateRule::Absent => rate.is_none(),
    };
    match ctx {
        RateContext::Line => {
            for (i, line) in inv.lines.iter().enumerate() {
                if line.vat.semantics() == Some(p.category) && !ok(line.vat.rate) {
                    f.at(Path::at_term(Group::Line, i, bt::LINE_VAT_RATE));
                }
            }
            for (i, line) in inv.extensions.grouping_lines.iter().enumerate() {
                if let Some(vat) = &line.vat
                    && vat.semantics() == Some(p.category)
                    && !ok(vat.rate)
                {
                    f.at(Path::at_term(Group::GroupingLine, i, bt::LINE_VAT_RATE));
                }
            }
        }
        RateContext::Allowance => {
            for (i, a) in inv.allowances.iter().enumerate() {
                if a.vat.semantics() == Some(p.category) && !ok(a.vat.rate) {
                    f.at(Path::at_term(
                        Group::DocumentAllowance,
                        i,
                        bt::ALLOWANCE_VAT_RATE,
                    ));
                }
            }
        }
        RateContext::Charge => {
            for (i, c) in inv.charges.iter().enumerate() {
                if c.vat.semantics() == Some(p.category) && !ok(c.vat.rate) {
                    f.at(Path::at_term(Group::DocumentCharge, i, bt::CHARGE_VAT_RATE));
                }
            }
        }
    }
}

/// What the `-02` / `-03` / `-04` rows require of the seller's and buyer's tax
/// identifiers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum IdentifierRule {
    /// `S`, `Z`, `E`, `AF`, `AG`: BT-31, BT-32 **or** BT-63.
    SellerAny,
    /// `G`: BT-31 **or** BT-63 — the tax registration identifier is not enough
    /// for an export.
    SellerVatOnly,
    /// `AE`: the seller set **and** (BT-48 or BT-47) — the buyer accounts for
    /// the tax, so the buyer must be identified too.
    SellerAnyAndBuyer,
    /// `IC`: (BT-31 or BT-63) **and** BT-48.
    SellerVatAndBuyerVat,
    /// `O`: BT-31, BT-63 and BT-48 shall **not** be present at all.
    NoneAllowed,
}

/// `-02` / `-03` / `-04` — the identifier requirement, in one of the three
/// contexts.
pub fn check_identifiers(
    inv: &Invoice,
    p: CategoryProfile,
    ctx: RateContext,
    f: &mut Findings<'_>,
) {
    let present = match ctx {
        RateContext::Line => inv
            .lines
            .iter()
            .any(|l| l.vat.semantics() == Some(p.category)),
        RateContext::Allowance => inv
            .allowances
            .iter()
            .any(|a| a.vat.semantics() == Some(p.category)),
        RateContext::Charge => inv
            .charges
            .iter()
            .any(|c| c.vat.semantics() == Some(p.category)),
    };
    if !present {
        return;
    }

    let seller_vat = inv.seller.vat_identifier.is_some();
    let seller_tax = inv.seller.tax_registration.is_some();
    let rep_vat = inv
        .tax_representative
        .as_ref()
        .is_some_and(|r| r.vat_identifier.is_some());
    let buyer_vat = inv.buyer.vat_identifier.is_some();
    let buyer_legal = inv.buyer.legal_registration.is_some();

    let seller_at = Path::group_term(Group::Seller, crate::bt::BtId(31));
    let buyer_at = Path::group_term(Group::Buyer, crate::bt::BtId(48));
    // Each side is reported at its own term: a missing buyer identifier is
    // the buyer's BT-48, never the seller's BT-31.
    let (seller_ok, buyer_ok) = match identifier_rule(p.category) {
        IdentifierRule::SellerAny => (seller_vat || seller_tax || rep_vat, true),
        IdentifierRule::SellerVatOnly => (seller_vat || rep_vat, true),
        IdentifierRule::SellerAnyAndBuyer => (
            seller_vat || seller_tax || rep_vat,
            buyer_vat || buyer_legal,
        ),
        IdentifierRule::SellerVatAndBuyerVat => (seller_vat || rep_vat, buyer_vat),
        // The only row phrased as a prohibition: each present identifier is
        // reported where it stands.
        IdentifierRule::NoneAllowed => {
            if seller_vat {
                f.at(seller_at);
            }
            if rep_vat {
                f.at(Path::group_term(
                    Group::TaxRepresentative,
                    crate::bt::BtId(63),
                ));
            }
            if buyer_vat {
                f.at(buyer_at);
            }
            return;
        }
    };
    if !seller_ok {
        f.at(seller_at);
    }
    if !buyer_ok {
        f.at(buyer_at);
    }
}

/// The `-02` / `-03` / `-04` requirement for a category.
const fn identifier_rule(category: VatCategory) -> IdentifierRule {
    match category {
        VatCategory::Export => IdentifierRule::SellerVatOnly,
        VatCategory::ReverseCharge => IdentifierRule::SellerAnyAndBuyer,
        VatCategory::IntraCommunity => IdentifierRule::SellerVatAndBuyerVat,
        VatCategory::OutOfScope => IdentifierRule::NoneAllowed,
        _ => IdentifierRule::SellerAny,
    }
}

/// `-08` — BT-116 equals Σ line net + Σ charges − Σ allowances for the category
/// (and, for the categories that may repeat, the rate).
pub fn check_taxable_amount(inv: &Invoice, p: CategoryProfile, f: &mut Findings<'_>) {
    for (i, entry) in inv.vat_breakdown.iter().enumerate() {
        if entry.semantics() != Some(p.category) {
            continue;
        }
        let matches = |v: &crate::invoice::LineVat| {
            v.semantics() == Some(p.category) && (!p.grouped_by_rate() || v.rate == entry.rate)
        };
        let lines = inv
            .lines
            .iter()
            .filter(|l| matches(&l.vat))
            .map(|l| l.net_amount);
        let charges = inv
            .charges
            .iter()
            .filter(|c| matches(&c.vat))
            .map(|c| c.amount);
        let allowances = inv
            .allowances
            .iter()
            .filter(|a| matches(&a.vat))
            .map(|a| a.amount);

        let expected = exact_sum(lines.chain(charges)) - exact_sum(allowances);

        // To the cent in one syntax's artefact and ±1.00 in the other's, on the
        // signed values (`-09` takes absolutes). UBL's tolerant form also wants
        // the rate to be used at all.
        let stated = entry.taxable_amount.into_decimal();
        let (exact, wants_use) = match p.category {
            VatCategory::OutOfScope => (true, false),
            _ if p.grouped_by_rate() => (f.binding().cii(), f.binding().ubl()),
            _ => (f.binding().ubl(), false),
        };
        let used = || {
            (inv.lines.iter().map(|l| &l.vat))
                .chain(inv.charges.iter().map(|c| &c.vat))
                .chain(inv.allowances.iter().map(|a| &a.vat))
                .any(matches)
        };
        let holds = if exact {
            stated == expected
        } else {
            within_vat_tolerance(stated, expected)
        };
        if holds && wants_use && !used() {
            f.at_with_hint(
                Path::at_term(Group::VatBreakdown, i, bt::VAT_TAXABLE_AMOUNT),
                "no line, allowance or charge has this category at this rate; leave the \
                 breakdown out",
            );
        } else if !holds {
            f.arithmetic(
                Path::at_term(Group::VatBreakdown, i, bt::VAT_TAXABLE_AMOUNT),
                expected,
                entry.taxable_amount,
            );
        }
    }
}

/// `-09` — the tax amount, either exactly zero or derived from the base.
pub fn check_tax_amount(inv: &Invoice, p: CategoryProfile, f: &mut Findings<'_>) {
    for (i, entry) in inv.vat_breakdown.iter().enumerate() {
        if entry.semantics() != Some(p.category) {
            continue;
        }
        let path = Path::at_term(Group::VatBreakdown, i, bt::VAT_TAX_AMOUNT);
        match p.tax {
            TaxRule::Zero => {
                if !entry.tax_amount.is_zero() {
                    f.arithmetic(path, "0.00", entry.tax_amount);
                }
            }
            TaxRule::Derived => {
                let rate = entry.rate.map_or(Decimal::ZERO, Percentage::into_decimal);
                let expected = match derived_vat(entry.taxable_amount.into_decimal(), rate) {
                    Ok(expected) => expected,
                    Err(reason) => {
                        f.at_with_hint(path, reason.hint());
                        continue;
                    }
                };
                let stated = entry.tax_amount.into_decimal().abs();
                if !within_vat_tolerance(stated, expected) {
                    f.arithmetic(path, expected, entry.tax_amount);
                }
            }
        }
    }
}

/// `-10` — whether an exemption reason is required or forbidden.
pub fn check_exemption_reason(inv: &Invoice, p: CategoryProfile, f: &mut Findings<'_>) {
    for (i, entry) in inv.vat_breakdown.iter().enumerate() {
        if entry.semantics() != Some(p.category) {
            continue;
        }
        let has = entry.has_exemption_reason();
        let bad = (p.category.requires_exemption_reason() && !has)
            || (p.category.forbids_exemption_reason() && has);
        if bad {
            f.at(Path::at_term(Group::VatBreakdown, i, bt::EXEMPTION_REASON));
        }
    }
}

// ── Rule emission ─────────────────────────────────────────────────────────────

/// Emit one [`Rule`] per (family, row), each with its real id.
macro_rules! family {
    // `expr`, not `literal`: ids and texts are built with `concat!`.
    ($konst:ident, $id:expr, $cat:ident, $checker:ident, $text:expr, [$($t:expr),*]) => {
        #[doc = $text]
        pub static $konst: Rule = Rule {
            id: RuleId::new($id),
            severity: Severity::Fatal,
            text: $text,
            terms: &[$($t),*],
            source: Source::Both,
            eval: |inv, f| $checker(inv, profile(VatCategory::$cat), f),
        };
    };
    // The three-context rows: `-02/-03/-04` and `-05/-06/-07`.
    ($konst:ident, $id:expr, $cat:ident, $checker:ident, $ctx:ident, $text:expr, [$($t:expr),*]) => {
        #[doc = $text]
        pub static $konst: Rule = Rule {
            id: RuleId::new($id),
            severity: Severity::Fatal,
            text: $text,
            terms: &[$($t),*],
            source: Source::Both,
            eval: |inv, f| $checker(inv, profile(VatCategory::$cat), RateContext::$ctx, f),
        };
    };
}

/// Emit all ten rows of one category's table.
macro_rules! category_family {
    (
        $cat:ident, $prefix:literal, $konsts:ident,
        ids: [$($id:literal),*],
        texts: [$t01:literal, $t02:literal, $t03:literal, $t04:literal, $t05:literal,
                $t06:literal, $t07:literal, $t08:literal, $t09:literal, $t10:literal $(,)?]
    ) => {
        /// One VAT category's ten rows, each with CEN's text. Public so a caller
        /// can name a single rule — `category::s::R08` is `BR-S-08`.
        pub mod $konsts {
            use super::*;

            family!(R01, concat!($prefix, "-01"), $cat, check_groups, $t01,
                [crate::bt::BtId(118), crate::bt::BtId(151), crate::bt::BtId(95), crate::bt::BtId(102)]);

            // `ids`: the tax identifiers this category's `-02/-03/-04` read.
            family!(R02, concat!($prefix, "-02"), $cat, check_identifiers, Line, $t02,
                [$(crate::bt::BtId($id),)* crate::bt::BtId(151)]);
            family!(R03, concat!($prefix, "-03"), $cat, check_identifiers, Allowance, $t03,
                [$(crate::bt::BtId($id),)* crate::bt::BtId(95)]);
            family!(R04, concat!($prefix, "-04"), $cat, check_identifiers, Charge, $t04,
                [$(crate::bt::BtId($id),)* crate::bt::BtId(102)]);

            family!(R05, concat!($prefix, "-05"), $cat, check_rate, Line, $t05,
                [crate::bt::BtId(152), crate::bt::BtId(151)]);
            family!(R06, concat!($prefix, "-06"), $cat, check_rate, Allowance, $t06,
                [crate::bt::BtId(96), crate::bt::BtId(95)]);
            family!(R07, concat!($prefix, "-07"), $cat, check_rate, Charge, $t07,
                [crate::bt::BtId(103), crate::bt::BtId(102)]);

            family!(R08, concat!($prefix, "-08"), $cat, check_taxable_amount, $t08,
                [crate::bt::BtId(116), crate::bt::BtId(118), crate::bt::BtId(119), crate::bt::BtId(131), crate::bt::BtId(92), crate::bt::BtId(99)]);
            family!(R09, concat!($prefix, "-09"), $cat, check_tax_amount, $t09,
                [crate::bt::BtId(117), crate::bt::BtId(116), crate::bt::BtId(118), crate::bt::BtId(119)]);
            family!(R10, concat!($prefix, "-10"), $cat, check_exemption_reason, $t10,
                [crate::bt::BtId(120), crate::bt::BtId(121), crate::bt::BtId(118)]);

            /// All ten rows of this family.
            pub static ALL: &[&Rule] =
                &[&R01, &R02, &R03, &R04, &R05, &R06, &R07, &R08, &R09, &R10];
        }
    };
}

category_family!(Standard, "BR-S", s, ids: [31, 32, 63], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"Standard rated\" shall contain in the VAT breakdown (BG-23) at least \
         one VAT category code (BT-118) equal with \"Standard rated\".",
        "An Invoice that contains an Invoice line (BG-25) where the Invoiced item VAT \
         category code (BT-151) is \"Standard rated\" shall contain the Seller VAT Identifier \
         (BT-31), the Seller tax registration identifier (BT-32) and/or the Seller tax \
         representative VAT identifier (BT-63).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"Standard rated\" shall contain the Seller \
         VAT Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the \
         Seller tax representative VAT identifier (BT-63).",
        "An Invoice that contains a Document level charge (BG-21) where the Document level \
         charge VAT category code (BT-102) is \"Standard rated\" shall contain the Seller VAT \
         Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the Seller \
         tax representative VAT identifier (BT-63).",
        "In an Invoice line (BG-25) where the Invoiced item VAT category code (BT-151) is \
         \"Standard rated\" the Invoiced item VAT rate (BT-152) shall be greater than zero.",
        "In a Document level allowance (BG-20) where the Document level allowance VAT \
         category code (BT-95) is \"Standard rated\" the Document level allowance VAT rate \
         (BT-96) shall be greater than zero.",
        "In a Document level charge (BG-21) where the Document level charge VAT category code \
         (BT-102) is \"Standard rated\" the Document level charge VAT rate (BT-103) shall be \
         greater than zero.",
        "For each different value of VAT category rate (BT-119) where the VAT category code \
         (BT-118) is \"Standard rated\", the VAT category taxable amount (BT-116) in a VAT \
         breakdown (BG-23) shall equal the sum of Invoice line net amounts (BT-131) plus the \
         sum of document level charge amounts (BT-99) minus the sum of document level \
         allowance amounts (BT-92) where the VAT category code (BT-151, BT-102, BT-95) is \
         \"Standard rated\" and the VAT rate (BT-152, BT-103, BT-96) equals the VAT category \
         rate (BT-119).",
        "The VAT category tax amount (BT-117) in a VAT breakdown (BG-23) where VAT category \
         code (BT-118) is \"Standard rated\" shall equal the VAT category taxable amount \
         (BT-116) multiplied by the VAT category rate (BT-119).",
        "A VAT breakdown (BG-23) with VAT Category code (BT-118) \"Standard rate\" shall not \
         have a VAT exemption reason code (BT-121) or VAT exemption reason text (BT-120).",
]);
category_family!(ZeroRated, "BR-Z", z, ids: [31, 32, 63], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"Zero rated\" shall contain in the VAT breakdown (BG-23) exactly one VAT \
         category code (BT-118) equal with \"Zero rated\".",
        "An Invoice that contains an Invoice line where the Invoiced item VAT category code \
         (BT-151) is \"Zero rated\" shall contain the Seller VAT Identifier (BT-31), the \
         Seller tax registration identifier (BT-32) and/or the Seller tax representative VAT \
         identifier (BT-63).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"Zero rated\" shall contain the Seller VAT \
         Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the Seller \
         tax representative VAT identifier (BT-63).",
        "An Invoice that contains a Document level charge where the Document level charge VAT \
         category code (BT-102) is \"Zero rated\" shall contain the Seller VAT Identifier \
         (BT-31), the Seller tax registration identifier (BT-32) and/or the Seller tax \
         representative VAT identifier (BT-63).",
        "In an Invoice line (BG-25) where the Invoiced item VAT category code (BT-151) is \
         \"Zero rated\" the Invoiced item VAT rate (BT-152) shall be 0 (zero).",
        "In a Document level allowance (BG-20) where the Document level allowance VAT \
         category code (BT-95) is \"Zero rated\" the Document level allowance VAT rate \
         (BT-96) shall be 0 (zero).",
        "In a Document level charge (BG-21) where the Document level charge VAT category code \
         (BT-102) is \"Zero rated\" the Document level charge VAT rate (BT-103) shall be 0 \
         (zero).",
        "In a VAT breakdown (BG-23) where VAT category code (BT-118) is \"Zero rated\" the \
         VAT category taxable amount (BT-116) shall equal the sum of Invoice line net amount \
         (BT-131) minus the sum of Document level allowance amounts (BT-92) plus the sum of \
         Document level charge amounts (BT-99) where the VAT category codes (BT-151, BT-95, \
         BT-102) are \"Zero rated\".",
        "The VAT category tax amount (BT-117) in a VAT breakdown (BG-23) where VAT category \
         code (BT-118) is \"Zero rated\" shall equal 0 (zero).",
        "A VAT breakdown (BG-23) with VAT Category code (BT-118) \"Zero rated\" shall not \
         have a VAT exemption reason code (BT-121) or VAT exemption reason text (BT-120).",
]);
category_family!(Exempt, "BR-E", e, ids: [31, 32, 63], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"Exempt from VAT\" shall contain exactly one VAT breakdown (BG-23) with \
         the VAT category code (BT-118) equal to \"Exempt from VAT\".",
        "An Invoice that contains an Invoice line (BG-25) where the Invoiced item VAT \
         category code (BT-151) is \"Exempt from VAT\" shall contain the Seller VAT \
         Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the Seller \
         tax representative VAT identifier (BT-63).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"Exempt from VAT\" shall contain the Seller \
         VAT Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the \
         Seller tax representative VAT identifier (BT-63).",
        "An Invoice that contains a Document level charge (BG-21) where the Document level \
         charge VAT category code (BT-102) is \"Exempt from VAT\" shall contain the Seller \
         VAT Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the \
         Seller tax representative VAT identifier (BT-63).",
        "In an Invoice line (BG-25) where the Invoiced item VAT category code (BT-151) is \
         \"Exempt from VAT\", the Invoiced item VAT rate (BT-152) shall be 0 (zero).",
        "In a Document level allowance (BG-20) where the Document level allowance VAT \
         category code (BT-95) is \"Exempt from VAT\", the Document level allowance VAT rate \
         (BT-96) shall be 0 (zero).",
        "In a Document level charge (BG-21) where the Document level charge VAT category code \
         (BT-102) is \"Exempt from VAT\", the Document level charge VAT rate (BT-103) shall \
         be 0 (zero).",
        "In a VAT breakdown (BG-23) where the VAT category code (BT-118) is \"Exempt from \
         VAT\" the VAT category taxable amount (BT-116) shall equal the sum of Invoice line \
         net amounts (BT-131) minus the sum of Document level allowance amounts (BT-92) plus \
         the sum of Document level charge amounts (BT-99) where the VAT category codes \
         (BT-151, BT-95, BT-102) are \"Exempt from VAT\".",
        "The VAT category tax amount (BT-117) In a VAT breakdown (BG-23) where the VAT \
         category code (BT-118) equals \"Exempt from VAT\" shall equal 0 (zero).",
        "A VAT breakdown (BG-23) with VAT Category code (BT-118) \"Exempt from VAT\" shall \
         have a VAT exemption reason code (BT-121) or a VAT exemption reason text (BT-120).",
]);
category_family!(ReverseCharge, "BR-AE", ae, ids: [31, 32, 63, 47, 48], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"Reverse charge\" shall contain in the VAT Breakdown (BG-23) exactly one \
         VAT category code (BT-118) equal with \"VAT reverse charge\".",
        "An Invoice that contains an Invoice line (BG-25) where the Invoiced item VAT \
         category code (BT-151) is \"Reverse charge\" shall contain the Seller VAT Identifier \
         (BT-31), the Seller Tax registration identifier (BT-32) and/or the Seller tax \
         representative VAT identifier (BT-63) and the Buyer VAT identifier (BT-48) and/or \
         the Buyer legal registration identifier (BT-47).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"Reverse charge\" shall contain the Seller \
         VAT Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the \
         Seller tax representative VAT identifier (BT-63) and the Buyer VAT identifier \
         (BT-48) and/or the Buyer legal registration identifier (BT-47).",
        "An Invoice that contains a Document level charge (BG-21) where the Document level \
         charge VAT category code (BT-102) is \"Reverse charge\" shall contain the Seller VAT \
         Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the Seller \
         tax representative VAT identifier (BT-63) and the Buyer VAT identifier (BT-48) \
         and/or the Buyer legal registration identifier (BT-47).",
        "In an Invoice line (BG-25) where the Invoiced item VAT category code (BT-151) is \
         \"Reverse charge\" the Invoiced item VAT rate (BT-152) shall be 0 (zero).",
        "In a Document level allowance (BG-20) where the Document level allowance VAT \
         category code (BT-95) is \"Reverse charge\" the Document level allowance VAT rate \
         (BT-96) shall be 0 (zero).",
        "In a Document level charge (BG-21) where the Document level charge VAT category code \
         (BT-102) is \"Reverse charge\" the Document level charge VAT rate (BT-103) shall be \
         0 (zero).",
        "In a VAT breakdown (BG-23) where the VAT category code (BT-118) is \"Reverse \
         charge\" the VAT category taxable amount (BT-116) shall equal the sum of Invoice \
         line net amounts (BT-131) minus the sum of Document level allowance amounts (BT-92) \
         plus the sum of Document level charge amounts (BT-99) where the VAT category codes \
         (BT-151, BT-95, BT-102) are \"Reverse charge\".",
        "The VAT category tax amount (BT-117) in a VAT breakdown (BG-23) where the VAT \
         category code (BT-118) is \"Reverse charge\" shall be 0 (zero).",
        "A VAT breakdown (BG-23) with VAT Category code (BT-118) \"Reverse charge\" shall \
         have a VAT exemption reason code (BT-121), meaning \"Reverse charge\" or the VAT \
         exemption reason text (BT-120) \"Reverse charge\" (or the equivalent standard text \
         in another language).",
]);
category_family!(IntraCommunity, "BR-IC", ic, ids: [31, 63, 48], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"Intra-community supply\" shall contain in the VAT breakdown (BG-23) \
         exactly one VAT category code (BT-118) equal with \"Intra-community supply\".",
        "An Invoice that contains an Invoice line (BG-25) where the Invoiced item VAT \
         category code (BT-151) is \"Intra-community supply\" shall contain the Seller VAT \
         Identifier (BT-31) or the Seller tax representative VAT identifier (BT-63) and the \
         Buyer VAT identifier (BT-48).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"Intra-community supply\" shall contain the \
         Seller VAT Identifier (BT-31) or the Seller tax representative VAT identifier \
         (BT-63) and the Buyer VAT identifier (BT-48).",
        "An Invoice that contains a Document level charge (BG-21) where the Document level \
         charge VAT category code (BT-102) is \"Intra-community supply\" shall contain the \
         Seller VAT Identifier (BT-31) or the Seller tax representative VAT identifier \
         (BT-63) and the Buyer VAT identifier (BT-48).",
        "In an Invoice line (BG-25) where the Invoiced item VAT category code (BT-151) is \
         \"Intracommunity supply\" the Invoiced item VAT rate (BT-152) shall be 0 (zero).",
        "In a Document level allowance (BG-20) where the Document level allowance VAT \
         category code (BT-95) is \"Intra-community supply\" the Document level allowance VAT \
         rate (BT-96) shall be 0 (zero).",
        "In a Document level charge (BG-21) where the Document level charge VAT category code \
         (BT-102) is \"Intra-community supply\" the Document level charge VAT rate (BT-103) \
         shall be 0 (zero).",
        "In a VAT breakdown (BG-23) where the VAT category code (BT-118) is \"Intra-community \
         supply\" the VAT category taxable amount (BT-116) shall equal the sum of Invoice \
         line net amounts (BT-131) minus the sum of Document level allowance amounts (BT-92) \
         plus the sum of Document level charge amounts (BT-99) where the VAT category codes \
         (BT-151, BT-95, BT-102) are \"Intra-community supply\".",
        "The VAT category tax amount (BT-117) in a VAT breakdown (BG-23) where the VAT \
         category code (BT-118) is \"Intra-community supply\" shall be 0 (zero).",
        "A VAT breakdown (BG-23) with the VAT Category code (BT-118) \"Intra-community \
         supply\" shall have a VAT exemption reason code (BT-121), meaning \"Intra-community \
         supply\" or the VAT exemption reason text (BT-120) \"Intra-community supply\" (or \
         the equivalent standard text in another language).",
]);
category_family!(Export, "BR-G", g, ids: [31, 63], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"Export outside the EU\" shall contain in the VAT breakdown (BG-23) \
         exactly one VAT category code (BT-118) equal with \"Export outside the EU\".",
        "An Invoice that contains an Invoice line (BG-25) where the Invoiced item VAT \
         category code (BT-151) is \"Export outside the EU\" shall contain the Seller VAT \
         Identifier (BT-31) or the Seller tax representative VAT identifier (BT-63).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"Export outside the EU\" shall contain the \
         Seller VAT Identifier (BT-31) or the Seller tax representative VAT identifier \
         (BT-63).",
        "An Invoice that contains a Document level charge (BG-21) where the Document level \
         charge VAT category code (BT-102) is \"Export outside the EU\" shall contain the \
         Seller VAT Identifier (BT-31) or the Seller tax representative VAT identifier \
         (BT-63).",
        "In an Invoice line (BG-25) where the Invoiced item VAT category code (BT-151) is \
         \"Export outside the EU\" the Invoiced item VAT rate (BT-152) shall be 0 (zero).",
        "In a Document level allowance (BG-20) where the Document level allowance VAT \
         category code (BT-95) is \"Export outside the EU\" the Document level allowance VAT \
         rate (BT-96) shall be 0 (zero).",
        "In a Document level charge (BG-21) where the Document level charge VAT category code \
         (BT-102) is \"Export outside the EU\" the Document level charge VAT rate (BT-103) \
         shall be 0 (zero).",
        "In a VAT breakdown (BG-23) where the VAT category code (BT-118) is \"Export outside \
         the EU\" the VAT category taxable amount (BT-116) shall equal the sum of Invoice \
         line net amounts (BT-131) minus the sum of Document level allowance amounts (BT-92) \
         plus the sum of Document level charge amounts (BT-99) where the VAT category codes \
         (BT-151, BT-95, BT-102) are \"Export outside the EU\".",
        "The VAT category tax amount (BT-117) in a VAT breakdown (BG-23) where the VAT \
         category code (BT-118) is \"Export outside the EU\" shall be 0 (zero).",
        "A VAT breakdown (BG-23) with the VAT Category code (BT-118) \"Export outside the \
         EU\" shall have a VAT exemption reason code (BT-121), meaning \"Export outside the \
         EU\" or the VAT exemption reason text (BT-120) \"Export outside the EU\" (or the \
         equivalent standard text in another language).",
]);
category_family!(OutOfScope, "BR-O", o, ids: [31, 63, 48], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"Not subject to VAT\" shall contain exactly one VAT breakdown group \
         (BG-23) with the VAT category code (BT-118) equal to \"Not subject to VAT\".",
        "An Invoice that contains an Invoice line (BG-25) where the Invoiced item VAT \
         category code (BT-151) is \"Not subject to VAT\" shall not contain the Seller VAT \
         identifier (BT-31), the Seller tax representative VAT identifier (BT-63) or the \
         Buyer VAT identifier (BT-48).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"Not subject to VAT\" shall not contain the \
         Seller VAT identifier (BT-31), the Seller tax representative VAT identifier (BT-63) \
         or the Buyer VAT identifier (BT-48).",
        "An Invoice that contains a Document level charge (BG-21) where the Document level \
         charge VAT category code (BT-102) is \"Not subject to VAT\" shall not contain the \
         Seller VAT identifier (BT-31), the Seller tax representative VAT identifier (BT-63) \
         or the Buyer VAT identifier (BT-48).",
        "An Invoice line (BG-25) where the VAT category code (BT-151) is \"Not subject to \
         VAT\" shall not contain an Invoiced item VAT rate (BT-152).",
        "A Document level allowance (BG-20) where VAT category code (BT-95) is \"Not subject \
         to VAT\" shall not contain a Document level allowance VAT rate (BT-96).",
        "A Document level charge (BG-21) where the VAT category code (BT-102) is \"Not \
         subject to VAT\" shall not contain a Document level charge VAT rate (BT-103).",
        "In a VAT breakdown (BG-23) where the VAT category code (BT-118) is \" Not subject to \
         VAT\" the VAT category taxable amount (BT-116) shall equal the sum of Invoice line \
         net amounts (BT-131) minus the sum of Document level allowance amounts (BT-92) plus \
         the sum of Document level charge amounts (BT-99) where the VAT category codes \
         (BT-151, BT-95, BT-102) are \"Not subject to VAT\".",
        "The VAT category tax amount (BT-117) in a VAT breakdown (BG-23) where the VAT \
         category code (BT-118) is \"Not subject to VAT\" shall be 0 (zero).",
        "A VAT breakdown (BG-23) with VAT Category code (BT-118) \" Not subject to VAT\" \
         shall have a VAT exemption reason code (BT-121), meaning \" Not subject to VAT\" or \
         a VAT exemption reason text (BT-120) \" Not subject to VAT\" (or the equivalent \
         standard text in another language).",
]);
category_family!(CanaryIslands, "BR-IG", ig, ids: [31, 32, 63], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"IGIC\" shall contain in the VAT breakdown (BG-23) at least one VAT \
         category code (BT-118) equal with \"IGIC\".",
        "An Invoice that contains an Invoice line (BG-25) where the Invoiced item VAT \
         category code (BT-151) is \"IGIC\" shall contain the Seller VAT Identifier (BT-31), \
         the Seller tax registration identifier (BT-32) and/or the Seller tax representative \
         VAT identifier (BT-63).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"IGIC\" shall contain the Seller VAT \
         Identifier (BT-31), the Seller tax registration identifier (BT-32) and/or the Seller \
         tax representative VAT identifier (BT-63).",
        "An Invoice that contains a Document level charge (BG-21) where the Document level \
         charge VAT category code (BT-102) is \"IGIC\" shall contain the Seller VAT \
         Identifier (BT-31), the Seller Tax registration identifier (BT-32) and/or the Seller \
         tax representative VAT identifier (BT-63).",
        "In an Invoice line (BG-25) where the Invoiced item VAT category code (BT-151) is \
         \"IGIC\" the invoiced item VAT rate (BT-152) shall be 0 (zero) or greater than zero.",
        "In a Document level allowance (BG-20) where the Document level allowance VAT \
         category code (BT-95) is \"IGIC\" the Document level allowance VAT rate (BT-96) \
         shall be 0 (zero) or greater than zero.",
        "In a Document level charge (BG-21) where the Document level charge VAT category code \
         (BT-102) is \"IGIC\" the Document level charge VAT rate (BT-103) shall be 0 (zero) \
         or greater than zero.",
        "For each different value of VAT category rate (BT-119) where the VAT category code \
         (BT-118) is \"IGIC\", the VAT category taxable amount (BT-116) in a VAT breakdown \
         (BG-23) shall equal the sum of Invoice line net amounts (BT-131) plus the sum of \
         document level charge amounts (BT-99) minus the sum of document level allowance \
         amounts (BT-92) where the VAT category code (BT-151, BT-102, BT-95) is \"IGIC\" and \
         the VAT rate (BT-152, BT-103, BT-96) equals the VAT category rate (BT-119).",
        "The VAT category tax amount (BT-117) in a VAT breakdown (BG-23) where VAT category \
         code (BT-118) is \"IGIC\" shall equal the VAT category taxable amount (BT-116) \
         multiplied by the VAT category rate (BT-119).",
        "A VAT breakdown (BG-23) with VAT Category code (BT-118) \"IGIC\" shall not have a \
         VAT exemption reason code (BT-121) or VAT exemption reason text (BT-120).",
]);
category_family!(CeutaMelilla, "BR-IP", ip, ids: [31, 32, 63], texts: [
        "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) \
         or a Document level charge (BG-21) where the VAT category code (BT-151, BT-95 or \
         BT-102) is \"IPSI\" shall contain in the VAT breakdown (BG-23) at least one VAT \
         category code (BT-118) equal with \"IPSI\".",
        "An Invoice that contains an Invoice line (BG-25) where the Invoiced item VAT \
         category code (BT-151) is \"IPSI\" shall contain the Seller VAT Identifier (BT-31), \
         the Seller tax registration identifier (BT-32) and/or the Seller tax representative \
         VAT identifier (BT-63).",
        "An Invoice that contains a Document level allowance (BG-20) where the Document level \
         allowance VAT category code (BT-95) is \"IPSI\" shall contain the Seller VAT \
         Identifier (BT-31), the Seller Tax registration identifier (BT-32) and/or the Seller \
         tax representative VAT identifier (BT-63).",
        "An Invoice that contains a Document level charge (BG-21) where the Document level \
         charge VAT category code (BT-102) is \"IPSI\" shall contain the Seller VAT \
         Identifier (BT-31), the Seller Tax registration identifier (BT-32) and/or the Seller \
         tax representative VAT identifier (BT-63).",
        "In an Invoice line (BG-25) where the Invoiced item VAT category code (BT-151) is \
         \"IPSI\" the Invoiced item VAT rate (BT-152) shall be 0 (zero) or greater than zero.",
        "In a Document level allowance (BG-20) where the Document level allowance VAT \
         category code (BT-95) is \"IPSI\" the Document level allowance VAT rate (BT-96) \
         shall be 0 (zero) or greater than zero.",
        "In a Document level charge (BG-21) where the Document level charge VAT category code \
         (BT-102) is \"IPSI\" the Document level charge VAT rate (BT-103) shall be 0 (zero) \
         or greater than zero.",
        "For each different value of VAT category rate (BT-119) where the VAT category code \
         (BT-118) is \"IPSI\", the VAT category taxable amount (BT-116) in a VAT breakdown \
         (BG-23) shall equal the sum of Invoice line net amounts (BT-131) plus the sum of \
         document level charge amounts (BT-99) minus the sum of document level allowance \
         amounts (BT-92) where the VAT category code (BT-151, BT-102, BT-95) is \"IPSI\" and \
         the VAT rate (BT-152, BT-103, BT-96) equals the VAT category rate (BT-119).",
        "The VAT category tax amount (BT-117) in a VAT breakdown (BG-23) where VAT category \
         code (BT-118) is \"IPSI\" shall equal the VAT category taxable amount (BT-116) \
         multiplied by the VAT category rate (BT-119).",
        "A VAT breakdown (BG-23) with VAT Category code (BT-118) \"IPSI\" shall not have a \
         VAT exemption reason code (BT-121) or VAT exemption reason text (BT-120).",
]);

// ── `B` — split payment, which has only two rules of its own ─────────────────

/// `BR-B-01` — split payment is domestic Italian only.
pub static BR_B_01: Rule = Rule {
    id: RuleId::new("BR-B-01"),
    severity: Severity::Fatal,
    text: "An Invoice where the VAT category code (BT-151, BT-95 or BT-102) is “Split payment” \
     shall be a domestic Italian invoice.",
    terms: &[bt::SELLER_COUNTRY, bt::BUYER_COUNTRY],
    source: Source::ArtefactOnly,
    eval: |inv, f| {
        if used_in_content(inv, VatCategory::SplitPayment).is_empty() {
            return;
        }
        let italian = |c: Option<&crate::invoice::Code>| c.is_some_and(|c| c.as_str() == "IT");
        // The party that is not Italian, at its country code.
        if !italian(inv.seller.address.country.as_ref()) {
            f.at(Path::group_term(Group::Seller, bt::SELLER_COUNTRY));
        }
        if !italian(inv.buyer.address.country.as_ref()) {
            f.at(Path::group_term(Group::Buyer, bt::BUYER_COUNTRY));
        }
    },
};

/// `BR-B-02` — split payment and standard rated cannot coexist.
pub static BR_B_02: Rule = Rule {
    id: RuleId::new("BR-B-02"),
    severity: Severity::Fatal,
    text: "An Invoice that contains an Invoice line (BG-25), a Document level allowance (BG-20) or \
     a Document level charge (BG-21) where the VAT category code (BT-151, BT-95, BT-118 or \
     BT-102) is “Split payment\" shall not contain an invoice line (BG-25), a Document level \
     allowance (BG-20) or a Document level charge (BG-21) where the VAT category code \
     (BT-151, BT-95, BT-118 or BT-102) is “Standard rated”.",
    terms: &[bt::LINE_VAT_CATEGORY],
    source: Source::ArtefactOnly,
    eval: |inv, f| {
        let used = inv.categories_used();
        if used.contains(&VatCategory::SplitPayment) && used.contains(&VatCategory::Standard) {
            f.at(Path::group(Group::VatBreakdown));
        }
    },
};

/// `BR-O-11` — an `O` breakdown excludes other breakdown groups.
pub static BR_O_11: Rule = Rule {
    id: RuleId::new("BR-O-11"),
    severity: Severity::Fatal,
    text: "An Invoice that contains a VAT breakdown group (BG-23) with a VAT category code \
           (BT-118) \"Not subject to VAT\" shall not contain other VAT breakdown groups (BG-23).",
    terms: &[bt::VAT_CATEGORY],
    source: Source::Both,
    eval: |inv, f| {
        let has_o = |e: &VatBreakdown| e.semantics() == Some(VatCategory::OutOfScope);
        if inv.vat_breakdown.iter().any(has_o) && inv.vat_breakdown.len() > 1 {
            for (i, e) in inv.vat_breakdown.iter().enumerate() {
                if !has_o(e) {
                    f.at(Path::at_term(Group::VatBreakdown, i, bt::VAT_CATEGORY));
                }
            }
        }
    },
};

/// `BR-O-12` — nor an invoice line in another category.
pub static BR_O_12: Rule = Rule {
    id: RuleId::new("BR-O-12"),
    severity: Severity::Fatal,
    text: "An Invoice that contains a VAT breakdown group (BG-23) with a VAT category code (BT-118) \
     \"Not subject to VAT\" shall not contain an Invoice line (BG-25) where the Invoiced item \
     VAT category code (BT-151) is not \"Not subject to VAT\".",
    terms: &[bt::LINE_VAT_CATEGORY],
    source: Source::Both,
    eval: |inv, f| {
        if !inv
            .vat_breakdown
            .iter()
            .any(|e| e.semantics() == Some(VatCategory::OutOfScope))
        {
            return;
        }
        for (i, line) in inv.lines.iter().enumerate() {
            if line.vat.semantics() != Some(VatCategory::OutOfScope) {
                f.at(Path::at_term(Group::Line, i, bt::LINE_VAT_CATEGORY));
            }
        }
    },
};

/// `BR-O-13` — nor an allowance in another category.
pub static BR_O_13: Rule = Rule {
    id: RuleId::new("BR-O-13"),
    severity: Severity::Fatal,
    text: "An Invoice that contains a VAT breakdown group (BG-23) with a VAT category code (BT-118) \
     \"Not subject to VAT\" shall not contain Document level allowances (BG-20) where \
     Document level allowance VAT category code (BT-95) is not \"Not subject to VAT\".",
    terms: &[bt::ALLOWANCE_VAT_CATEGORY],
    source: Source::Both,
    eval: |inv, f| {
        if !has_out_of_scope_group(inv) {
            return;
        }
        for (i, a) in inv.allowances.iter().enumerate() {
            if a.vat.semantics() != Some(VatCategory::OutOfScope) {
                f.at(Path::at_term(
                    Group::DocumentAllowance,
                    i,
                    bt::ALLOWANCE_VAT_CATEGORY,
                ));
            }
        }
    },
};

/// `BR-O-14` — nor a charge in another category.
pub static BR_O_14: Rule = Rule {
    id: RuleId::new("BR-O-14"),
    severity: Severity::Fatal,
    text: "An Invoice that contains a VAT breakdown group (BG-23) with a VAT category code (BT-118) \
     \"Not subject to VAT\" shall not contain Document level charges (BG-21) where Document \
     level charge VAT category code (BT-102) is not \"Not subject to VAT\".",
    terms: &[bt::CHARGE_VAT_CATEGORY],
    source: Source::Both,
    eval: |inv, f| {
        if !has_out_of_scope_group(inv) {
            return;
        }
        for (i, c) in inv.charges.iter().enumerate() {
            if c.vat.semantics() != Some(VatCategory::OutOfScope) {
                f.at(Path::at_term(
                    Group::DocumentCharge,
                    i,
                    bt::CHARGE_VAT_CATEGORY,
                ));
            }
        }
    },
};

/// Whether the breakdown contains an `O` group, which BR-O-11..14 all turn on.
fn has_out_of_scope_group(inv: &Invoice) -> bool {
    inv.vat_breakdown
        .iter()
        .any(|e| e.semantics() == Some(VatCategory::OutOfScope))
}

/// Every rule this module defines — ninety family rows plus the extras.
pub static ALL: std::sync::LazyLock<Vec<&'static Rule>> = std::sync::LazyLock::new(|| {
    let families: [&[&'static Rule]; 9] = [
        s::ALL,
        z::ALL,
        e::ALL,
        ae::ALL,
        ic::ALL,
        g::ALL,
        o::ALL,
        ig::ALL,
        ip::ALL,
    ];
    let extras: [&'static Rule; 6] = [&BR_B_01, &BR_B_02, &BR_O_11, &BR_O_12, &BR_O_13, &BR_O_14];
    families
        .into_iter()
        .flatten()
        .copied()
        .chain(extras)
        .collect()
});

#[cfg(test)]
mod tests {
    use super::*;

    /// The paths `rule` reports on the EN 16931 example with every line,
    /// allowance and charge recategorised to `cat`, after `edit`.
    fn identifier_paths(
        rule: &'static Rule,
        cat: &str,
        edit: impl FnOnce(&mut Invoice),
    ) -> Vec<String> {
        let mut inv = crate::examples::for_profile(&crate::profiles::EN16931).expect("an example");
        for l in &mut inv.lines {
            l.vat.category = crate::invoice::Code::new(cat);
        }
        edit(&mut inv);
        let mut out = Vec::new();
        (rule.eval)(&inv, &mut Findings::for_test(&mut out, rule));
        out.iter().map(|f| f.path.to_string()).collect()
    }

    #[test]
    fn identifier_rows_report_the_missing_side() {
        // Reverse charge without buyer identifiers names the buyer.
        let none = |i: &mut Invoice| {
            i.buyer.vat_identifier = None;
            i.buyer.legal_registration = None;
        };
        assert_eq!(identifier_paths(&ae::R02, "AE", none), ["BG-7/BT-48"]);
        // A legal registration (BT-47) satisfies AE's buyer side…
        let legal_only = |i: &mut Invoice| {
            i.buyer.vat_identifier = None;
            i.buyer.legal_registration = Some(crate::Identifier::new("HRB 1"));
        };
        assert!(identifier_paths(&ae::R02, "AE", legal_only).is_empty());
        // …but not IC's, which needs BT-48.
        assert_eq!(identifier_paths(&ic::R02, "K", legal_only), ["BG-7/BT-48"]);
        // The seller side is still reported at the seller.
        let no_seller = |i: &mut Invoice| {
            i.seller.vat_identifier = None;
            i.seller.tax_registration = None;
            i.tax_representative = None;
        };
        assert_eq!(identifier_paths(&s::R02, "S", no_seller), ["BG-4/BT-31"]);
        // Both sides missing: both reported.
        assert_eq!(
            identifier_paths(&ae::R02, "AE", |i| {
                no_seller(i);
                none(i);
            }),
            ["BG-4/BT-31", "BG-7/BT-48"]
        );
    }

    #[test]
    fn the_out_of_scope_prohibition_reports_each_present_identifier() {
        let paths = identifier_paths(&o::R02, "O", |i| {
            i.seller.vat_identifier = Some("DE123456789".into());
            i.buyer.vat_identifier = Some("NL123456789B01".into());
        });
        assert_eq!(paths, ["BG-4/BT-31", "BG-7/BT-48"]);
        let paths = identifier_paths(&o::R02, "O", |i| {
            i.seller.vat_identifier = None;
            i.buyer.vat_identifier = None;
            i.tax_representative = None;
        });
        assert!(paths.is_empty(), "{paths:?}");
    }

    #[test]
    fn the_table_matches_the_standards_nine_tables() {
        // Taxed categories may repeat per rate; zero-tax ones may not.
        for c in [
            VatCategory::Standard,
            VatCategory::CanaryIslands,
            VatCategory::CeutaMelilla,
        ] {
            assert_eq!(profile(c).groups, Groups::AtLeastOne, "{c}");
            assert_eq!(profile(c).tax, TaxRule::Derived, "{c}");
            assert!(profile(c).grouped_by_rate(), "{c}");
        }
        for c in [
            VatCategory::ZeroRated,
            VatCategory::Exempt,
            VatCategory::ReverseCharge,
            VatCategory::IntraCommunity,
            VatCategory::Export,
            VatCategory::OutOfScope,
        ] {
            assert_eq!(profile(c).groups, Groups::ExactlyOne, "{c}");
            assert_eq!(profile(c).tax, TaxRule::Zero, "{c}");
            assert!(!profile(c).grouped_by_rate(), "{c}");
        }
    }

    #[test]
    fn only_out_of_scope_forbids_the_rate_outright() {
        for c in VatCategory::ALL {
            if c == VatCategory::SplitPayment {
                continue; // no rate rule in the artefacts
            }
            assert_eq!(
                profile(c).rate == RateRule::Absent,
                c == VatCategory::OutOfScope,
                "{c}"
            );
        }
        assert_eq!(profile(VatCategory::Standard).rate, RateRule::Positive);
        assert_eq!(profile(VatCategory::ZeroRated).rate, RateRule::Zero);
        assert_eq!(
            profile(VatCategory::CanaryIslands).rate,
            RateRule::ZeroOrPositive
        );
    }

    #[test]
    fn every_family_emits_its_own_real_id() {
        let ids: Vec<_> = ALL.iter().map(|r| r.id.as_str()).collect();
        for expect in [
            "BR-S-02", "BR-S-06", "BR-S-07", "BR-S-08", "BR-Z-09", "BR-E-10", "BR-AE-01",
            "BR-AE-03", "BR-IC-04", "BR-IC-05", "BR-G-08", "BR-O-05", "BR-O-14", "BR-IG-10",
            "BR-IP-09", "BR-B-01",
        ] {
            assert!(ids.contains(&expect), "{expect} missing from {ids:?}");
        }
        // Nine families x ten rows, plus BR-B-01/02 and BR-O-11..14.
        assert_eq!(ids.len(), 9 * 10 + 6);
    }

    #[test]
    fn the_ig_ip_spellings_are_the_rules_and_af_ag_are_gone() {
        // CEN 1.3.17 names them as EN 16931-1 does; the old `BR-AF-*` /
        // `BR-AG-*` spellings are not aliases.
        let by = |q: &str| ALL.iter().find(|r| r.id.matches(q)).map(|r| r.id.as_str());
        assert_eq!(by("BR-IG-1"), Some("BR-IG-01"));
        assert_eq!(by("BR-IP-10"), Some("BR-IP-10"));
        assert_eq!(by("BR-AF-1"), None);
        assert_eq!(by("BR-AG-10"), None);
    }
}
