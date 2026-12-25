+++
title = "Getting started"
weight = 1
description = "Install the en16931 command or Rust crates, validate an e-invoice file, build an EN 16931 invoice in code and read the validation report."

[extra]
head_title = "Validate and build EN 16931 e-invoices in Rust"
+++

To check an invoice **file**, install the command. To build or check an invoice
in a **program**, add the library.

## Validate a file from the command line

```sh
cargo install en16931-cli
```

The binary is `en16931`. It reads UBL, CII and ZUGFeRD PDFs and picks the rules
by the document's specification identifier (BT-24).

```sh
en16931 validate rechnung.xml                # accept, reject or undefined, and why
en16931 validate rechnung.xml -r xrechnung   # …and require XRechnung
en16931 inspect  rechnung.pdf                # what is this file?
en16931 explain  BR-CO-14                    # what does this rule say, and who runs it?
```

Exit `0` accepted, `1` rejected or undefined, `2` a file that could not be
read. [The command line](@/docs/cli.md) covers converting, comparing, extracting
and embedding.

## Add the library

```toml
[dependencies]
en16931 = "0.15"
rust_decimal = { version = "1", features = ["macros"] }
```

`en16931` has two dependencies, no XML parser and no I/O, and builds for
`wasm32`. To read or write UBL, CII or ZUGFeRD, add the syntax layer:

```toml
en16931-formats = { version = "0.15", features = ["ubl", "cii"] }
```

## Build a first invoice

Two lines at two VAT rates, built, reconciled and validated:

```rust
use en16931::invoice::{Party, PaymentInstructions, PostalAddress};
use en16931::{Date, Identifier, InvoiceAmount, Percentage, Quantity, prelude::*, profiles};
use rust_decimal::dec;

let seller = Party::new(
        "Stadtwerke Musterstadt GmbH",
        PostalAddress::new("Hauptstraße 1", "Musterstadt", "12345", "DE")?,  // BR-09
    )
    .with_vat_identifier("DE123456789")
    .with_electronic_address(Identifier::eas("4012345000009", "0088")?);    // GLN
let buyer = Party::new(
        "Beispiel AG",
        PostalAddress::new("Marktplatz 2", "Beispielstadt", "54321", "DE")?, // BR-11
    )
    .with_electronic_address(Identifier::eas("991-01234-56", "0204")?);

let invoice = Invoice::builder(
        &profiles::EN16931,             // BT-24 — and BT-23, where the profile needs it
        "R-2026-0001",                   // BT-1
        Date::parse("2026-07-31")?,      // BT-2
        "380",                           // BT-3 — commercial invoice
        "EUR",                           // BT-5
    )
    .seller(seller)
    .buyer(buyer)
    .payment(PaymentInstructions::sepa_credit_transfer("DE02120300000000202051", None))
    .due_in_days(14)                     // BT-9 — satisfies BR-CO-25
    .line(InvoiceLine::new(
        "1", "Netznutzung Arbeitspreis",
        Quantity::new(dec!(10000)), "KWH",
        InvoiceAmount::parse("2890.00")?,
        "S", Some(Percentage::new(dec!(19))),
    ))
    .line(InvoiceLine::new(
        "2", "Messstellenbetrieb",
        Quantity::new(dec!(12)), "MON",
        InvoiceAmount::parse("120.00")?,
        "S", Some(Percentage::new(dec!(7))),
    ))
    .build_reconciled()?;

assert_eq!(invoice.vat_breakdown.len(), 2);          // one group per rate
assert_eq!(invoice.totals.gross_total.to_string(), "3567.50");
assert!(validate(&invoice).is_valid());
```

- **`build_reconciled` computes the totals** (BG-22) and the VAT breakdown (BG-23)
  from the lines. Use `.build()` when your totals are authoritative and should be
  checked, not replaced.
- **`Identifier::eas` checks at the call**: the scheme, and the check digit of a
  GLN (`0088`). The withdrawn `9958` is refused with its successor named.
- **Mandatory terms are arguments** of `builder`. In `Invoice` they are `Option`,
  so a received document without one can be read and reported on.

### Start from a valid example

`examples::for_profile` returns a valid invoice for each profile, and
`examples::annex_a()` the eight worked examples of EN 16931-1 Annex A. Change one
field and the report names what broke:

```rust
use en16931::{examples, profiles};

let mut invoice = examples::for_profile(&profiles::XRECHNUNG).expect("shipped");
invoice.buyer_reference = None;                     // drop the Leitweg-ID
let report = profiles::XRECHNUNG.validate(&invoice);
assert_eq!(report.fatal().map(|f| f.rule.as_str()).collect::<Vec<_>>(), ["BR-DE-15"]);
```

## Read a validation report

```rust
use en16931::{validate, prelude::*};

let invoice = Invoice::default();          // nothing filled in
let report = validate(&invoice);

assert!(!report.is_valid());
assert!(report.has("BR-02"));              // no invoice number
assert!(report.has("BR-16"));              // no invoice line

// Findings point at business terms, never at an XPath.
assert_eq!(report.fatal().next().unwrap().path.to_string(), "BT-1");
```

Findings come in a stable order, so reports can be diffed.
`report.into_result()?` turns a report into a `Result`, and
[`rules::explain`](@/docs/validation.md#how-do-i-look-up-a-rule) looks up a rule
id.

## Validate against XRechnung or Peppol

`validate` runs the core rules. `Invoice::builder(&profiles::XRECHNUNG, …)` sets
the BT-24 and BT-23 a German public-sector invoice needs, and a *proof* checks it:

```rust
use en16931::profiles::XRechnung;
use en16931::validation::profile::Validated;

let proof: Validated<XRechnung> = Validated::new(invoice)?;   // Err carries the report
```

A writer that takes a `Validated<XRechnung>` cannot be given an unchecked
invoice. See [profiles](@/docs/profiles.md).

## Read and write UBL or CII

`en16931-formats` has one call per task. `receive` takes bytes and a policy and
returns a decision:

```rust
use en16931::profiles;
use en16931_formats::{Policy, Recommendation, Syntax};

let policy = Policy { require: Some(&profiles::XRECHNUNG), ..Policy::default() };
let got = en16931_formats::receive(&bytes, &policy);
if got.recommendation != Recommendation::Accept {
    eprintln!("{got}");                 // the decision, why, and every finding
}

let out = en16931_formats::write(&proof, Syntax::Ubl);   // a proof in, BT-24 stamped
```

See [syntaxes](@/docs/syntaxes.md) for reading, writing and converting, and
[ZUGFeRD](@/docs/zugferd.md) for hybrid PDFs.

## See also

- **[The semantic model](@/docs/model.md)** — business terms and data types.
- **[Validation](@/docs/validation.md)** — rules, severities, tolerances, reports.
- **[Conformance](@/docs/conformance.md)** — what is measured, and against whom.
