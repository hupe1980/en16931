+++
title = "The semantic model"
weight = 2
description = "The EN 16931 semantic data model as Rust types: business terms and groups, two-decimal amounts, calendar dates, percentages and 18 code lists."

[extra]
head_title = "EN 16931 semantic data model in Rust: BT and BG terms"
+++

`Invoice` is a plain Rust struct whose fields are the business terms of
EN 16931-1: **164 terms** (BT-1 … BT-165) in **business groups**
(BG-1 … BG-32). Validation, both XML syntaxes and the PDF container are built on
it.

## Which guarantees do the types give?

**No `f64`.** Amounts are fixed-point; rates and quantities are `Decimal`. A
binary float cannot represent `0.10`.

**No implicit rounding.** An amount that does not fit two decimals is an error.
Numbers are read in the `xs:decimal` spelling (`.5` yes, `1e3` and `1_000` no),
exactly or not at all.

**An invalid invoice still loads**, so it can be reported on. BT-1, BT-2, BT-3,
BT-5 and BT-24 are `Option`, and `BR-01` … `BR-05` report their absence. The types
exclude only what no document can carry: a third decimal on an amount, a time of
day on a date.

**No I/O, no async, no `unsafe`**, and `wasm32` is built in CI.

## The ten semantic data types

Each data type of EN 16931-1 §6.5 is a distinct Rust type:

| §6.5 | Rust | What it holds |
|---|---|---|
| Amount | `InvoiceAmount` | exactly two decimals |
| Unit Price Amount | `UnitPriceAmount` | any number of decimals |
| Quantity | `Quantity` | may be negative |
| Percentage | `Percentage` | per cent, not a fraction |
| Date | `Date` | a calendar day, with no time of day |
| Identifier | `Identifier` | a value and an optional scheme |
| Document reference | `DocumentReference` | an identifier with no scheme |
| Code | `Code` | a value from a named list |
| Text | `String` | |
| Binary object | `Attachment` | bytes, MIME type and filename |

### `InvoiceAmount`: two decimals

§6.5.2 allows an amount "up to two fraction digits", and CEN checks it with 21
`BR-DEC-*` assertions. A type that cannot hold a third decimal retires all of
them.

```rust
use en16931::InvoiceAmount;

let net = InvoiceAmount::parse("1000.00")?;
let vat = InvoiceAmount::parse("190.00")?;
assert_eq!(net.checked_add(vat)?.to_string(), "1190.00");

// Refused, not rounded — neither 0.01 nor 0.00.
assert!(InvoiceAmount::parse("0.005").is_err());
```

Every operation is `checked_`: an overflowing total is an error.

A unit price (§6.5.3) has no cap, because metering, freight and commodity prices
need the fourth and fifth decimal:

```rust
use en16931::{InvoiceAmount, UnitPriceAmount};
use rust_decimal::dec;

let price = UnitPriceAmount::new(dec!(0.28901));   // EUR/kWh
assert_eq!(price.to_string(), "0.28901");

// The same value as an Amount would be refused outright.
assert!(InvoiceAmount::from_decimal_exact(dec!(0.28901)).is_err());
```

### `Date`: a calendar day, not an instant

```rust
use en16931::Date;

let from = Date::parse("2026-06-01")?;
let to   = Date::parse("2026-06-30")?;
assert!(to >= from);                                   // BR-29

assert!(Date::parse("2026-02-30").is_err());           // not a real day
assert!(Date::parse("2026-06-01T00:00:00").is_err());  // §6.5.9: no time of day
```

A date has no time zone: shifting BT-2 by one can change its VAT period. The
`time` feature converts to and from `time::Date`.

### `Percentage`: per cent, never a fraction

```rust
use en16931::Percentage;
use rust_decimal::dec;

let vat = Percentage::new(dec!(19));       // nineteen per cent, NOT 0.19
assert_eq!(vat.to_string(), "19");
assert_eq!(vat.as_fraction(), dec!(0.19)); // what you multiply by
```

`19` and `19.00` are equal, sort equal and hash equal, so they are one VAT
breakdown group.

### `Quantity`: may be negative

An ordinary invoice can credit returned goods on a line of its own, as in EN 16931-1
Annex A.1.6:

| BT-126 | BT-129 | BT-146 | BT-131 |
|---|---|---|---|
| 1 | `25` | `8,50` | `212,50` |
| 2 | **`−10`** | `8,50` | **`−85,00`** |

The sign belongs to the **quantity**: `BR-27` forbids a negative item net price.

## Code lists — 4 896 values, generated

The 4 896 values across 18 tables come from the CEN artefacts: ISO 3166-1 countries,
ISO 4217 currencies, UNTDID 1001 document types, UNTDID 5305 VAT categories, UNTDID 4451
note subjects, UN/ECE Rec 20 and Rec 21 unit codes, the EAS scheme list, ISO 6523 ICD,
VATEX exemption reasons and others.

`contains` answers yes or no. `guard` checks the same list where you map a code,
and names the fix:

```rust
use en16931::codes::guard;

// `9958`, the former Leitweg-ID scheme, is withdrawn.
let err = guard::eas("9958").unwrap_err();
assert!(err.to_string().contains("use 0204 instead"));

// Unit codes are case-sensitive.
assert!(guard::unit("kwh").unwrap_err().to_string().contains("did you mean \"KWH\""));
```

The table names a successor for each of the twelve EAS schemes that CEN's list has
withdrawn.

## How are amounts formatted?

No `Display` truncates or rounds. On the numeric types, **precision is a minimum
number of fraction digits**: `{:.4}` on `1190.00` is `1190.0000`, and `{:.0}` is
still `1190.00`. Width, fill and alignment work as usual. For text that came from a
document, `en16931::fmt::Escaped` writes control and bidirectional characters
visibly.

## Which edition of EN 16931?

Each profile names its `Edition` (`Profile::edition`), printed in every report
header: EN 16931-1:2017+A1:2019.

## See also

- **[Validation](@/docs/validation.md)** — the business rules on this model.
- **[Profiles](@/docs/profiles.md)** — the model restricted for XRechnung or Peppol.
