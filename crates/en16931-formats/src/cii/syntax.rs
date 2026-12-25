//! The CII rules the model cannot show a breach of: CEN's fatal ones on
//! attributes and on children outside the subset, assertions that count an
//! element by an attribute or a type code, KoSIT's `BR-TMP-3`, and `FeRD`'s on
//! elements of EXTENDED.
//!
//! The rules of one Schematron pattern apply to the first context a node matches
//! and to no later one, so `CII-DT-010` to `-012` (behind `//ram:TypeCode`) never
//! fire, and are not reported here. `CII-DT-015` to `-030` on the header's
//! `ram:AdditionalReferencedDocument` are behind `CII-SR-475` in CEN's artefact
//! but not in the older one KoSIT's configuration ships; `receive` tells them
//! apart.

use std::sync::OnceLock;

use super::prohibitions_generated::FORBIDDEN_PATHS;
use crate::report::{Entry, Kind};
use crate::unmapped::Unmapped;
use crate::xml::{Node, child_text, is_empty, kid, kids, name, path_of, text};

/// `(attribute, rule)` lists, by the element they are forbidden on.
type Forbidden = &'static [(&'static str, &'static str)];

/// BT-24, BT-1, BT-126 and BT-155: identifiers without a scheme.
const PLAIN_ID: Forbidden = &[
    ("schemeName", "CII-DT-001"),
    ("schemeAgencyName", "CII-DT-002"),
    ("schemeDataURI", "CII-DT-003"),
    ("schemeURI", "CII-DT-004"),
    ("schemeID", "CII-DT-005"),
    ("schemeAgencyID", "CII-DT-006"),
    ("schemeVersionID", "CII-DT-007"),
];
const ID: Forbidden = &[
    ("schemeName", "CII-DT-101"),
    ("schemeAgencyName", "CII-DT-102"),
    ("schemeDataURI", "CII-DT-103"),
    ("schemeURI", "CII-DT-104"),
];
/// The other mapped identifiers whose term has no scheme, which no rule of CEN's
/// forbids one on.
const WITHOUT_SCHEME: &[&str] = &[
    "BuyerAssignedID",
    "IssuerAssignedID",
    "LineID",
    "IBANID",
    "ProprietaryID",
    "BICID",
    "CreditorReferenceID",
    "DirectDebitMandateID",
];
const TYPE_CODE: Forbidden = &[("name", "CII-DT-008"), ("listURI", "CII-DT-009")];
const AMOUNT: Forbidden = &[
    ("currencyID", "CII-DT-031"),
    ("currencyCodeListVersionID", "CII-DT-032"),
];
/// `CII-DT-033` is not here: it asks for one unit of measure in the whole
/// document, and `BR-23` for one on every line.
const QUANTITY: Forbidden = &[
    ("unitCodeListID", "CII-DT-034"),
    ("unitCodeListAgencyID", "CII-DT-035"),
    ("unitCodeListAgencyName", "CII-DT-036"),
];
const DOCUMENT: Forbidden = &[
    ("languageID", "CII-DT-013"),
    ("languageLocaleID", "CII-DT-014"),
];

/// Children no `…ReferencedDocument` may have.
pub(crate) const REFERENCE: Forbidden = &[
    ("StatusCode", "CII-DT-016"),
    ("CopyIndicator", "CII-DT-017"),
    ("GlobalID", "CII-DT-019"),
    ("RevisionID", "CII-DT-020"),
    ("Information", "CII-DT-023"),
    ("SectionName", "CII-DT-025"),
    ("PreviousRevisionID", "CII-DT-026"),
    ("EffectiveSpecifiedPeriod", "CII-DT-028"),
    ("IssuerTradeParty", "CII-DT-029"),
    ("AttachedSpecifiedBinaryFile", "CII-DT-030"),
];

/// Every attribute rule above.
pub(crate) fn forbidden_attributes() -> impl Iterator<Item = &'static (&'static str, &'static str)>
{
    [PLAIN_ID, ID, TYPE_CODE, AMOUNT, QUANTITY, DOCUMENT]
        .into_iter()
        .flatten()
}

/// `(element, forbidden path below it, rule)`: the generated rows that are fatal.
fn children() -> &'static [(&'static str, Vec<&'static str>, &'static str)] {
    static ROWS: OnceLock<Vec<(&str, Vec<&str>, &str)>> = OnceLock::new();
    ROWS.get_or_init(|| {
        let local = |s: &'static str| s.rsplit([':', '/']).next().unwrap_or(s);
        FORBIDDEN_PATHS
            .iter()
            .filter(|(rule, ..)| rule.starts_with("CII-DT-"))
            .map(|(rule, context, path)| {
                (local(context), path.split('/').map(local).collect(), *rule)
            })
            .collect()
    })
}

/// Whether `rule` is one only CEN's own artefact, and KoSIT's configuration of
/// it, publishes: the rule sets of Factur-X / ZUGFeRD's own profiles leave
/// CEN's data-type rules out, except the date format.
pub(crate) fn is_cen_only(rule: &str) -> bool {
    rule.starts_with("CII-DT-") && rule != "CII-DT-097"
}

/// Say every breach in the document.
///
/// `extended` adds `FeRD`'s rules on elements the model does not have, for a
/// document that declares ZUGFeRD / Factur-X EXTENDED.
pub(crate) fn check(root: Node<'_, '_>, extended: bool, say: &mut dyn FnMut(Entry)) {
    let mut c = Check {
        say,
        unmapped: Unmapped::default(),
        extended,
    };
    c.attributes(root, DOCUMENT);
    for n in root.descendants().filter(Node::is_element) {
        c.element(n);
        if extended {
            c.ferd(n);
        }
    }
    c.unmapped.into_entries().for_each(c.say);
}

struct Check<'s> {
    say: &'s mut dyn FnMut(Entry),
    unmapped: Unmapped,
    extended: bool,
}

impl Check<'_> {
    fn push(&mut self, path: String, rule: &str, what: &str, value: Option<String>) {
        let mut e = Entry::new(Kind::Schema, path, what).rule(rule);
        e.value = value;
        (self.say)(e);
    }

    fn attributes(&mut self, n: Node<'_, '_>, forbidden: Forbidden) {
        // Most elements have no attribute at all.
        if n.attributes().len() == 0 {
            return;
        }
        for (attribute, rule) in forbidden {
            if let Some(v) = n.attribute(*attribute) {
                self.push(
                    format!("{}/@{attribute}", path_of(n)),
                    rule,
                    "an attribute CEN's CII binding does not allow on this element",
                    Some(v.to_owned()),
                );
            }
        }
    }

    /// A scheme on an identifier that has none, and a scheme version, which
    /// EN 16931 has for BT-158 alone (`@listVersionID`).
    fn scheme(&mut self, n: Node<'_, '_>, local: &str) {
        if let Some(v) = n.attribute("schemeVersionID") {
            self.unmapped.attribute(n, "schemeVersionID", v);
        }
        if WITHOUT_SCHEME.contains(&local)
            && let Some(v) = n.attribute("schemeID")
        {
            self.unmapped.attribute(n, "schemeID", v);
        }
    }

    fn child(&mut self, c: Node<'_, '_>, rule: &str) {
        let value = kids(c).next().is_none().then(|| text(c)).flatten();
        self.push(
            path_of(c),
            rule,
            "an element CEN's CII binding does not allow here",
            value,
        );
    }

    fn element(&mut self, n: Node<'_, '_>) {
        let local = name(n);
        let parent = n.parent_element().map_or("", |p| name(p));
        // KoSIT's CII form of the rule exempts the group D16B requires.
        if is_empty(n) && local != "ApplicableHeaderTradeDelivery" {
            self.push(path_of(n), "PEPPOL-EN16931-R008", "an empty element", None);
        }
        match local {
            "BillingSpecifiedPeriod" | "PostalTradeAddress" => {
                for (_, path, rule) in children().iter().filter(|(on, ..)| *on == local) {
                    let found = path.iter().try_fold(n, |at, step| kid(at, step));
                    if let Some(c) = found {
                        self.child(c, rule);
                    }
                }
            }
            "DateTimeString" if !n.has_attribute("format") => {
                let group = n
                    .ancestors()
                    .nth(3)
                    .map_or("", |g| if g.is_element() { name(g) } else { "" });
                let rule = match (parent, group) {
                    ("IssueDateTime", _) if in_path(n, 2, "ExchangedDocument") => "BR-03",
                    ("StartDateTime" | "EndDateTime", "ApplicableHeaderTradeSettlement") => "BR-29",
                    ("StartDateTime" | "EndDateTime", "SpecifiedLineTradeSettlement") => "BR-30",
                    _ => return,
                };
                self.push(
                    format!("{}/@format", path_of(n)),
                    rule,
                    "absent, so CEN's assertion finds no date in format 102 here",
                    None,
                );
            }
            "DateTimeString" => {
                if n.attribute("format") == Some("102")
                    && !is_ccyymmdd(&text(n).unwrap_or_default())
                {
                    self.push(
                        path_of(n),
                        "CII-DT-097",
                        "not a date in format 102, CCYYMMDD",
                        text(n),
                    );
                }
            }
            "AttachmentBinaryObject" if parent == "AdditionalReferencedDocument" => {
                let header = n.parent_element().and_then(|p| p.parent_element());
                if header.is_some_and(|h| name(h) == "ApplicableHeaderTradeAgreement") {
                    for (attribute, rule) in
                        [("mimeCode", "CII-DT-105"), ("filename", "CII-DT-106")]
                    {
                        if !n.has_attribute(attribute) {
                            self.push(
                                format!("{}/@{attribute}", path_of(n)),
                                rule,
                                "an attached document (BT-125) without it",
                                None,
                            );
                        }
                    }
                }
            }
            "TypeCode" => self.attributes(n, TYPE_CODE),
            "SpecifiedTradeSettlementHeaderMonetarySummation" => self.tax_totals(n),
            "ApplicableHeaderTradeSettlement"
            | "SpecifiedLineTradeSettlement"
            | "SpecifiedTradeAllowanceCharge" => {
                let rule = vat_rule(n, local);
                for tax in kids(n).filter(|t| is_vat_category(local, name(*t))) {
                    self.tax(tax, Some(rule));
                }
            }
            "AppliedTradeAllowanceCharge" if kid(n, "ChargeIndicator").is_none() => self.push(
                format!("{}/ChargeIndicator", path_of(n)),
                "PEPPOL-EN16931-R044",
                "absent, so whether the price has an allowance or a charge is not said",
                None,
            ),
            "SpecifiedLineTradeAgreement" => self.base_quantities(n),
            _ if local.ends_with("ID") => {
                let plain = matches!(
                    (parent, local),
                    (
                        "GuidelineSpecifiedDocumentContextParameter" | "ExchangedDocument",
                        "ID"
                    ) | ("AssociatedDocumentLineDocument", "LineID")
                        | ("SpecifiedTradeProduct", "SellerAssignedID")
                );
                self.attributes(n, if plain { PLAIN_ID } else { ID });
                if !plain {
                    self.scheme(n, local);
                }
            }
            // The one amount that states its currency.
            "TaxTotalAmount" => {}
            _ if local.ends_with("Amount") => self.attributes(n, AMOUNT),
            _ if local.ends_with("Quantity") => {
                self.attributes(n, QUANTITY);
            }
            _ if local.ends_with("TradeTax") && !is_vat_category(parent, local) => {
                self.tax(n, None);
            }
            _ if local.ends_with("ReferencedDocument") => self.reference(n, local),
            _ => {}
        }
    }

    /// `BR-CO-15` counts the total by its currency.
    fn tax_totals(&mut self, n: Node<'_, '_>) {
        let totals = || kids(n).filter(|t| name(*t) == "TaxTotalAmount");
        let document = n
            .parent_element()
            .and_then(|s| child_text(s, "InvoiceCurrencyCode"));
        let stated = totals().any(|t| t.attribute("currencyID") == document.as_deref());
        let total = |want| crate::xml::xs_decimal(&child_text(n, want)?).ok();
        // The assertion's other branch: no VAT, so BT-112 is BT-109.
        let without_vat = total("GrandTotalAmount") == total("TaxBasisTotalAmount");
        if stated || without_vat {
            return;
        }
        for t in totals().filter(|t| !t.has_attribute("currencyID")) {
            self.push(
                format!("{}/@currencyID", path_of(t)),
                if self.extended {
                    "BR-FXEXT-CO-15"
                } else {
                    "BR-CO-15"
                },
                "absent, so CEN's assertion finds no VAT total (BT-110) in the invoice currency",
                None,
            );
        }
    }

    /// One tax; `vat` is the rule that wants a VAT category code in it.
    fn tax(&mut self, n: Node<'_, '_>, vat: Option<&str>) {
        let code = child_text(n, "TypeCode");
        if let Some(rule) = vat
            && !code
                .as_deref()
                .is_some_and(|c| c.eq_ignore_ascii_case("VAT"))
        {
            self.push(
                format!("{}/TypeCode", path_of(n)),
                rule,
                "not VAT, so CEN's assertion finds no VAT category code here",
                code,
            );
        } else if let Some(t) = kid(n, "TypeCode")
            && text(t).as_deref() != Some("VAT")
        {
            self.push(
                path_of(t),
                "CII-DT-037",
                "a tax whose type code is not VAT",
                text(t),
            );
        }
    }

    /// `BR-TMP-3`: BT-149 and BT-150 on both prices, and not the same.
    fn base_quantities(&mut self, n: Node<'_, '_>) {
        let basis = |price| kid(n, price).and_then(|p| kid(p, "BasisQuantity"));
        let (Some(gross), Some(net)) = (
            basis("GrossPriceProductTradePrice"),
            basis("NetPriceProductTradePrice"),
        ) else {
            return;
        };
        let unit = |q: Node<'_, '_>| q.attribute("unitCode").map(str::to_owned);
        let units_differ = unit(net).is_some() && unit(gross).is_some() && unit(gross) != unit(net);
        if text(gross) != text(net) || units_differ {
            self.push(
                path_of(gross),
                "BR-TMP-3",
                "the gross price's base quantity (BT-149, BT-150) differs from the net price's",
                text(gross),
            );
        }
    }

    /// `FeRD`'s EXTENDED rules on one element.
    fn ferd(&mut self, n: Node<'_, '_>) {
        let has = |want| kid(n, want).is_some();
        let stated = |want| child_text(n, want).is_some();
        let within = |names: &[&str]| {
            n.ancestors()
                .filter(Node::is_element)
                .any(|a| names.contains(&name(a)))
        };
        let parent = n.parent_element().map_or("", |p| name(p));
        let (rule, what) = match name(n) {
            "IncludedNote" if has("SubjectCode") && !has("ContentCode") && !has("Content") => (
                if parent == "ExchangedDocument" {
                    "BR-FXEXT-01"
                } else {
                    "BR-FXEXT-02"
                },
                "a note with a subject code and no text",
            ),
            "SpecifiedTaxRegistration"
                if kids(n).any(|i| name(i) == "ID" && i.attribute("schemeID") != Some("VA"))
                    && !within(&[
                        "SellerTradeParty",
                        "ManufacturerTradeParty",
                        "ItemSellerTradeParty",
                    ]) =>
            {
                (
                    "BR-FXEXT-03",
                    "a local tax registration of a party that may only have a VAT identifier",
                )
            }
            "AssociatedDocumentLineDocument"
                if stated("ParentLineID") && !stated("LineStatusReasonCode") =>
            {
                (
                    "BR-FXEXT-06",
                    "a line with a parent (BT-X-304) and no subtype (BT-X-8)",
                )
            }
            "SpecifiedLineTradeAgreement" => {
                for (price, rule) in [
                    ("GrossPriceProductTradePrice", "BR-FXEXT-13"),
                    ("NetPriceProductTradePrice", "BR-FXEXT-14"),
                ] {
                    let untyped =
                        |p: &Node<'_, '_>| name(*p) == price && kid(*p, "TypeCode").is_none();
                    if kids(n).filter(untyped).count() > 1 {
                        self.push(
                            format!("{}/{price}", path_of(n)),
                            rule,
                            "more than one price without a type",
                            None,
                        );
                    }
                }
                return;
            }
            "SpecifiedTradeAllowanceCharge"
                if kid(n, "ChargeIndicator")
                    .and_then(|i| child_text(i, "Indicator"))
                    .is_some_and(|i| matches!(i.as_str(), "true" | "1"))
                    && !has("Reason")
                    && !has("ReasonCode") =>
            {
                let rule = if parent == "SpecifiedLineTradeSettlement" {
                    "BR-FXEXT-BR-44"
                } else {
                    "BR-FXEXT-BR-38"
                };
                (rule, "a charge without a reason or a reason code")
            }
            "ApplicableProductCharacteristic" if !has("Description") && !has("TypeCode") => (
                "BR-FXEXT-BR-54-1",
                "an item attribute without a name or a code",
            ),
            "ApplicableProductCharacteristic" if has("Value") == has("ValueMeasure") => (
                "BR-FXEXT-BR-54-2",
                "an item attribute has either a value or a measure",
            ),
            _ => return,
        };
        self.push(path_of(n), rule, what, None);
    }

    fn reference(&mut self, n: Node<'_, '_>, local: &str) {
        let additional = local == "AdditionalReferencedDocument";
        let code = child_text(n, "TypeCode");
        let is = |want: &str| additional && code.as_deref() == Some(want);
        for c in kids(n) {
            let rule = match name(c) {
                "URIID" if !is("916") => "CII-DT-015",
                "TypeCode" if !(is("50") || is("130") || is("916")) => "CII-DT-018",
                "Name" if !is("916") => "CII-DT-021",
                "AttachmentBinaryObject" if !is("916") => "CII-DT-022",
                "ReferenceTypeCode" if !is("130") => "CII-DT-024",
                "FormattedIssueDateTime" if local != "InvoiceReferencedDocument" => "CII-DT-027",
                other => match REFERENCE.iter().find(|(child, _)| *child == other) {
                    Some((_, rule)) => rule,
                    None => continue,
                },
            };
            self.child(c, rule);
        }
    }
}

/// Whether CEN wants a VAT category code in the tax `local` of `parent`.
fn is_vat_category(parent: &str, local: &str) -> bool {
    matches!(
        (parent, local),
        (
            "ApplicableHeaderTradeSettlement" | "SpecifiedLineTradeSettlement",
            "ApplicableTradeTax"
        ) | ("SpecifiedTradeAllowanceCharge", "CategoryTradeTax")
    )
}

/// The rule that wants it, for every such tax of the group `n`. Asked of the
/// group: a look at its other children from every tax is quadratic.
fn vat_rule(n: Node<'_, '_>, local: &str) -> &'static str {
    match local {
        "ApplicableHeaderTradeSettlement" => "BR-47",
        "SpecifiedLineTradeSettlement" => "BR-CO-04",
        _ => {
            let charge = kid(n, "ChargeIndicator").and_then(|i| child_text(i, "Indicator"));
            match charge.as_deref() {
                Some("true" | "1") => "BR-37",
                _ => "BR-32",
            }
        }
    }
}

/// Whether the ancestor `up` levels above `n` is called `want`.
fn in_path(n: Node<'_, '_>, up: usize, want: &str) -> bool {
    n.ancestors()
        .nth(up)
        .is_some_and(|a| a.is_element() && name(a) == want)
}

/// `CII-DT-097`: eight digits, a month and a day in range.
fn is_ccyymmdd(s: &str) -> bool {
    s.len() == 8
        && s.bytes().all(|b| b.is_ascii_digit())
        && ("01"..="12").contains(&&s[4..6])
        && ("01"..="31").contains(&&s[6..8])
}
