#![cfg(all(feature = "ubl", feature = "cii"))]

//! A writer never leaves a term out silently.
//!
//! Every optional field of the complete invoice and credit note is emptied in
//! turn, and every group hollowed. Many terms ride on another in a syntax (BT-111
//! on BT-6, BT-85 on BT-84), so what is left must come back from the document,
//! or an entry must say what did not.

mod common;

use en16931::Invoice;
use en16931::invoice::{DirectDebit, PaymentCard};
use en16931_formats::report::Entry;
use en16931_formats::{Syntax, read, write_unchecked};
use serde_json::Value;

/// Each party's BT-29 sorted: CII's `ram:GlobalID` / `ram:ID` split changes the
/// order, which EN 16931 gives no meaning.
fn canonical(mut inv: Invoice) -> Invoice {
    for party in [&mut inv.seller, &mut inv.buyer] {
        party.identifiers.sort();
    }
    inv
}

/// `inv` without its empty groups, which hold no term to lose.
fn terms(inv: Invoice) -> Value {
    fn prune(v: &mut Value) -> bool {
        match v {
            Value::Object(m) => {
                m.retain(|_, v| prune(v));
                !m.is_empty()
            }
            Value::Array(a) => {
                a.retain_mut(prune);
                !a.is_empty()
            }
            v => !v.is_null(),
        }
    }
    let mut v = serde_json::to_value(canonical(inv)).expect("the model serialises");
    prune(&mut v);
    v
}

/// Every pointer to a value below `at` that is an object, an array or set.
fn pointers(v: &Value, at: &str, out: &mut Vec<String>) {
    match v {
        Value::Object(m) => {
            for (k, v) in m {
                let here = format!("{at}/{k}");
                pointers(v, &here, out);
                out.push(here);
            }
        }
        Value::Array(a) => {
            for (i, v) in a.iter().enumerate() {
                let here = format!("{at}/{i}");
                pointers(v, &here, out);
                out.push(here);
            }
        }
        _ => {}
    }
}

/// `v` with every optional field set to null and every list emptied.
fn hollow(whole: &mut Value, at: &str) {
    let mut below = Vec::new();
    pointers(
        whole.pointer(at).expect("a path of this value"),
        at,
        &mut below,
    );
    for p in below {
        empty(whole, &p);
    }
}

/// The value at `at` nulled, or emptied when it is a list — if the model has a
/// form for that.
fn empty(whole: &mut Value, at: &str) -> bool {
    let Some(slot) = whole.pointer_mut(at) else {
        return false;
    };
    let with = if slot.is_array() {
        Value::Array(vec![])
    } else {
        Value::Null
    };
    if *slot == with {
        return false;
    }
    let before = std::mem::replace(slot, with);
    if serde_json::from_value::<Invoice>(whole.clone()).is_ok() {
        return true;
    }
    *whole.pointer_mut(at).expect("just written") = before;
    false
}

/// What became of a term the case leaves without company.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Outcome {
    /// The document gives the case back.
    Carried,
    /// It does not, and an entry says so that the whole fixture has not.
    Reported,
    /// The schema has no form for it; the refusal names what it wants.
    Refused,
    Silent,
}

fn outcome(case: Value, syntax: Syntax, known: &[Entry], origin: &str) -> Outcome {
    let inv: Invoice = serde_json::from_value(case).expect("checked");
    let Ok(written) = write_unchecked(&inv, syntax) else {
        return Outcome::Refused;
    };
    common::assert_indexed(origin, &written.entries);
    let back = read(written.xml.as_bytes()).expect("the writer's own document");
    common::assert_indexed(origin, &back.entries);
    if terms(back.invoice) == terms(inv) {
        Outcome::Carried
    } else if written.entries.iter().any(|e| !known.contains(e)) {
        Outcome::Reported
    } else {
        Outcome::Silent
    }
}

#[test]
fn no_term_is_left_out_without_an_entry() {
    let mut fixtures = vec![
        ("invoice", common::maximal()),
        ("credit note", common::maximal_credit_note()),
    ];
    for (_, inv) in &mut fixtures {
        // The fixture pays by credit transfer; the card and the mandate have terms
        // of their own.
        let payment = inv.payment.as_mut().expect("the fixture pays");
        payment.card = Some(PaymentCard {
            primary_account_number: Some("1234".into()),
            holder_name: Some("Holder".into()),
        });
        payment.direct_debit = Some(DirectDebit {
            mandate_reference: Some("MANDATE-1".into()),
            creditor_identifier: Some("DE98ZZZ09999999999".into()),
            debited_account: Some("DE75512108001245126199".into()),
        });
    }
    let mut outcomes: Vec<(Outcome, String)> = Vec::new();
    for (doc, inv) in &fixtures {
        let whole = serde_json::to_value(inv).expect("the model serialises");
        let mut at = Vec::new();
        pointers(&whole, "", &mut at);
        for syntax in [Syntax::Ubl, Syntax::Cii] {
            let base = write_unchecked(inv, syntax).expect("the fixture is writable");
            assert_eq!(
                canonical(read(base.xml.as_bytes()).expect("readable").invoice),
                canonical(inv.clone()),
                "{syntax} {doc}: the whole fixture round-trips"
            );
            for p in &at {
                let mut nulled = whole.clone();
                let mut hollowed = whole.clone();
                hollow(&mut hollowed, p);
                let nulled = empty(&mut nulled, p).then_some(nulled);
                for (what, case) in [
                    ("without", nulled),
                    ("hollow", (hollowed != whole).then_some(hollowed)),
                ] {
                    let Some(case) = case else { continue };
                    let origin = format!("{syntax} {doc} {what} {p}");
                    outcomes.push((outcome(case, syntax, &base.entries, &origin), origin));
                }
            }
        }
    }
    let count = |o: Outcome| outcomes.iter().filter(|(got, _)| *got == o).count();
    let summary = [
        ("cases:", outcomes.len()),
        ("carried:", count(Outcome::Carried)),
        ("reported:", count(Outcome::Reported)),
        ("refused:", count(Outcome::Refused)),
        ("silent:", count(Outcome::Silent)),
    ]
    .iter()
    .fold("writer sweep".to_owned(), |s, (label, n)| {
        format!("{s}\n  {label:<22}{n:>5}")
    });
    println!("{summary}");
    let silent: Vec<&str> = outcomes
        .iter()
        .filter(|(o, _)| *o == Outcome::Silent)
        .map(|(_, origin)| origin.as_str())
        .collect();
    assert!(
        silent.is_empty(),
        "a writer left something out and said nothing:\n  {}",
        silent.join("\n  ")
    );
    common::assert_page_pastes("conformance.md", &summary);
}

/// The terms that hang on another one, by name.
#[test]
fn a_term_without_the_one_that_carries_it_is_dropped_by_name() {
    let dropped = |change: fn(&mut Invoice), syntax| -> Vec<(String, Option<String>)> {
        let mut inv = common::maximal();
        change(&mut inv);
        let known = write_unchecked(&common::maximal(), syntax)
            .expect("writable")
            .entries;
        write_unchecked(&inv, syntax)
            .expect("writable")
            .entries
            .into_iter()
            .filter(|e| !known.contains(e))
            .map(|e| {
                assert_eq!(e.kind, en16931_formats::report::Kind::Dropped, "{e}");
                (e.term.clone().unwrap_or_default(), e.value.clone())
            })
            .collect()
    };
    let one = |term: &str, value: &str| vec![(term.to_owned(), Some(value.to_owned()))];
    for syntax in [Syntax::Ubl, Syntax::Cii] {
        assert_eq!(
            dropped(|i| i.vat_accounting_currency = None, syntax),
            one("BG-22/BT-111", "1200.00")
        );
        // Where BT-6 is BT-5, one element is both totals.
        assert_eq!(
            dropped(|i| i.vat_accounting_currency = i.currency.clone(), syntax),
            one("BG-22/BT-111", "1200.00")
        );
        let mut same = common::maximal();
        same.vat_accounting_currency = same.currency.clone();
        same.totals.vat_total_accounting = same.totals.vat_total;
        let out = write_unchecked(&same, syntax).expect("writable");
        let back = read(out.xml.as_bytes()).expect("readable");
        assert_eq!(back.invoice.totals, same.totals, "{syntax}");
        assert!(
            back.entries
                .iter()
                .all(|e| e.level() != en16931::Severity::Fatal),
            "{syntax}: {:?}",
            back.entries
        );
        assert_eq!(
            dropped(|i| i.lines[1].price.base_quantity = None, syntax),
            one("BG-25[1]/BT-150", "C62")
        );
    }
    let no_code: fn(&mut Invoice) = |i| i.payment.as_mut().expect("BG-16").means_code = None;
    assert_eq!(
        dropped(no_code, Syntax::Ubl),
        one("BT-82", "SEPA credit transfer")
    );
    let no_account: fn(&mut Invoice) =
        |i| i.payment.as_mut().expect("BG-16").credit_transfers[0].account_identifier = None;
    assert_eq!(
        dropped(no_account, Syntax::Cii),
        one("BG-17[0]/BT-85", "Seller GmbH")
    );
}

/// Where BT-6 is BT-5 and UBL gets BT-110 as the sum of BT-117, that element is
/// BT-111 too: the same amount is not written twice, another is dropped by name.
#[test]
fn a_derived_vat_total_is_the_accounting_one_in_the_same_currency() {
    use en16931_formats::report::Kind;

    let mut inv = common::maximal();
    inv.vat_accounting_currency = inv.currency.clone();
    inv.totals.vat_total = None;
    let sum = en16931::InvoiceAmount::checked_sum(inv.vat_breakdown.iter().map(|b| b.tax_amount))
        .expect("a sum");
    for (accounting, dropped) in [
        (sum, None),
        (
            en16931::InvoiceAmount::parse("1200.00").expect("an amount"),
            Some("1200.00"),
        ),
    ] {
        inv.totals.vat_total_accounting = Some(accounting);
        let out = write_unchecked(&inv, Syntax::Ubl).expect("writable");
        let entry = out.entries.iter().find(|e| e.kind == Kind::Dropped);
        assert_eq!(
            entry.map(|e| (e.term.as_deref(), e.value.as_deref())),
            dropped.map(|v| (Some("BG-22/BT-111"), Some(v))),
        );
        let back = read(out.xml.as_bytes()).expect("readable");
        assert_eq!(
            back.entries_of(Kind::Duplicate).count(),
            0,
            "{:?}",
            back.entries
        );
        assert_eq!(back.invoice.totals.vat_total, Some(sum));
    }
}

/// EN 16931 has a scheme version for BT-158 alone: on any other identifier
/// neither writer emits it, and both say so.
#[test]
fn a_scheme_version_outside_bt_158_is_dropped_by_name() {
    let mut inv = common::maximal();
    let versioned = |i: &en16931::Identifier| i.clone().with_scheme_version("7");
    let seller = &mut inv.seller;
    seller.electronic_address = seller.electronic_address.as_ref().map(versioned);
    seller.identifiers[1] = versioned(&seller.identifiers[1]);
    seller.legal_registration = seller.legal_registration.as_ref().map(versioned);
    let buyer = &mut inv.buyer;
    buyer.electronic_address = buyer.electronic_address.as_ref().map(versioned);
    buyer.identifiers[0] = versioned(&buyer.identifiers[0]);
    buyer.legal_registration = buyer.legal_registration.as_ref().map(versioned);
    let payee = inv.payee.as_mut().expect("BG-10");
    payee.identifier = payee.identifier.as_ref().map(versioned);
    payee.legal_registration = payee.legal_registration.as_ref().map(versioned);
    let delivery = inv.delivery.as_mut().expect("BG-13");
    delivery.location = delivery.location.as_ref().map(versioned);
    inv.object_identifier = inv.object_identifier.as_ref().map(versioned);
    let line = &mut inv.lines[1];
    line.object_identifier = line.object_identifier.as_ref().map(versioned);
    line.item.standard_identifier = line.item.standard_identifier.as_ref().map(versioned);
    // The one place there is.
    line.item.classification_identifiers[0] = versioned(&line.item.classification_identifiers[0]);

    for syntax in [Syntax::Ubl, Syntax::Cii] {
        let out = write_unchecked(&inv, syntax).expect("writable");
        assert!(
            !out.xml.contains("schemeVersionID"),
            "{syntax}: {}",
            out.xml
        );
        assert_eq!(
            out.xml.matches("listVersionID=\"7\"").count(),
            1,
            "{syntax}"
        );
        let mut terms: Vec<&str> = out
            .entries
            .iter()
            .filter(|e| e.value.as_deref() == Some("7"))
            .filter_map(|e| e.term.as_deref())
            .collect();
        terms.sort_unstable();
        assert_eq!(
            terms,
            [
                "BG-25[1]/BT-128",
                "BG-25[1]/BT-157",
                "BT-18",
                "BT-29",
                "BT-30",
                "BT-34",
                "BT-46",
                "BT-47",
                "BT-49",
                "BT-60",
                "BT-61",
                "BT-71",
            ],
            "{syntax}"
        );
    }
}
