//! Runs Peppol's own unit-test suite (`rules/unit-UBL-PEPPOL`,
//! `rules/unit-CII-PEPPOL`) through [`en16931_formats::receive`] with Peppol BIS
//! required, as a Peppol access point receives a document.
//!
//! Each file is a Difi `testSet`. A `<success>` names a rule that must not fire
//! on the fragment, an `<error>` / `<fatal>` one that must fire as an error, a
//! `<warning>` one that must fire as a warning. A registered rule is judged by
//! the rules' findings, and a cardinality rule (`R141` … `R276`) by the read's
//! entries. Every case the sweep cannot judge is counted under its reason, and
//! the counts are asserted, so a moved or truncated suite cannot pass with a
//! smaller denominator.

#![cfg(all(feature = "ubl", feature = "cii"))]
#![allow(
    clippy::disallowed_methods,
    reason = "roxmltree on documents of this repository and its reference corpus"
)]

mod common;

use std::collections::BTreeMap;
use std::path::PathBuf;

use en16931::Severity;
use en16931::profiles::PEPPOL_BIS_3;
use en16931_formats::ubl::exactly_one::EXACTLY_ONE;
use en16931_formats::{Policy, receive};

/// What a case expects of its rule.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Expect {
    Silent,
    Fires(Severity),
}

/// One expectation of one `<test>`.
struct Case {
    file: String,
    rule: String,
    expect: Expect,
    description: String,
    xml: String,
}

/// The suite directories at the pinned release.
fn suite_dirs() -> Vec<PathBuf> {
    let Some(root) = common::require("Peppol unit tests") else {
        return Vec::new();
    };
    let rules = root.join("peppol-bis-invoice-3/rules");
    ["unit-UBL-PEPPOL", "unit-CII-PEPPOL"]
        .iter()
        .map(|d| rules.join(d))
        .collect()
}

/// Every file in `dir`, whatever its extension: Peppol ships one test file as
/// `PEPPOL-COMMON-R048.xm`, and its cases count as much as the others.
fn files(dir: &std::path::Path) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = std::fs::read_dir(dir)
        .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.is_file())
        .collect();
    out.sort();
    out
}

fn cases() -> Vec<Case> {
    let mut out = Vec::new();
    for dir in suite_dirs() {
        let syntax = dir.file_name().unwrap().to_string_lossy().into_owned();
        for path in files(&dir) {
            let text = std::fs::read_to_string(&path).expect("read case");
            let doc = roxmltree::Document::parse(&text)
                .unwrap_or_else(|e| panic!("{}: {e}", path.display()));
            let file = format!("{syntax}/{}", path.file_name().unwrap().to_string_lossy());
            for test in doc.descendants().filter(|n| n.has_tag_name("test")) {
                let Some(assertion) = test.children().find(|n| n.has_tag_name("assert")) else {
                    continue;
                };
                let Some(root) = test.children().find(|n| {
                    matches!(
                        n.tag_name().name(),
                        "Invoice" | "CreditNote" | "CrossIndustryInvoice"
                    )
                }) else {
                    continue;
                };
                let description = assertion
                    .children()
                    .find(|n| n.has_tag_name("description"))
                    .and_then(|n| n.text())
                    .unwrap_or("")
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ");
                for c in assertion.children().filter(roxmltree::Node::is_element) {
                    let expect = match c.tag_name().name() {
                        "success" => Expect::Silent,
                        "error" | "fatal" => Expect::Fires(Severity::Fatal),
                        "warning" => Expect::Fires(Severity::Warning),
                        _ => continue,
                    };
                    let Some(rule) = c.text().map(str::trim).filter(|t| !t.is_empty()) else {
                        continue;
                    };
                    out.push(Case {
                        file: file.clone(),
                        rule: rule.to_owned(),
                        expect,
                        description: description.clone(),
                        xml: text[root.range()].to_owned(),
                    });
                }
            }
        }
    }
    out
}

/// The result of running one case.
#[derive(Debug)]
enum Outcome {
    Agreed,
    /// By the read's entries: a cardinality rule.
    AgreedByReader,
    Disagreed(String),
    /// Diverges for the reason the [`DIVERGENCES`] row at this index gives.
    Diverged(usize),
    /// A registered rule the model retires (it cannot fire on a built invoice).
    SkippedRetired,
    /// Neither a rule Peppol BIS runs here nor a reader row.
    SkippedUnregistered,
    Unreadable(String),
}

/// Where this crate's reading differs from the suite's, and why: (file, rule,
/// cases, reason). Asserted exactly: a new disagreement fails, and so does a
/// divergence that ends or changes its count.
///
/// - An empty element: UBL and CII can carry `<cbc:BuyerReference/>`, and the
///   model cannot; an empty term is an absent one. Peppol's `R008` reports the
///   element itself, so the fragment's other rule sees a term Peppol counts.
/// - Not UBL: the fragment puts an element where UBL 2.1 does not define it.
///   The reader reports it as unmapped, and its value never reaches the model.
/// - BG-24: UBL's root `cbc:EmbeddedDocumentBinaryObject` and CII's root
///   `ram:AttachmentBinaryObject` are not where either syntax carries BG-24.
/// - BT-129: an absent quantity is a `0` placeholder reported missing, where
///   Peppol defaults it to 1 before `R120`'s test.
/// - BT-149: the model's base quantity is the net price's, and `R130` tests the
///   gross price's.
const WHY_A: &str = "an empty element is an absent term here (Peppol's R008 reports it)";
const WHY_B: &str = "a cbc:CompanyID directly in cac:Party is not UBL";
const WHY_C: &str = "the binary object is not at its syntax's BG-24 place";
const WHY_D: &str = "cac:AccountingSellerParty is not UBL";
const WHY_E: &str = "an absent BT-129 is reported missing, not read as 1";
const WHY_F: &str = "a base quantity on the gross price only is not BT-149";
const DIVERGENCES: &[(&str, &str, usize, &str)] = &[
    (
        "unit-UBL-PEPPOL/PEPPOL-COMMON-R054.xml",
        "PEPPOL-COMMON-R054",
        6,
        WHY_B,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-COMMON-R055.xml",
        "PEPPOL-COMMON-R055",
        6,
        WHY_B,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-COMMON-R056-1.xml",
        "PEPPOL-COMMON-R056-1",
        6,
        WHY_B,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-COMMON-R057.xml",
        "PEPPOL-COMMON-R057",
        6,
        WHY_B,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-EN16931-R001.xml",
        "PEPPOL-EN16931-R001",
        1,
        WHY_A,
    ),
    (
        "unit-CII-PEPPOL/PEPPOL-EN16931-R001.xml",
        "PEPPOL-EN16931-R001",
        1,
        WHY_A,
    ),
    (
        "unit-CII-PEPPOL/PEPPOL-EN16931-R002.xml",
        "PEPPOL-EN16931-R002",
        1,
        WHY_A,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-EN16931-R003.xml",
        "PEPPOL-EN16931-R003",
        3,
        WHY_A,
    ),
    (
        "unit-CII-PEPPOL/PEPPOL-EN16931-R003.xml",
        "PEPPOL-EN16931-R003",
        2,
        WHY_A,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-EN16931-R061.xml",
        "PEPPOL-EN16931-R061",
        1,
        WHY_A,
    ),
    (
        "unit-CII-PEPPOL/PEPPOL-EN16931-R061.xml",
        "PEPPOL-EN16931-R061",
        1,
        WHY_A,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-EN16931-CL001.xml",
        "PEPPOL-EN16931-CL001",
        1,
        WHY_C,
    ),
    (
        "unit-CII-PEPPOL/PEPPOL-EN16931-CL001.xml",
        "PEPPOL-EN16931-CL001",
        1,
        WHY_C,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-COMMON-EAS.xml",
        "PEPPOL-EN16931-CL008",
        1,
        WHY_D,
    ),
    (
        "unit-UBL-PEPPOL/PEPPOL-EN16931-R120.xml",
        "PEPPOL-EN16931-R120",
        1,
        WHY_E,
    ),
    (
        "unit-CII-PEPPOL/PEPPOL-EN16931-R130.xml",
        "PEPPOL-EN16931-R130",
        1,
        WHY_F,
    ),
];

fn fired(case: &Case) -> Result<Option<Severity>, String> {
    let policy = Policy {
        require: Some(&PEPPOL_BIS_3),
        ..Policy::default()
    };
    let received = receive(case.xml.as_bytes(), &policy);
    let report = received
        .report_required
        .as_ref()
        .unwrap_or(&received.report_declared);
    if received.invoice.is_none() {
        return Err(received.reasons.join("; "));
    }
    if EXACTLY_ONE.iter().any(|r| r.0 == case.rule) {
        let hit = report
            .syntax
            .entries
            .iter()
            .chain(&report.schema.entries)
            .any(|e| e.rule.as_deref() == Some(case.rule.as_str()));
        return Ok(hit.then_some(Severity::Fatal));
    }
    let semantic = report
        .semantic
        .report
        .as_ref()
        .ok_or("no semantic report")?;
    Ok(semantic
        .findings()
        .iter()
        .filter(|f| f.rule.eq_ignore_ascii_case(&case.rule))
        .map(|f| f.severity)
        .max())
}

fn run(case: &Case) -> Outcome {
    let cardinality = EXACTLY_ONE.iter().any(|r| r.0 == case.rule);
    if !cardinality {
        if !PEPPOL_BIS_3.runs(&case.rule) {
            return Outcome::SkippedUnregistered;
        }
        if en16931::validation::rules::peppol::BY_TYPE
            .iter()
            .any(|r| r.id.matches(&case.rule))
        {
            return Outcome::SkippedRetired;
        }
    }
    let got = match fired(case) {
        Ok(g) => g,
        Err(why) => return Outcome::Unreadable(why),
    };
    let agrees = match case.expect {
        Expect::Silent => got.is_none(),
        Expect::Fires(level) => got == Some(level),
    };
    if agrees {
        return if cardinality {
            Outcome::AgreedByReader
        } else {
            Outcome::Agreed
        };
    }
    if let Some(i) = DIVERGENCES
        .iter()
        .position(|(f, r, _, _)| *f == case.file && *r == case.rule)
    {
        return Outcome::Diverged(i);
    }
    Outcome::Disagreed(format!(
        "{} [{}] expects {:?}, got {got:?}\n      {}",
        case.file, case.rule, case.expect, case.description
    ))
}

/// **The oracle.** Peppol's rules here agree with Peppol's own unit tests.
#[test]
fn peppol_conformance_suite() {
    let cases = cases();
    if cases.is_empty() {
        eprintln!("skipping: artefacts not present (run `cargo xtask fetch`)");
        return;
    }
    let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
    let mut disagreed = Vec::new();
    let mut unreadable = Vec::new();
    let mut unregistered: BTreeMap<String, usize> = BTreeMap::new();
    let mut diverged = vec![0_usize; DIVERGENCES.len()];
    for case in &cases {
        let key = match run(case) {
            Outcome::Agreed => "agreed",
            Outcome::AgreedByReader => "agreed, by the reader",
            Outcome::Diverged(i) => {
                diverged[i] += 1;
                "diverged, declared"
            }
            Outcome::SkippedRetired => "skipped, retired by the model",
            Outcome::SkippedUnregistered => {
                *unregistered.entry(case.rule.clone()).or_default() += 1;
                "skipped, not a Peppol BIS rule here"
            }
            Outcome::Unreadable(why) => {
                unreadable.push(format!("{} [{}] {why}", case.file, case.rule));
                "skipped, unreadable"
            }
            Outcome::Disagreed(why) => {
                disagreed.push(why);
                "disagreed"
            }
        };
        *counts.entry(key).or_default() += 1;
    }
    let line = |label: &str, n: usize| format!("  {:<24}{n:>5}", format!("{label}:"));
    let mut summary = vec![
        "Peppol conformance suite".to_owned(),
        line("assertions", cases.len()),
        line("agreed", counts.get("agreed").copied().unwrap_or(0)),
        line(
            "agreed, by the reader",
            counts.get("agreed, by the reader").copied().unwrap_or(0),
        ),
        line("disagreed", disagreed.len()),
        line(
            "diverged, declared",
            counts.get("diverged, declared").copied().unwrap_or(0),
        ),
    ];
    let mut by_reason: Vec<(&str, usize)> = Vec::new();
    for ((_, _, _, why), n) in DIVERGENCES.iter().zip(&diverged) {
        match by_reason.iter_mut().find(|(w, _)| w == why) {
            Some((_, total)) => *total += n,
            None => by_reason.push((why, *n)),
        }
    }
    summary.extend(
        by_reason
            .iter()
            .map(|(why, n)| format!("    {n:>2} × {why}")),
    );
    summary.extend([
        line(
            "skipped, type-retired",
            counts
                .get("skipped, retired by the model")
                .copied()
                .unwrap_or(0),
        ),
        line("skipped, unreadable", unreadable.len()),
    ]);
    let summary = summary.join("\n");
    eprintln!("{summary}");
    assert!(
        disagreed.is_empty(),
        "{} disagreement(s) with Peppol's unit tests:\n  {}",
        disagreed.len(),
        disagreed.join("\n  ")
    );
    assert!(
        unreadable.is_empty(),
        "unreadable fragments:\n  {}",
        unreadable.join("\n  ")
    );
    for ((file, rule, expected, why), got) in DIVERGENCES.iter().zip(&diverged) {
        assert_eq!(
            got, expected,
            "{file} [{rule}] diverges in {got} case(s), declared {expected}: {why}"
        );
    }
    // Every Peppol id the suite names is the registry's or the reader's.
    assert!(
        unregistered.is_empty(),
        "rules Peppol BIS does not run here: {unregistered:?}"
    );
    let expected = BTreeMap::from([
        ("agreed", 417),
        ("agreed, by the reader", 6),
        ("diverged, declared", 39),
        ("skipped, retired by the model", 67),
    ]);
    assert_eq!(counts, expected, "the suite's counts moved");
    assert_eq!(cases.len(), 529, "the suite's size moved");
    // The conformance page pastes this summary.
    common::assert_page_pastes("conformance.md", &summary);
}
