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
use std::path::{Path, PathBuf};
use std::process::Command;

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

/// `xmllint`, if it is on `PATH`.
fn xmllint() -> Option<()> {
    Command::new("xmllint")
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|_| ())
}

/// Skip with a line naming what is missing — or fail, under `EN16931_REQUIRE_SPEC`.
fn skip(gate: &str, what: &str) {
    assert!(
        std::env::var_os(common::REQUIRE).is_none(),
        "the {gate} schema gate needs {what}, and {} is set, so skipping is not \
         permitted here",
        common::REQUIRE
    );
    eprintln!(
        "note: {gate} schema gate SKIPPED — {what}. Set {}=1 to make this a failure.",
        common::REQUIRE
    );
}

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

/// The longest command line handed to `xmllint`, in UTF-16 units. Windows'
/// `CreateProcess` takes 32 767, the terminating NUL included; the rest is
/// headroom for the program's resolved path.
const COMMAND_LINE: usize = 30_000;

/// What `arg` adds to a Windows command line at most: itself in UTF-16 units, a
/// pair of quotes and a space. (Paths hold no quote, which would need escaping.)
fn cost(arg: &OsStr) -> usize {
    arg.to_string_lossy().encode_utf16().count() + 3
}

/// Split `files` into runs, in order, whose command lines stay within `limit`
/// when each starts with `fixed`. A file too long for the limit is a run of its
/// own so the command still attempts to validate it.
fn batches<'a>(fixed: &[&OsStr], files: &'a [PathBuf], limit: usize) -> Vec<&'a [PathBuf]> {
    let fixed: usize = fixed.iter().map(|a| cost(a)).sum();
    let mut out = Vec::new();
    let (mut start, mut used) = (0, fixed);
    for (i, f) in files.iter().enumerate() {
        let c = cost(f.as_os_str());
        if i > start && used + c > limit {
            out.push(&files[start..i]);
            (start, used) = (i, fixed);
        }
        used += c;
    }
    if start < files.len() {
        out.push(&files[start..]);
    }
    out
}

/// Validate `docs` against `xsd`; the failures, by origin.
fn validate(xsd: &Path, docs: &[&Doc]) -> BTreeMap<String, Vec<String>> {
    let stem = xsd.file_stem().and_then(|s| s.to_str()).unwrap_or("schema");
    validate_within(xsd, docs, COMMAND_LINE, stem).0
}

/// [`validate`], in `xmllint` runs whose command lines stay within `limit`, over
/// scratch copies in a directory named for `scratch`; also the number of runs.
fn validate_within(
    xsd: &Path,
    docs: &[&Doc],
    limit: usize,
    scratch: &str,
) -> (BTreeMap<String, Vec<String>>, usize) {
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("schema-gate-{scratch}"));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch directory");
    let files: Vec<PathBuf> = docs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let f = dir.join(format!("{i:05}.xml"));
            std::fs::write(&f, &d.xml).expect("write scratch document");
            f
        })
        .collect();

    let mut failures: BTreeMap<String, Vec<String>> = BTreeMap::new();
    let runs = batches(
        &[
            OsStr::new("xmllint"),
            OsStr::new("--noout"),
            OsStr::new("--schema"),
            xsd.as_os_str(),
        ],
        &files,
        limit,
    );
    let mut first = 0;
    for run in &runs {
        lint(xsd, run, &docs[first..first + run.len()], &mut failures);
        first += run.len();
    }
    (failures, runs.len())
}

/// One `xmllint` run over `files`, the scratch copies of `docs`; adds the
/// failures by origin.
fn lint(
    xsd: &Path,
    files: &[PathBuf],
    docs: &[&Doc],
    failures: &mut BTreeMap<String, Vec<String>>,
) {
    let run = Command::new("xmllint")
        .arg("--noout")
        .arg("--schema")
        .arg(xsd) // one argument: the path holds spaces and parentheses
        .args(files)
        .output()
        .expect("run xmllint");
    let stderr = String::from_utf8_lossy(&run.stderr);
    assert!(
        !stderr.contains("failed to compile") && !stderr.contains("WXS schema"),
        "xmllint could not load the schema {}:\n{stderr}",
        xsd.display()
    );

    // Lines look like `<file>:<line>: element …: Schemas validity error : …`
    // and `<file> fails to validate`; map each back to its origin.
    let mut named = false;
    for line in stderr.lines() {
        let Some((i, f)) = files
            .iter()
            .enumerate()
            .find(|(_, f)| line.starts_with(&*f.to_string_lossy()))
        else {
            continue;
        };
        // Status lines carry no message; the errors before them do.
        let Some(message) = line[f.to_string_lossy().len()..].strip_prefix(':') else {
            continue;
        };
        named = true;
        failures
            .entry(docs[i].origin.clone())
            .or_default()
            .push(format!("line {message}"));
    }
    // A non-zero exit with nothing attributed means the output was misread.
    // Judged per run: another run's failures say nothing about this one's.
    assert!(
        run.status.success() || named,
        "xmllint exited {:?} and no document was named:\n{stderr}",
        run.status.code()
    );
}

/// Gate every `syntax` document the suites write against `schemas`.
fn gate(syntax: Syntax, name: &str, schemas: &[&str], floor: usize, expected_exempt: usize) {
    let Some(root) = common::spec_root() else {
        skip(name, "the reference corpus (`cargo xtask fetch`)");
        return;
    };
    for xsd in schemas {
        if !root.join(xsd).is_file() {
            skip(name, &format!("the schema at {}", root.join(xsd).display()));
            return;
        }
    }
    if xmllint().is_none() {
        skip(name, "`xmllint` (libxml2) on PATH");
        return;
    }

    let (docs, exempt) = written(syntax);
    assert_eq!(
        exempt, expected_exempt,
        "{name}: models the writer refuses as unwritable"
    );
    let mut failures = BTreeMap::new();
    for xsd in schemas {
        let group: Vec<&Doc> = docs.iter().filter(|d| d.xsd == *xsd).collect();
        failures.extend(validate(&root.join(xsd), &group));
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
        skip(name, "the reference corpus (`cargo xtask fetch`)");
        return;
    };
    if !xsd.is_file() {
        skip(name, &format!("the schema at {}", xsd.display()));
        return;
    }
    if xmllint().is_none() {
        skip(name, "`xmllint` (libxml2) on PATH");
        return;
    }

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
    let docs: Vec<Doc> = (0..10)
        .map(|i| Doc {
            origin: format!("document {i}"),
            xsd: CII_XSD,
            xml: if bad.contains(&i) { &invalid } else { &valid }.clone(),
        })
        .collect();
    let docs: Vec<&Doc> = docs.iter().collect();

    let fixed: usize = ["xmllint", "--noout", "--schema"]
        .iter()
        .map(|a| cost(OsStr::new(a)))
        .sum::<usize>()
        + cost(xsd.as_os_str());
    let scratch = "batched";
    let file = PathBuf::from(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("schema-gate-{scratch}"))
        .join("00000.xml");
    let (split, runs) = validate_within(&xsd, &docs, fixed + 3 * cost(file.as_os_str()), scratch);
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

    let (whole, runs) = validate_within(&xsd, &docs, usize::MAX, scratch);
    assert_eq!(runs, 1);
    assert_eq!(split, whole);
}
