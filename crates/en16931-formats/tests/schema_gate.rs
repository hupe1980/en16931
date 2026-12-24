#![cfg(all(feature = "ubl", feature = "cii"))]

//! Every document the suites write is valid against its syntax's schema: CII
//! against CEN's uncoupled D16B subset schema (code lists are the `BR-CL-*`
//! rules' business), UBL against the OASIS UBL 2.1 `Invoice` or `CreditNote`
//! schema. The round-trip suites read by local name, so they cannot catch a
//! wrong child type or namespace.
//!
//! Uses `xmllint` at test time. Without it or the reference corpus the gate
//! skips; under `EN16931_REQUIRE_SPEC` it fails.

mod common;

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::PathBuf;

use common::xmllint::{self, COMMAND_LINE, batches, cost};
use en16931::Invoice;
use en16931::codes::generated::VAT_POINT_DATE_CODES;
use en16931::invoice::Code;
use en16931::profiles::{En16931, PeppolBis3, XRechnung, XRechnungCvd, XRechnungExtension};
use en16931::validation::profile::{ProfileMarker, Validated};
use en16931_formats::report::Kind;
use en16931_formats::{Syntax, Unwritable};

/// CEN's uncoupled D16B subset schema, relative to the reference corpus.
const CII_XSD: &str = "eInvoicing-EN16931/cii/schema/D16B SCRDM (Subset)/uncoupled clm/CII/uncefact/data/standard/CrossIndustryInvoice_100pD16B.xsd";

/// The OASIS UBL 2.1 schemas, relative to the reference corpus: one per root.
const UBL_INVOICE_XSD: &str = "oasis-ubl-2.1/xsd/maindoc/UBL-Invoice-2.1.xsd";
const UBL_CREDIT_NOTE_XSD: &str = "oasis-ubl-2.1/xsd/maindoc/UBL-CreditNote-2.1.xsd";

/// The number of documents gated per syntax at the pinned releases (CEN
/// `validation-1.3.17`, KoSIT `v2.6.0` / `v2026-08-31`, Peppol 3.1.0). Raise only.
const CII_FLOOR: usize = 509;
const UBL_FLOOR: usize = 509;

/// Models the schema has no valid form for, which the writer refuses
/// (`Unwritable`). Exact per syntax.
///
/// CII (D16B requires BT-1 and BT-2): the empty invoice `roundtrip` and
/// `zugferd` write, and KoSIT's `processing-valid/ubl005.xml`, whose
/// `cbc:IssueDate` is commented out.
const CII_EXEMPT: usize = 2;
/// UBL 2.1 also requires the seller, the buyer and a line: those two, and the
/// header-only payload `zugferd` embeds.
const UBL_EXEMPT: usize = 3;

/// One written document: where it came from, the schema it is checked
/// against, and the XML.
struct Doc {
    origin: String,
    xsd: &'static str,
    xml: String,
}

/// Write `inv` in `syntax`: the XML and the schema the document's root
/// selects — or the writer's refusal of a model the schema has no form for.
fn write(syntax: Syntax, inv: &Invoice) -> Result<(String, &'static str), Unwritable> {
    let w = en16931_formats::write_unchecked(inv, syntax)?;
    Ok((w.xml, xsd_for(syntax, inv)))
}

/// The schema a document of `syntax` written from `inv` is checked against.
fn xsd_for(syntax: Syntax, inv: &Invoice) -> &'static str {
    match syntax {
        Syntax::Cii => CII_XSD,
        Syntax::Ubl => ubl_xsd(inv),
        other => unreachable!("no schema gate for {other}"),
    }
}

/// `inv`, stamped with `P`'s BT-24, validated as `P` and written — `None` when
/// it does not pass `P`.
fn scoped<P: ProfileMarker>(syntax: Syntax, inv: &Invoice) -> Option<Doc> {
    let mut inv = inv.clone();
    inv.specification_id = Some(P::PROFILE.specification_id.to_owned());
    let proof = Validated::<P>::new(inv).ok()?;
    let w = en16931_formats::write(&proof, syntax);
    Some(Doc {
        origin: format!("profile-scoped: {}", P::PROFILE.id),
        xsd: xsd_for(syntax, proof.invoice()),
        xml: w.xml,
    })
}

fn ubl_xsd(inv: &Invoice) -> &'static str {
    if matches!(inv.kind, en16931::DocumentKind::CreditNote) {
        UBL_CREDIT_NOTE_XSD
    } else {
        UBL_INVOICE_XSD
    }
}

/// Every `syntax` document the suites write, with where it came from — minus
/// the exempt ones, which are counted.
fn written(syntax: Syntax) -> (Vec<Doc>, usize) {
    let (gate, other) = match syntax {
        Syntax::Cii => ("CII schema gate", Syntax::Ubl),
        Syntax::Ubl => ("UBL schema gate", Syntax::Cii),
        other => unreachable!("no schema gate for {other}"),
    };
    let mut out: Vec<Doc> = Vec::new();
    let mut exempt = 0;
    let mut push = |origin: String, inv: &Invoice| match write(syntax, inv) {
        Ok((xml, xsd)) => {
            assert!(
                inv.number.is_some() && inv.issue_date.is_some(),
                "{origin}: no BT-1 / BT-2, and the writer did not refuse it"
            );
            out.push(Doc { origin, xsd, xml });
        }
        Err(refused) => {
            assert!(
                refused.entries.iter().any(|e| e.kind == Kind::Schema),
                "{origin}: refused without naming what the schema lacks: {refused:?}"
            );
            exempt += 1;
        }
    };

    // The fixtures `roundtrip`, `order` and `subset` write.
    push("fixture: maximal invoice".into(), &common::maximal());
    push(
        "fixture: maximal credit note".into(),
        &common::maximal_credit_note(),
    );
    push("fixture: empty invoice".into(), &Invoice::default());
    // `subset`: the maximal invoice with sub invoice lines.
    let mut sub = common::maximal();
    let child = sub.lines[0].clone();
    sub.extensions.sub_invoice_lines = vec![(
        0,
        vec![en16931::SubInvoiceLine {
            vat: Some(sub.lines[0].vat.clone()),
            ..en16931::SubInvoiceLine::from(child)
        }],
    )];
    push("fixture: sub invoice lines".into(), &sub);
    // `zugferd`: the header-only payload it embeds.
    let mut header = Invoice::default();
    header.number = Some("RE-2026-0001".into());
    header.issue_date = Some(en16931::Date::parse("2026-01-15").expect("date"));
    header.currency = Some(Code::new("EUR"));
    header.specification_id = Some("urn:cen.eu:en16931:2017".into());
    push("fixture: header-only payload".into(), &header);
    // `billing_seam`: a derived `billing` document through the adapter.
    push("fixture: billing seam".into(), &common::billing_invoice());
    // BT-8 in each of its three spellings (`vat_point_date_code`).
    for code in VAT_POINT_DATE_CODES {
        let mut inv = common::maximal();
        inv.vat_point_date = None;
        inv.vat_point_date_code = Some(Code::new(*code));
        push(format!("fixture: BT-8 {code}"), &inv);
    }
    // `fidelity`: every authority document of this syntax, read and rewritten;
    // `cross_syntax`: every one of the other, converted.
    for (from, verb) in [(syntax, "rewritten"), (other, "converted")] {
        for (path, text) in common::authority_documents(from, gate) {
            if let Ok(read) = en16931_formats::read(text.as_bytes()) {
                push(format!("{verb}: {}", path.display()), &read.invoice);
            }
        }
    }

    // `profile_scoped`: the valid fixture written for every profile it passes.
    let mut valid = common::maximal();
    valid.vat_point_date_code = None; // BR-CO-03: BT-7 xor BT-8
    let docs = [
        scoped::<En16931>(syntax, &valid),
        scoped::<XRechnung>(syntax, &valid),
        scoped::<XRechnungCvd>(syntax, &valid),
        scoped::<XRechnungExtension>(syntax, &valid),
        scoped::<PeppolBis3>(syntax, &valid),
    ];
    assert_eq!(
        docs.len(),
        en16931::profiles::ALL.len(),
        "a profile was added: give its marker a line here"
    );
    let scoped = docs.iter().flatten().count();
    out.extend(docs.into_iter().flatten());
    assert!(scoped > 0, "the valid fixture passed no profile");
    (out, exempt)
}

/// Gate every `syntax` document the suites write against `schemas`.
fn gate(syntax: Syntax, name: &str, schemas: &[&str], floor: usize, expected_exempt: usize) {
    let Some(root) = common::spec_root() else {
        xmllint::skip(name, "the reference corpus (`cargo xtask fetch`)");
        return;
    };

    let (docs, exempt) = written(syntax);
    assert_eq!(
        exempt, expected_exempt,
        "{name}: models the writer refuses as unwritable"
    );
    let mut failures = BTreeMap::new();
    for xsd in schemas {
        let group: Vec<_> = (docs.iter().filter(|d| d.xsd == *xsd))
            .map(|d| (&*d.origin, d.xml.as_bytes()))
            .collect();
        let Some(failed) = xmllint::validate(name, &root.join(xsd), &group) else {
            return;
        };
        failures.extend(failed);
    }
    let report: Vec<String> = failures
        .iter()
        .map(|(origin, errs)| format!("{origin}\n    {}", errs.join("\n    ")))
        .collect();
    assert!(
        failures.is_empty(),
        "{} of {} written {name} document(s) fail the schema:\n\n{}",
        failures.len(),
        docs.len(),
        report.join("\n\n")
    );
    println!(
        "{name} schema gate: {} written documents validate ({exempt} exempt: refused as \
         unwritable)",
        docs.len()
    );
    assert!(
        docs.len() >= floor,
        "only {} {name} documents gated, the floor is {floor} — is the corpus complete?",
        docs.len()
    );
}

#[test]
fn every_written_cii_document_is_valid_against_d16b() {
    gate(Syntax::Cii, "CII", &[CII_XSD], CII_FLOOR, CII_EXEMPT);
}

#[test]
fn every_written_ubl_document_is_valid_against_ubl_2_1() {
    gate(
        Syntax::Ubl,
        "UBL",
        &[UBL_INVOICE_XSD, UBL_CREDIT_NOTE_XSD],
        UBL_FLOOR,
        UBL_EXEMPT,
    );
}

/// The gated documents, at paths as long as a Windows checkout's, do not fit one
/// `CreateProcess` command line; the runs they are split into do, and hold every
/// document once, in order.
#[test]
fn the_gated_documents_fit_windows_command_lines() {
    const WINDOWS: usize = 32_767;
    let line = |fixed: &[&OsStr], files: &[PathBuf]| -> usize {
        fixed.iter().map(|a| cost(a)).sum::<usize>()
            + files.iter().map(|f| cost(f.as_os_str())).sum::<usize>()
    };
    let target = r"C:\Users\contributor\source\repos\en16931\target\tmp";
    let files: Vec<PathBuf> = (0..CII_FLOOR)
        .map(|i| {
            PathBuf::from(format!(
                r"{target}\schema-gate-CrossIndustryInvoice_100pD16B\{i:05}.xml"
            ))
        })
        .collect();
    let fixed = ["xmllint", "--noout", "--schema", CII_XSD].map(OsStr::new);
    assert!(line(&fixed, &files) > WINDOWS, "the case is representative");

    let runs = batches(&fixed, &files, COMMAND_LINE);
    assert!(runs.len() > 1);
    for run in &runs {
        assert!(!run.is_empty() && line(&fixed, run) <= COMMAND_LINE);
    }
    const { assert!(COMMAND_LINE < WINDOWS) };
    assert_eq!(runs.concat(), files);

    // Under the limit, one run; nothing to check, none; a file over the limit is
    // still handed over, alone.
    assert_eq!(batches(&fixed, &files[..100], COMMAND_LINE).len(), 1);
    assert!(batches(&fixed, &[], COMMAND_LINE).is_empty());
    let alone: Vec<usize> = batches(&fixed, &files[..3], 1)
        .iter()
        .map(|r| r.len())
        .collect();
    assert_eq!(alone, [1, 1, 1]);
}

/// Splitting the run changes no verdict: an invalid document is named, and a
/// valid one is not, on either side of a boundary, in a run of valid documents
/// and in a run of its own.
#[test]
fn a_document_is_judged_alike_on_either_side_of_a_run_boundary() {
    let name = "batched CII";
    let Some(xsd) = common::spec_root().map(|root| root.join(CII_XSD)) else {
        xmllint::skip(name, "the reference corpus (`cargo xtask fetch`)");
        return;
    };

    let (valid, _) = write(Syntax::Cii, &common::maximal()).expect("written");
    let invalid = valid.replacen(
        "<rsm:ExchangedDocument>",
        "<rsm:ExchangedDocument><ram:NotInD16B/>",
        1,
    );
    assert_ne!(valid, invalid);
    // Runs of three: valid only | an invalid one last | an invalid one first |
    // a short run of one invalid document.
    let bad = [5, 6, 9];
    let origins: Vec<String> = (0..10).map(|i| format!("document {i}")).collect();
    let docs: Vec<_> = (origins.iter().enumerate())
        .map(|(i, origin)| {
            let xml = if bad.contains(&i) { &invalid } else { &valid };
            (&**origin, xml.as_bytes())
        })
        .collect();

    let fixed: usize = ["xmllint", "--noout", "--schema"]
        .iter()
        .map(|a| cost(OsStr::new(a)))
        .sum::<usize>()
        + cost(xsd.as_os_str());
    let file = xmllint::scratch(name, &xsd).join("00000.xml");
    let limit = fixed + 3 * cost(file.as_os_str());
    let Some((split, runs)) = xmllint::validate_within(name, &xsd, &docs, limit) else {
        return;
    };
    assert_eq!(runs, 4);
    assert_eq!(
        split.keys().map(String::as_str).collect::<Vec<_>>(),
        ["document 5", "document 6", "document 9"]
    );
    for (origin, errors) in &split {
        assert!(
            errors.iter().any(|e| e.contains("NotInD16B")),
            "{origin}: {errors:?}"
        );
    }

    let whole = xmllint::validate_within(name, &xsd, &docs, usize::MAX);
    assert_eq!(whole, Some((split, 1)));
}
