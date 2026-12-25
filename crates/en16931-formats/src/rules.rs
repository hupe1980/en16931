//! What a syntax rule says, by id.
//!
//! The rules behind the entries of the syntax and schema layers are tables the
//! readers and writers walk; [`explain`] reads the same tables.

use en16931::Severity;
use en16931::validation::RuleId;

/// A rule of a syntax binding, as an [`Entry`](crate::report::Entry) cites it.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SyntaxRule {
    /// The id, as the authority spells it — `UBL-SR-01`.
    pub id: &'static str,
    /// The severity its authority publishes. An entry's own level follows from
    /// its [`Kind`](crate::report::Kind).
    pub severity: Severity,
    /// What it asks: the authority's wording, or a sentence naming the elements
    /// where this crate holds the rule as a table row.
    pub text: String,
}

/// Look up a syntax rule — `UBL-*`, `CII-*`, Peppol's cardinality rules, and
/// the rules of KoSIT and `FeRD` on elements no business term maps — matched as
/// loosely as [`en16931::validation::rules::explain`], which knows the rest.
///
/// ```
/// use en16931_formats::explain;
///
/// let rule = explain("ubl-dt-1").expect("known");
/// assert_eq!(rule.id, "UBL-DT-01");
/// assert_eq!(rule.text, "Amounts shall be decimal up to two fraction digits");
/// assert!(explain("BR-CO-14").is_none()); // a business rule
/// ```
#[must_use]
pub fn explain(query: &str) -> Option<SyntaxRule> {
    let named = |id: &'static str| !id.is_empty() && RuleId::new(id).matches(query);
    if let Some(&(id, severity, text)) = WORDED.iter().find(|r| named(r.0)) {
        return Some(SyntaxRule {
            id,
            severity,
            text: text.to_owned(),
        });
    }
    #[cfg(feature = "ubl")]
    {
        use crate::ubl::{exactly_one::EXACTLY_ONE, once::ONCE, prohibitions as p};
        let found = counted(ONCE, "at most", named)
            .or_else(|| counted(EXACTLY_ONE, "exactly", named))
            .or_else(|| forbidden(p::FORBIDDEN_PATHS, named))
            .or_else(|| {
                attribute(
                    p::FORBIDDEN_ATTRIBUTES.iter().copied(),
                    Severity::Warning,
                    named,
                )
            });
        if found.is_some() {
            return found;
        }
    }
    #[cfg(feature = "cii")]
    {
        use crate::cii::{once::ONCE, prohibitions as p, syntax};
        let found = counted(ONCE, "at most", named)
            .or_else(|| forbidden(p::FORBIDDEN_PATHS, named))
            .or_else(|| {
                attribute(
                    syntax::forbidden_attributes().map(|&(name, id)| (id, name)),
                    Severity::Fatal,
                    named,
                )
            })
            .or_else(|| {
                let (child, id) = syntax::REFERENCE.iter().find(|r| named(r.1))?;
                Some(SyntaxRule {
                    id,
                    severity: Severity::Fatal,
                    text: format!("`{child}` must not be used in a document reference"),
                })
            });
        if found.is_some() {
            return found;
        }
    }
    None
}

/// The rows a rule has in a table of `(rule, level, context, child)`.
fn counted(
    rows: &'static [(&str, &'static str, &str, &str)],
    how_many: &str,
    named: impl Fn(&'static str) -> bool,
) -> Option<SyntaxRule> {
    let mut rows = rows.iter().filter(|r| named(r.0)).peekable();
    let (id, level, ..) = **rows.peek()?;
    let (contexts, children) = distinct(rows.map(|r| (r.2, r.3)));
    Some(SyntaxRule {
        id,
        // Peppol's table says `exactly`; Peppol publishes all of it as fatal.
        severity: level.parse().unwrap_or(Severity::Fatal),
        text: format!("{contexts} must have {how_many} one {children}"),
    })
}

/// The rows a rule has in a table of `(rule, context, forbidden path)`.
fn forbidden(
    rows: &'static [(&str, &str, &str)],
    named: impl Fn(&'static str) -> bool,
) -> Option<SyntaxRule> {
    let mut rows = rows.iter().filter(|r| named(r.0)).peekable();
    let id = rows.peek()?.0;
    let (contexts, children) = distinct(rows.map(|r| (r.1, r.2)));
    Some(SyntaxRule {
        id,
        // CEN publishes its data-type rules as fatal, "not in the subset" as a
        // warning.
        severity: if id.starts_with("CII-DT-") {
            Severity::Fatal
        } else {
            Severity::Warning
        },
        text: format!("{children} must not be used in {contexts}"),
    })
}

fn attribute(
    mut rows: impl Iterator<Item = (&'static str, &'static str)>,
    severity: Severity,
    named: impl Fn(&'static str) -> bool,
) -> Option<SyntaxRule> {
    let (id, name) = rows.find(|r| named(r.0))?;
    Some(SyntaxRule {
        id,
        severity,
        text: format!("the attribute `{name}` must not be used"),
    })
}

/// Both columns of a rule's rows, each value once: `` `/ubl:Invoice` or … ``.
fn distinct(rows: impl Iterator<Item = (&'static str, &'static str)>) -> (String, String) {
    let (mut contexts, mut children) = (Vec::new(), Vec::new());
    for (context, child) in rows {
        for (column, value) in [(&mut contexts, context), (&mut children, child)] {
            let value = format!("`{value}`");
            if !column.contains(&value) {
                column.push(value);
            }
        }
    }
    (contexts.join(" or "), children.join(" or "))
}

/// The rules checked in code rather than by a table, in their authority's
/// words.
#[rustfmt::skip]
const WORDED: &[(&str, Severity, &str)] = &[
    ("BR-DEX-15", Severity::Warning, "This CII file might use the concept of Sub Invoice Lines. However XRechnung does not support this."),
    ("BR-FXEXT-01", Severity::Fatal, "If the Invoice Free Text subject Code (BT-21) is specified, either the coded message free text (BT-X-5) or the message free text (BT-22) must be specified, or both. If both BT-X-5 and BT-22 are specified, both must have the same meaning."),
    ("BR-FXEXT-02", Severity::Fatal, "If the invoice line item free text subject code (BT-X-10) is specified, either the coded invoice line item free text (BT-X-9) or the invoice line item free text (BT-127) must be specified, or both. If both BT-X-9 and BT-127 are specified, both must have the same meaning."),
    ("BR-FXEXT-03", Severity::Fatal, "Only the following Parties may have a local Tax Registration ID in addition to a VAT ID : The seller (in BT-32 in addition to BT-31), the Seller on line level (in BT-X-588 in addition to BT-X-587), and the Line level Manufacturer (in BT-X-615 in addition to BT-X-614)."),
    ("BR-FXEXT-06", Severity::Fatal, "For each item (BG-25), if the \"ID of the parent line\" (BT-X-304) is used, the \"Subtype of the invoice item\" (BT-X-8) must be specified."),
    ("BR-FXEXT-13", Severity::Fatal, "The gross price group (BT-148-00) without a gross price type specification (BT-X-617) may appear no more than once."),
    ("BR-FXEXT-14", Severity::Fatal, "The ‘net price group’ (BT-146-00) without a price type specification (BT-X-618) may appear no more than once. BT-146 without BT-X-618 is the net price applied to the item."),
    ("BR-FXEXT-BR-38", Severity::Fatal, "Each Document level charge or tax (BG-21) shall contain a Document level charge or tax reason (BT-104) or a Document level charge reason code (BT-105) or Document level non-VAT tax code (BT-177), or both reason and code."),
    ("BR-FXEXT-BR-44", Severity::Fatal, "Each Invoice line charge or tax (BG-28) shall have an Invoice line charge or tax reason (BT-144), an Invoice line charge reason code (BT-145) or an Invoice line-level non-VAT tax type code (BT-193)."),
    ("BR-FXEXT-BR-54-1", Severity::Fatal, "Each Item attribute (BG-32) shall contain an Item attribute name (BT-160) or an Item attribute code (BT-X-11), or both."),
    ("BR-FXEXT-BR-54-2", Severity::Fatal, "Each Item attribute (BG-32) shall contain an Item attribute value (BT-161) or an Item attribute value with unit of measure (BT-X-12, with BT-X-12-0), but noth both."),
    ("BR-TMP-3", Severity::Fatal, "Wenn BT-149 (Item price base quantity) sowohl in GrossPriceProductTradePrice als auch in NetPriceProductTradePrice vorhanden ist, müssen die Werte identisch sein. Wenn BT-150 (unit of measure code) auf dem NetPrice-Pfad vorhanden ist, muss es auch auf dem GrossPrice-Pfad vorhanden und identisch sein."),
    ("CII-DT-015", Severity::Fatal, "URIID should not be present"),
    ("CII-DT-018", Severity::Fatal, "TypeCode should not be present"),
    ("CII-DT-021", Severity::Fatal, "Name should not be present"),
    ("CII-DT-022", Severity::Fatal, "AttachmentBinaryObject should not be present"),
    ("CII-DT-024", Severity::Fatal, "ReferenceTypeCode should not be present"),
    ("CII-DT-027", Severity::Fatal, "FormattedIssueDateTime should not be present"),
    ("CII-DT-037", Severity::Fatal, "TypeCode shall be 'VAT'"),
    ("CII-DT-097", Severity::Fatal, "Date time string with format attribute 102 shall be YYYYMMDD."),
    ("CII-DT-105", Severity::Fatal, "Attached document Mime code (BT-125-1) shall be provided."),
    ("CII-DT-106", Severity::Fatal, "Attached document Filename (BT-125-2) shall be provided."),
    ("CII-SR-090", Severity::Fatal, "ID should exist maximum once."),
    ("CII-SR-119", Severity::Warning, "Only allowances on price a price should be present"),
    ("CII-SR-462", Severity::Fatal, "Only one DueDateTypeCode shall be present"),
    ("CII-SR-465", Severity::Warning, "Only one BT-41 element is allowed on an invoice."),
    ("CII-SR-466", Severity::Warning, "Only one BT-56 element is allowed on an invoice."),
    ("CII-SR-467", Severity::Fatal, "All Payment means type codes (BT-81) shall have the same value across all SpecifiedTradeSettlementPaymentMeans."),
    ("CII-SR-468", Severity::Fatal, "All Payment means texts (BT-82) shall have the same value across all SpecifiedTradeSettlementPaymentMeans."),
    ("CII-SR-470", Severity::Fatal, "Either the IBAN or a Proprietary ID (BT-84) shall be used."),
    ("UBL-CR-666", Severity::Fatal, "A UBL invoice shall not include an AdditionalDocumentReference simultaneously referring an Invoice Object Identifier and an Attachment"),
    ("UBL-CR-673", Severity::Fatal, "A UBL invoice shall not include an AdditionalDocumentReference simultaneously referring an Invoice Object Identifier and an Document Description"),
    ("UBL-DT-01", Severity::Fatal, "Amounts shall be decimal up to two fraction digits"),
    ("UBL-DT-06", Severity::Fatal, "Binary object elements shall contain the mime code attribute"),
    ("UBL-DT-07", Severity::Fatal, "Binary object elements shall contain the file name attribute"),
    ("UBL-SR-07", Severity::Fatal, "If there is a preceding invoice reference, the preceding invoice number shall be present"),
    ("UBL-SR-19", Severity::Fatal, "Payee name shall occur maximum once, if the Payee is different from the Seller"),
    ("UBL-SR-20", Severity::Fatal, "Payee identifier shall occur maximum once, if the Payee is different from the Seller"),
    ("UBL-SR-21", Severity::Fatal, "Payee legal registration identifier shall occur maximum once, if the Payee is different from the Seller"),
    ("UBL-SR-29", Severity::Fatal, "Bank creditor reference shall occur maximum once"),
    ("UBL-SR-30", Severity::Fatal, "Document level allowance reason shall occur maximum once"),
    ("UBL-SR-31", Severity::Fatal, "Document level charge reason shall occur maximum once"),
    ("UBL-SR-42", Severity::Fatal, "Party tax scheme shall occur maximum twice in accounting supplier party"),
    ("UBL-SR-43", Severity::Fatal, "Scheme identifier shall only be used for invoiced object (document type code with value 130 or 50)"),
    ("UBL-SR-44", Severity::Fatal, "An Invoice may only have one unique PaymentID, but the PaymentID may be used for multiple PaymentMeans"),
    ("UBL-SR-46", Severity::Fatal, "Payment means text shall occur maximum once"),
    ("UBL-SR-47", Severity::Fatal, "When there are more than one payment means code, they shall be equal"),
    ("UBL-SR-53", Severity::Fatal, "CompanyID (VAT Identifier) must be stated when providing the PartyTaxScheme/TaxScheme/ID."),
];
