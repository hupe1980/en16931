//! The Rust blocks of the READMEs and the site, as a reader would type them.
//!
//! Each page becomes a crate. Its dependencies are the page's own `toml` blocks;
//! a page without any gets every crate with every feature. A block sees the
//! imports of the blocks above it on the page, the names in [`GIVEN`] and the
//! functions in [`YOURS`], and nothing else. A block that needs none of
//! [`GIVEN`] also runs, so its assertions hold.
//!
//! A line only rustdoc hides (`# …`) fails: every other renderer prints it.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;

/// What a block may take as given: a name the prose around it introduces.
const GIVEN: &[(&str, &str)] = &[
    ("bytes", "Vec<u8>"),
    ("pdf", "Vec<u8>"),
    ("pdf_bytes", "Vec<u8>"),
    ("rendered_pdf_a3", "Vec<u8>"),
    ("date", "en16931::Date"),
    ("seller", "en16931::invoice::Party"),
    ("buyer", "en16931::invoice::Party"),
    ("invoice", "en16931::Invoice"),
    ("header", "en16931::Invoice"),
    ("payment", "en16931::invoice::PaymentInstructions"),
    // Inferred from its use: `billing::Document` is no dependency of the page's.
    ("document", "_"),
    ("proof", "en16931::Validated<en16931::XRechnung>"),
];

/// Functions that stand for the reader's own code.
const YOURS: &str = "
fn process(_: en16931::Invoice) {}
fn refuse<T: ?Sized>(_: &T) {}
fn review<T: ?Sized>(_: &T) {}
fn submit(_: &str) {}
fn serialise_peppol(_: &en16931::Validated<en16931::PeppolBis3>) {}
fn accepts_core(_: en16931::Validated<en16931::En16931>) {}
fn given<T>() -> T { unreachable!(\"only compiled\") }
";

fn root() -> &'static Path {
    Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap()
}

/// Every page: the READMEs, and the Markdown under `site/content/`.
fn pages() -> Vec<PathBuf> {
    let mut pages = vec![root().join("README.md")];
    let mut dirs = vec![root().join("site/content")];
    for member in std::fs::read_dir(root().join("crates")).unwrap() {
        pages.push(member.unwrap().path().join("README.md"));
    }
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|e| e == "md") {
                pages.push(path);
            }
        }
    }
    pages.sort();
    pages
}

/// The fenced blocks of `page` as (info string, line, body).
fn blocks(page: &str) -> Vec<(&str, usize, String)> {
    let mut out = Vec::new();
    let mut lines = page.lines().enumerate();
    while let Some((n, line)) = lines.next() {
        if let Some(info) = line.strip_prefix("```") {
            let body = lines.by_ref().map(|(_, l)| l);
            let body: Vec<&str> = body.take_while(|l| !l.starts_with("```")).collect();
            out.push((info, n + 1, body.join("\n") + "\n"));
        }
    }
    out
}

/// Whether `code` uses `name` before binding it with `let`.
fn takes(code: &str, name: &str) -> bool {
    let word = |c: char| c.is_alphanumeric() || c == '_';
    code.lines()
        .map(|line| line.split("//").next().unwrap_or(""))
        .find_map(|line| {
            // Not `x.name` or `name::`: a field, a method or a module.
            let (at, _) = line.match_indices(name).find(|&(at, _)| {
                let (before, after) = (&line[..at], &line[at + name.len()..]);
                !before.ends_with(|c| word(c) || c == '.')
                    && !after.starts_with(word)
                    && !after.starts_with("::")
            })?;
            let before = line[..at].trim_end();
            Some(!before.ends_with("let") && !before.ends_with("let mut"))
        })
        .unwrap_or(false)
}

/// `main.rs` for a page's Rust blocks.
fn program(name: &str, page: &str) -> String {
    let (mut functions, mut calls) = (String::new(), String::new());
    // One scope per block above, so a repeated import shadows the earlier one.
    let (mut open, mut close) = (String::new(), String::new());
    for (info, line, code) in blocks(page) {
        if !info.starts_with("rust") {
            continue;
        }
        assert_eq!(info, "rust", "{name}:{line}: every Rust block is compiled");
        assert!(
            !code.lines().any(|l| l == "#" || l.starts_with("# ")),
            "{name}:{line}: only rustdoc hides a line that starts with `# `"
        );
        let mut given = String::new();
        for (var, ty) in GIVEN.iter().filter(|(var, _)| takes(&code, var)) {
            writeln!(given, "let mut {var}: {ty} = given();").unwrap();
        }
        if given.is_empty() {
            writeln!(calls, "    block_{line}()?;").unwrap();
        }
        writeln!(
            functions,
            "// {name}:{line}\nfn block_{line}() -> Result<(), Box<dyn std::error::Error>> \
             {{\n{open}{{\n{given}{code};}}\n{close}Ok(())\n}}\n"
        )
        .unwrap();
        for item in code.split_inclusive(';').map(str::trim) {
            if item.starts_with("use ") {
                writeln!(open, "{{ {item}").unwrap();
                close.push('}');
            }
        }
    }
    format!(
        "#![allow(unused, path_statements, unreachable_code)]\n{YOURS}\n{functions}\n\
         fn main() -> Result<(), Box<dyn std::error::Error>> {{\n{calls}    Ok(())\n}}\n"
    )
}

/// `Cargo.toml` for a page: its own dependency lines, resolved to this checkout.
fn manifest(page: &str) -> String {
    let krate = |name: &str| format!("path = '{}'", root().join("crates").join(name).display());
    let documented: String = blocks(page)
        .into_iter()
        .filter(|(info, ..)| *info == "toml")
        .map(|(.., body)| body)
        .collect();
    let dependencies = if documented.is_empty() {
        format!(
            "[dependencies]\n\
             rust_decimal = {{ version = \"1\", features = [\"macros\"] }}\n\
             en16931 = {{ {}, features = [\"serde\", \"svrl\", \"sepa\", \"time\", \"billing\"] }}\n\
             en16931-formats = {{ {}, features = [\"ubl\", \"cii\", \"zugferd\", \"serde\"] }}\n",
            krate("en16931"),
            krate("en16931-formats"),
        )
    } else {
        let mut patched = documented + "\n[patch.crates-io]\n";
        for name in ["en16931", "en16931-formats"] {
            if patched.contains(&format!("\n{name} = ")) {
                writeln!(patched, "{name} = {{ {} }}", krate(name)).unwrap();
            }
        }
        patched
    };
    format!(
        "[package]\nname = \"doc-examples\"\nversion = \"0.0.0\"\nedition = \"2024\"\n\n\
         {dependencies}\n[workspace]\n"
    )
}

#[test]
fn every_rust_block_in_the_documentation_compiles() {
    let scratch = root().join("target/doc-examples");
    let mut failed = Vec::new();
    let mut compiled = 0;
    for path in pages() {
        let name = path.strip_prefix(root()).unwrap().display().to_string();
        let page = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        if !page.contains("\n```rust") {
            continue;
        }
        let dir = scratch.join(name.replace(['/', '\\', '.'], "-"));
        std::fs::create_dir_all(dir.join("src")).unwrap();
        std::fs::write(dir.join("src/main.rs"), program(&name, &page)).unwrap();
        std::fs::write(dir.join("Cargo.toml"), manifest(&page)).unwrap();
        // The versions the workspace is tested with, and nothing to download.
        std::fs::copy(root().join("Cargo.lock"), dir.join("Cargo.lock")).unwrap();
        let out = Command::new(env!("CARGO"))
            .args(["run", "--quiet", "--manifest-path"])
            .arg(dir.join("Cargo.toml"))
            .env("CARGO_TARGET_DIR", scratch.join("target"))
            .env("CARGO_PROFILE_DEV_DEBUG", "0")
            .env_remove("RUSTFLAGS")
            .output()
            .unwrap();
        // A documented version this checkout does not satisfy leaves the patch unused.
        let lock = std::fs::read_to_string(dir.join("Cargo.lock")).unwrap();
        if !out.status.success() || lock.contains("[[patch.unused]]") {
            let stderr = String::from_utf8_lossy(&out.stderr);
            failed.push(format!("── {name}\n{stderr}\n{}", manifest(&page)));
        }
        compiled += 1;
    }
    assert!(failed.is_empty(), "{}", failed.join("\n"));
    assert!(
        compiled >= 10,
        "only {compiled} pages with Rust blocks found"
    );
}

#[test]
fn a_name_is_given_only_where_the_block_does_not_bind_it() {
    assert!(takes("let r = validate(&invoice);", "invoice"));
    assert!(!takes("let mut invoice = x;\nf(&invoice);", "invoice"));
    assert!(!takes(
        "use en16931::invoice::Party;\nb.invoice(1);",
        "invoice"
    ));
    assert!(!takes("// the invoice\nlet invoices = 1;", "invoice"));
}
