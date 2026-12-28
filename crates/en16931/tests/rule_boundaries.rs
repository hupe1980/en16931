//! Rule branches the corpus fixtures do not reach, pinned so a mutant of the
//! rule (a dropped arm, `||` for `&&`, a lost `!`) fails.

use en16931::invoice::{Code, VatBreakdown};
use en16931::{Invoice, InvoiceAmount, Percentage, profiles, validate};

fn base() -> Invoice {
    en16931::examples::for_profile(&profiles::EN16931).expect("a shipped example")
}

fn paths(inv: &Invoice, rule: &str) -> Vec<String> {
    validate(inv)
        .findings()
        .iter()
        .filter(|f| f.rule.as_str() == rule)
        .map(|f| f.path.to_string())
        .collect()
}

fn hints(inv: &Invoice, rule: &str) -> Vec<String> {
    validate(inv)
        .findings()
        .iter()
        .filter(|f| f.rule.as_str() == rule)
        .map(|f| f.hint.clone().unwrap_or_default())
        .collect()
}

fn categorise(inv: &mut Invoice, category: &str) {
    for l in &mut inv.lines {
        l.vat.category = Code::new(category);
        l.vat.rate = Some(Percentage::ZERO);
    }
}

/// Export (`G`) needs the seller's **VAT** identifier (`BR-G-02`): a tax
/// registration (BT-32) is enough for the other categories, not for this one.
#[test]
fn export_needs_the_sellers_vat_identifier_not_a_tax_registration() {
    let mut inv = base();
    categorise(&mut inv, "G");
    inv.seller.vat_identifier = None;
    inv.seller.tax_registration = Some("201/113/40209".to_owned());
    inv.tax_representative = None;
    assert!(!paths(&inv, "BR-G-02").is_empty());
}

/// Split payment is a domestic Italian invoice: **either** party abroad is
/// enough to break `BR-B-01`.
#[test]
fn split_payment_with_one_party_abroad_breaks_br_b_01() {
    let mut inv = base();
    categorise(&mut inv, "B");
    inv.seller.address.country = Some(Code::new("IT"));
    inv.buyer.address.country = Some(Code::new("FR"));
    assert!(!paths(&inv, "BR-B-01").is_empty());
}

/// `BR-O-11` reports the breakdowns that are **not** `O`, at their index.
#[test]
fn br_o_11_points_at_the_other_breakdown() {
    let mut inv = base();
    let other = inv.vat_breakdown[0].clone();
    inv.vat_breakdown = vec![
        VatBreakdown {
            taxable_amount: InvoiceAmount::ZERO,
            tax_amount: InvoiceAmount::ZERO,
            category: Code::new("O"),
            rate: None,
            exemption_reason: Some("Not subject to VAT".to_owned()),
            exemption_reason_code: None,
        },
        other,
    ];
    let at = paths(&inv, "BR-O-11");
    assert_eq!(at.len(), 1, "{at:?}");
    assert!(at[0].starts_with("BG-23[1]"), "{at:?}");
}

/// Two exempt lines whose sum exceeds an `InvoiceAmount`, with every total at
/// zero: the sums are exact, so `BR-CO-10` and `BR-E-08` fail instead of
/// skipping on overflow.
#[test]
fn a_sum_beyond_an_invoice_amount_fails_its_total_rules() {
    let mut inv = base();
    categorise(&mut inv, "E");
    let half = InvoiceAmount::parse("50000000000000000.00").expect("fits an amount");
    inv.lines.truncate(1);
    inv.lines[0].net_amount = half;
    let mut second = inv.lines[0].clone();
    second.id = "2".to_owned();
    inv.lines.push(second);
    inv.allowances.clear();
    inv.charges.clear();
    inv.vat_breakdown = vec![VatBreakdown {
        taxable_amount: InvoiceAmount::ZERO,
        tax_amount: InvoiceAmount::ZERO,
        category: Code::new("E"),
        rate: Some(Percentage::ZERO),
        exemption_reason: Some("Exempt".to_owned()),
        exemption_reason_code: None,
    }];
    inv.totals = en16931::invoice::DocumentTotals::default();
    assert_eq!(
        (paths(&inv, "BR-CO-10").len(), paths(&inv, "BR-E-08").len()),
        (1, 1)
    );
}

/// A rate whose tax exceeds `Decimal`'s range matches no stated tax:
/// `BR-CO-17` and `BR-S-09` fail instead of skipping the breakdown.
#[test]
fn a_tax_beyond_the_decimal_range_fails_its_rules() {
    let mut inv = base();
    let entry = inv
        .vat_breakdown
        .iter_mut()
        .find(|e| e.category.as_str() == "S")
        .expect("the example has a standard rate");
    entry.rate = Some(Percentage::new(rust_decimal::Decimal::MAX));
    assert_eq!(
        (paths(&inv, "BR-CO-17").len(), paths(&inv, "BR-S-09").len()),
        (1, 1)
    );
}

/// A rate with 27 places makes the tax on 101.01 need 29: `BR-CO-17` says the
/// places are the reason, not the range; a rate at `Decimal::MAX` the range.
#[test]
fn a_tax_that_cannot_be_checked_names_the_reason() {
    let mut inv = base();
    let entry = inv
        .vat_breakdown
        .iter_mut()
        .find(|e| e.category.as_str() == "S")
        .expect("the example has a standard rate");
    entry.taxable_amount = InvoiceAmount::parse("101.01").expect("amount");
    entry.rate = Some(Percentage::new(
        rust_decimal::Decimal::from_str_exact("19.333333333333333333333333333").expect("rate"),
    ));
    let places = hints(&inv, "BR-CO-17");
    assert_eq!(places.len(), 1, "{places:?}");
    assert!(
        places[0].contains("28 decimal places") && !places[0].contains("range"),
        "{places:?}"
    );

    let entry = inv
        .vat_breakdown
        .iter_mut()
        .find(|e| e.category.as_str() == "S")
        .expect("the example has a standard rate");
    entry.rate = Some(Percentage::new(rust_decimal::Decimal::MAX));
    let range = hints(&inv, "BR-CO-17");
    assert_eq!(range.len(), 1, "{range:?}");
    assert!(
        range[0].contains("range") && !range[0].contains("places"),
        "{range:?}"
    );
}

/// A lone number sign in prose does not end a Skonto block (BT-20).
#[test]
fn br_de_18_reads_past_a_number_sign_in_prose() {
    let fires = |terms: &str| {
        let mut inv = en16931::examples::for_profile(&profiles::XRECHNUNG).expect("shipped");
        inv.payment_terms = Some(terms.replace('$', "#SKONTO#TAGE=14#PROZENT=2.00#"));
        profiles::XRECHNUNG.validate(&inv).has("BR-DE-18")
    };
    for lawful in [
        "$\n",
        "$ \r\n",
        "$\nRef #5",
        "$\nRef #a\r# x",
        "$\nRef #a#\r\n",
        "$\nRef #a#\r \t\n",
        "$\nRef #5\n",
        "$\nRef ##\n",
        "$\nRef ## x",
        "Ref #5\n$\n",
        "$\n#SKONTO#TAGE=30#PROZENT=1.00#\n",
        "Zahlung $\n",
        "Zahlung $",
        "Rechnung #5 zahlen",
        "\u{a0}#5 zahlen",
    ] {
        assert!(!fires(lawful), "{lawful:?}");
    }
    for unlawful in [
        "$",
        "$ sofort",
        "$\nabc #x# def\n",
        "$\nRef #a# x",
        "$\nRef #a#\r#\n",
        "$\nRef #a#\r",
        "$\n#x\n",
        "$\u{a0}\n$\n",
        "#SKONTO#TAGE=14#PROZENT=2.0#\n",
        "#skonto#TAGE=14#PROZENT=2.00#\n",
    ] {
        assert!(fires(unlawful), "{unlawful:?}");
    }
}
