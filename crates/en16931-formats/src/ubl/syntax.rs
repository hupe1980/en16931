//! The UBL rules the model cannot show a breach of: empty elements, the currency
//! and decimals of amounts, the attributes of binary objects, what each document
//! reference may carry, tax categories that are not VAT, and — warnings at CEN —
//! the attributes outside the subset.

use super::prohibitions::forbidden_attribute;
use crate::report::{Entry, Kind};
use crate::unmapped::Unmapped;
use crate::xml::{Node, child_text, is_empty, kid, kids, name, path_of, text};

/// `(parent, identifier)` of the mapped identifiers whose term has no scheme.
/// A document reference of type 130 has one ([`has_no_scheme`]).
const WITHOUT_SCHEME: &[(&str, &str)] = &[
    ("Invoice", "CustomizationID"),
    ("Invoice", "ProfileID"),
    ("Invoice", "ID"),
    ("CreditNote", "CustomizationID"),
    ("CreditNote", "ProfileID"),
    ("CreditNote", "ID"),
    ("OrderReference", "ID"),
    ("OrderReference", "SalesOrderID"),
    ("InvoiceDocumentReference", "ID"),
    ("DespatchDocumentReference", "ID"),
    ("ReceiptDocumentReference", "ID"),
    ("OriginatorDocumentReference", "ID"),
    ("ContractDocumentReference", "ID"),
    ("ProjectReference", "ID"),
    ("AdditionalDocumentReference", "ID"),
    ("PartyTaxScheme", "CompanyID"),
    ("PaymentMeans", "PaymentID"),
    ("PayeeFinancialAccount", "ID"),
    ("FinancialInstitutionBranch", "ID"),
    ("PayerFinancialAccount", "ID"),
    ("PaymentMandate", "ID"),
    ("CardAccount", "PrimaryAccountNumberID"),
    ("PrepaidPayment", "ID"),
    ("PrepaidPayment", "InstructionID"),
    ("InvoiceLine", "ID"),
    ("CreditNoteLine", "ID"),
    ("SubInvoiceLine", "ID"),
    ("OrderLineReference", "LineID"),
    ("BuyersItemIdentification", "ID"),
    ("SellersItemIdentification", "ID"),
];

/// Say every breach in the document.
pub(crate) fn check(root: Node<'_, '_>, say: &mut dyn FnMut(Entry)) {
    let mut attributes = Attributes::default();
    let mut push = |path: String, rule: &str, what: &str, value: Option<String>| {
        let mut e = Entry::new(Kind::Schema, path, what);
        e.rule = (!rule.is_empty()).then(|| rule.to_owned());
        e.value = value;
        say(e);
    };
    for n in root.descendants().filter(Node::is_element) {
        let local = name(n);
        attributes.read(n);
        if is_empty(n) {
            push(path_of(n), "PEPPOL-EN16931-R008", "an empty element", None);
        }
        if local.ends_with("Amount") && !n.has_attribute("currencyID") {
            push(
                format!("{}/@currencyID", path_of(n)),
                "",
                "absent: the UBL 2.1 schema requires it on every amount",
                None,
            );
        }
        if local.ends_with("Amount") && !local.ends_with("PriceAmount") {
            let raw = text(n).unwrap_or_default();
            if raw.split_once('.').is_some_and(|(_, d)| d.len() > 2) && !in_a_price(n) {
                push(
                    path_of(n),
                    "UBL-DT-01",
                    "an amount with more than two decimals",
                    Some(raw),
                );
            }
        } else if local.ends_with("BinaryObject") {
            for (attribute, rule) in [("mimeCode", "UBL-DT-06"), ("filename", "UBL-DT-07")] {
                if !n.has_attribute(attribute) {
                    push(
                        format!("{}/@{attribute}", path_of(n)),
                        rule,
                        "an attached document (BT-125) without it",
                        None,
                    );
                }
            }
        } else if local == "AdditionalDocumentReference" {
            let code = child_text(n, "DocumentTypeCode");
            let allowed = match code.as_deref() {
                Some("130") => true,
                Some("50") => name(root) == "CreditNote",
                Some(_) => false,
                None => {
                    kid(n, "DocumentTypeCode").is_none()
                        && kid(n, "ID").is_none_or(|id| !id.has_attribute("schemeID"))
                }
            };
            if !allowed {
                push(
                    path_of(n),
                    "UBL-SR-43",
                    "a supporting document (BG-24) with a type code or an identifier scheme; only \
                     the invoiced object (BT-18, type code 130) has them",
                    code.clone(),
                );
            }
            if code.as_deref() == Some("130") {
                for c in kids(n) {
                    let rule = match name(c) {
                        "Attachment" => "UBL-CR-666",
                        "DocumentDescription" => "UBL-CR-673",
                        _ => continue,
                    };
                    push(
                        path_of(c),
                        rule,
                        "an invoiced object identifier (BT-18) with what only a supporting \
                         document has",
                        None,
                    );
                }
            }
        } else if let Some((tax, rule)) = tax_rule(n, local) {
            for c in kids(n).filter(|c| name(*c) == tax) {
                let scheme = kid(c, "TaxScheme").and_then(|s| child_text(s, "ID"));
                if !scheme
                    .as_deref()
                    .is_some_and(|s| s.eq_ignore_ascii_case("VAT"))
                {
                    push(
                        format!("{}/TaxScheme/ID", path_of(c)),
                        rule,
                        "not VAT, so CEN's assertion finds no VAT category code here",
                        scheme,
                    );
                }
            }
        } else if local == "DocumentReference" && in_a_line(n) {
            let code = child_text(n, "DocumentTypeCode");
            if code.as_deref() != Some("130") {
                push(
                    path_of(n),
                    "PEPPOL-EN16931-R101",
                    "a line's document reference that is not the invoiced object (BT-128, type \
                     code 130)",
                    code,
                );
            }
        } else if local == "BillingReference"
            && kid(n, "InvoiceDocumentReference").is_none_or(|r| kid(r, "ID").is_none())
        {
            push(
                path_of(n),
                "UBL-SR-07",
                "a preceding invoice reference (BG-3) without its number (BT-25)",
                None,
            );
        }
    }
    attributes.prohibited.into_iter().for_each(&mut *say);
    attributes.unmapped.into_entries().for_each(say);
}

/// The attributes the reader does not map.
#[derive(Default)]
struct Attributes {
    /// CEN's `UBL-DT-*` and `UBL-CR-663`, each once: it warns of the document,
    /// not of the element.
    prohibited: Vec<Entry>,
    unmapped: Unmapped,
}

impl Attributes {
    fn read(&mut self, n: Node<'_, '_>) {
        for a in n.attributes().filter(|a| a.namespace().is_none()) {
            match a.name() {
                "currencyID" | "unitCode" => {}
                "schemeID" if has_no_scheme(n) => {
                    self.unmapped.attribute(n, "schemeID", a.value());
                }
                // EN 16931 has a scheme version for BT-158 alone, `@listVersionID`.
                "schemeVersionID" => self.unmapped.attribute(n, "schemeVersionID", a.value()),
                other => {
                    let Some(rule) = forbidden_attribute(other) else {
                        continue;
                    };
                    if !self
                        .prohibited
                        .iter()
                        .any(|e| e.rule.as_deref() == Some(rule))
                    {
                        self.prohibited.push(
                            Entry::new(
                                Kind::Prohibited,
                                format!("{}/@{other}", path_of(n)),
                                "an attribute CEN's syntax rules fence out of the EN 16931 \
                                 subset; not read",
                            )
                            .value(a.value())
                            .rule(rule),
                        );
                    }
                }
            }
        }
    }
}

/// Whether `n` is an identifier whose business term has no scheme.
fn has_no_scheme(n: Node<'_, '_>) -> bool {
    let parent = n.parent_element();
    let key = (parent.map_or("", |p| name(p)), name(n));
    WITHOUT_SCHEME.contains(&key)
        && !(key.0 == "AdditionalDocumentReference"
            && parent
                .and_then(|p| child_text(p, "DocumentTypeCode"))
                .as_deref()
                == Some("130"))
}

/// The tax category child of `n`, and the rule that wants a VAT category code in
/// each. Asked of the parent: a look at its other children from every category
/// is quadratic.
fn tax_rule(n: Node<'_, '_>, local: &str) -> Option<(&'static str, &'static str)> {
    match local {
        "TaxSubtotal" => Some(("TaxCategory", "BR-47")),
        "AllowanceCharge" => {
            let charge = child_text(n, "ChargeIndicator");
            let charge = matches!(charge.as_deref(), Some("true" | "1"));
            Some(("TaxCategory", if charge { "BR-37" } else { "BR-32" }))
        }
        "Item" if in_a_line(n) => Some(("ClassifiedTaxCategory", "BR-CO-04")),
        _ => None,
    }
}

/// Whether `n` is a child of an invoice line (BG-25).
fn in_a_line(n: Node<'_, '_>) -> bool {
    n.parent_element()
        .is_some_and(|p| matches!(name(p), "InvoiceLine" | "CreditNoteLine"))
}

/// Whether `n` is in the allowance of a price, whose amounts are unit prices.
fn in_a_price(n: Node<'_, '_>) -> bool {
    n.ancestors().any(|a| {
        name(a) == "AllowanceCharge" && a.parent_element().is_some_and(|p| name(p) == "Price")
    })
}
