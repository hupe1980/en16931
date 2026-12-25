#![cfg(all(feature = "ubl", feature = "cii"))]

//! No reader skips an element silently.
//!
//! Every child the schema declares ([`en16931_formats::ubl::order`],
//! [`en16931_formats::cii::order`]) is inserted under every parent the
//! authorities' published documents and the complete fixtures show: once and
//! twice, a group with all its leaves and with each alone. Every value written
//! must be in the model or in an entry for it or its group, and none that was
//! there may go missing.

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
    (
        Syntax::Cii,
        "/SpecifiedFinancialAdjustment",
        "a group in EXTENDED, where the sweep writes text",
    ),
    (
        Syntax::Cii,
        "/LineStatusReasonCode",
        "makes the line a grouping line, whose entries name the groups it has no place for",
    ),
    (
        Syntax::Cii,
        "/NetPriceProductTradePrice/TypeCode",
        "makes the price a further one, reported by its amount and quantity without the unit",
    ),
];

const EXTENDED: &str = "urn:cen.eu:en16931:2017#conformant#urn:factur-x.eu:1p0:extended";

/// Text no published document holds.
const TEXT: &str = "SWEPT";

fn children_of(syntax: Syntax, parent: &str) -> Option<&'static [&'static str]> {
    match syntax {
        Syntax::Ubl => ubl::order::children_of(parent),
        _ => cii::order::children_of(parent),
    }
}

/// A value written, and the end of its element's path.
struct Leaf {
    tail: String,
    value: String,
}

/// Writes elements whose every leaf has a value of its own, which no published
/// document holds.
struct Filler {
    syntax: Syntax,
    leaves: Vec<Leaf>,
}

impl Filler {
    /// The leaf `name` under `parent`, with a value of the type its name tells.
    fn leaf(&mut self, parent: &str, name: &str) -> String {
        let n = self.leaves.len();
        let ends = |suffixes: &[&str]| suffixes.iter().any(|s| name.ends_with(s));
        let date = format!("2031-{:02}-{:02}", n / 28 + 1, n % 28 + 1);
        let digits = date.replace('-', "");
        let (value, xml) = match self.syntax {
            Syntax::Ubl if ends(&["Indicator"]) => ("true".into(), "<@>true</@>".into()),
            Syntax::Cii if ends(&["Indicator"]) => {
                let xml = "<@><Indicator>true</Indicator></@>".into();
                ("true".into(), xml)
            }
            Syntax::Cii if ends(&["DateTime"]) => (
                date,
                format!("<@><DateTimeString format=\"102\">{digits}</DateTimeString></@>"),
            ),
            Syntax::Cii if ends(&["PointDate"]) => (
                date,
                format!("<@><DateString format=\"102\">{digits}</DateString></@>"),
            ),
            _ if ends(&["Date"]) => (date.clone(), format!("<@>{date}</@>")),
            _ if ends(&["Amount"]) => {
                let value = format!("{}.86", 7001 + n);
                let xml = match self.syntax {
                    Syntax::Ubl => format!("<@ currencyID=\"EUR\">{value}</@>"),
                    _ => format!("<@>{value}</@>"),
                };
                (value, xml)
            }
            _ if ends(&["Quantity"]) => {
                let value = (7001 + n).to_string();
                let xml = format!("<@ unitCode=\"C62\">{value}</@>");
                (value, xml)
            }
            _ if ends(&["Percent", "Rate", "Numeric"]) => {
                let value = (7001 + n).to_string();
                (value.clone(), format!("<@>{value}</@>"))
            }
            _ => {
                let value = format!("{TEXT}-{n}");
                (value.clone(), format!("<@>{value}</@>"))
            }
        };
        self.leaves.push(Leaf {
            tail: format!("{parent}/{name}"),
            value,
        });
        xml.replace('@', name)
    }

    /// `child` under `parent`: a leaf, or a group of `leaves`.
    fn element(&mut self, parent: &str, child: &str, leaves: Option<&[&str]>) -> String {
        match leaves {
            Some(leaves) => {
                let inner: String = leaves.iter().map(|l| self.leaf(child, l)).collect();
                format!("<{child}>{inner}</{child}>")
            }
            None => self.leaf(parent, child),
        }
    }
}

/// Whether the schema gives `name` a value and no children.
fn is_leaf(syntax: Syntax, name: &str) -> bool {
    children_of(syntax, name).is_none()
        || ["Indicator", "DateTime", "PointDate"]
            .iter()
            .any(|s| name.ends_with(s))
}

/// The values of a model, each as often as it occurs.
fn leaves_of(v: &Value, out: &mut BTreeMap<String, usize>) {
    match v {
        Value::Object(m) => m.values().for_each(|v| leaves_of(v, out)),
        Value::Array(a) => a.iter().for_each(|v| leaves_of(v, out)),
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
        leaves_of(&serde_json::to_value(&r.invoice).ok()?, &mut model);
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

    /// What becomes of `times` occurrences of `parent`'s `child`, a group of
    /// `leaves`, inserted at `at`.
    fn insert(
        &self,
        syntax: Syntax,
        at: usize,
        (parent, child): (&str, &str),
        leaves: Option<&[&str]>,
        times: usize,
    ) -> Vec<String> {
        let mut filler = Filler {
            syntax,
            leaves: Vec::new(),
        };
        let xml: String = (0..times)
            .map(|_| filler.element(parent, child, leaves))
            .collect();
        let mutated = format!("{}{xml}{}", &self.xml[..at], &self.xml[at..]);
        let Ok(r) = read(mutated.as_bytes()) else {
            return Vec::new(); // Refused outright: said, as `Error`.
        };
        common::assert_indexed(&self.origin, &r.entries);
        let occurs = |all: &[Entry], e: &Entry| all.iter().filter(|o| *o == e).count();
        let new: Vec<&Entry> = (r.entries.iter())
            .filter(|e| occurs(&r.entries, e) > occurs(&self.entries, e))
            .collect();
        // A group reported says its leaves. What is not mapped is one entry a
        // path, everything else one an occurrence, the last ones.
        let group = format!("/{child}");
        let whole: usize = (new.iter())
            .filter(|e| leaves.is_some() && e.path.ends_with(&group))
            .filter(|e| matches!(e.kind, Kind::Unmapped | Kind::Duplicate | Kind::Repeated))
            .map(|e| {
                if e.message.ends_with(" times)") {
                    times
                } else {
                    1
                }
            })
            .sum();
        let said = |v: &str| new.iter().any(|e| e.value.as_deref() == Some(v));
        let named = |tail: &str| {
            new.iter().any(|e| {
                // An attribute's entry says nothing of its element's value.
                !e.path.contains('@')
                    && format!("/{}/", e.path).contains(&format!("/{tail}/"))
                    // What no term holds is given with its value.
                    && (e.kind != Kind::Unmapped || e.value.is_some())
            })
        };
        let mut model = BTreeMap::new();
        leaves_of(
            &serde_json::to_value(&r.invoice).expect("serialises"),
            &mut model,
        );
        let count = |m: &BTreeMap<String, usize>, v: &str| m.get(v).copied().unwrap_or(0);
        let per_occurrence = filler.leaves.len() / times;
        let mut lost: Vec<String> = (filler.leaves.iter().enumerate())
            .filter(|(i, l)| {
                let read = match l.value.as_str() {
                    // The one flag a reader follows and does not keep.
                    "true" => l.tail.ends_with("/ChargeIndicator"),
                    v => count(&model, v) > count(&self.model, v),
                };
                !(read || said(&l.value) || named(&l.tail) || *i / per_occurrence + whole >= times)
            })
            .map(|(_, l)| format!("{} = {}", l.tail, l.value))
            .collect();
        lost.extend(
            (self.model.iter())
                .filter(|(v, n)| count(&model, v) < **n && !said(v))
                .map(|(v, _)| format!("pushed out: {v}")),
        );
        lost
    }

    /// How many ways `child` was inserted at `at`, and what was lost: once and
    /// twice, and a group also with each leaf alone.
    fn insert_all(
        &self,
        syntax: Syntax,
        at: usize,
        (parent, child): (&str, &str),
    ) -> (usize, Vec<String>) {
        let group = (!is_leaf(syntax, child)).then(|| {
            let mut all = children_of(syntax, child).expect("a group").to_vec();
            all.retain(|c| is_leaf(syntax, c));
            all
        });
        let mut ways = vec![(group.clone(), 1), (group.clone(), 2)];
        ways.extend(group.into_iter().flatten().map(|l| (Some(vec![l]), 2)));
        let mut lost = Vec::new();
        for (leaves, times) in &ways {
            lost.extend(self.insert(syntax, at, (parent, child), leaves.as_deref(), *times));
        }
        lost.sort();
        lost.dedup();
        (ways.len(), lost)
    }
}

/// `f` of each item, in order, on every core.
fn in_parallel<T: Sync, R: Send>(items: &[T], f: impl Fn(&T) -> R + Sync) -> Vec<R> {
    let threads = std::thread::available_parallelism().map_or(1, usize::from);
    let share = items.len().div_ceil(threads).max(1);
    std::thread::scope(|s| {
        let running: Vec<_> = (0..threads)
            .map(|t| {
                let f = &f;
                // Every nth, so that a large document's cases are spread.
                s.spawn(move || items.iter().skip(t).step_by(threads).map(f).collect())
            })
            .collect();
        let mut parts: Vec<std::vec::IntoIter<R>> = (running.into_iter())
            .map(|h| h.join().expect("no panic"))
            .map(Vec::into_iter)
            .collect();
        (0..share * threads)
            .filter_map(|i| parts[i % threads].next())
            .collect()
    })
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
    let mut silent: Vec<(Syntax, String, Vec<String>)> = Vec::new();
    let mut total = 0;
    // EXTENDED again on its own: its readers take a further price, for one, and a
    // core document showing the same parent would stand in for it.
    for (syntax, label, extended) in [
        (Syntax::Ubl, "UBL", false),
        (Syntax::Cii, "CII", false),
        (Syntax::Cii, "CII, EXTENDED", true),
    ] {
        let mut seeds: Vec<Seed> = [common::maximal(), common::maximal_credit_note()]
            .into_iter()
            .map(|mut inv| {
                if extended {
                    inv.specification_id = Some(EXTENDED.to_owned());
                }
                write_unchecked(&inv, syntax).expect("writable").xml
            })
            .map(|xml| Seed::new(format!("{label} fixture"), xml).expect("readable"))
            .collect();
        let mut published = common::authority_documents(syntax, "reader_children");
        if published.is_empty() {
            return;
        }
        // Not the bulk samples: a megabyte of the same lines.
        published.retain(|(_, xml)| !extended && xml.len() < 300_000);
        published.sort_by_key(|(_, xml)| xml.len());
        seeds.extend(
            published
                .into_iter()
                .filter_map(|(path, xml)| Seed::new(path.display().to_string(), xml)),
        );
        let (parents, reported) = parents(syntax, &seeds);
        let mut places = Vec::new();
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
                places.push((format!("{path}/{child}"), seed, at));
            }
        }
        let results = in_parallel(&places, |(path, seed, at)| {
            let mut names = path.rsplit('/');
            let (child, parent) = (names.next().unwrap(), names.next().unwrap());
            seed.insert_all(syntax, *at, (parent, child))
        });
        let mut cases = 0;
        for ((path, ..), (ways, lost)) in places.into_iter().zip(results) {
            cases += ways;
            if !lost.is_empty() {
                silent.push((syntax, path, lost));
            }
        }
        lines.push(format!(
            "  {:<22}{cases:>5}  (under {} parents; {reported} more reported whole)",
            format!("{label}:"),
            parents.len()
        ));
        total += cases;
    }
    let excuse = |(syntax, path, _): &(Syntax, String, Vec<String>)| {
        EXCEPTIONS
            .iter()
            .position(|(s, p, _)| s == syntax && path.ends_with(p))
    };
    let unexcused: Vec<String> = silent
        .iter()
        .filter(|c| excuse(c).is_none())
        .map(|(s, p, lost)| format!("{s} {p}: {}", lost.join(", ")))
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
