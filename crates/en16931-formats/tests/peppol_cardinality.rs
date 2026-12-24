//! Peppol's UBL "exactly one child" rules (`PEPPOL-EN16931-R141` … `R276`) in
//! the reader: generated from Peppol's Schematron, reported only for a document
//! under Peppol BIS, once per node.

#![cfg(feature = "ubl")]
#![allow(
    clippy::disallowed_methods,
    reason = "roxmltree on documents of this repository and its reference corpus"
)]

mod common;

use en16931_formats::report::{Entry, Kind};
use en16931_formats::ubl::exactly_one::EXACTLY_ONE;
use en16931_formats::{Policy, Syntax, receive};

const PEPPOL_ID: &str =
    "urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0";

/// The maximal fixture written as UBL, declaring `bt24`.
fn written(bt24: &str, credit_note: bool) -> String {
    let mut inv = if credit_note {
        common::maximal_credit_note()
    } else {
        common::maximal()
    };
    inv.specification_id = Some(bt24.to_owned());
    en16931_formats::write_unchecked(&inv, Syntax::Ubl)
        .expect("the maximal fixture writes")
        .xml
}

/// The buyer's `cac:AccountingCustomerParty` element, start to end.
fn buyer(xml: &str) -> std::ops::Range<usize> {
    let start = xml.find("<cac:AccountingCustomerParty>").expect("a buyer");
    let end = xml.find("</cac:AccountingCustomerParty>").expect("a buyer");
    start..end
}

/// `xml` with the first `needle` inside the buyer replaced by `with`.
fn in_buyer(xml: &str, needle: &str, with: &str) -> String {
    let b = buyer(xml);
    let at = xml[b.clone()]
        .find(needle)
        .expect("the needle is in the buyer")
        + b.start;
    format!("{}{with}{}", &xml[..at], &xml[at + needle.len()..])
}

/// The buyer's first `<tag>…</tag>`, whole.
fn buyer_element(xml: &str, tag: &str) -> String {
    let b = &xml[buyer(xml)];
    let start = b.find(&format!("<{tag}>")).expect("the element");
    let close = format!("</{tag}>");
    let end = b[start..].find(&close).expect("its end") + start + close.len();
    b[start..end].to_owned()
}

fn cardinality(entries: &[Entry]) -> Vec<(Kind, &str, &str)> {
    entries
        .iter()
        .filter(|e| {
            e.rule
                .as_deref()
                .is_some_and(|r| EXACTLY_ONE.iter().any(|row| row.0 == r))
        })
        .map(|e| (e.kind, e.rule.as_deref().unwrap_or(""), e.path.as_str()))
        .collect()
}

fn read(xml: &str) -> en16931_formats::Read {
    en16931_formats::read(xml.as_bytes()).expect("readable")
}

/// For this crate's own writer: a complete invoice or credit note
/// written for Peppol meets every cardinality rule.
#[test]
fn a_complete_peppol_document_draws_no_cardinality_entry() {
    for credit_note in [false, true] {
        let r = read(&written(PEPPOL_ID, credit_note));
        assert_eq!(cardinality(&r.entries), [], "credit note: {credit_note}");
    }
}

/// US3-1/2: an absent `cbc:RegistrationName` is `R212` (an invoice's; `R143`
/// is a credit note's), once, at its path, under Peppol; under XRechnung no
/// Peppol cardinality entry appears.
#[test]
fn an_absent_required_child_is_missing_under_peppol_only() {
    let name = buyer_element(&written(PEPPOL_ID, false), "cbc:RegistrationName");
    for (bt24, expected) in [
        (PEPPOL_ID, 1),
        (en16931::profiles::XRECHNUNG.specification_id, 0),
    ] {
        let xml = in_buyer(&written(bt24, false), &name, "");
        let r = read(&xml);
        let found = cardinality(&r.entries);
        assert_eq!(found.len(), expected, "{bt24}: {found:?}");
        if expected == 1 {
            assert_eq!(
                found[0],
                (
                    Kind::Missing,
                    "PEPPOL-EN16931-R212",
                    "Invoice/AccountingCustomerParty/Party/PartyLegalEntity/RegistrationName"
                )
            );
            let e = r
                .entries
                .iter()
                .find(|e| e.kind == Kind::Missing && e.rule.is_some());
            assert!(
                e.is_some_and(
                    |e| e.message.contains("Peppol") && e.message.contains("RegistrationName")
                ),
                "{e:?}"
            );
        }
    }
}

/// A child the schema and CEN allow many times but Peppol exactly once
/// (`cac:PayeeParty/cac:PartyName`, BT-59): the second is a `Duplicate` under
/// the Peppol rule, cut like every duplicate, and BT-59 reads the first.
#[test]
fn a_repeat_only_peppol_forbids_is_a_duplicate_citing_it() {
    let xml = written(PEPPOL_ID, false);
    let payee = xml.find("<cac:PayeeParty>").expect("a payee");
    let at = xml[payee..].find("<cac:PartyName>").expect("a payee name") + payee;
    let end = xml[at..].find("</cac:PartyName>").expect("its end") + at + "</cac:PartyName>".len();
    let other = "<cac:PartyName><cbc:Name>Another payee</cbc:Name></cac:PartyName>";
    let twice = format!("{}{other}", &xml[..end]) + &xml[end..];
    let r = read(&twice);
    assert_eq!(
        cardinality(&r.entries),
        [(
            Kind::Duplicate,
            "PEPPOL-EN16931-R256",
            "Invoice/PayeeParty/PartyName"
        )]
    );
    let name = |r: &en16931_formats::Read| r.invoice.payee.as_ref().map(|p| p.name.clone());
    assert_eq!(name(&r), name(&read(&xml)), "BT-59 is the first name");
    let duplicate = r.entries_of(Kind::Duplicate).next().expect("the duplicate");
    assert!(
        duplicate.message.contains("Peppol"),
        "{}",
        duplicate.message
    );
}

/// A repeat the schema already forbids is reported once, by the schema's row,
/// never also under the Peppol rule.
#[test]
fn a_repeat_the_schema_forbids_is_reported_once() {
    let xml = written(PEPPOL_ID, false);
    let name = buyer_element(&xml, "cbc:RegistrationName");
    let twice = in_buyer(&xml, &name, &format!("{name}{name}"));
    let r = read(&twice);
    let duplicates: Vec<&Entry> = r.entries_of(Kind::Duplicate).collect();
    assert_eq!(duplicates.len(), 1, "{duplicates:?}");
    assert_eq!(
        duplicates[0].rule.as_deref(),
        Some("UBL-SR-15"),
        "CEN's row reports it, not Peppol's R213"
    );
    assert_eq!(cardinality(&r.entries), []);
}

/// A receiver requiring Peppol BIS gets Peppol's cardinality rules whatever the
/// document declares, in the required report only.
#[test]
fn a_receiver_requiring_peppol_gets_its_cardinality_rules() {
    let xml = written(en16931::profiles::XRECHNUNG.specification_id, false);
    let name = buyer_element(&xml, "cbc:RegistrationName");
    let xml = in_buyer(&xml, &name, "");
    let policy = Policy {
        require: Some(&en16931::profiles::PEPPOL_BIS_3),
        ..Policy::default()
    };
    let received = receive(xml.as_bytes(), &policy);
    let required = received
        .report_required
        .as_ref()
        .expect("a required report");
    assert_eq!(
        cardinality(&required.syntax.entries),
        [(
            Kind::Missing,
            "PEPPOL-EN16931-R212",
            "Invoice/AccountingCustomerParty/Party/PartyLegalEntity/RegistrationName"
        )]
    );
    assert_eq!(cardinality(&received.report_declared.syntax.entries), []);
}

/// Every `PEPPOL-EN16931-R141` … `R276` in the pinned Schematron is a
/// generated row, every row is in the Schematron, and none is a registered
/// rule of the model.
#[test]
fn every_peppol_cardinality_rule_is_generated() {
    let Some(root) = common::require("Peppol cardinality rules") else {
        return;
    };
    let path = root.join("peppol-bis-invoice-3/rules/sch/PEPPOL-EN16931-UBL.sch");
    let text = std::fs::read_to_string(&path).expect("the Peppol Schematron");
    let doc = roxmltree::Document::parse(&text).expect("parse");
    let published: std::collections::BTreeSet<&str> = doc
        .descendants()
        .filter(|n| n.has_tag_name("assert"))
        .filter_map(|a| a.attribute("id"))
        .filter(|id| {
            id.strip_prefix("PEPPOL-EN16931-R")
                .and_then(|n| n.parse::<u16>().ok())
                .is_some_and(|n| (141..=276).contains(&n))
        })
        .collect();
    let generated: std::collections::BTreeSet<&str> = EXACTLY_ONE.iter().map(|r| r.0).collect();
    assert_eq!(published, generated);
    assert_eq!(generated.len(), 120);
    for id in &generated {
        assert!(
            !en16931::profiles::PEPPOL_BIS_3.runs(id),
            "{id} is a reader row and a registered rule"
        );
    }
}

/// None of Peppol's published example invoices draws a cardinality
/// entry.
#[test]
fn peppols_examples_meet_its_cardinality_rules() {
    let Some(root) = common::require("Peppol examples") else {
        return;
    };
    let dir = root.join("peppol-bis-invoice-3/rules/examples");
    let mut read_files = 0;
    for entry in std::fs::read_dir(&dir).expect("the examples") {
        let path = entry.expect("entry").path();
        if path.extension().is_none_or(|e| e != "xml") {
            continue;
        }
        let bytes = std::fs::read(&path).expect("read");
        let Ok(r) = en16931_formats::read(&bytes) else {
            continue;
        };
        if r.syntax != Syntax::Ubl {
            continue;
        }
        read_files += 1;
        assert_eq!(cardinality(&r.entries), [], "{}", path.display());
    }
    assert!(read_files > 0, "no UBL example read from {}", dir.display());
}
