#![cfg(all(feature = "ubl", feature = "cii"))]

//! The verdict gate: KoSIT's validator and [`receive`] over every XRechnung 3.0
//! document of the reference corpus, and KoSIT's over what this crate writes.
//!
//! What is compared is the recommendation, accept or reject. A document the two
//! judge differently is in [`DIFFERENCES`] with the side that is right and why;
//! an entry that no longer differs fails too.

#![allow(
    clippy::disallowed_methods,
    reason = "roxmltree on documents of this repository and its reference corpus"
)]

mod common;
#[path = "common/java.rs"]
mod java;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use en16931::Invoice;
use en16931::profiles::XRechnung;
use en16931::validation::profile::Validated;
use en16931_formats::{Policy, Recommendation, Syntax, cii, receive, ubl, write};

/// `(document name contains, KoSIT accepts, reason)`.
const DIFFERENCES: &[(&str, bool, &str)] = &[
    (
        "cii-br-53-test-1",
        true,
        "BT-110 is absent, only BT-111 is given: BR-CO-15 needs BT-110. CEN's CII assertion \
         passes when BT-112 = BT-109. This crate is right",
    ),
    (
        "cii-peppol-en16931-r008",
        true,
        "BT-112 leaves the VAT out (BR-CO-15); CEN's CII assertion passes when \
         BT-112 = BT-109. This crate is right",
    ),
    (
        "cii-peppol-en16931-r010",
        true,
        "as cii-peppol-en16931-r008",
    ),
    (
        "cii-peppol-en16931-r020",
        true,
        "as cii-peppol-en16931-r008",
    ),
];

/// What KoSIT said about one document.
#[derive(Debug, Default)]
struct Kosit {
    accepts: bool,
    errors: Vec<String>,
}

/// KoSIT's verdict on each document, in order.
fn kosit<'a>(suite: &str, documents: impl IntoIterator<Item = &'a [u8]>) -> Option<Vec<Kosit>> {
    let script = format!(
        "java -jar {jar} -s /ref/kosit-configuration/scenarios.xml -r /ref/kosit-configuration \
           -o /tmp /in/*.xml >/tmp/log 2>&1 || true
         cd /tmp
         for f in *-report.xml; do
           echo \"@ $f\"
           grep -oE '<rep:(accept|reject|message)[ >][^>]*' \"$f\"
         done",
        jar = java::JAR
    );
    let out = java::run(suite, documents, &script)?;
    let mut all: Vec<Kosit> = Vec::new();
    for line in out.lines() {
        if let Some(name) = line.strip_prefix("@ ") {
            assert_eq!(
                name,
                format!("{:04}-report.xml", all.len()),
                "a report is missing"
            );
            all.push(Kosit::default());
        } else if let Some(k) = all.last_mut() {
            if line.starts_with("<rep:accept") {
                k.accepts = true;
            } else if line.contains("level=\"error\"") {
                let code = line
                    .split_once("code=\"")
                    .and_then(|(_, c)| c.split('"').next())
                    .unwrap_or("(schema)");
                k.errors.push(code.to_owned());
            }
        }
    }
    Some(all)
}

/// Every document of the corpus that declares XRechnung 3.0.
fn corpus() -> Vec<(String, Vec<u8>)> {
    let Some(root) = common::require("KoSIT gate") else {
        return Vec::new();
    };
    let mut paths: Vec<PathBuf> = Vec::new();
    for source in common::AUTHORITY_SOURCES.iter().chain(&["zugferd-corpus"]) {
        common::collect(&root.join(source), &mut paths);
    }
    paths.sort();
    paths
        .into_iter()
        .filter_map(|p| {
            let bytes = std::fs::read(&p).ok()?;
            let declares = bytes.windows(13).any(|w| w == b"xrechnung_3.0");
            let name = p.strip_prefix(&root).expect("under the root").display();
            declares.then(|| (name.to_string(), bytes))
        })
        .collect()
}

#[test]
fn every_xrechnung_document_gets_kosits_verdict() {
    let documents = corpus();
    let Some(kosit) = kosit("kosit-corpus", documents.iter().map(|(_, b)| &b[..])) else {
        return;
    };
    assert_eq!(documents.len(), kosit.len(), "one report per document");
    let mut wrong = Vec::new();
    let mut used = BTreeMap::<&str, usize>::new();
    let mut tally = BTreeMap::<(bool, bool), usize>::new();
    for ((name, bytes), k) in documents.iter().zip(&kosit) {
        let ours = receive(bytes, &Policy::default());
        let accepts = ours.recommendation == Recommendation::Accept;
        *tally.entry((k.accepts, accepts)).or_default() += 1;
        let listed = DIFFERENCES.iter().find(|(part, ..)| name.contains(part));
        match listed {
            Some((part, side, _)) if *side == k.accepts && k.accepts != accepts => {
                *used.entry(part).or_default() += 1;
            }
            None if k.accepts == accepts => {}
            _ => wrong.push(format!(
                "{name}\n    KoSIT {} {:?}\n    ours  {:?} {:?}",
                if k.accepts { "accepts" } else { "rejects" },
                k.errors,
                ours.recommendation,
                ours.reasons
            )),
        }
    }
    println!("(KoSIT accepts, this crate accepts): {tally:?}");
    let count = |both| tally.get(&(both, both)).copied().unwrap_or_default();
    common::assert_page_states(
        "conformance.md",
        &[
            ("of the corpus | <N> accepted and", count(true)),
            ("accepted and <N> rejected by both", count(false)),
            ("rejected by both; <N> differ", DIFFERENCES.len()),
        ],
    );
    assert!(
        wrong.is_empty(),
        "{} differ:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    for (part, _, why) in DIFFERENCES {
        assert_eq!(used.get(part), Some(&1), "{part} is listed once: {why}");
    }
}

/// The maximal fixture as this crate writes it from a proof.
fn written(mut inv: Invoice, syntax: Syntax) -> String {
    // BT-7 and BT-8 exclude each other (`BR-CO-03`).
    inv.vat_point_date = None;
    let proof = Validated::<XRechnung>::new(inv).expect("the fixture is a valid XRechnung");
    write(&proof, syntax).xml
}

/// One edit of the first element at a path.
#[derive(Clone, Copy)]
enum Edit {
    Attribute(&'static str, &'static str),
    WithoutAttribute(&'static str),
    Text(&'static str),
    /// A child with this content, where the schema's sequence puts it.
    Child(&'static str, &'static str),
    /// The element again, with this text in place of the other.
    Again(&'static str, &'static str),
    Remove,
}
use Edit::*;

/// `xml` with `edit` made at `path`, a chain of local names below the root.
fn edited(xml: &str, path: &str, edit: Edit) -> String {
    let doc = roxmltree::Document::parse(xml).expect("well-formed");
    let node = path
        .split('/')
        .filter(|s| !s.is_empty())
        .fold(doc.root_element(), |n, step| {
            let (step, skip) = step.strip_suffix("[3]").map_or((step, 0), |s| (s, 2));
            n.children()
                .filter(|c| c.tag_name().name() == step)
                .nth(skip)
                .unwrap_or_else(|| panic!("no {step} of {path}"))
        });
    let range = node.range();
    let element = &xml[range.clone()];
    let close = element.rfind("</").unwrap_or(element.len());
    let splice = |at: usize, end: usize, new: &str| format!("{}{new}{}", &xml[..at], &xml[end..]);
    match edit {
        Attribute(name, value) => {
            let at = range.start + element.find([' ', '>', '/']).expect("a tag");
            splice(at, at, &format!(" {name}=\"{value}\""))
        }
        WithoutAttribute(name) => {
            let from = element.find(&format!(" {name}=\"")).expect("the attribute");
            let value = from + name.len() + 3;
            let to = value + element[value..].find('"').expect("closed") + 1;
            splice(range.start + from, range.start + to, "")
        }
        Text(new) => {
            let from = element.find('>').expect("a tag") + 1;
            splice(range.start + from, range.start + close, new)
        }
        Remove => splice(range.start, range.end, ""),
        Again(from, to) => splice(range.end, range.end, &element.replacen(from, to, 1)),
        Child(name, content) => {
            let parent = node.tag_name().name();
            let (prefix, index) = if xml.contains("CrossIndustryInvoice") {
                ("ram", cii::order::index_of(parent, name))
            } else {
                let prefix = if content.starts_with('<') {
                    "cac"
                } else {
                    "cbc"
                };
                (prefix, ubl::order::index_of(parent, name))
            };
            let index = index.unwrap_or_else(|| panic!("{parent} has no {name}"));
            let after = |c: &roxmltree::Node| {
                let sibling = c.tag_name().name();
                let at = if prefix == "ram" {
                    cii::order::index_of(parent, sibling)
                } else {
                    ubl::order::index_of(parent, sibling)
                };
                c.is_element() && at.is_some_and(|i| i > index)
            };
            let at = node
                .children()
                .find(after)
                .map_or(range.start + close, |c| c.range().start);
            splice(
                at,
                at,
                &format!("<{prefix}:{name}>{content}</{prefix}:{name}>"),
            )
        }
    }
}

const TRANSACTION: &str = "SupplyChainTradeTransaction";
const LINE: &str = "SupplyChainTradeTransaction/IncludedSupplyChainTradeLineItem";

/// `(rule, path, edit)`: a breach of each fatal syntax rule the
/// single-occurrence tables do not hold, `~` standing for the transaction and
/// `#` for its first line.
const CII_BREACHES: &[(&str, &str, Edit)] = &[
    (
        "CII-DT-001",
        "#/AssociatedDocumentLineDocument/LineID",
        Attribute("schemeName", "x"),
    ),
    (
        "CII-DT-002",
        "ExchangedDocument/ID",
        Attribute("schemeAgencyName", "x"),
    ),
    (
        "CII-DT-003",
        "ExchangedDocument/ID",
        Attribute("schemeDataURI", "x"),
    ),
    (
        "CII-DT-004",
        "#/SpecifiedTradeProduct/SellerAssignedID",
        Attribute("schemeURI", "x"),
    ),
    (
        "CII-DT-005",
        "ExchangedDocumentContext/GuidelineSpecifiedDocumentContextParameter/ID",
        Attribute("schemeID", "x"),
    ),
    (
        "CII-DT-006",
        "ExchangedDocument/ID",
        Attribute("schemeAgencyID", "x"),
    ),
    (
        "CII-DT-007",
        "ExchangedDocument/ID",
        Attribute("schemeVersionID", "x"),
    ),
    (
        "CII-DT-008",
        "ExchangedDocument/TypeCode",
        Attribute("name", "x"),
    ),
    (
        "CII-DT-009",
        "ExchangedDocument/TypeCode",
        Attribute("listURI", "x"),
    ),
    (
        "CII-DT-010",
        "ExchangedDocument/TypeCode",
        Attribute("listID", "1001"),
    ),
    (
        "CII-DT-011",
        "ExchangedDocument/TypeCode",
        Attribute("listAgencyID", "6"),
    ),
    (
        "CII-DT-012",
        "ExchangedDocument/TypeCode",
        Attribute("listVersionID", "x"),
    ),
    ("CII-DT-013", "", Attribute("languageID", "de")),
    ("CII-DT-014", "", Attribute("languageLocaleID", "de")),
    (
        "CII-DT-015",
        "#/SpecifiedLineTradeAgreement/BuyerOrderReferencedDocument",
        Child("URIID", "x"),
    ),
    (
        "CII-DT-015",
        "#/SpecifiedLineTradeSettlement/AdditionalReferencedDocument",
        Child("URIID", "x"),
    ),
    (
        "CII-DT-016",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("StatusCode", "1"),
    ),
    (
        "CII-DT-017",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("CopyIndicator", "<udt:Indicator>true</udt:Indicator>"),
    ),
    (
        "CII-DT-018",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("TypeCode", "130"),
    ),
    (
        "CII-DT-018",
        "#/SpecifiedLineTradeSettlement/AdditionalReferencedDocument/TypeCode",
        Text("380"),
    ),
    (
        "CII-DT-018",
        "~/ApplicableHeaderTradeAgreement/AdditionalReferencedDocument/TypeCode",
        Text("380"),
    ),
    (
        "CII-DT-015",
        "~/ApplicableHeaderTradeAgreement/AdditionalReferencedDocument/TypeCode",
        Remove,
    ),
    (
        "CII-DT-019",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("GlobalID", "1"),
    ),
    (
        "CII-DT-020",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("RevisionID", "1"),
    ),
    (
        "CII-DT-020",
        "~/ApplicableHeaderTradeAgreement/AdditionalReferencedDocument",
        Child("RevisionID", "1"),
    ),
    (
        "CII-DT-021",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("Name", "x"),
    ),
    (
        "CII-DT-022",
        "#/SpecifiedLineTradeSettlement/AdditionalReferencedDocument",
        Child("AttachmentBinaryObject", "QQ=="),
    ),
    (
        "CII-DT-023",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("Information", "x"),
    ),
    (
        "CII-DT-024",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("ReferenceTypeCode", "AAJ"),
    ),
    (
        "CII-DT-025",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("SectionName", "x"),
    ),
    (
        "CII-DT-026",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("PreviousRevisionID", "x"),
    ),
    (
        "CII-DT-027",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("FormattedIssueDateTime", DATE),
    ),
    (
        "CII-DT-028",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("EffectiveSpecifiedPeriod", ""),
    ),
    (
        "CII-DT-029",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("IssuerTradeParty", ""),
    ),
    (
        "CII-DT-030",
        "~/ApplicableHeaderTradeAgreement/ContractReferencedDocument",
        Child("AttachedSpecifiedBinaryFile", ""),
    ),
    (
        "CII-DT-031",
        "#/SpecifiedLineTradeSettlement/SpecifiedTradeSettlementLineMonetarySummation/LineTotalAmount",
        Attribute("currencyID", "EUR"),
    ),
    (
        "CII-DT-032",
        "~/ApplicableHeaderTradeSettlement/SpecifiedTradeSettlementHeaderMonetarySummation/GrandTotalAmount",
        Attribute("currencyCodeListVersionID", "x"),
    ),
    (
        "CII-DT-034",
        "#/SpecifiedLineTradeDelivery/BilledQuantity",
        Attribute("unitCodeListID", "x"),
    ),
    (
        "CII-DT-035",
        "#/SpecifiedLineTradeDelivery/BilledQuantity",
        Attribute("unitCodeListAgencyID", "x"),
    ),
    (
        "CII-DT-036",
        "#/SpecifiedLineTradeDelivery/BilledQuantity",
        Attribute("unitCodeListAgencyName", "x"),
    ),
    (
        "CII-DT-037",
        "#/SpecifiedLineTradeSettlement/ApplicableTradeTax/TypeCode",
        Text("GST"),
    ),
    (
        "CII-DT-097",
        "~/ApplicableHeaderTradeDelivery/ActualDeliverySupplyChainEvent/OccurrenceDateTime/DateTimeString",
        Text("20261301"),
    ),
    (
        "CII-DT-101",
        "#/SpecifiedTradeProduct/BuyerAssignedID",
        Attribute("schemeName", "x"),
    ),
    (
        "CII-DT-102",
        "#/SpecifiedTradeProduct/BuyerAssignedID",
        Attribute("schemeAgencyName", "x"),
    ),
    (
        "CII-DT-103",
        "#/SpecifiedTradeProduct/BuyerAssignedID",
        Attribute("schemeDataURI", "x"),
    ),
    (
        "CII-DT-104",
        "#/SpecifiedTradeProduct/BuyerAssignedID",
        Attribute("schemeURI", "x"),
    ),
    (
        "CII-DT-105",
        "~/ApplicableHeaderTradeAgreement/AdditionalReferencedDocument/AttachmentBinaryObject",
        WithoutAttribute("mimeCode"),
    ),
    (
        "CII-DT-106",
        "~/ApplicableHeaderTradeAgreement/AdditionalReferencedDocument/AttachmentBinaryObject",
        WithoutAttribute("filename"),
    ),
    (
        "CII-SR-046",
        "#/SpecifiedTradeProduct/GlobalID",
        WithoutAttribute("schemeID"),
    ),
    (
        "CII-SR-090",
        "#/SpecifiedTradeProduct/OriginTradeCountry/ID",
        Remove,
    ),
    (
        "CII-SR-462",
        "~/ApplicableHeaderTradeSettlement/ApplicableTradeTax",
        Again("<ram:DueDateTypeCode>29<", "<ram:DueDateTypeCode>5<"),
    ),
    (
        "CII-SR-463",
        "~/ApplicableHeaderTradeSettlement/SpecifiedTradeAllowanceCharge/ChargeIndicator",
        Remove,
    ),
    (
        "CII-SR-467",
        "~/ApplicableHeaderTradeSettlement/SpecifiedTradeSettlementPaymentMeans",
        Again("<ram:TypeCode>58<", "<ram:TypeCode>30<"),
    ),
    (
        "CII-SR-468",
        "~/ApplicableHeaderTradeSettlement/SpecifiedTradeSettlementPaymentMeans",
        Again("SEPA credit transfer", "something else"),
    ),
    (
        "CII-SR-470",
        "~/ApplicableHeaderTradeSettlement/SpecifiedTradeSettlementPaymentMeans/PayeePartyCreditorFinancialAccount/IBANID",
        Remove,
    ),
];

const DATE: &str = "<qdt:DateTimeString format=\"102\">20260101</qdt:DateTimeString>";

/// As [`CII_BREACHES`].
const UBL_BREACHES: &[(&str, &str, Edit)] = &[
    (
        "UBL-DT-01",
        "LegalMonetaryTotal/PayableAmount",
        Text("700.000"),
    ),
    (
        "UBL-DT-01",
        "InvoiceLine/LineExtensionAmount",
        Text("300.0000"),
    ),
    (
        "UBL-DT-06",
        "AdditionalDocumentReference/Attachment/EmbeddedDocumentBinaryObject",
        WithoutAttribute("mimeCode"),
    ),
    (
        "UBL-DT-07",
        "AdditionalDocumentReference/Attachment/EmbeddedDocumentBinaryObject",
        WithoutAttribute("filename"),
    ),
    (
        "UBL-CR-666",
        "",
        Child("AdditionalDocumentReference", OBJECT_WITH_ATTACHMENT),
    ),
    (
        "UBL-CR-673",
        "",
        Child("AdditionalDocumentReference", OBJECT_WITH_DESCRIPTION),
    ),
    (
        "UBL-SR-07",
        "BillingReference/InvoiceDocumentReference",
        Remove,
    ),
    (
        "UBL-SR-19",
        "PayeeParty/PartyName/Name",
        Text("Seller GmbH"),
    ),
    ("UBL-SR-19", "PayeeParty/PartyName", Remove),
    (
        "UBL-SR-20",
        "PayeeParty/PartyIdentification",
        Again("PAY-1", "PAY-2"),
    ),
    (
        "UBL-SR-21",
        "PayeeParty/PartyLegalEntity",
        Again("HRB 5678", "HRB 9"),
    ),
    (
        "UBL-SR-29",
        "AccountingSupplierParty/Party",
        Child("PartyIdentification", SEPA),
    ),
    (
        "UBL-SR-30",
        "AllowanceCharge/AllowanceChargeReason",
        Again("discount", "more"),
    ),
    (
        "UBL-SR-31",
        "AllowanceCharge[3]",
        Child("AllowanceChargeReason", "more"),
    ),
    (
        "UBL-SR-42",
        "AccountingSupplierParty/Party/PartyTaxScheme",
        Again("DE123456789", "DE1"),
    ),
    (
        "UBL-SR-43",
        "",
        Child(
            "AdditionalDocumentReference",
            "<cbc:ID>1</cbc:ID><cbc:DocumentTypeCode>916</cbc:DocumentTypeCode>",
        ),
    ),
    (
        "UBL-SR-43",
        "",
        Child(
            "AdditionalDocumentReference",
            "<cbc:ID>1</cbc:ID><cbc:DocumentTypeCode>50</cbc:DocumentTypeCode>",
        ),
    ),
    (
        "UBL-SR-43",
        "",
        Child(
            "AdditionalDocumentReference",
            "<cbc:ID schemeID=\"AAJ\">1</cbc:ID>",
        ),
    ),
    ("UBL-SR-44", "PaymentMeans", Again("RE-2026-0001", "RE-2")),
    (
        "UBL-SR-46",
        "PaymentMeans",
        Again("RE-2026-0001", "RE-2026-0001"),
    ),
    ("UBL-SR-47", "PaymentMeans", Again(">58<", ">30<")),
    (
        "UBL-SR-53",
        "AccountingSupplierParty/Party/PartyTaxScheme/CompanyID",
        Remove,
    ),
];

const OBJECT_WITH_ATTACHMENT: &str = "<cbc:ID>1</cbc:ID><cbc:DocumentTypeCode>130\
    </cbc:DocumentTypeCode><cac:Attachment><cac:ExternalReference><cbc:URI>https://example.org\
    </cbc:URI></cac:ExternalReference></cac:Attachment>";
const OBJECT_WITH_DESCRIPTION: &str = "<cbc:ID>1</cbc:ID><cbc:DocumentTypeCode>130\
    </cbc:DocumentTypeCode><cbc:DocumentDescription>x</cbc:DocumentDescription>";
/// Two of them.
const SEPA: &str = "<cbc:ID schemeID=\"SEPA\">1</cbc:ID></cac:PartyIdentification>\
    <cac:PartyIdentification><cbc:ID schemeID=\"SEPA\">2</cbc:ID>";

/// Every breach of `syntax`, as `(rule, where, document)`.
fn breaches(syntax: Syntax) -> Vec<(String, String, String)> {
    let base = written(common::maximal(), syntax);
    let mut out: Vec<(String, String, String)> = Vec::new();
    let mut add = |rule: &str, path: &str, edit: Edit| {
        let full = path.replace('#', LINE).replace('~', TRANSACTION);
        out.push((rule.to_owned(), path.to_owned(), edited(&base, &full, edit)));
    };
    if syntax == Syntax::Ubl {
        for (rule, path, edit) in UBL_BREACHES {
            add(rule, path, *edit);
        }
    } else {
        for (rule, path, edit) in CII_BREACHES {
            add(rule, path, *edit);
        }
        for (rule, context, child) in cii::prohibitions_generated::FORBIDDEN_PATHS {
            if !rule.starts_with("CII-DT-") {
                continue;
            }
            let (child, inner) = child.split_once('/').unwrap_or((child, ""));
            let content = if inner.is_empty() {
                "1"
            } else {
                "<udt:DateTime>2026-01-01T00:00:00</udt:DateTime>"
            };
            let path = if context.ends_with("PostalTradeAddress") {
                "~/ApplicableHeaderTradeAgreement/SellerTradeParty/PostalTradeAddress"
            } else {
                "#/SpecifiedLineTradeSettlement/BillingSpecifiedPeriod"
            };
            let child = child.trim_start_matches("ram:");
            add(rule, path, Child(child, content));
        }
    }
    out
}

/// Rules KoSIT accepts a breach of: `(rule, this crate accepts too, reason)`.
const NOT_AT_KOSIT: &[(&str, bool, &str)] = &[
    (
        "CII-DT-010",
        true,
        "behind `//ram:TypeCode` in the same pattern",
    ),
    (
        "CII-DT-011",
        true,
        "behind `//ram:TypeCode` in the same pattern",
    ),
    (
        "CII-DT-012",
        true,
        "behind `//ram:TypeCode` in the same pattern",
    ),
    (
        "CII-DT-105",
        false,
        "newer than the CEN artefact KoSIT's configuration ships",
    ),
    (
        "CII-DT-106",
        false,
        "newer than the CEN artefact KoSIT's configuration ships",
    ),
];

#[test]
fn a_breach_of_every_fatal_syntax_rule_gets_kosits_verdict() {
    for syntax in [Syntax::Ubl, Syntax::Cii] {
        let all = breaches(syntax);
        let Some(kosit) = kosit(
            &format!("kosit-breaches-{syntax:?}"),
            all.iter().map(|(.., xml)| xml.as_bytes()),
        ) else {
            return;
        };
        let mut wrong = Vec::new();
        for ((rule, path, xml), k) in all.iter().zip(&kosit) {
            let ours = receive(xml.as_bytes(), &Policy::default());
            let accepts = ours.recommendation == Recommendation::Accept;
            let expected = match NOT_AT_KOSIT.iter().find(|r| r.0 == rule) {
                Some((_, ours, _)) => (true, *ours),
                None => (false, false),
            };
            // A value the schema refuses never gets to the rule.
            let schema = k.errors.iter().any(|e| e.starts_with("cvc-"));
            let named = k.accepts || schema || k.errors.contains(rule);
            if (k.accepts, accepts) != expected || !named {
                wrong.push(format!(
                    "{rule} at {path}: KoSIT {:?}, ours {:?}",
                    k.errors, ours.reasons
                ));
            }
        }
        assert!(wrong.is_empty(), "{}", wrong.join("\n"));
    }
}

/// Every fatal syntax rule CEN publishes has a breach above or a row in the
/// single-occurrence table.
#[test]
fn every_fatal_syntax_rule_has_a_breach() {
    let Some(root) = common::require("kosit_gate") else {
        return;
    };
    for (syntax, artefact, once) in [
        (
            Syntax::Ubl,
            "ubl/schematron/preprocessed/EN16931-UBL-validation-preprocessed.sch",
            en16931_formats::ubl::once::ONCE,
        ),
        (
            Syntax::Cii,
            "cii/schematron/preprocessed/EN16931-CII-validation-preprocessed.sch",
            cii::once::ONCE,
        ),
    ] {
        let path = root.join("eInvoicing-EN16931").join(artefact);
        let text = std::fs::read_to_string(path).expect("readable");
        let doc = roxmltree::Document::parse(&text).expect("well-formed");
        let known: BTreeSet<String> = (breaches(syntax).into_iter().map(|b| b.0))
            .chain(once.iter().map(|r| r.0.to_owned()))
            // One unit of measure in the document, where `BR-23` asks for one a line.
            .chain(["CII-DT-033".to_owned()])
            .collect();
        let missing: BTreeSet<&str> = (doc.descendants())
            .filter(|n| n.attribute("flag") == Some("fatal"))
            .filter_map(|n| n.attribute("id"))
            .filter(|id| id.starts_with("CII-") || id.starts_with("UBL-"))
            .filter(|id| !known.contains(*id))
            .collect();
        assert!(missing.is_empty(), "{syntax:?}: {missing:?}");
    }
}

/// Every XRechnung of the corpus that yields a proof, the maximal fixture and
/// one with several accounts, written in both syntaxes.
#[test]
fn what_this_crate_writes_from_a_proof_kosit_accepts() {
    let mut many = common::maximal();
    let payment = many.payment.as_mut().expect("the fixture pays");
    let mut second = payment.credit_transfers[0].clone();
    second.account_identifier = Some("DE75512108001245126199".into());
    payment.credit_transfers.push(second);
    let mut documents: Vec<(String, String)> = Vec::new();
    for syntax in [Syntax::Ubl, Syntax::Cii] {
        for (name, inv) in [
            ("maximal", common::maximal()),
            ("several accounts", many.clone()),
            ("credit note", common::maximal_credit_note()),
        ] {
            documents.push((format!("{name} as {syntax:?}"), written(inv, syntax)));
        }
    }
    let mut proofs = 0;
    for (name, bytes) in corpus() {
        let Some(proof) = en16931_formats::read(&bytes)
            .ok()
            .and_then(|read| Validated::<XRechnung>::new(read.invoice).ok())
        else {
            continue;
        };
        proofs += 1;
        for syntax in [Syntax::Ubl, Syntax::Cii] {
            documents.push((format!("{name} as {syntax:?}"), write(&proof, syntax).xml));
        }
    }
    let Some(kosit) = kosit("kosit-written", documents.iter().map(|(_, d)| d.as_bytes())) else {
        return;
    };
    assert!(proofs > 100, "{proofs} proofs");
    let refused: Vec<String> = documents
        .iter()
        .zip(&kosit)
        .filter(|(_, k)| !k.accepts)
        .map(|((name, _), k)| format!("{name}: {:?}", k.errors))
        .collect();
    println!("{proofs} proofs, {} documents", documents.len());
    common::assert_page_states(
        "conformance.md",
        &[
            ("| <N> documents written from", documents.len()),
            ("documents written from <N> proofs", proofs),
        ],
    );
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// The complete invoice with one element or attribute changed at a time: removed,
/// doubled, emptied, or given another value. The first two of a kind are enough.
fn mutants(syntax: Syntax) -> Vec<(String, String)> {
    let xml = written(common::maximal(), syntax);
    let doc = roxmltree::Document::parse(&xml).unwrap();
    let mut out = vec![("base".to_owned(), xml.clone())];
    let mut seen = std::collections::HashMap::<String, usize>::new();
    for n in doc.descendants().filter(|n| n.is_element()).skip(1) {
        let path: Vec<_> = {
            let mut v: Vec<_> = n
                .ancestors()
                .filter(|a| a.is_element())
                .map(|a| a.tag_name().name().to_owned())
                .collect();
            v.reverse();
            v
        };
        let mut path = path[1..].join("/");
        let c = seen.entry(path.clone()).or_default();
        *c += 1;
        if *c > 2 {
            continue;
        }
        path = format!("{path}#{c}");
        let r = n.range();
        let el = &xml[r.clone()];
        let leaf = !n.children().any(|c| c.is_element());
        let put = |new: &str| format!("{}{new}{}", &xml[..r.start], &xml[r.end..]);
        out.push((format!("remove {path}"), put("")));
        out.push((format!("double {path}"), put(&format!("{el}{el}"))));
        let text = n.text().unwrap_or("").to_owned();
        if leaf {
            let open = el.find('>').unwrap() + 1;
            let close = el.rfind("</").unwrap_or(el.len());
            let with = |t: &str| put(&format!("{}{t}{}", &el[..open], &el[close..]));
            out.push((format!("empty {path}"), with("")));
            if let Ok(d) = text.parse::<rust_decimal::Decimal>() {
                for delta in ["0.01", "-1.02"] {
                    let v = d + delta.parse::<rust_decimal::Decimal>().unwrap();
                    out.push((format!("{delta} {path}"), with(&v.to_string())));
                }
            } else {
                out.push((format!("other {path}"), with("ZZZ")));
            }
        }
        for a in n.attributes() {
            let from = a.range().start - r.start;
            let to = a.range().end - r.start;
            out.push((
                format!("no @{} {path}", a.name()),
                put(&format!("{}{}", &el[..from], &el[to..])),
            ));
            out.push((
                format!("other @{} {path}", a.name()),
                put(&format!("{}{}=\"ZZZ\"{}", &el[..from], a.name(), &el[to..])),
            ));
        }
    }
    out
}

/// Changes KoSIT's validator and this crate judge differently, by a part of the
/// change's name: `(syntax, part, reason)`. This crate is the stricter in each.
const STRICTER: &[(Syntax, &str, &str)] = &[
    (
        Syntax::Cii,
        "no @mimeCode",
        "CII-DT-105, which the older CEN artefact in KoSIT's configuration does not have",
    ),
    (Syntax::Cii, "no @filename", "CII-DT-106, likewise"),
    (
        Syntax::Cii,
        "other @format",
        "a date in an unknown format is no date this crate can state",
    ),
    (
        Syntax::Cii,
        "InvoiceReferencedDocument/FormattedIssueDateTime/DateTimeString",
        "BT-26 is no calendar date; CEN tests the format of `udt:` dates only",
    ),
    (
        Syntax::Cii,
        "remove SupplyChainTradeTransaction/ApplicableHeaderTradeSettlement/SpecifiedTradePaymentTerms",
        "BR-CO-25, which CEN's CII binding asserts on payment terms that exist",
    ),
];

/// One change anywhere in a complete invoice moves both verdicts alike.
#[test]
fn a_change_of_any_element_or_attribute_gets_kosits_verdict() {
    let mut unexplained = Vec::new();
    let mut used = std::collections::BTreeSet::new();
    for syntax in [Syntax::Ubl, Syntax::Cii] {
        let all = mutants(syntax);
        let suite = |i: usize| format!("kosit-gate-mutants-{syntax:?}-{i}");
        let verdicts: Vec<Kosit> = std::thread::scope(|s| {
            let runs: Vec<_> = all
                .chunks(all.len().div_ceil(3))
                .enumerate()
                .map(|(i, part)| {
                    s.spawn(move || kosit(&suite(i), part.iter().map(|(_, x)| x.as_bytes())))
                })
                .collect();
            runs.into_iter()
                .filter_map(|r| r.join().expect("the run ends"))
                .flatten()
                .collect()
        });
        if verdicts.is_empty() {
            return;
        }
        assert_eq!(all.len(), verdicts.len());
        assert!(verdicts[0].accepts, "the unchanged {syntax:?} invoice");
        let (mut refused, mut stopped) = (0, 0);
        for ((name, xml), kosit) in all.iter().zip(&verdicts) {
            if !kosit.accepts && kosit.errors.is_empty() {
                stopped += 1; // with a processing error, so there is no verdict
                continue;
            }
            refused += usize::from(!kosit.accepts);
            let ours = receive(xml.as_bytes(), &Policy::default());
            let accepts = ours.recommendation == Recommendation::Accept;
            if accepts == kosit.accepts {
                continue;
            }
            match STRICTER
                .iter()
                .find(|(s, part, _)| *s == syntax && name.contains(part))
            {
                Some((_, part, _)) if !accepts => {
                    used.insert(*part);
                }
                _ => unexplained.push(format!(
                    "{syntax:?} {name}: KoSIT {:?}, this crate {:?}",
                    kosit.errors, ours.reasons
                )),
            }
        }
        println!(
            "{syntax:?}: {} changes, {refused} refused by KoSIT, {stopped} without a verdict",
            all.len()
        );
        let changed = if syntax == Syntax::Ubl {
            "| <N> changed copies of a complete UBL invoice"
        } else {
            "| <N> changed copies of the same invoice in CII"
        };
        common::assert_page_states("conformance.md", &[(changed, all.len() - 1 - stopped)]);
    }
    assert!(unexplained.is_empty(), "{}", unexplained.join("\n"));
    let listed: std::collections::BTreeSet<_> = STRICTER.iter().map(|(_, p, _)| *p).collect();
    assert_eq!(
        used, listed,
        "a listed change that no longer differs is stale"
    );
}
