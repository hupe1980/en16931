//! Runs `xmllint --schema` over many documents. Without `xmllint` or the schema a
//! gate skips; under `EN16931_REQUIRE_SPEC` it fails.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Where a document came from, and its XML.
pub type Doc<'a> = (&'a str, &'a [u8]);

/// What the schema says against each document that fails it, by origin.
pub type Failures = BTreeMap<String, Vec<String>>;

/// Skip with a line naming what is missing — or fail, under `EN16931_REQUIRE_SPEC`.
pub fn skip(gate: &str, what: &str) {
    assert!(
        std::env::var_os(super::REQUIRE).is_none(),
        "the {gate} schema gate needs {what}, and {} is set, so skipping is not \
         permitted here",
        super::REQUIRE
    );
    eprintln!(
        "note: {gate} schema gate SKIPPED — {what}. Set {}=1 to make this a failure.",
        super::REQUIRE
    );
}

/// The longest command line handed to `xmllint`, in UTF-16 units. Windows'
/// `CreateProcess` takes 32 767, the terminating NUL included; the rest is a
/// margin.
pub const COMMAND_LINE: usize = 30_000;

/// What `arg` adds to a Windows command line at most: itself in UTF-16 units, a
/// pair of quotes and a space. (Paths hold no quote, which would need escaping.)
pub fn cost(arg: &OsStr) -> usize {
    arg.to_string_lossy().encode_utf16().count() + 3
}

/// Split `files` into runs, in order, whose command lines stay within `limit`
/// when each starts with `fixed`. A file too long for the limit is a run of its
/// own so the command still attempts to validate it.
pub fn batches<'a>(fixed: &[&OsStr], files: &'a [PathBuf], limit: usize) -> Vec<&'a [PathBuf]> {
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

/// Validate `docs` against `xsd`. `None` when `gate` was skipped.
pub fn validate(gate: &str, xsd: &Path, docs: &[Doc<'_>]) -> Option<Failures> {
    validate_within(gate, xsd, docs, COMMAND_LINE).map(|(failures, _)| failures)
}

/// Where [`validate_within`] puts its copies of the documents.
pub fn scratch(gate: &str, xsd: &Path) -> PathBuf {
    let stem = xsd.file_stem().and_then(OsStr::to_str).unwrap_or("schema");
    PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("{gate}-{stem}").replace(' ', "-"))
}

/// [`validate`], in `xmllint` runs whose command lines stay within `limit`; also
/// the number of runs.
pub fn validate_within(
    gate: &str,
    xsd: &Path,
    docs: &[Doc<'_>],
    limit: usize,
) -> Option<(Failures, usize)> {
    if !xsd.is_file() {
        skip(gate, &format!("the schema at {}", xsd.display()));
        return None;
    }
    let version = Command::new("xmllint").arg("--version").output();
    if !version.is_ok_and(|o| o.status.success()) {
        skip(gate, "`xmllint` (libxml2) on PATH");
        return None;
    }

    let dir = scratch(gate, xsd);
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("scratch directory");
    let files: Vec<PathBuf> = (docs.iter().enumerate())
        .map(|(i, (_, xml))| {
            let f = dir.join(format!("{i:05}.xml"));
            std::fs::write(&f, xml).expect("write scratch document");
            f
        })
        .collect();

    let mut failures = Failures::new();
    let fixed = ["xmllint", "--noout", "--schema"].map(OsStr::new);
    let runs = batches(&[&fixed[..], &[xsd.as_os_str()]].concat(), &files, limit);
    let mut first = 0;
    for run in &runs {
        lint(xsd, run, &docs[first..first + run.len()], &mut failures);
        first += run.len();
    }
    Some((failures, runs.len()))
}

/// One `xmllint` run over `files`, the scratch copies of `docs`; adds the
/// failures by origin.
fn lint(xsd: &Path, files: &[PathBuf], docs: &[Doc<'_>], failures: &mut Failures) {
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
            .entry(docs[i].0.to_owned())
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
