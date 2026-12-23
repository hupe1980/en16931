//! FeRD's rules for ZUGFeRD / Factur-X EXTENDED.
//!
//! EXTENDED is an extension of EN 16931 (§4.3): its Schematron drops some core
//! rules, and allows a cent per item where the core's sums are exact. Lines that
//! group or inform ([`GroupingLine`](crate::extensions::GroupingLine)) are no
//! invoice lines here, so FeRD's `DETAIL` condition needs no code of its own.
//!
//! Each `-08b` rule accepts a group's taxable amount against the items of its
//! exemption reason, or of its category and rate alone. The model has no
//! reason on an item, so groups that differ only in their reason are held to
//! the items together.
//!
//! Rules that turn on elements the model does not have are the CII reader's.

use std::collections::BTreeMap;

use rust_decimal::Decimal;

use super::arith::{exact_mul, exact_sum, xpath_round};
use super::{BR_CO_04, bt};
use crate::bt::{BtId, Group, Path};
use crate::invoice::{Invoice, LineVat, VatBreakdown};
use crate::validation::{Findings, Rule, RuleId, Severity, Source};
use crate::{Percentage, VatCategory};

/// Core rules EXTENDED does not run: FeRD's Schematron has no assertion of them,
/// or one of its own under another id.
pub static REPLACED: &[&str] = &[
    "BR-22", "BR-23", "BR-24", "BR-26", "BR-27", "BR-28", "BR-38", "BR-44", "BR-54", "BR-CO-04",
    "BR-CO-06", "BR-CO-08", "BR-CO-10", "BR-CO-11", "BR-CO-12", "BR-CO-13", "BR-CO-15", "BR-CO-16",
    "BR-CO-17", "BR-CO-22", "BR-CO-24", "BR-S-01", "BR-S-08", "BR-Z-01", "BR-Z-08", "BR-E-01",
    "BR-E-08", "BR-AE-01", "BR-AE-08", "BR-IC-01", "BR-IC-08", "BR-G-01", "BR-G-08", "BR-O-01",
    "BR-O-08", "BR-IG-01", "BR-IG-08", "BR-IP-01", "BR-IP-08", "BR-S-09", "BR-S-10", "BR-Z-10",
    "BR-IG-10", "BR-IP-10", "BR-O-02", "BR-O-03", "BR-O-04", "BR-O-11", "BR-O-12", "BR-O-13",
    "BR-O-14", "BR-CL-24",
];

/// A cent for each of `items`.
fn slack(items: usize) -> Decimal {
    Decimal::new(i64::try_from(items).unwrap_or(i64::MAX), 2)
}

fn within(stated: Decimal, expected: Decimal, items: usize) -> bool {
    (stated - expected).abs() <= slack(items)
}

/// How many invoice lines, document level allowances and charges there are.
fn items(inv: &Invoice) -> usize {
    inv.lines.len() + inv.allowances.len() + inv.charges.len()
}

/// The smallest unit of BT-5, as FeRD's rules list the currencies without
/// decimals.
fn minor_unit(inv: &Invoice) -> Decimal {
    const WHOLE: &[&str] = &[
        "BIF", "CLP", "DJF", "GNF", "ISK", "JPY", "KMF", "KRW", "PYG", "RWF", "UGX", "UYI", "VND",
        "VUV", "XAF", "XOF", "XPF",
    ];
    match &inv.currency {
        Some(c) if WHOLE.contains(&c.as_str()) => Decimal::ONE,
        _ => Decimal::new(1, 2),
    }
}

/// The signed amount and VAT category of every invoice line, allowance and
/// charge.
fn content(inv: &Invoice) -> impl Iterator<Item = (Decimal, &LineVat)> {
    (inv.lines
        .iter()
        .map(|l| (l.net_amount.into_decimal(), &l.vat)))
    .chain((inv.allowances.iter()).map(|a| (-a.amount.into_decimal(), &a.vat)))
    .chain((inv.charges.iter()).map(|c| (c.amount.into_decimal(), &c.vat)))
}

fn check_groups(inv: &Invoice, category: VatCategory, f: &mut Findings<'_>) {
    let groups = inv
        .vat_breakdown
        .iter()
        .filter(|e| e.semantics() == Some(category))
        .count();
    let used = content(inv).any(|(_, v)| v.semantics() == Some(category));
    let expected = match (groups, used) {
        (0, true) => "at least one group",
        (1.., false) => "no group, as no line, allowance or charge has this category",
        _ => return,
    };
    f.arithmetic(Path::group(Group::VatBreakdown), expected, groups);
}

/// Whether two groups differ only in their exemption reason.
fn siblings(a: &VatBreakdown, b: &VatBreakdown) -> bool {
    a.semantics() == b.semantics()
        && a.rate == b.rate
        && (&a.exemption_reason, &a.exemption_reason_code)
            != (&b.exemption_reason, &b.exemption_reason_code)
}

fn check_taxable_amount(inv: &Invoice, category: VatCategory, f: &mut Findings<'_>) {
    for (i, entry) in inv.vat_breakdown.iter().enumerate() {
        if entry.semantics() != Some(category) {
            continue;
        }
        let (mut expected, mut count) = (Decimal::new(0, 2), 0);
        for (amount, _) in
            content(inv).filter(|(_, v)| v.semantics() == Some(category) && v.rate == entry.rate)
        {
            expected += amount;
            count += 1;
        }
        let stated = exact_sum(
            (inv.vat_breakdown.iter())
                .filter(|e| siblings(e, entry))
                .chain([entry])
                .map(|e| e.taxable_amount),
        );
        if !within(stated, expected, count) {
            f.arithmetic(
                Path::at_term(Group::VatBreakdown, i, bt::VAT_TAXABLE_AMOUNT),
                expected,
                stated,
            );
        }
    }
}

macro_rules! ferd {
    ($konst:ident, $id:literal, terms: [$($t:expr),* $(,)?], $text:literal, $eval:expr) => {
        #[doc = $text]
        pub static $konst: Rule = Rule {
            id: RuleId::new($id),
            severity: Severity::Fatal,
            text: $text,
            terms: &[$($t),*],
            source: Source::ArtefactOnly,
            eval: $eval,
        };
    };
}

ferd!(
    BR_FXEXT_CO_04,
    "BR-FXEXT-CO-04",
    terms: [bt::LINE_VAT_CATEGORY],
    "Each Invoice line (BG-25) shall be categorized with an Invoiced item VAT category code \
     (BT-151) if the \"Subtype of invoice line item\" (BT-X-8) has the value \"Normal line \
     item (standard case)\" (DETAIL) or is not specified.",
    BR_CO_04.eval
);

ferd!(
    BR_FXEXT_CO_10,
    "BR-FXEXT-CO-10",
    terms: [bt::LINE_TOTAL, bt::LINE_NET_AMOUNT],
    "Absolute Value of (Sum of Invoice line net amount (BT-106) - Σ Invoice line net amounts \
     (BT-131))<= 0,01 * Number of line net amounts (BT-131).",
    |inv, f| {
        let expected = exact_sum(inv.lines.iter().map(|l| l.net_amount));
        // FeRD counts the grouping lines here, and in no other rule.
        let count = inv.lines.len() + inv.extensions.grouping_lines.len();
        if !within(inv.totals.line_total.into_decimal(), expected, count) {
            f.arithmetic(
                Path::group_term(Group::Totals, bt::LINE_TOTAL),
                expected,
                inv.totals.line_total,
            );
        }
    }
);

ferd!(
    BR_FXEXT_CO_11,
    "BR-FXEXT-CO-11",
    terms: [bt::ALLOWANCE_TOTAL, bt::ALLOWANCE_AMOUNT],
    "Absolute Value of (Sum of allowances on document level (BT-107) - Σ Document level \
     allowance amounts (BT-92))<= 0,01 * Number of Document level allowance amounts (BT-92).",
    |inv, f| {
        let path = Path::group_term(Group::Totals, bt::ALLOWANCE_TOTAL);
        let expected = exact_sum(inv.allowances.iter().map(|a| a.amount));
        match inv.totals.allowance_total {
            Some(stated) if !within(stated.into_decimal(), expected, inv.allowances.len()) => {
                f.arithmetic(path, expected, stated);
            }
            None if !inv.allowances.is_empty() => f.arithmetic(path, expected, "absent"),
            _ => {}
        }
    }
);

ferd!(
    BR_FXEXT_CO_12,
    "BR-FXEXT-CO-12",
    terms: [bt::CHARGE_TOTAL, bt::CHARGE_AMOUNT],
    "Absolute Value of (Sum of charges on document level (BT-108) - Σ Document level charge \
     amounts (BT-99) - Σ Logistics Service fee amounts (BT-x-272))<= 0,01 * (Number of \
     Document level charge amounts (BT-99) + Number of Logistics Service fee amounts \
     (BT-X-272)).",
    |inv, f| {
        let path = Path::group_term(Group::Totals, bt::CHARGE_TOTAL);
        let expected = exact_sum(inv.charges.iter().map(|a| a.amount));
        match inv.totals.charge_total {
            Some(stated) if !within(stated.into_decimal(), expected, inv.charges.len()) => {
                f.arithmetic(path, expected, stated);
            }
            None if !inv.charges.is_empty() => f.arithmetic(path, expected, "absent"),
            _ => {}
        }
    }
);

ferd!(
    BR_FXEXT_CO_13,
    "BR-FXEXT-CO-13",
    terms: [bt::TAXABLE_TOTAL, bt::LINE_NET_AMOUNT, bt::ALLOWANCE_AMOUNT, bt::CHARGE_AMOUNT],
    "Absolute Value of (Invoice total amount without VAT (BT-109) - ∑ Invoice line net \
     amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ Document level charge \
     amounts (BT-99)) <= 0,01 * (Number of line net amounts (BT-131) + Number of Document \
     level allowance amounts (BT-92) + Number of Document level charge amounts (BT-99)).",
    |inv, f| {
        let expected = content(inv).fold(Decimal::new(0, 2), |sum, (amount, _)| sum + amount);
        if !within(inv.totals.taxable_total.into_decimal(), expected, items(inv)) {
            f.arithmetic(
                Path::group_term(Group::Totals, bt::TAXABLE_TOTAL),
                expected,
                inv.totals.taxable_total,
            );
        }
    }
);

ferd!(
    BR_FXEXT_CO_15,
    "BR-FXEXT-CO-15",
    terms: [bt::GROSS_TOTAL, bt::TAXABLE_TOTAL, bt::VAT_TOTAL],
    "If Invoice Total VAT amount (BT-110) ,where currency (BT-110-0) is equal to BT-5, is \
     present, then the Absolute Value of (Invoice total amount with VAT (BT-112) - Invoice \
     total amount without VAT (BT-109) - Invoice total VAT amount (BT-110)) &lt;= 0,01 * \
     (Number of line net amounts (BT-131) + Number of Document level allowance amounts \
     (BT-92) + Number of Document level charges amounts (BT-99) + Number of Logistics Service \
     fee amounts (BT-X-272). Else, Invoice total amount with VAT (BT-112) is equal to Invoice \
     total amount without VAT (BT-109).",
    |inv, f| {
        let t = &inv.totals;
        let Some(vat) = t.vat_total else {
            f.at_with_hint(
                Path::group_term(Group::Totals, bt::VAT_TOTAL),
                "FeRD's assertion holds only where BT-110 is stated, zero included",
            );
            return;
        };
        let expected = t.taxable_total.into_decimal() + vat.into_decimal();
        if !within(t.gross_total.into_decimal(), expected, items(inv)) {
            f.arithmetic(
                Path::group_term(Group::Totals, bt::GROSS_TOTAL),
                expected,
                t.gross_total,
            );
        }
    }
);

ferd!(
    BR_FXEXT_CO_16,
    "BR-FXEXT-CO-16",
    terms: [bt::DUE, bt::GROSS_TOTAL, bt::PAID, bt::ROUNDING],
    "Amount due for payment (BT-115) = Invoice total amount with VAT (BT-112) -Paid amount \
     (BT-113) + Rounding amount (BT-114) + Sum of Charge amount collected on behalf of a \
     third party (BT-179).",
    |inv, f| {
        let t = &inv.totals;
        let third_party = (inv.extensions.third_party_payments.iter()).filter_map(|p| p.amount);
        let expected = t.gross_total.into_decimal() - t.paid.unwrap_or_default().into_decimal()
            + t.rounding.unwrap_or_default().into_decimal()
            + exact_sum(third_party);
        if expected != t.due.into_decimal() {
            f.arithmetic(Path::group_term(Group::Totals, bt::DUE), expected, t.due);
        }
    }
);

ferd!(
    BR_FXEXT_S_09B,
    "BR-FXEXT-S-09b",
    terms: [bt::VAT_TAX_AMOUNT, bt::VAT_TAXABLE_AMOUNT, bt::VAT_RATE],
    "For each different value of VAT rate (BT-119) where the VAT category code (BT-118) is \
     equal to “S” (\"Standard rated\"), Absolute Value of (VAT category tax amount (BT-117) - \
     VAT category taxable amount (BT-116) multiplied by the VAT category rate (BT-119)/100), \
     rounded at minor currency unit, less than or equal to minor currency unit * max (1, \
     (Number of line net amounts (BT-131) + Number of Document level allowance amounts \
     (BT-92) + Number of Document level charge amounts (BT-99) + Number of Logistics Service \
     fee amounts (BT-X-272))), where the VAT category code (BT-151, BT-95, BT-102, BT-X-273) \
     is \"Standard rated\" (S), and the VAT rate (BT-152, BT-96, BT-103, BT-X-274) equals the \
     VAT category rate (BT-119), and only for lines where the \"Subtype of invoice line \
     item\" (EXT-FR-FE-163 / BT-X-8) has the value \"DETAIL\" or is not specified, or the \
     same rule but also taking into account the exemption reasons in Text (BT-120) and Code \
     (BT-121) in BG-23 and the exemption reasons on each line (BT-X-96 / BT-X-97), on \
     Document level Allowances (BT-173 / BT-174) and on Document Level Charges (BT-175 / \
     BT-176) and on Service logistic charges (BT-X-591 / BT-X-592). One of the two rules must \
     be followed, bearing in mind that ultimately only the second one will have to be \
     followed.",
    |inv, f| {
        let unit = minor_unit(inv);
        for (i, entry) in inv.vat_breakdown.iter().enumerate() {
            if entry.semantics() != Some(VatCategory::Standard) {
                continue;
            }
            let path = Path::at_term(Group::VatBreakdown, i, bt::VAT_TAX_AMOUNT);
            let rate = entry.rate.map_or(Decimal::ZERO, Percentage::into_decimal);
            // The rate over a hundred, in units of the currency.
            let per_unit = if unit == Decimal::ONE { Decimal::new(1, 2) } else { Decimal::ONE };
            let tax = exact_mul(entry.taxable_amount.into_decimal(), rate)
                .and_then(|product| exact_mul(product, per_unit));
            let expected = match tax {
                Ok(tax) => xpath_round(tax) * unit,
                Err(reason) => {
                    f.at_with_hint(path, reason.hint());
                    continue;
                }
            };
            let count = content(inv)
                .filter(|(_, v)| {
                    v.semantics() == Some(VatCategory::Standard) && v.rate == entry.rate
                })
                .count();
            let slack = unit * Decimal::from(count.max(1));
            if (entry.tax_amount.into_decimal() - expected).abs() > slack {
                f.arithmetic(path, expected, entry.tax_amount);
            }
        }
    }
);

ferd!(
    BR_FXEXT_S_01,
    "BR-FXEXT-S-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice line \
     item\" (BT-X-8) has the value \"DETAIL\" or is not specified, a Document level allowance \
     (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service Charge ( \
     BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is “S” \
     (\"Standard rated\") shall contain in the VAT breakdown (BG-23) at least one VAT \
     category code (BT-118) equal with “S” (\"Standard rated\").",
    |inv, f| check_groups(inv, VatCategory::Standard, f)
);

ferd!(
    BR_FXEXT_S_08B,
    "BR-FXEXT-S-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23), for each different value of VAT rate (BT-119) where VAT \
     category code (BT-118) is equal to “S” (\"Standard Rated\"), Absolute Value of (VAT \
     category taxable amount (BT-116) - ∑ Invoice line net amounts (BT-131) + Σ Document \
     level allowance amounts (BT-92) - Σ Document level charge amounts (BT-99) - Σ Logistics \
     Service fee amounts (BT-x-272)) <= 0,01 * ((Number of line net amounts (BT-131) + Number \
     of Document level allowance amounts (BT-92) + Number of Document level charge amounts \
     (BT-99) + Number of Logistics Service fee amounts (BT-X-272)), where the VAT category \
     code (BT-151, BT-95, BT-102, BT-X-273) is \"Standard Rated\" (S), but only for lines \
     where the \"Subtype of invoice item\" (BT-X-8) has the value \"DETAIL\" or is not \
     specified, or the same rule but also taking into account the exemption reasons in Text \
     (BT-120) and Code (BT-121) in BG-23 and the exemption reasons on each line (BT-X-96 / \
     BT-X-97), on Document level Allowances (BT-173 / BT-174) and on Document Level Charges \
     (BT-175 / BT-176), and on Service logistic charges (BT-X-591 / BT-X-592). One of the two \
     rules must be followed, bearing in mind that ultimately only the second one will have to \
     be followed.",
    |inv, f| check_taxable_amount(inv, VatCategory::Standard, f)
);

ferd!(
    BR_FXEXT_Z_01,
    "BR-FXEXT-Z-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice item\" \
     (BT-X-8) has the value \"DETAIL\" or is not specified, a Document level allowance \
     (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service Charge ( \
     BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is “Z” (\"Zero \
     Rated\") shall contain in the VAT breakdown (BG-23) at least one VAT category code \
     (BT-118) equal with “Z” (\"Zero Rated\").",
    |inv, f| check_groups(inv, VatCategory::ZeroRated, f)
);

ferd!(
    BR_FXEXT_Z_08B,
    "BR-FXEXT-Z-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23) where VAT category code (BT-118) is equal to “Z” (\"Zero \
     Rated\"), Absolute Value of (VAT category taxable amount (BT-116) - ∑ Invoice line net \
     amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ Document level charge \
     amounts (BT-99) - Σ Logistics Service fee amounts (BT-X-272)) <= 0,01 * ((Number of line \
     net amounts (BT-131) + Number of Document level allowance amounts (BT-92) + Number of \
     Document level charge amounts (BT-99) + Number of Logistics Service fee amounts \
     (BT-X-272)), where the VAT category code (BT-151, BT-95, BT-102, BT-X-273) is \"Zero \
     Rated\" (Z), but only for lines where the \"Subtype of invoice item\" (BT-X-8) has the \
     value \"DETAIL\" or is not specified.",
    |inv, f| check_taxable_amount(inv, VatCategory::ZeroRated, f)
);

ferd!(
    BR_FXEXT_E_01,
    "BR-FXEXT-E-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice line \
     item\" (EXT-FR-FE-163 / BT-X-8) has the value \"DETAIL\" or is not specified, a Document \
     level allowance (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service \
     Charge ( BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is \
     \"E\" (\"Exempt from VAT\") shall contain in the VAT breakdown (BG-23) at least one VAT \
     category code (BT-118) equal with \"E\" (\"Exempt from VAT\").",
    |inv, f| check_groups(inv, VatCategory::Exempt, f)
);

ferd!(
    BR_FXEXT_E_08B,
    "BR-FXEXT-E-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23) where VAT category code (BT-118) is equal to “E” (\"Exempt \
     from VAT\"), Absolute Value of (VAT category taxable amount (BT-116) - ∑ Invoice line \
     net amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ Document level \
     charge amounts (BT-99) - Σ Logistics Service fee amounts (BT-X-272)) <= 0,01 * ((Number \
     of line net amounts (BT-131) + Number of Document level allowance amounts (BT-92) + \
     Number of Document level charge amounts (BT-99) + Number of Logistics Service fee \
     amounts (BT-X-272)), where the VAT category code (BT-151, BT-95, BT-102, BT-X-273) is \
     \"Exempt from VAT\" (E), but only for lines where the \"Subtype of invoice item\" \
     (BT-X-8) has the value \"\"DETAIL\" or is not specified or the same rule but also taking \
     into account the exemption reasons in Text (BT-120) and Code (BT-121) in BG-23 and the \
     exemption reasons on each line (BT-X-96 / BT-X-97), on Document level Allowances (BT-173 \
     / BT-174) and on Document Level Charges (BT-175 / BT-176) and on Service logistic \
     charges (BT-X-591 / BT-X-592). One of the two rules must be followed, bearing in mind \
     that ultimately only the second one will have to be followed.",
    |inv, f| check_taxable_amount(inv, VatCategory::Exempt, f)
);

ferd!(
    BR_FXEXT_AE_01,
    "BR-FXEXT-AE-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice line \
     item\" (EXT-FR-FE-163 / BT-X-8) has the value \"DETAIL\" or is not specified, a Document \
     level allowance (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service \
     Charge ( BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is \
     “AE” (\"Reverse Charge\") shall contain in the VAT breakdown (BG-23) at least one VAT \
     category code (BT-118) equal with “AE” (\"Reverse Charge\").",
    |inv, f| check_groups(inv, VatCategory::ReverseCharge, f)
);

ferd!(
    BR_FXEXT_AE_08B,
    "BR-FXEXT-AE-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23) where VAT category code (BT-118) is equal to “AE” (\"Reverse \
     charge\"), Absolute Value of (VAT category taxable amount (BT-116) - ∑ Invoice line net \
     amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ Document level charge \
     amounts (BT-99) - Σ Logistics Service fee amounts (BT-x-272)) <= 0,01 * ((Number of line \
     net amounts (BT-131) + Number of Document level allowance amounts (BT-92) + Number of \
     Document level charge amounts (BT-99) + Number of Logistics Service fee amounts \
     (BT-X-272)), where the VAT category code (BT-151, BT-95, BT-102, BT-X-273) is \"Reverse \
     charge\" (AE), but only for lines where the \"Subtype of invoice item\" (BT-X-8) has the \
     value \"DETAIL\" or is not specified or the same rule but also taking into account the \
     exemption reasons in Text (BT-120) and Code (BT-121) in BG-23 and the exemption reasons \
     on each line (BT-X-96 / BT-X-97), on Document level Allowances (BT-173 / BT-174) and on \
     Document Level Charges (BT-175 / BT-176) and on Service logistic charges (BT-X-591 / \
     BT-X-592). One of the two rules must be followed, bearing in mind that ultimately only \
     the second one will have to be followed.",
    |inv, f| check_taxable_amount(inv, VatCategory::ReverseCharge, f)
);

ferd!(
    BR_FXEXT_IC_01,
    "BR-FXEXT-IC-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice line \
     item\" (BT-X-8) has the value \"DETAIL\" or is not specified, a Document level allowance \
     (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service Charge ( \
     BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is “K” \
     (\"Intra-community supply\") shall contain in the VAT breakdown (BG-23) at least one VAT \
     category code (BT-118) equal with “K” (\"Intra-community supply\").",
    |inv, f| check_groups(inv, VatCategory::IntraCommunity, f)
);

ferd!(
    BR_FXEXT_IC_08B,
    "BR-FXEXT-IC-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23) where VAT category code (BT-118) is equal to “K” \
     (\"Intra-community supply\"), Absolute Value of (VAT category taxable amount (BT-116) - \
     ∑ Invoice line net amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ \
     Document level charge amounts (BT-99) - Σ Logistics Service fee amounts (BT-x-272)) <= \
     0,01 * ((Number of line net amounts (BT-131) + Number of Document level allowance \
     amounts (BT-92) + Number of Document level charge amounts (BT-99) + Number of Logistics \
     Service fee amounts (BT-X-272)), where the VAT category code (BT-151, BT-95, BT-102, \
     BT-X-273) is \"Intra-community supply\" (K), but only for lines where the \"Subtype of \
     invoice item\" (BT-X-8) has the value \"DETAIL\" or is not specified or the same rule \
     but also taking into account the exemption reasons in Text (BT-120) and Code (BT-121) in \
     BG-23 and the exemption reasons on each line (BT-X-96 / BT-X-97), on Document level \
     Allowances (BT-173 / BT-174) and on Document Level Charges (BT-175 / BT-176) and on \
     Service logistic charges (BT-X-591 / BT-X-592). One of the two rules must be followed, \
     bearing in mind that ultimately only the second one will have to be followed.",
    |inv, f| check_taxable_amount(inv, VatCategory::IntraCommunity, f)
);

ferd!(
    BR_FXEXT_G_01,
    "BR-FXEXT-G-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice line \
     item\" ( BT-X-8) has the value \"DETAIL\" or is not specified, a Document level \
     allowance (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service \
     Charge ( BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is \
     “G” (\"Export outside the EU\") shall contain in the VAT breakdown (BG-23) at least one \
     VAT category code (BT-118) equal with “G” (\"Export outside the EU\").",
    |inv, f| check_groups(inv, VatCategory::Export, f)
);

ferd!(
    BR_FXEXT_G_08B,
    "BR-FXEXT-G-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23) where VAT category code (BT-118) is equal to “G” (\"Export \
     outside the EU\"), Absolute Value of (VAT category taxable amount (BT-116) - ∑ Invoice \
     line net amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ Document \
     level charge amounts (BT-99) - Σ Logistics Service fee amounts (BT-x-272)) <= 0,01 * \
     ((Number of line net amounts (BT-131) + Number of Document level allowance amounts \
     (BT-92) + Number of Document level charge amounts (BT-99) + Number of Logistics Service \
     fee amounts (BT-X-272)), where the VAT category code (BT-151, BT-95, BT-102, BT-X-273) \
     is \"Export outside the EU\" (G), but only for lines where the \"Subtype of invoice \
     item\" (BT-X-8) has the value \"DETAIL\" or is not specified or the same rule but also \
     taking into account the exemption reasons in Text (BT-120) and Code (BT-121) in BG-23 \
     and the exemption reasons on each line (BT-X-96 / BT-X-97), on Document level Allowances \
     (BT-173 / BT-174) and on Document Level Charges (BT-175 / BT-176) and on Service \
     logistic charges (BT-X-591 / BT-X-592). One of the two rules must be followed, bearing \
     in mind that ultimately only the second one will have to be followed.",
    |inv, f| check_taxable_amount(inv, VatCategory::Export, f)
);

ferd!(
    BR_FXEXT_O_01,
    "BR-FXEXT-O-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice line \
     item\" (BT-X-8) has the value \"DETAIL\" or is not specified, a Document level allowance \
     (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service Charge ( \
     BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is “O” (\"Not \
     subject to VAT\") shall contain in the VAT breakdown (BG-23) at least one VAT category \
     code (BT-118) equal with “O” (\"Not subject to VAT\").",
    |inv, f| check_groups(inv, VatCategory::OutOfScope, f)
);

ferd!(
    BR_FXEXT_O_08B,
    "BR-FXEXT-O-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23) where VAT category code (BT-118) is equal to “O” (\"Not \
     subject to VAT\"), Absolute Value of (VAT category taxable amount (BT-116) - ∑ Invoice \
     line net amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ Document \
     level charge amounts (BT-99) - Σ Logistics Service fee amounts (BT-x-272)) <= 0,01 * \
     ((Number of line net amounts (BT-131) + Number of Document level allowance amounts \
     (BT-92) + Number of Document level charge amounts (BT-99) + Number of Logistics Service \
     fee amounts (BT-X-272)), where the VAT category code (BT-151, BT-95, BT-102, BT-X-273) \
     is \"Not subject to VAT\" (O), but only for lines where the \"Subtype of invoice item\" \
     (BT-X-8) has the value \"DETAIL\" or is not specified or the same rule but also taking \
     into account the exemption reasons in Text (BT-120) and Code (BT-121) in BG-23 and the \
     exemption reasons on each line (BT-X-96 / BT-X-97), on Document level Allowances (BT-173 \
     / BT-174) and on Document Level Charges (BT-175 / BT-176) and on Service logistic \
     charges (BT-X-591 / BT-X-592). One of the two rules must be followed, bearing in mind \
     that ultimately only the second one will have to be followed.",
    |inv, f| check_taxable_amount(inv, VatCategory::OutOfScope, f)
);

ferd!(
    BR_FXEXT_IG_01,
    "BR-FXEXT-IG-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice line \
     item\" (BT-X-8) has the value \"DETAIL\" or is not specified, a Document level allowance \
     (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service Charge ( \
     BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is “L” \
     (\"Canary Islands tax\") shall contain in the VAT breakdown (BG-23) at least one VAT \
     category code (BT-118) equal with “L” (\"Canary Islands tax\").",
    |inv, f| check_groups(inv, VatCategory::CanaryIslands, f)
);

ferd!(
    BR_FXEXT_IG_08B,
    "BR-FXEXT-IG-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23) where VAT category code (BT-118) is equal to “L” (\"Canary \
     Islands tax\"), Absolute Value of (VAT category taxable amount (BT-116) - ∑ Invoice line \
     net amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ Document level \
     charge amounts (BT-99) - Σ Logistics Service fee amounts (BT-x-272)) <= 0,01 * ((Number \
     of line net amounts (BT-131) + Number of Document level allowance amounts (BT-92) + \
     Number of Document level charge amounts (BT-99) + Number of Logistics Service fee \
     amounts (BT-X-272)), where the VAT category code (BT-151, BT-95, BT-102, BT-X-273) is \
     \"Canary Islands tax\" (L), but only for lines where the \"Subtype of invoice item\" \
     (BT-X-8) has the value \"DETAIL\" or is not specified or the same rule but also taking \
     into account the exemption reasons in Text (BT-120) and Code (BT-121) in BG-23 and the \
     exemption reasons on each line (BT-X-96 / BT-X-97), on Document level Allowances (BT-173 \
     / BT-174) and on Document Level Charges (BT-175 / BT-176) and on Service logistic \
     charges (BT-X-591 / BT-X-592). One of the two rules must be followed, bearing in mind \
     that ultimately only the second one will have to be followed.",
    |inv, f| check_taxable_amount(inv, VatCategory::CanaryIslands, f)
);

ferd!(
    BR_FXEXT_IP_01,
    "BR-FXEXT-IP-01",
    terms: [BtId(118), BtId(151), BtId(95), BtId(102)],
    "An Invoice that contains an Invoice line (BG-25) where the \"Subtype of invoice line \
     item\" (BT-X-8) has the value \"DETAIL\" or is not specified, a Document level allowance \
     (BG-20) or a Document level charge or tax (BG-21) or a Logistics Service Charge ( \
     BG-X-42) where the VAT category code (BT-151, BT-95, BT-102, or BT-X-273) is “M” \
     (\"Ceuta and Mellita tax\") shall contain in the VAT breakdown (BG-23) at least one VAT \
     category code (BT-118) equal with “M” (\"Ceuta and Melilla tax\").",
    |inv, f| check_groups(inv, VatCategory::CeutaMelilla, f)
);

ferd!(
    BR_FXEXT_IP_08B,
    "BR-FXEXT-IP-08b",
    terms: [BtId(116), BtId(118), BtId(119), BtId(131), BtId(92), BtId(99)],
    "In a VAT breakdown (BG-23) where VAT category code (BT-118) is equal to “M” (\"Ceuta and \
     Mellita tax\"), Absolute Value of (VAT category taxable amount (BT-116) - ∑ Invoice line \
     net amounts (BT-131) + Σ Document level allowance amounts (BT-92) - Σ Document level \
     charge amounts (BT-99) - Σ Logistics Service fee amounts (BT-x-272)) <= 0,01 * ((Number \
     of line net amounts (BT-131) + Number of Document level allowance amounts (BT-92) + \
     Number of Document level charge amounts (BT-99) + Number of Logistics Service fee \
     amounts (BT-X-272)), where the VAT category code (BT-151, BT-95, BT-102, BT-X-273) is \
     \"Ceuta and Mellita tax\" (M), but only for lines where the \"Subtype of invoice item\" \
     (BT-X-8) has the value \"DETAIL\" or is not specified or the same rule but also taking \
     into account the exemption reasons in Text (BT-120) and Code (BT-121) in BG-23 and the \
     exemption reasons on each line (BT-X-96 / BT-X-97), on Document level Allowances (BT-173 \
     / BT-174) and on Document Level Charges (BT-175 / BT-176) and on Service logistic \
     charges (BT-X-591 / BT-X-592). One of the two rules must be followed, bearing in mind \
     that ultimately only the second one will have to be followed.",
    |inv, f| check_taxable_amount(inv, VatCategory::CeutaMelilla, f)
);

ferd!(
    BR_FXEXT_08,
    "BR-FXEXT-08",
    terms: [bt::LINE_NET_AMOUNT],
    "If the \"Subtype of invoice item\" (BT-X-8) has the value \"Subtotal\" (GROUP) and the \
     \"Net amount of the invoice item\" (BT-131) is specified, it must correspond to the sum \
     of the BT-131 of the next lower levels for which the \"Subtype of the invoice item\" \
     (BT-X-8) has the value \"Regular item (standard case)\" (DETAIL) or \"Subtotal\" \
     (GROUP). As a consequence, all lower levels shall contain a BT-131 value, when BT-X-8 \
     has the value DETAIL or GROUP.",
    |inv, f| {
        let children = children(inv);
        for (i, line) in inv.extensions.grouping_lines.iter().enumerate() {
            let Some(stated) = line.net_amount.filter(|_| line.is_group()) else {
                continue;
            };
            let path = Path::at_term(Group::GroupingLine, i, bt::LINE_NET_AMOUNT);
            match children.get(line.id.trim()) {
                Some(None) => {
                    f.at_with_hint(path, "a line that belongs to it states no net amount (BT-131)");
                }
                sum => {
                    let expected = sum.copied().flatten().unwrap_or(Decimal::new(0, 2));
                    if stated.into_decimal() != expected {
                        f.arithmetic(path, expected, stated);
                    }
                }
            }
        }
    }
);

ferd!(
    BR_FXEXT_11,
    "BR-FXEXT-11",
    terms: [bt::LINE_ID],
    "Each \"ID of parent line\" (BT-X-304) must refer to an existing \"ID of invoice item\" \
     (BT-126).",
    |inv, f| {
        let e = &inv.extensions;
        let ids: std::collections::BTreeSet<&str> = (inv.lines.iter().map(|l| l.id.trim()))
            .chain(e.grouping_lines.iter().map(|l| l.id.trim()))
            .collect();
        let unknown = |parent: &str| !parent.trim().is_empty() && !ids.contains(parent.trim());
        let hint = |parent: &str| format!("no line has the identifier {parent:?} (BT-X-304)");
        for (i, parent) in &e.line_parents {
            if unknown(parent) {
                f.at_with_hint(Path::at_term(Group::Line, *i, bt::LINE_ID), hint(parent));
            }
        }
        for (i, line) in e.grouping_lines.iter().enumerate() {
            if let Some(parent) = line.parent.as_deref().filter(|p| unknown(p)) {
                f.at_with_hint(Path::at_term(Group::GroupingLine, i, bt::LINE_ID), hint(parent));
            }
        }
    }
);

ferd!(
    FX_SCH_A_000644,
    "FX-SCH-A-000644",
    terms: [BtId(125)],
    "Value of '@mimeCode' is not allowed.",
    |inv, f| {
        const ALSO: &[&str] = &["application/json", "application/xml", "text/xml"];
        for (i, d) in inv.attachments.iter().enumerate() {
            if let Some(mime) = d.attachment.as_ref().map(crate::Attachment::mime_code)
                && !crate::Attachment::RECEIVER_MUST_ACCEPT.contains(&mime)
                && !ALSO.contains(&mime)
            {
                f.at(Path::at_term(Group::Attachment, i, BtId(125)));
            }
        }
    }
);

/// The sum of the lines that name each parent; `None` when one states no amount.
fn children(inv: &Invoice) -> BTreeMap<&str, Option<Decimal>> {
    let mut sums: BTreeMap<&str, Option<Decimal>> = BTreeMap::new();
    let e = &inv.extensions;
    let lines = (e.line_parents.iter())
        .filter_map(|(i, parent)| Some((parent.trim(), Some(inv.lines.get(*i)?.net_amount))));
    let groups = (e.grouping_lines.iter())
        .filter(|l| l.is_group())
        .filter_map(|l| Some((l.parent.as_deref()?.trim(), l.net_amount)));
    for (parent, amount) in lines.chain(groups) {
        let sum = sums.entry(parent).or_insert(Some(Decimal::new(0, 2)));
        *sum = sum.zip(amount).map(|(s, a)| s + a.into_decimal());
    }
    sums
}

/// Every rule of this module, for [`crate::profiles::ZUGFERD_EXTENDED`].
pub static EXTENDED: &[&Rule] = &[
    &BR_FXEXT_CO_04,
    &BR_FXEXT_CO_10,
    &BR_FXEXT_CO_11,
    &BR_FXEXT_CO_12,
    &BR_FXEXT_CO_13,
    &BR_FXEXT_CO_15,
    &BR_FXEXT_CO_16,
    &BR_FXEXT_S_09B,
    &BR_FXEXT_S_01,
    &BR_FXEXT_S_08B,
    &BR_FXEXT_Z_01,
    &BR_FXEXT_Z_08B,
    &BR_FXEXT_E_01,
    &BR_FXEXT_E_08B,
    &BR_FXEXT_AE_01,
    &BR_FXEXT_AE_08B,
    &BR_FXEXT_IC_01,
    &BR_FXEXT_IC_08B,
    &BR_FXEXT_G_01,
    &BR_FXEXT_G_08B,
    &BR_FXEXT_O_01,
    &BR_FXEXT_O_08B,
    &BR_FXEXT_IG_01,
    &BR_FXEXT_IG_08B,
    &BR_FXEXT_IP_01,
    &BR_FXEXT_IP_08B,
    &BR_FXEXT_08,
    &BR_FXEXT_11,
    &FX_SCH_A_000644,
];
