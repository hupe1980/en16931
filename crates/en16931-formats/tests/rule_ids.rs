//! Every rule id this crate can cite can be looked up, at the severity its
//! authority publishes.

#![cfg(all(feature = "ubl", feature = "cii"))]
#![allow(
    clippy::disallowed_methods,
    reason = "roxmltree on documents of this repository and its reference corpus"
)]

mod common;

use std::collections::BTreeSet;
use std::path::Path;

use en16931::validation::rules;
use en16931_formats::explain;

/// Every string literal in this crate's sources that is a rule id.
fn cited() -> BTreeSet<String> {
    fn walk(dir: &Path, out: &mut BTreeSet<String>) {
        for entry in std::fs::read_dir(dir).expect("the sources are there") {
            let path = entry.expect("a directory entry").path();
            if path.is_dir() {
                walk(&path, out);
            } else {
                let source = std::fs::read_to_string(&path).expect("UTF-8");
                out.extend(source.split('"').filter(|s| is_id(s)).map(str::to_owned));
            }
        }
    }
    let mut out = BTreeSet::new();
    walk(&Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut out);
    out
}

/// `UBL-SR-01`, `BR-DE-25-b` — and not the prefix `CII-DT-`.
fn is_id(s: &str) -> bool {
    let s = s
        .strip_suffix("-a")
        .or_else(|| s.strip_suffix("-b"))
        .unwrap_or(s);
    ["BR-", "UBL-", "CII-", "PEPPOL-", "FX-", "EN-"]
        .iter()
        .any(|p| s.starts_with(p))
        && s.ends_with(|c: char| c.is_ascii_digit())
        && s.bytes()
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b == b'-')
}

#[test]
fn every_cited_rule_is_explained() {
    let cited = cited();
    assert!(cited.len() > 1_400, "found only {}", cited.len());
    let unknown: Vec<&String> = cited
        .iter()
        .filter(|id| {
            rules::explain(id).is_none()
                && rules::explain_restriction(id).is_none()
                && explain(id).is_none_or(|r| r.id != id.as_str() || r.text.is_empty())
        })
        .collect();
    assert!(unknown.is_empty(), "cited and not explained: {unknown:?}");
    assert!(explain("").is_none());
    assert!(explain("UBL-CR-99999").is_none());
}

/// A rule held as table rows names its elements.
#[test]
fn a_table_row_reads_as_a_sentence() {
    let text = |id| explain(id).expect("known").text;
    assert_eq!(
        text("UBL-CR-005"),
        "`cbc:UUID` must not be used in `/cn:CreditNote` or `/ubl:Invoice`"
    );
    assert_eq!(
        text("UBL-SR-26"),
        "`cac:PaymentMeans` must have at most one `cbc:PaymentID`"
    );
    assert_eq!(
        text("PEPPOL-EN16931-R229"),
        "`/Invoice/AccountingSupplierParty/Party` must have exactly one `EndpointID`"
    );
    assert_eq!(
        text("UBL-DT-19"),
        "the attribute `languageID` must not be used"
    );
}

/// The pinned Schematrons, those whose severity and wording count first.
const SOURCES: &[&str] = &[
    "eInvoicing-EN16931/ubl/schematron/preprocessed/EN16931-UBL-validation-preprocessed.sch",
    "eInvoicing-EN16931/cii/schematron/preprocessed/EN16931-CII-validation-preprocessed.sch",
    "peppol-bis-invoice-3/rules/sch/PEPPOL-EN16931-UBL.sch",
    "xrechnung-schematron/src/validation/schematron/cii/XRechnung-CII-validation.sch",
    "mustang/validator/src/main/resources/schematron/ZF_260/FACTUR-X_EXTENDED.sch",
];

/// The severity is the artefact's flag, and a text without a table row — one
/// that names no element in backticks — is the artefact's, word for word.
#[test]
fn a_syntax_rule_is_the_authoritys() {
    let Some(root) = common::require("rule_ids") else {
        return;
    };
    let mut checked = BTreeSet::new();
    for rel in SOURCES {
        let path = root.join(rel);
        let sch =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let doc = roxmltree::Document::parse(&sch).expect("a Schematron parses");
        for n in doc
            .descendants()
            .filter(|n| n.tag_name().name() == "assert")
        {
            let Some(rule) = n.attribute("id").and_then(explain) else {
                continue;
            };
            if !checked.insert(rule.id) {
                continue;
            }
            assert_eq!(
                n.attribute("flag"),
                Some(rule.severity.to_string().as_str()),
                "{}",
                rule.id
            );
            if !rule.text.contains('`') {
                let said: String = n
                    .descendants()
                    .filter_map(|t| if t.is_text() { t.text() } else { None })
                    .collect();
                let said = said.split_whitespace().collect::<Vec<_>>().join(" ");
                let (_, said) = said.split_once(']').expect("an [ID] label");
                assert_eq!(
                    said.trim_start_matches([' ', '-']),
                    rule.text,
                    "{}",
                    rule.id
                );
            }
        }
    }
    let mut syntax = cited();
    syntax.retain(|id| explain(id).is_some());
    let missing: Vec<&String> = syntax
        .iter()
        .filter(|id| !checked.contains(id.as_str()))
        .collect();
    assert!(missing.is_empty(), "in no pinned artefact: {missing:?}");
}
