//! Every rule and restriction says what its authority's assert says, verbatim.
//!
//! The reference text of an id is the first `assert` / `report` carrying it in
//! the pinned Schematrons, searched in [`SOURCES`] order, with its leading
//! `[ID]-` label removed and whitespace collapsed. A `<value-of>` or `<name>`
//! inside it is XPath, which a finding never shows: the registry fills that hole
//! with business-term wording, and the comparison treats it as a wildcard.
//! Everything outside the holes must match exactly — the authority's own
//! spelling, quotation marks and language (KoSIT's texts are German).

#![allow(
    clippy::disallowed_methods,
    reason = "roxmltree on documents of this repository and its reference corpus"
)]

mod common;

use en16931::profiles;
use en16931::validation::rules;
use std::collections::BTreeMap;
use std::path::Path;

/// The Schematrons, in the order their texts are preferred.
const SOURCES: &[&str] = &[
    "eInvoicing-EN16931/ubl/schematron/abstract/EN16931-model.sch",
    "eInvoicing-EN16931/ubl/schematron/UBL/EN16931-UBL-syntax.sch",
    "eInvoicing-EN16931/ubl/schematron/abstract/EN16931-syntax.sch",
    "eInvoicing-EN16931/ubl/schematron/codelist/EN16931-UBL-codes.sch",
    "peppol-bis-invoice-3/rules/sch/PEPPOL-EN16931-UBL.sch",
    // `PEPPOL-EN16931-R006` is asserted only in Peppol's CII Schematron.
    "peppol-bis-invoice-3/rules/sch/PEPPOL-EN16931-CII.sch",
    "xrechnung-schematron/src/validation/schematron/ubl/XRechnung-UBL-validation.sch",
    "xrechnung-schematron/src/validation/schematron/cii/XRechnung-CII-validation.sch",
    // `BR-CO-25` is asserted only in CEN's EDIFACT model.
    // `BR-FXEXT-*`.
    "mustang/validator/src/main/resources/schematron/ZF_260/FACTUR-X_EXTENDED.sch",
    "eInvoicing-EN16931/edifact/schematron/abstract/EN16931-EDIFACT-model.sch",
];

/// Rules this crate defines itself: no pinned artefact has an assert of the id.
const CRATE_OWNED: &[&str] = &["EN-CURRENCY-01", "EN-EXT-01", "EN-EXT-02", "EN-SEPA-01"];

/// An assert's text as literal segments; a hole lies between two segments.
type Pattern = Vec<String>;

fn flat(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn pattern(node: roxmltree::Node<'_, '_>) -> Pattern {
    let mut segments = vec![String::new()];
    for child in node.descendants().skip(1) {
        if child.is_text() {
            // Text inside a `<value-of>`/`<name>` cannot occur; both are empty.
            segments
                .last_mut()
                .unwrap()
                .push_str(child.text().unwrap_or(""));
        } else if matches!(child.tag_name().name(), "value-of" | "name") {
            segments.push(String::new());
        }
    }
    let mut segments: Pattern = segments.iter().map(|s| flat(s)).collect();
    // `[BR-CO-14]-The Invoice total VAT amount …`: the label is not the text.
    if let Some(first) = segments.first_mut()
        && first.starts_with('[')
        && let Some(end) = first.find(']')
    {
        let rest = first[end + 1..]
            .trim_start()
            .trim_start_matches('-')
            .trim_start();
        *first = rest.to_owned();
    }
    segments
}

fn load(root: &Path) -> BTreeMap<String, Pattern> {
    let mut out = BTreeMap::new();
    for rel in SOURCES {
        let path = root.join(rel);
        let xml =
            std::fs::read_to_string(&path).unwrap_or_else(|e| panic!("{}: {e}", path.display()));
        let doc = roxmltree::Document::parse(&xml).expect("a Schematron parses");
        for n in doc.descendants() {
            if matches!(n.tag_name().name(), "assert" | "report")
                && let Some(id) = n.attribute("id")
            {
                out.entry(id.to_owned()).or_insert_with(|| pattern(n));
            }
        }
    }
    out
}

/// `text` matches `p` with each hole as a non-empty-or-empty wildcard.
fn matches(text: &str, p: &Pattern) -> bool {
    let text = flat(text);
    if p.len() == 1 {
        return text == p[0];
    }
    let (first, last) = (&p[0], &p[p.len() - 1]);
    if !text.starts_with(first.as_str()) || !text.ends_with(last.as_str()) {
        return false;
    }
    let mut rest = &text[first.len()..text.len() - last.len()];
    for seg in &p[1..p.len() - 1] {
        match rest.find(seg.as_str()) {
            Some(i) => rest = &rest[i + seg.len()..],
            None => return false,
        }
    }
    true
}

fn shown(p: &Pattern) -> String {
    p.join(" ⟨…⟩ ")
}

#[test]
fn every_text_is_its_authoritys_assert() {
    let Some(root) = common::require("rule_texts") else {
        return;
    };
    let artefact = load(&root);

    let mut checked = 0;
    let mut wrong = Vec::new();
    let mut owned = Vec::new();

    let restrictions = profiles::ALL
        .iter()
        .flat_map(|p| p.restrictions.iter())
        .map(|r| (r.id(), r.text()));
    let registry = rules::all().map(|r| (r.id.as_str(), r.text));

    let mut seen = std::collections::BTreeSet::new();
    for (id, text) in registry.chain(restrictions) {
        if !seen.insert((id, text)) {
            continue; // a restriction shared by several profiles
        }
        match artefact.get(id) {
            None => owned.push(id),
            Some(p) => {
                checked += 1;
                if !matches(text, p) {
                    wrong.push(format!(
                        "{id}\n   ours: {}\n   theirs: {}",
                        flat(text),
                        shown(p)
                    ));
                }
            }
        }
    }

    owned.sort_unstable();
    owned.dedup();
    assert_eq!(
        owned, CRATE_OWNED,
        "the rules with no assert in any pinned artefact are exactly the crate's own"
    );
    assert!(
        wrong.is_empty(),
        "{} of {checked} texts differ from their authority's assert:\n{}",
        wrong.len(),
        wrong.join("\n")
    );
    eprintln!(
        "rule texts: {checked} verbatim, {} crate-owned",
        owned.len()
    );
}

/// SR-001: a filled hole is static text, so a document value never reaches a
/// message — a control sequence in BT-125's MIME code stays out of `BR-DEX-01`.
#[test]
fn a_document_value_never_reaches_a_message() {
    use en16931::Attachment;
    let mut inv = en16931::examples::for_profile(&profiles::XRECHNUNG_EXTENSION)
        .expect("an Extension example");
    inv.attachments.push(en16931::invoice::SupportingDocument {
        reference: en16931::DocumentReference::new("ATT-1"),
        attachment: Some(
            Attachment::new(b"x".to_vec(), "\x1b[2Jtext/evil", "a.bin").expect("non-blank"),
        ),
        description: None,
        uri: None,
    });
    let report = profiles::XRECHNUNG_EXTENSION.validate(&inv);
    let finding = report
        .findings()
        .iter()
        .find(|f| f.rule == "BR-DEX-01")
        .expect("BR-DEX-01 fires on an inadmissible MIME code");
    let rule = rules::explain("BR-DEX-01").expect("registered");
    assert_eq!(finding.message, rule.text);
    assert!(!finding.message.chars().any(char::is_control));
}
