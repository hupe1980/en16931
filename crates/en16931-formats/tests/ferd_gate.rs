#![cfg(all(feature = "ubl", feature = "zugferd"))]

//! The ZUGFeRD gate: FeRD's official samples, and FeRD's own compiled rules
//! against [`receive`] over them and over changed copies.
//!
//! FeRD's rules check structure this crate does not ([`STRUCTURE`]); a changed
//! copy is therefore compared on the rules of `BR-*` ids only. What this crate
//! writes for a hybrid is held to all of them, and to FeRD's schema.

mod common;
#[path = "common/java.rs"]
mod java;

use std::collections::{BTreeMap, BTreeSet};
use std::path::PathBuf;

use en16931::Invoice;
use en16931::profiles::{EN16931, En16931};
use en16931::validation::profile::Validated;
use en16931_formats::{Policy, Received, Recommendation, Syntax, receive, zugferd};

/// Where the samples and rules are in the reference corpus.
const SAMPLES: &str = "mustang/library/src/test/resources";
const RULES: &str = "/ref/mustang/validator/src/main/resources/xslt/ZF_260";

/// FeRD's rules on structure: cardinality, unused elements, code lists.
const STRUCTURE: &str = "FX-SCH-";

/// The fatal rules FeRD's stylesheet of each document's profile raises.
fn ferd(suite: &str, documents: &[(&'static str, Vec<u8>)]) -> Option<Vec<Vec<String>>> {
    let mut script = String::from("mkdir /tmp/in /tmp/out\n");
    for profile in ["MINIMUM", "BASIC-WL", "BASIC", "EN16931", "EXTENDED"] {
        let files: Vec<_> = (documents.iter().enumerate())
            .filter(|(_, (p, _))| *p == profile)
            .map(|(i, _)| format!("/in/{i:04}.xml"))
            .collect();
        if files.is_empty() {
            continue;
        }
        script += &format!(
            "mkdir /tmp/in/{profile}\ncp {} /tmp/in/{profile}\n\
             java -XX:+UseSerialGC -cp {} net.sf.saxon.Transform -s:/tmp/in/{profile} \
             -o:/tmp/out -xsl:{RULES}/FACTUR-X_{profile}.xslt 2>/dev/null\n",
            files.join(" "),
            java::JAR,
        );
    }
    script += "for f in /tmp/out/*; do echo \"= $(basename \"$f\")\"; tr '\\n' ' ' < \"$f\" \
               | grep -oE '<svrl:(failed-assert|successful-report)[^>]*>' || true; done\n";
    let out = java::run(suite, documents.iter().map(|(_, x)| x.as_slice()), &script)?;
    let mut raised = vec![None; documents.len()];
    let mut at = usize::MAX;
    for line in out.lines() {
        if let Some(file) = line.strip_prefix("= ") {
            at = file[..4].parse().expect("a document's number");
            raised[at] = Some(Vec::new());
        } else if line.contains("flag=\"fatal\"") {
            let id = line
                .split(" id=\"")
                .nth(1)
                .and_then(|r| r.split('"').next());
            let rules = raised[at].as_mut().expect("the document's line came first");
            rules.push(id.unwrap_or("?").to_owned());
        }
    }
    Some(
        raised
            .into_iter()
            .map(|r| r.expect("every document has a report"))
            .collect(),
    )
}

/// FeRD's stylesheet for a sample, by its folder.
fn profile(path: &str) -> &'static str {
    match () {
        () if path.contains("MINIMUM/") => "MINIMUM",
        () if path.contains("BASIC WL/") => "BASIC-WL",
        () if path.contains("BASIC/") => "BASIC",
        () if path.contains("EXTENDED/") => "EXTENDED",
        () => "EN16931",
    }
}

fn walk(dir: &std::path::Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).expect("a sample folder").flatten() {
        let p = e.path();
        match () {
            () if p.is_dir() && p.file_name().is_some_and(|n| n == "attachments") => {}
            () if p.is_dir() => walk(&p, out),
            () => out.push(p),
        }
    }
}

/// The official samples of 2.5.2 and 2.6 with the extension `ext`, by path.
fn samples(ext: &str) -> BTreeMap<String, PathBuf> {
    let Some(root) = common::require("ferd_gate") else {
        return BTreeMap::new();
    };
    let root = root.join(SAMPLES);
    let mut files = Vec::new();
    for release in ["ZF252_Beispiele", "ZF260_Beispiele"] {
        walk(&root.join(release), &mut files);
    }
    files
        .into_iter()
        .filter(|p| p.extension().is_some_and(|e| e == ext))
        .map(|p| {
            let name = p.strip_prefix(&root).expect("beneath the root");
            (name.to_string_lossy().into_owned(), p)
        })
        .collect()
}

/// Official samples this crate refuses, and why each is right.
const REFUSED: &[(&str, &str)] = &[
    (
        "XRECHNUNG_Betriebskostenabrechnung",
        "declares XRechnung 2.1, which no profile here is",
    ),
    (
        "XRECHNUNG_Einfach",
        "a contact's name and department: KoSIT raises CII-SR-465 to an error",
    ),
    ("XRECHNUNG_Elektron", "likewise"),
    ("XRECHNUNG_Reisekostenabrechnung", "likewise"),
];

/// Changes FeRD's rules and this crate judge differently: a part of the
/// change's name, FeRD's verdict, and the reason.
const DIFFERENCES: &[(&str, bool, &str)] = &[
    (
        "ChargeAmount<GrossPriceProductTradePrice<SpecifiedLineTradeAgreement",
        true,
        "the D16B schema requires the amount of a gross price; an EN 16931 document is held to it",
    ),
    (
        "ChargeTotalAmount<SpecifiedTradeSettlementHeaderMonetarySummation<ApplicableHeaderTradeSettlement#1 removed",
        true,
        "BR-FXEXT-CO-12 counts logistics charges, but its assertion does not ask for BT-108 where \
         they are the only charges",
    ),
];

/// Changes that leave a sum exactly as far off as FeRD's rule allows, which its
/// assertion refuses: it takes the sum in binary floating point.
const ON_THE_LIMIT: &[&str] = &[
    "X06_01_Fallschutz-Set_SubInvoiceLine_Bsp5.xml LineTotalAmount<SpecifiedTradeSettlementLineMonetarySummation<SpecifiedLineTradeSettlement#1 0.01",
    "X07_01_Fremdwaehrung.xml ActualAmount<SpecifiedTradeAllowanceCharge<ApplicableHeaderTradeSettlement#1 0.01",
    "X07_01_Fremdwaehrung.xml ActualAmount<SpecifiedTradeAllowanceCharge<ApplicableHeaderTradeSettlement#2 0.01",
    "X10_01_Kleinunternehmer_ohneUStId.xml LineTotalAmount<SpecifiedTradeSettlementLineMonetarySummation<SpecifiedLineTradeSettlement#1 0.01",
    "X11_01_Kostenrechnung.xml TaxBasisTotalAmount<SpecifiedTradeSettlementHeaderMonetarySummation<ApplicableHeaderTradeSettlement#1 -0.07",
    "X12_01_Maschinen-Serial_NR__BT-X-307.xml LineTotalAmount<SpecifiedTradeSettlementHeaderMonetarySummation<ApplicableHeaderTradeSettlement#1 0.01",
    "X12_01_Maschinen-Serial_NR__BT-X-307.xml TaxBasisTotalAmount<SpecifiedTradeSettlementHeaderMonetarySummation<ApplicableHeaderTradeSettlement#1 0.01",
    "X22_01_Beispiel Zentralregulierung.xml LineTotalAmount<SpecifiedTradeSettlementLineMonetarySummation<SpecifiedLineTradeSettlement#1 0.01",
    "X22_01_Beispiel Zentralregulierung.xml LineTotalAmount<SpecifiedTradeSettlementHeaderMonetarySummation<ApplicableHeaderTradeSettlement#1 0.01",
    "X22_01_Beispiel Zentralregulierung.xml TaxBasisTotalAmount<SpecifiedTradeSettlementHeaderMonetarySummation<ApplicableHeaderTradeSettlement#1 0.01",
];

fn accepts(r: &Received) -> bool {
    // MINIMUM and BASIC WL are no invoices; what can be said of them is.
    r.recommendation != Recommendation::Reject
}

/// Every official sample is accepted, as XML and as PDF, and the PDF's payload
/// is judged as the XML is.
#[test]
fn every_official_sample_is_accepted() {
    let xml = samples("xml");
    let pdf = samples("pdf");
    if xml.is_empty() {
        return;
    }
    let mut refused = Vec::new();
    let mut listed = BTreeSet::new();
    for (name, path) in xml.iter().chain(&pdf) {
        let bytes = std::fs::read(path).expect("readable");
        let got = receive(&bytes, &Policy::default());
        if let Some((part, _)) = REFUSED.iter().find(|(part, _)| name.contains(part)) {
            assert!(!accepts(&got), "{name} is accepted now");
            listed.insert(*part);
        } else if !accepts(&got) {
            refused.push(format!("{name}: {:?}", got.reasons));
        }
    }
    println!("{} XML and {} PDF samples", xml.len(), pdf.len());
    common::assert_page_states(
        "conformance.md",
        &[
            ("| <N> official samples of ZUGFeRD", xml.len()),
            ("as XML, and <N> as PDF", pdf.len()),
            ("but for <N> that declare XRechnung", REFUSED.len()),
        ],
    );
    assert!(xml.len() > 90 && pdf.len() > 90);
    assert_eq!(listed.len(), REFUSED.len(), "a listed sample is gone");
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// Where FeRD's rules and this crate judge a corpus document differently: the
/// rule only one of them raises, and why.
const CORPUS_DIFFERENCES: &[(&str, &str)] = &[
    (
        "CII-SR-465",
        "a contact's name and department: a warning in CEN's artefact, which an EN 16931 \
         document is held to, and fatal in FeRD's copy",
    ),
    (
        "CII-DT-031",
        "a currency on every amount: CEN's rule, which FeRD leaves out",
    ),
    (
        "FX-SCH-A-000493",
        "an older spelling of BASIC's identifier, which is still recognised",
    ),
    (
        "FX-SCH-A-001084",
        "the unit of a package quantity, which no term maps: reported as unmapped",
    ),
];

/// The ZUGFeRD 2 corpus gets the verdict of FeRD's rules.
#[test]
fn the_corpus_gets_ferds_verdict() {
    let Some(root) = common::require("ferd_gate") else {
        return;
    };
    let mut pdfs = Vec::new();
    walk(&root.join("zugferd-corpus"), &mut pdfs);
    pdfs.sort();
    let mut names = Vec::new();
    let mut documents = Vec::new();
    for path in pdfs {
        let bytes = std::fs::read(&path).expect("readable");
        let Ok(got) = zugferd::extract(&bytes, &zugferd::Limits::default()) else {
            continue;
        };
        let profile = match got.profile {
            zugferd::Profile::Minimum => "MINIMUM",
            zugferd::Profile::BasicWl => "BASIC-WL",
            zugferd::Profile::Basic => "BASIC",
            zugferd::Profile::En16931 => "EN16931",
            zugferd::Profile::Extended => "EXTENDED",
            _ => continue,
        };
        // ZUGFeRD 1 has another root element, and is not read.
        if String::from_utf8_lossy(&got.xml).contains("CrossIndustryInvoice") {
            names.push(path.display().to_string());
            documents.push((profile, got.xml));
        }
    }
    let Some(raised) = ferd("ferd-gate-corpus", &documents) else {
        return;
    };
    let mut differ = Vec::new();
    let mut seen = BTreeSet::new();
    for ((name, (profile, xml)), raised) in names.iter().zip(&documents).zip(&raised) {
        let ours = receive(xml, &Policy::default());
        let ferd = raised.is_empty();
        if accepts(&ours) == ferd {
            continue;
        }
        let only: Vec<_> = if ferd {
            (ours.report_declared.schema.entries.iter())
                .filter_map(|e| e.rule.clone())
                .collect()
        } else {
            raised.clone()
        };
        let listed: Option<Vec<_>> = (only.iter())
            .map(|r| (CORPUS_DIFFERENCES.iter().map(|d| d.0)).find(|d| d == r))
            .collect();
        if let Some(listed) = listed.filter(|l| !l.is_empty()) {
            seen.extend(listed);
        } else {
            differ.push(format!(
                "{name} ({profile}): FeRD {raised:?}, here {:?}",
                ours.reasons
            ));
        }
    }
    println!("{} corpus documents", names.len());
    common::assert_page_states(
        "conformance.md",
        &[
            ("| <N> PDFs of the ZUGFeRD 2 community corpus", names.len()),
            ("agree, but for <N> rules", CORPUS_DIFFERENCES.len()),
        ],
    );
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    assert_eq!(
        seen.len(),
        CORPUS_DIFFERENCES.len(),
        "a listed difference is gone"
    );
}

/// Changed amounts in the EXTENDED samples move both verdicts alike.
#[test]
fn a_changed_amount_gets_ferds_verdict() {
    let mut names = Vec::new();
    let mut documents = Vec::new();
    for (name, path) in samples("xml") {
        const OTHERS: [&str; 5] = [
            "MINIMUM_Rechnung.xml",
            "BASIC-WL_Einfach.xml",
            "B01_01_Einfach.xml",
            "E05_01_Einfach.xml",
            "E19_01_Rabatte.xml",
        ];
        if !(name.starts_with("ZF260") && profile(&name) == "EXTENDED")
            && !OTHERS.iter().any(|o| name.ends_with(o))
        {
            continue;
        }
        let xml = std::fs::read_to_string(&path).expect("UTF-8");
        for (change, changed) in changes(&xml) {
            names.push(format!("{} {change}", name.rsplit('/').next().unwrap()));
            documents.push((profile(&name), changed.into_bytes()));
        }
    }
    if documents.is_empty() {
        return;
    }
    let part = documents.len().div_ceil(3);
    let verdicts: Vec<_> = std::thread::scope(|s| {
        let runs: Vec<_> = documents
            .chunks(part)
            .enumerate()
            .map(|(i, d)| s.spawn(move || ferd(&format!("ferd-gate-{i}"), d)))
            .collect();
        runs.into_iter()
            .filter_map(|r| r.join().expect("the run ends"))
            .flatten()
            .collect()
    });
    if verdicts.is_empty() {
        return;
    }
    let mut differ = Vec::new();
    let mut seen = BTreeSet::new();
    let mut refused = 0;
    for ((name, (_, xml)), raised) in names.iter().zip(&documents).zip(&verdicts) {
        let rules: Vec<_> = (raised.iter())
            .filter(|r| !r.starts_with(STRUCTURE))
            .collect();
        let ours = receive(xml, &Policy::default());
        refused += usize::from(!rules.is_empty());
        if accepts(&ours) == rules.is_empty() {
            continue;
        }
        let listed = (DIFFERENCES.iter())
            .find(|(part, ferd, _)| name.contains(part) && *ferd == rules.is_empty())
            .map(|(part, ..)| *part)
            .or_else(|| {
                let sums = rules.iter().all(|r| r.starts_with("BR-FXEXT-CO-1"));
                (ON_THE_LIMIT.iter().copied()).find(|n| *n == name && !rules.is_empty() && sums)
            });
        if let Some(part) = listed {
            seen.insert(part);
        } else {
            differ.push(format!("{name}: FeRD {rules:?}, here {:?}", ours.reasons));
        }
    }
    println!("{} documents, {refused} refused by FeRD", documents.len());
    common::assert_page_states(
        "conformance.md",
        &[
            ("| <N> copies with one amount", documents.len()),
            ("| <N> kinds of change differ;", DIFFERENCES.len()),
            ("differ; <N> copies sit on the limit", ON_THE_LIMIT.len()),
        ],
    );
    assert!(differ.is_empty(), "{}", differ.join("\n"));
    assert_eq!(
        seen.len(),
        DIFFERENCES.len() + ON_THE_LIMIT.len(),
        "a listed difference is gone: {seen:?}"
    );
}

/// What [`zugferd::payload`] writes from a proof is valid against `FeRD`'s 2.6
/// schema of its profile, and raises none of its rules.
#[test]
fn what_this_crate_writes_for_a_hybrid_ferd_accepts() {
    let Some(root) = common::require("ferd_gate") else {
        return;
    };
    let mut names = Vec::new();
    let mut documents = Vec::new();
    let mut push = |name: String, inv: Invoice| {
        let mut inv = inv;
        inv.specification_id = Some(EN16931.specification_id.to_owned());
        match Validated::<En16931>::new(inv) {
            Ok(proof) => {
                names.push(name);
                documents.push(("EN16931", zugferd::payload(&proof).xml.into_bytes()));
            }
            Err(e) => assert!(name.contains('/'), "{name}: {e}"),
        }
    };
    for (name, mut inv) in [
        ("maximal", common::maximal()),
        ("credit note", common::maximal_credit_note()),
    ] {
        // BT-7 and BT-8 exclude each other (`BR-CO-03`).
        inv.vat_point_date = None;
        push(name.to_owned(), inv);
    }
    for syntax in [Syntax::Ubl, Syntax::Cii] {
        for (path, text) in common::authority_documents(syntax, "ferd_gate") {
            if let Ok(read) = en16931_formats::read(text.as_bytes()) {
                push(path.display().to_string(), read.invoice);
            }
        }
    }
    assert!(names.len() > 100, "{} payloads", names.len());

    let schema = root
        .join("mustang/validator/src/main/resources/schema/ZF_260/EN16931/Factur-X_EN16931.xsd");
    let dir = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join("ferd-schema");
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).expect("writable");
    let files: Vec<_> = (documents.iter().enumerate())
        .map(|(i, (_, xml))| {
            let file = dir.join(format!("{i:04}.xml"));
            std::fs::write(&file, xml).expect("written");
            file
        })
        .collect();
    match std::process::Command::new("xmllint")
        .args(["--noout", "--schema"])
        .arg(schema)
        .args(&files)
        .output()
    {
        Ok(run) => assert!(
            run.status.success(),
            "{}",
            String::from_utf8_lossy(&run.stderr)
                .lines()
                .filter(|l| !l.ends_with(" validates"))
                .take(20)
                .collect::<Vec<_>>()
                .join("\n")
        ),
        Err(e) => assert!(std::env::var_os(common::REQUIRE).is_none(), "xmllint: {e}"),
    }

    let Some(raised) = ferd("ferd-gate-written", &documents) else {
        return;
    };
    // FeRD's EN 16931 profile has no VAT category B, the Italian split payment,
    // which CEN's code list allows.
    let split_payment =
        |rule: &String| ["FX-SCH-A-000587", "FX-SCH-A-000619"].contains(&rule.as_str());
    let refused: Vec<_> = (names.iter().zip(&raised))
        .filter(|(n, r)| {
            !r.is_empty() && !(n.contains("FT G2G_TD01") && r.iter().all(split_payment))
        })
        .map(|(n, r)| format!("{n}: {r:?}"))
        .collect();
    println!("{} payloads", names.len());
    common::assert_page_states(
        "conformance.md",
        &[("| <N> payloads written by", names.len())],
    );
    assert!(refused.is_empty(), "{}", refused.join("\n"));
}

/// The document as it is, and with one amount, or the subtype or parent of a
/// line, changed at a time.
fn changes(xml: &str) -> Vec<(String, String)> {
    let doc = roxmltree::Document::parse(xml).expect("well-formed");
    let mut out = vec![("unchanged".to_owned(), xml.to_owned())];
    let mut seen = BTreeMap::<String, usize>::new();
    for n in doc.descendants().filter(|n| {
        let local = n.tag_name().name();
        local.ends_with("Amount")
            || matches!(
                local,
                "ParentLineID" | "LineStatusReasonCode" | "CategoryCode"
            )
    }) {
        let path: Vec<_> = (n.ancestors().filter(|a| a.is_element()).take(3))
            .map(|a| a.tag_name().name())
            .collect();
        let path = path.join("<");
        let count = seen.entry(path.clone()).or_default();
        *count += 1;
        let (Some(text), true) = (n.first_child().filter(|t| t.is_text()), *count <= 3) else {
            continue;
        };
        let with = |new: &str| {
            let r = text.range();
            format!("{}{new}{}", &xml[..r.start], &xml[r.end..])
        };
        let old = text.text().unwrap_or("").trim();
        if let Ok(d) = old.parse::<rust_decimal::Decimal>()
            && n.tag_name().name().ends_with("Amount")
        {
            for delta in ["0.01", "-0.07", "1.50"] {
                let new = d + delta.parse::<rust_decimal::Decimal>().unwrap();
                out.push((format!("{path}#{count} {delta}"), with(&new.to_string())));
            }
        } else {
            for new in ["GROUP", "INFORMATION", "Z", "99"] {
                let fits = match n.tag_name().name() {
                    "ParentLineID" => new == "99",
                    "CategoryCode" => new == "Z",
                    _ => new.len() > 2,
                };
                if fits {
                    out.push((format!("{path}#{count} {new}"), with(new)));
                }
            }
        }
        let r = n.range();
        out.push((
            format!("{path}#{count} removed"),
            format!("{}{}", &xml[..r.start], &xml[r.end..]),
        ));
    }
    out
}

/// A breach of each of FeRD's EXTENDED rules on elements the model does not
/// have: the rule, the text to find (its first occurrence) and what replaces it.
const BREACHES: &[(&str, &str, &str)] = &[
    (
        "BR-FXEXT-01",
        "</rsm:ExchangedDocument>",
        "<ram:IncludedNote><ram:SubjectCode>AAI</ram:SubjectCode></ram:IncludedNote></rsm:ExchangedDocument>",
    ),
    (
        "BR-FXEXT-02",
        "</ram:AssociatedDocumentLineDocument>",
        "<ram:IncludedNote><ram:SubjectCode>AAI</ram:SubjectCode></ram:IncludedNote></ram:AssociatedDocumentLineDocument>",
    ),
    (
        "BR-FXEXT-03",
        "</ram:BuyerTradeParty>",
        "<ram:SpecifiedTaxRegistration><ram:ID schemeID=\"FC\">1</ram:ID></ram:SpecifiedTaxRegistration></ram:BuyerTradeParty>",
    ),
    (
        "BR-FXEXT-06",
        "</ram:LineID>",
        "</ram:LineID><ram:ParentLineID>99</ram:ParentLineID>",
    ),
    (
        "BR-FXEXT-13",
        "<ram:NetPriceProductTradePrice>",
        "<ram:GrossPriceProductTradePrice><ram:ChargeAmount>1</ram:ChargeAmount></ram:GrossPriceProductTradePrice>\
         <ram:GrossPriceProductTradePrice><ram:ChargeAmount>1</ram:ChargeAmount></ram:GrossPriceProductTradePrice>\
         <ram:NetPriceProductTradePrice>",
    ),
    (
        "BR-FXEXT-14",
        "<ram:NetPriceProductTradePrice>",
        "<ram:NetPriceProductTradePrice><ram:ChargeAmount>1</ram:ChargeAmount></ram:NetPriceProductTradePrice>\
         <ram:NetPriceProductTradePrice>",
    ),
    ("BR-FXEXT-BR-22", "ram:BilledQuantity", "ram:Billed"),
    (
        "BR-FXEXT-BR-23",
        "<ram:BilledQuantity unitCode=",
        "<ram:BilledQuantity other=",
    ),
    ("BR-FXEXT-BR-24", "ram:LineTotalAmount", "ram:LineTotal"),
    (
        "BR-FXEXT-BR-26",
        "<ram:NetPriceProductTradePrice>",
        "<ram:NetPriceProductTradePrice><ram:TypeCode>AAA</ram:TypeCode>",
    ),
    (
        "BR-FXEXT-BR-38",
        "<ram:SpecifiedTradePaymentTerms>",
        "<ram:SpecifiedTradeAllowanceCharge><ram:ChargeIndicator><udt:Indicator>true\
         </udt:Indicator></ram:ChargeIndicator><ram:ActualAmount>0</ram:ActualAmount><ram:CategoryTradeTax><ram:TypeCode>VAT</ram:TypeCode><ram:CategoryCode>S</ram:CategoryCode><ram:RateApplicablePercent>19</ram:RateApplicablePercent></ram:CategoryTradeTax>\
         </ram:SpecifiedTradeAllowanceCharge><ram:SpecifiedTradePaymentTerms>",
    ),
    (
        "BR-FXEXT-BR-44",
        "<ram:SpecifiedTradeSettlementLineMonetarySummation>",
        "<ram:SpecifiedTradeAllowanceCharge><ram:ChargeIndicator><udt:Indicator>true</udt:Indicator>\
         </ram:ChargeIndicator><ram:ActualAmount>0</ram:ActualAmount></ram:SpecifiedTradeAllowanceCharge>\
         <ram:SpecifiedTradeSettlementLineMonetarySummation>",
    ),
    (
        "BR-FXEXT-BR-54-1",
        "</ram:SpecifiedTradeProduct>",
        "<ram:ApplicableProductCharacteristic><ram:Value>1</ram:Value></ram:ApplicableProductCharacteristic>\
         </ram:SpecifiedTradeProduct>",
    ),
    (
        "BR-FXEXT-BR-54-2",
        "</ram:SpecifiedTradeProduct>",
        "<ram:ApplicableProductCharacteristic><ram:Description>1</ram:Description>\
         </ram:ApplicableProductCharacteristic></ram:SpecifiedTradeProduct>",
    ),
];

/// FeRD's fatal EXTENDED rules this crate does not check, and why. The warnings
/// among them (`-08ini`, `-08rev`, `CO-32`) cannot change a verdict.
const UNCHECKED: &[(&str, &str)] = &[
    (
        "BR-FXEXT-12",
        "a group's amount is its lines': BR-FXEXT-08 holds it to them",
    ),
    (
        "BR-FXEXT-27",
        "the codes of an item attribute, which no term maps",
    ),
    (
        "BR-FXEXT-CII-DT-097a",
        "a time without seconds, where its text asks for them",
    ),
];

#[test]
fn a_breach_of_each_structural_rule_is_ferds() {
    let samples = samples("xml");
    let Some((_, path)) = samples
        .iter()
        .find(|(n, _)| n.ends_with("X11_01_Kostenrechnung.xml"))
    else {
        return;
    };
    let base = std::fs::read_to_string(path).expect("UTF-8");
    let documents: Vec<_> = (BREACHES.iter())
        .map(|(rule, from, to)| {
            assert!(base.contains(from), "{rule}: the sample has no {from}");
            let count = if to.starts_with("ram:") { 2 } else { 1 };
            ("EXTENDED", base.replacen(from, to, count).into_bytes())
        })
        .collect();
    let Some(raised) = ferd("ferd-gate-breaches", &documents) else {
        return;
    };
    for (((rule, ..), (_, xml)), raised) in BREACHES.iter().zip(&documents).zip(&raised) {
        assert!(raised.iter().any(|r| r == rule), "{rule}: FeRD {raised:?}");
        let got = receive(xml, &Policy::default());
        assert!(!accepts(&got), "{rule} is accepted");
        assert!(
            (got.report_declared.schema.entries.iter())
                .chain(&got.report_declared.syntax.entries)
                .any(|e| e.rule.as_deref() == Some(rule)
                    || e.message.contains(&format!("{rule} requires"))),
            "{rule}: {:?}",
            got.reasons
        );
    }
}

/// The elements FeRD's schemas allow several of where D16B allows one are the
/// ones the reader does: in its table for every profile, or for EXTENDED.
#[test]
fn what_ferds_schema_repeats_is_no_duplicate() {
    use en16931_formats::cii::{EXTENDED_MANY, FACTUR_X_MANY, once::ONCE};
    const XS: &str = "http://www.w3.org/2001/XMLSchema";
    let Some(root) = common::require("ferd_gate") else {
        return;
    };
    for profile in ["BASIC", "EN16931", "EXTENDED"] {
        let dir = root
            .join("mustang/validator/src/main/resources/schema/ZF_260")
            .join(profile);
        // The type of each element name, and each type's repeatable children.
        let mut types = BTreeMap::<String, BTreeSet<String>>::new();
        let mut many = BTreeMap::<String, BTreeSet<String>>::new();
        for file in std::fs::read_dir(dir).expect("the schema").flatten() {
            let text = std::fs::read_to_string(file.path()).expect("readable");
            let doc = roxmltree::Document::parse(&text).expect("well-formed");
            for t in doc
                .descendants()
                .filter(|n| n.has_tag_name((XS, "complexType")))
            {
                for e in t.descendants().filter(|n| n.has_tag_name((XS, "element"))) {
                    let (Some(n), Some(ty)) = (e.attribute("name"), e.attribute("type")) else {
                        continue;
                    };
                    let ty = ty.rsplit(':').next().unwrap_or(ty).to_owned();
                    types.entry(n.to_owned()).or_default().insert(ty);
                    if e.attribute("maxOccurs").is_some_and(|m| m != "1") {
                        let of = t.attribute("name").unwrap_or_default().to_owned();
                        many.entry(of).or_default().insert(n.to_owned());
                    }
                }
            }
        }
        let published: BTreeSet<(&str, &str)> = (ONCE.iter())
            .filter(|r| r.0.is_empty())
            .map(|r| (r.2, r.3))
            .filter(|(parent, child)| {
                (types.get(*parent).into_iter().flatten())
                    .any(|t| many.get(t).is_some_and(|m| m.contains(*child)))
            })
            .collect();
        let extended = if profile == "EXTENDED" {
            EXTENDED_MANY
        } else {
            &[]
        };
        let ours: BTreeSet<_> = FACTUR_X_MANY.iter().chain(extended).copied().collect();
        assert_eq!(ours, published, "{profile}");
    }
}

/// Prices with a type and further contacts, which EXTENDED adds, are accepted
/// and reported, not duplicates.
#[test]
fn typed_prices_and_further_contacts_are_accepted() {
    let samples = samples("xml");
    let Some((_, path)) = samples
        .iter()
        .find(|(n, _)| n.ends_with("X11_01_Kostenrechnung.xml"))
    else {
        return;
    };
    let contact =
        "<ram:DefinedTradeContact><ram:PersonName>A</ram:PersonName></ram:DefinedTradeContact>";
    let base = std::fs::read_to_string(path).expect("UTF-8");
    let changed = base
        .replacen(
            "</ram:NetPriceProductTradePrice>",
            "</ram:NetPriceProductTradePrice><ram:NetPriceProductTradePrice><ram:TypeCode>AAA</ram:TypeCode>\
             <ram:ChargeAmount>1</ram:ChargeAmount></ram:NetPriceProductTradePrice>",
            1,
        )
        .replacen(
            "<ram:PostalTradeAddress>",
            &format!("{contact}{contact}<ram:PostalTradeAddress>"),
            1,
        );
    assert_ne!(base, changed);
    let plain = receive(base.as_bytes(), &Policy::default());
    let got = receive(changed.as_bytes(), &Policy::default());
    assert!(accepts(&got), "{:?}", got.reasons);
    assert_eq!(got.invoice.unwrap().lines, plain.invoice.unwrap().lines);
    let text = got.report_declared.to_string();
    assert!(text.contains("CII-SR-455"), "{text}");
    if let Some(raised) = ferd("ferd-gate-prices", &[("EXTENDED", changed.into_bytes())]) {
        assert!(
            raised[0].iter().all(|r| r.starts_with(STRUCTURE)),
            "{raised:?}"
        );
    }
}

/// Every fatal rule of FeRD's EXTENDED is run on the model, read off the
/// document or listed with its reason, and no list names one that is neither.
#[test]
fn every_extended_rule_is_checked_or_listed() {
    let Some(root) = common::require("ferd_gate") else {
        return;
    };
    let text = std::fs::read_to_string(
        root.join("mustang/validator/src/main/resources/schematron/ZF_260/FACTUR-X_EXTENDED.sch"),
    )
    .expect("readable");
    let doc = roxmltree::Document::parse(&text).expect("well-formed");
    let published: BTreeSet<&str> = doc
        .descendants()
        .filter(|n| n.attribute("flag") == Some("fatal"))
        .filter_map(|n| n.attribute("id"))
        .filter(|id| id.starts_with("BR-FXEXT-"))
        .collect();
    let run: BTreeSet<&str> = (en16931::profiles::ZUGFERD_EXTENDED.check_ids())
        .filter(|id| id.starts_with("BR-FXEXT-"))
        .chain(BREACHES.iter().map(|b| b.0))
        .collect();
    let listed: BTreeSet<&str> = UNCHECKED.iter().map(|u| u.0).collect();
    assert!(run.is_disjoint(&listed));
    assert_eq!(
        run.union(&listed).copied().collect::<BTreeSet<_>>(),
        published
    );
}
