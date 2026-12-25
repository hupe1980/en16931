#![cfg(any(feature = "ubl", feature = "cii"))]

//! Reading the reference corpus: CEN's, KoSIT's and OpenPeppol's documents,
//! including several hundred deliberately invalid ones.
//!
//! The corpus is not committed (`cargo xtask fetch`). Absent, the suites skip
//! with a message; CI sets `EN16931_REQUIRE_SPEC=1` to make that a failure.

#![allow(
    clippy::disallowed_methods,
    reason = "roxmltree on documents of this repository and its reference corpus"
)]

mod common;

use std::path::{Path, PathBuf};

/// The workspace's artefacts, or a loud skip.
///
/// One tree at the workspace root serves both crates (see `tests/common/mod.rs`).
fn spec_root() -> Option<PathBuf> {
    common::require("corpus")
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for e in entries.flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else if p.extension().is_some_and(|x| x == "xml") {
            out.push(p);
        }
    }
}

/// Every document in the corpus written in `syntax`, with its text.
fn documents(syntax: en16931_formats::Syntax) -> Vec<(PathBuf, String)> {
    let Some(root) = spec_root() else {
        return Vec::new();
    };
    let mut paths = Vec::new();
    for source in common::AUTHORITY_SOURCES {
        collect(&root.join(source), &mut paths);
    }
    paths
        .into_iter()
        .filter_map(|p| {
            let text = std::fs::read_to_string(&p).ok()?;
            (common::sniff(&text) == Some(syntax)).then_some((p, text))
        })
        .collect()
}

macro_rules! syntaxes {
    ($($feature:literal => ($module:ident, $syntax:ident, $min:literal, $allow:expr)),* $(,)?) => {$(
        #[cfg(feature = $feature)]
        mod $module {
            use super::{documents, spec_root};
            use en16931_formats::{Error, Syntax, report::Kind};

            #[test]
            fn the_reader_survives_every_published_instance() {
                let docs = documents(Syntax::$syntax);
                if docs.is_empty() {
                    println!("SKIPPED: no artefacts — run `cargo xtask fetch`");
                    assert!(spec_root().is_none(), "artefacts present but no documents found");
                    return;
                }
                let (mut read, mut rejected, mut malformed) = (0usize, 0usize, 0usize);
                for (path, text) in &docs {
                    match en16931_formats::read(text.as_bytes()) {
                        Ok(r) => {
                            assert_eq!(r.syntax, Syntax::$syntax, "{}", path.display());
                            read += 1;
                            malformed += r.entries_of(Kind::Malformed).count();
                        }
                        // Some instances are deliberately not well-formed;
                        // refusing them is correct.
                        Err(Error::Xml { .. }) => rejected += 1,
                        // Sniffing said this syntax and the reader disagreed.
                        Err(e) => panic!("{}: {e}", path.display()),
                    }
                }
                println!(
                    "{}: {read} documents read, {rejected} correctly rejected as not \
                     well-formed; {malformed} values present but not representable \
                     (deliberate — the corpus is partly invalid by design)",
                    stringify!($module)
                );
                assert!(read > $min, "only {read} documents — is the corpus complete?");
                assert!(
                    rejected < read / 10,
                    "{rejected} of {} unreadable — that is a reader bug, not a corpus of \
                     negative tests",
                    read + rejected
                );
            }

            /// Every element in the corpus is either mapped or named in an
            /// explicit allowlist, which is exact: an entry nothing needs any
            /// more fails.
            #[test]
            fn nothing_is_ignored_without_being_named() {
                let docs = documents(Syntax::$syntax);
                let Some(root) = spec_root().filter(|_| !docs.is_empty()) else {
                    println!("SKIPPED: no artefacts — run `cargo xtask fetch`");
                    return;
                };
                let allowed: &[&str] = $allow;
                // Unmapped path → the first file carrying it.
                let mut unmapped = std::collections::BTreeMap::new();
                for (path, text) in &docs {
                    let file = path
                        .strip_prefix(&root)
                        .unwrap_or(path)
                        .to_string_lossy()
                        .replace('\\', "/");
                    let Ok(r) = en16931_formats::read(text.as_bytes()) else {
                        continue;
                    };
                    for e in r.entries_of(Kind::Unmapped) {
                        unmapped.entry(e.path.clone()).or_insert_with(|| file.clone());
                    }
                }
                let unexpected: Vec<String> = unmapped
                    .iter()
                    .filter(|(p, _)| !allowed.contains(&p.as_str()))
                    .map(|(p, f)| format!("{p} (in {f})"))
                    .collect();
                assert!(
                    unexpected.is_empty(),
                    "{} ignored {} element path(s) nobody has justified:\n  {}",
                    stringify!($module),
                    unexpected.len(),
                    unexpected.join("\n  ")
                );
                let stale: Vec<&&str> = allowed
                    .iter()
                    .filter(|p| !unmapped.contains_key(**p))
                    .collect();
                assert!(stale.is_empty(), "allowed paths nothing carries any more: {stale:?}");
                println!(
                    "{}: {} unmapped element paths, all accounted for",
                    stringify!($module),
                    unmapped.len()
                );
            }
        }
    )*};
}

syntaxes! {
    // `UBLExtensions` is forbidden by UBL-CR-001 and appears only in negative
    // instances; `CreditAccount` is a UBL payment element EN 16931 does not use.
    //
    // `InvoiceLine/DocumentReference`: a line reference other
    // than BT-128 (Peppol `R101`).
    "ubl" => (ubl, Ubl, 200, &[
        "InvoiceLine/DocumentReference",
        // `BR-DEX-03`'s failing case: several VAT categories on a sub-line.
        "ClassifiedTaxCategory/ID",
        "ClassifiedTaxCategory/Percent",
        "Invoice/UBLExtensions",
        // BT-32 is the seller's; so in CII below.
        "Invoice/AccountingCustomerParty/Party/PartyTaxScheme",
        "PaymentMeans/CreditAccount",
        // A document type in words, a card network, and the order a line
        // reference points into: EN 16931 has no term for any of them.
        "AdditionalDocumentReference/DocumentType",
        "CardAccount/NetworkID",
        "OrderLineReference/OrderReference",
    ]),
    "cii" => (cii, Cii, 100, &[
        // BT-149 as the price's own basis is read from the net price; CEN's
        // example 2 gives it on the gross price only.
        "GrossPriceProductTradePrice/BasisQuantity",
        // CEN's examples: a header and a line reference without a type code
        // that says which term it is.
        "ApplicableHeaderTradeAgreement/AdditionalReferencedDocument",
        "SpecifiedLineTradeSettlement/AdditionalReferencedDocument",
        "CrossIndustryInvoice/SupplyChainTradeTransaction/ApplicableHeaderTradeAgreement/BuyerTradeParty/SpecifiedTaxRegistration",
        // Sub invoice lines, which XRechnung forbids in CII (`BR-DEX-15`).
        "AssociatedDocumentLineDocument/ParentLineID",
        // The debtor's bank: BG-19 has only the account.
        "SpecifiedTradeSettlementPaymentMeans/PayerSpecifiedDebtorFinancialInstitution",
        // BT-122 and BT-156 have no scheme, a line no exemption reason.
        "AdditionalReferencedDocument/IssuerAssignedID/@schemeID",
        "SpecifiedTradeProduct/BuyerAssignedID/@schemeID",
        "ApplicableTradeTax/ExemptionReason",
    ]),
}

/// The limits on nesting and attributes leave headroom over every published UBL
/// and CII instance.
///
/// The asserted floor is that no corpus document reaches a third of either.
#[test]
fn the_limits_clear_every_published_document() {
    // One pair of limits, shared by both readers.
    let limit = en16931_formats::MAX_DEPTH;
    let widest = en16931_formats::MAX_ATTRIBUTES;
    common::assert_page_states(
        "cli.md",
        &[
            ("nested more than <N> elements", limit),
            ("more than <N> attributes on one element", widest),
            (
                "keeps the first <N> findings",
                en16931_formats::report::MAX_PER_GROUP,
            ),
        ],
    );
    let syntaxes = [
        #[cfg(feature = "ubl")]
        en16931_formats::Syntax::Ubl,
        #[cfg(feature = "cii")]
        en16931_formats::Syntax::Cii,
    ];

    let mut deepest = 0usize;
    let mut worst = String::new();
    let mut most = 0usize;
    let mut seen = 0usize;
    for syntax in syntaxes {
        for (path, text) in documents(syntax) {
            seen += 1;
            // Counted independently of the crate's own scanner.
            let (d, attributes) = nesting_and_attributes(&text);
            most = most.max(attributes);
            assert!(
                d <= limit,
                "{} is {d} levels deep and the reader will refuse it",
                path.display()
            );
            if d > deepest {
                deepest = d;
                worst = path.display().to_string();
            }
        }
    }
    if seen == 0 {
        return; // no artefacts; `common::require` has already said so
    }
    println!("of {seen} published documents: deepest {deepest} ({worst}), most attributes {most}");
    assert!(
        deepest * 3 <= limit,
        "the deepest published document is {deepest} levels ({worst}) and the \
         limit is {limit}. That is less than three times the headroom — raise the \
         limit deliberately, or find out why a document grew."
    );
    assert!(
        most * 3 <= widest,
        "a published document has {most} attributes on one element or namespaces in scope, \
         and the limit is {widest}"
    );
    common::assert_page_states(
        "syntaxes.md",
        &[
            ("`MAX_ATTRIBUTES` is <N>", widest),
            ("has more than **<N>**", most),
            (
                "keeps the first <N> entries",
                en16931_formats::report::MAX_PER_GROUP,
            ),
            ("`MAX_DEPTH` is <N>;", limit),
            ("the deepest of the <N> published", seen),
            ("instances is **<N>**", deepest),
        ],
    );
}

/// The corpus's own counter, independent of the crate's: the deepest nesting, and
/// the most attributes on one element or namespaces in scope of one.
fn nesting_and_attributes(xml: &str) -> (usize, usize) {
    let Ok(doc) = roxmltree::Document::parse(xml) else {
        return (0, 0); // the negative instances include unparseable ones
    };
    (doc.descendants().filter(roxmltree::Node::is_element)).fold((0, 0), |(depth, most), n| {
        let above = n.ancestors().filter(roxmltree::Node::is_element).count();
        let declared = n.parent_element().map_or(0, |p| p.namespaces().len());
        let own = n.namespaces().len().saturating_sub(declared) + n.attributes().len();
        (depth.max(above), most.max(own).max(n.namespaces().len()))
    })
}

/// The syntaxes page states the single-occurrence tables' sizes.
#[cfg(all(feature = "ubl", feature = "cii"))]
#[test]
fn the_single_occurrence_tables_have_the_documented_size() {
    common::assert_page_states(
        "syntaxes.md",
        &[
            (
                "UBL 2.1 schemas and CEN's `count(…) <= 1` rules | <N> rows",
                en16931_formats::ubl::once::ONCE.len(),
            ),
            (
                "subset schema and CEN's `count(…) <= 1` rules | <N> rows",
                en16931_formats::cii::once::ONCE.len(),
            ),
        ],
    );
}
