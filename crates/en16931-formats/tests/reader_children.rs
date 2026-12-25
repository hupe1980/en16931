#![cfg(all(feature = "ubl", feature = "cii"))]

//! No reader skips an element silently.
//!
//! Every child the schema declares ([`en16931_formats::ubl::order`],
//! [`en16931_formats::cii::order`]) is inserted under every parent the
//! authorities' published documents and the complete fixtures show. Its value
//! must reach the model without pushing out another one, or an entry must name
//! it.

#![allow(
    clippy::disallowed_methods,
    reason = "roxmltree on documents of this repository and its reference corpus"
)]

mod common;

use std::collections::BTreeMap;

use en16931_formats::report::{Entry, Kind};
use en16931_formats::{Syntax, cii, read, ubl, write_unchecked};
use serde_json::Value;

/// `(syntax, path suffix of the child, why it is no loss)`.
const EXCEPTIONS: &[(Syntax, &str, &str)] = &[
    (
        Syntax::Ubl,
        "/UBLVersionID",
        "the version of the syntax, which `Syntax` says",
    ),
    (
        Syntax::Cii,
        "/SpecifiedLogisticsServiceCharge",
        "reported with its amount, which the sweep's empty group lacks",
    ),
];

/// Values no published document holds, by the type the name tells.
const TEXT: &str = "SWEPT";
const DATE: &str = "2031-07-19";
const NUMBER: &str = "7531";
const AMOUNT: &str = "7531.86";

fn children_of(syntax: Syntax, parent: &str) -> Option<&'static [&'static str]> {
    match syntax {
        Syntax::Ubl => ubl::order::children_of(parent),
        _ => cii::order::children_of(parent),
    }
}

/// The element `name` with a value of its type — a group with one in every
/// leaf the table declares — and the values written.
fn filled(syntax: Syntax, name: &str, values: &mut Vec<&'static str>) -> String {
    let mut leaf = |attributes: &str, value: &'static str| {
        values.push(value);
        format!("<{name}{attributes}>{value}</{name}>")
    };
    let ends = |suffixes: &[&str]| suffixes.iter().any(|s| name.ends_with(s));
    match syntax {
        _ if ends(&["Indicator"]) => {
            values.push("true");
            match syntax {
                Syntax::Ubl => format!("<{name}>true</{name}>"),
                _ => format!("<{name}><Indicator>true</Indicator></{name}>"),
            }
        }
        Syntax::Cii if ends(&["DateTime"]) => {
            values.push(DATE);
            let digits = DATE.replace('-', "");
            format!("<{name}><DateTimeString format=\"102\">{digits}</DateTimeString></{name}>")
        }
        Syntax::Cii if ends(&["PointDate"]) => {
            values.push(DATE);
            let digits = DATE.replace('-', "");
            format!("<{name}><DateString format=\"102\">{digits}</DateString></{name}>")
        }
        _ if ends(&["Date"]) => leaf("", DATE),
        _ if ends(&["Amount"]) => leaf(" currencyID=\"EUR\"", AMOUNT),
        _ if ends(&["Quantity"]) => leaf(" unitCode=\"C62\"", NUMBER),
        _ if ends(&["Percent", "Rate", "Numeric"]) => leaf("", NUMBER),
        _ => match children_of(syntax, name) {
            Some(children) => {
                let inner: String = children
                    .iter()
                    .filter(|c| children_of(syntax, c).is_none())
                    .map(|c| filled(syntax, c, values))
                    .collect();
                format!("<{name}>{inner}</{name}>")
            }
            None => leaf("", TEXT),
        },
    }
}

/// The values of a model, each as often as it occurs.
fn leaves(v: &Value, out: &mut BTreeMap<String, usize>) {
    match v {
        Value::Object(m) => m.values().for_each(|v| leaves(v, out)),
        Value::Array(a) => a.iter().for_each(|v| leaves(v, out)),
        Value::Null => {}
        v => {
            let text = v.as_str().map_or_else(|| v.to_string(), str::to_owned);
            *out.entry(text).or_default() += 1;
        }
    }
}

/// One published document with its own reading.
struct Seed {
    origin: String,
    xml: String,
    entries: Vec<Entry>,
    model: BTreeMap<String, usize>,
}

impl Seed {
    fn new(origin: String, xml: String) -> Option<Self> {
        let r = read(xml.as_bytes()).ok()?;
        common::assert_indexed(&origin, &r.entries);
        let mut model = BTreeMap::new();
        leaves(&serde_json::to_value(&r.invoice).ok()?, &mut model);
        Some(Self {
            origin,
            xml,
            entries: r.entries.to_vec(),
            model,
        })
    }

    /// Whether one of `names`' groups is itself reported, which says its children.
    fn reports_a_group_of(&self, names: &[&str]) -> bool {
        self.entries.iter().any(|e| {
            e.kind == Kind::Unmapped
                && names
                    .windows(2)
                    .any(|w| e.path == format!("{}/{}", w[0], w[1]))
        })
    }

    /// Whether `child`, inserted at `at`, is read or said.
    fn answers(&self, syntax: Syntax, at: usize, child: &str) -> bool {
        let mut values = Vec::new();
        let xml = filled(syntax, child, &mut values);
        let mutated = format!("{}{xml}{}", &self.xml[..at], &self.xml[at..]);
        let Ok(r) = read(mutated.as_bytes()) else {
            return true; // Refused outright: said, as `Error`.
        };
        common::assert_indexed(&self.origin, &r.entries);
        let leaf = !xml.contains("><");
        let times = |all: &[Entry], e: &Entry| all.iter().filter(|o| *o == e).count();
        let said = r.entries.iter().any(|e| {
            times(&r.entries, e) > times(&self.entries, e)
                && e.path.split('/').any(|s| s == child)
                // What no term holds is given with its value.
                && (e.kind != Kind::Unmapped || !leaf || e.value.is_some())
        });
        if said {
            return true;
        }
        let mut model = BTreeMap::new();
        leaves(
            &serde_json::to_value(&r.invoice).expect("serialises"),
            &mut model,
        );
        let kept = self
            .model
            .iter()
            .all(|(v, n)| model.get(v).is_some_and(|m| m >= n));
        let count = |m: &BTreeMap<String, usize>, v: &str| m.get(v).copied().unwrap_or(0);
        let arrived = values
            .iter()
            .any(|v| *v == "true" || count(&model, v) > count(&self.model, v));
        kept && arrived && model != self.model
    }
}

/// Each distinct parent (its path from the root), at the smallest document that
/// shows it unreported.
fn parents(syntax: Syntax, seeds: &[Seed]) -> (BTreeMap<String, (usize, usize)>, usize) {
    let mut found: BTreeMap<String, Option<(usize, usize)>> = BTreeMap::new();
    for (s, seed) in seeds.iter().enumerate() {
        let doc = roxmltree::Document::parse(&seed.xml).expect("the reader parsed it");
        for n in doc.descendants().filter(roxmltree::Node::is_element) {
            if children_of(syntax, n.tag_name().name()).is_none()
                || !n.children().any(|c| c.is_element())
            {
                continue;
            }
            let mut names: Vec<&str> = n
                .ancestors()
                .filter(roxmltree::Node::is_element)
                .map(|a| a.tag_name().name())
                .collect();
            names.reverse();
            let slot = found.entry(names.join("/")).or_default();
            if slot.is_none() && !seed.reports_a_group_of(&names) {
                *slot = Some((s, n.range().start));
            }
        }
    }
    let all = found.len();
    let open: BTreeMap<_, _> = found
        .into_iter()
        .filter_map(|(p, at)| Some((p, at?)))
        .collect();
    let reported = all - open.len();
    (open, reported)
}

#[test]
fn every_child_the_schema_declares_is_read_or_said() {
    let mut lines = vec!["children sweep".to_owned()];
    let mut silent: Vec<(Syntax, String)> = Vec::new();
    let mut total = 0;
    for (syntax, label) in [(Syntax::Ubl, "UBL"), (Syntax::Cii, "CII")] {
        let mut seeds: Vec<Seed> = [common::maximal(), common::maximal_credit_note()]
            .iter()
            .map(|inv| write_unchecked(inv, syntax).expect("writable").xml)
            .map(|xml| Seed::new(format!("{label} fixture"), xml).expect("readable"))
            .collect();
        let mut published = common::authority_documents(syntax, "reader_children");
        if published.is_empty() {
            return;
        }
        // Not the bulk samples: a megabyte of the same lines.
        published.retain(|(_, xml)| xml.len() < 300_000);
        published.sort_by_key(|(_, xml)| xml.len());
        seeds.extend(
            published
                .into_iter()
                .filter_map(|(path, xml)| Seed::new(path.display().to_string(), xml)),
        );
        let (parents, reported) = parents(syntax, &seeds);
        let mut cases = 0;
        for (path, (seed, start)) in &parents {
            let seed = &seeds[*seed];
            let doc = roxmltree::Document::parse(&seed.xml).expect("parsed before");
            let parent = doc
                .descendants()
                .find(|n| n.is_element() && n.range().start == *start)
                .expect("found before");
            let declared = children_of(syntax, parent.tag_name().name()).expect("checked");
            let place = |n: &roxmltree::Node<'_, '_>| {
                declared.iter().position(|d| *d == n.tag_name().name())
            };
            for (i, child) in declared.iter().enumerate() {
                let mut kids = parent.children().filter(roxmltree::Node::is_element);
                let at = kids
                    .clone()
                    .find(|k| place(k).is_some_and(|p| p > i))
                    .map(|k| k.range().start)
                    .or_else(|| kids.next_back().map(|k| k.range().end))
                    .expect("a parent of something");
                cases += 1;
                if !seed.answers(syntax, at, child) {
                    silent.push((syntax, format!("{path}/{child}")));
                }
            }
        }
        lines.push(format!(
            "  {:<22}{cases:>5}  (under {} parents; {reported} more reported whole)",
            format!("{label}:"),
            parents.len()
        ));
        total += cases;
    }
    let excuse = |(syntax, path): &(Syntax, String)| {
        EXCEPTIONS
            .iter()
            .position(|(s, p, _)| s == syntax && path.ends_with(p))
    };
    let unexcused: Vec<String> = silent
        .iter()
        .filter(|c| excuse(c).is_none())
        .map(|(s, p)| format!("{s} {p}"))
        .collect();
    let stale: Vec<_> = EXCEPTIONS
        .iter()
        .enumerate()
        .filter(|(i, _)| !silent.iter().any(|c| excuse(c) == Some(*i)))
        .collect();
    lines.push(format!("  {:<22}{total:>5}", "cases:"));
    lines.push(format!(
        "  {:<22}{:>5}  (each with its reason)",
        "excused:",
        silent.len() - unexcused.len()
    ));
    lines.push(format!("  {:<22}{:>5}", "silent:", unexcused.len()));
    let summary = lines.join("\n");
    println!("{summary}");
    assert!(
        unexcused.is_empty(),
        "{} element(s) a reader skips silently:\n  {}",
        unexcused.len(),
        unexcused.join("\n  ")
    );
    assert!(
        stale.is_empty(),
        "exceptions nothing needs any more: {stale:?}"
    );
    common::assert_page_pastes("conformance.md", &summary);
}

/// `xml` with `attribute` on the first element whose start tag is `<{element}`.
fn with_attribute(xml: &str, element: &str, attribute: &str) -> String {
    let at = xml.find(&format!("<{element}")).expect("in the fixture") + element.len() + 1;
    format!("{} {attribute}{}", &xml[..at], &xml[at..])
}

/// An attribute no term holds is said with its value and is no breach: CEN
/// publishes its attribute rules as warnings.
#[test]
fn an_attribute_no_term_holds_is_said() {
    use en16931_formats::{Loss, Policy, convert, receive};

    for (syntax, element, attribute, kind, path) in [
        // EN 16931 has a scheme version for BT-158 alone.
        (
            Syntax::Ubl,
            "cbc:EndpointID",
            "schemeVersionID",
            Kind::Unmapped,
            "Party/EndpointID/@schemeVersionID",
        ),
        (
            Syntax::Cii,
            "ram:URIID",
            "schemeVersionID",
            Kind::Unmapped,
            "URIUniversalCommunication/URIID/@schemeVersionID",
        ),
        // BT-155, BT-156 and BT-84 have no scheme.
        (
            Syntax::Cii,
            "ram:BuyerAssignedID",
            "schemeID",
            Kind::Unmapped,
            "SpecifiedTradeProduct/BuyerAssignedID/@schemeID",
        ),
        (
            Syntax::Cii,
            "ram:IBANID",
            "schemeID",
            Kind::Unmapped,
            "PayeePartyCreditorFinancialAccount/IBANID/@schemeID",
        ),
        (
            Syntax::Ubl,
            "cac:PayeeFinancialAccount>\n      <cbc:ID",
            "schemeID",
            Kind::Unmapped,
            "PayeeFinancialAccount/ID/@schemeID",
        ),
        (
            Syntax::Ubl,
            "cbc:DocumentCurrencyCode",
            "listURI",
            Kind::Prohibited,
            "/DocumentCurrencyCode/@listURI",
        ),
    ] {
        let seed = write_unchecked(&common::maximal(), syntax)
            .expect("writable")
            .xml;
        let xml = with_attribute(&seed, element, &format!("{attribute}=\"{TEXT}\""));
        let r = read(xml.as_bytes()).expect("readable");
        let [e] = &r.entries[..] else {
            panic!("{syntax} {element}: one entry expected: {:?}", r.entries);
        };
        assert_eq!(e.kind, kind, "{e}");
        assert!(e.path.ends_with(path), "{e}");
        assert_eq!(e.value.as_deref(), Some(TEXT), "{e}");
        let unchanged = read(seed.as_bytes()).expect("readable");
        assert_eq!(r.invoice, unchanged.invoice, "{e}");
        let reasons = |xml: &str| receive(xml.as_bytes(), &Policy::default()).reasons;
        assert_eq!(reasons(&xml), reasons(&seed), "{e}: no reason to reject");
        // The value is lost in a conversion, which says so.
        let other = if syntax == Syntax::Ubl {
            Syntax::Cii
        } else {
            Syntax::Ubl
        };
        assert!(convert(xml.as_bytes(), other, Loss::Refuse).is_err(), "{e}");
        assert!(convert(seed.as_bytes(), other, Loss::Refuse).is_ok());
    }
}

/// CEN's rule warns of the document, so a thousand elements are one entry.
#[test]
fn a_forbidden_attribute_is_reported_once_a_rule() {
    let seed = write_unchecked(&common::maximal(), Syntax::Ubl)
        .expect("writable")
        .xml;
    let xml = seed.replace(
        "<cbc:InvoicedQuantity ",
        "<cbc:InvoicedQuantity unitCodeListID=\"6\" ",
    );
    assert!(xml.matches("unitCodeListID").count() > 1);
    let r = read(xml.as_bytes()).expect("readable");
    let [e] = &r.entries[..] else {
        panic!("one entry expected: {:?}", r.entries);
    };
    assert_eq!(e.rule.as_deref(), Some("UBL-CR-663"), "{e}");
}
