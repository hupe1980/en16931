+++
title = "The semantic model"
weight = 2
description = "EN 16931 business terms as Rust types: two-decimal amounts, calendar dates, per-cent percentages, signed quantities and 18 generated code lists."
+++

EN 16931-1 defines an invoice as **164 business terms** (BT-1 … BT-165) arranged
into **business groups** (BG-1 … BG-25). The two XML syntaxes bind it, and the
business rules constrain it.

`Invoice` is a plain Rust struct whose fields are business terms; validation,
reconciliation, both syntaxes and the PDF container are built on it.

## The design invariants

**No `f64`.** Amounts are fixed-point; rates and quantities are `Decimal`. A
binary float cannot represent `0.10`.

**Rounding is never implicit.** An amount that does not fit two decimals is an
error. Every number is read by one rule,
`numeric::parse_decimal`: the `xs:decimal` spelling (`.5` yes, `1e3` and `1_000`
no), exact or refused.

**Types enforce representability; rules enforce validity.** An *invalid* invoice
must still load so it can be reported on. The mandatory terms BT-1, BT-2, BT-3,
BT-5 and BT-24 are `Option` in `Invoice`, and `BR-01` … `BR-05` report their
absence; `Invoice::builder` takes them as arguments. Types exclude only what no
document can carry: a third decimal on an amount, a time of day on a date, two
payment groups at once.

**No I/O, no async, no `unsafe`.** `#![forbid(unsafe_code)]`, and `wasm32` is
tested in CI.

## The ten semantic data types

Each §6.5 data type is a distinct Rust type.

| §6.5 | Rust | Why it is its own type |
|---|---|---|
| Amount | `InvoiceAmount` | two decimals, hard |
| Unit Price Amount | `UnitPriceAmount` | *not* capped — see below |
| Quantity | `Quantity` | may be negative |
| Percentage | `Percentage` | per cent, not a fraction |
| Date | `Date` | a calendar day, with no time of day |
| Identifier | `Identifier` | value plus optional scheme |
| Document reference | `DocumentReference` | an identifier with no scheme |
| Code | `Code` | a value from a named list |
| Text | `String` | |
| Binary object | `Attachment` | bytes plus MIME type plus filename |

### `InvoiceAmount` — two decimals, 21 rules retired

§6.5.2 defines the semantic type with two decimals:

> EN 16931_ Amount. Type is floating up to two fraction digits.

Table 26 lists every term it applies to, and the CEN artefacts render that table
as 21 Schematron assertions — `BR-DEC-01`, `-02`, `-05`, `-06`, `-09`…`-20`,
`-23`…`-25`, `-27`, `-28`. A type that cannot hold a third decimal retires all 21
at compile time.

```rust
use en16931::InvoiceAmount;

let net = InvoiceAmount::parse("1000.00")?;
let vat = InvoiceAmount::parse("190.00")?;
assert_eq!(net.checked_add(vat)?.to_string(), "1190.00");

// Refused, not rounded — neither 0.01 nor 0.00.
assert!(InvoiceAmount::parse("0.005").is_err());
```

Every operation is `checked_`: an overflowing total is an error.

`Unit Price Amount` (§6.5.3) is a *different* semantic type, based on Amount but
with no cap; the standard's example is `10000.1234`.

```rust
use en16931::{InvoiceAmount, UnitPriceAmount};
use rust_decimal::dec;

let price = UnitPriceAmount::new(dec!(0.28901));   // EUR/kWh
assert_eq!(price.to_string(), "0.28901");

// The same value as an Amount would be refused outright.
assert!(InvoiceAmount::from_decimal_exact(dec!(0.28901)).is_err());
```

Metering, freight and commodity prices need the fourth and fifth decimal, so
BT-146 is not capped.

### `Date` — a calendar day, not an instant

§6.5.9:

> Dates shall be in accordance to the "Calendar date complete representation" as
> specified by ISO 8601. **Calendar dates do not include a specification for the
> time of the day.**

```rust
use en16931::Date;

let from = Date::parse("2026-06-01")?;
let to   = Date::parse("2026-06-30")?;
assert!(to >= from);                                   // BR-29

assert!(Date::parse("2026-02-30").is_err());           // not a real day
assert!(Date::parse("2026-06-01T00:00:00").is_err());  // §6.5.9: no time of day
```

Three integers, no timezone: shifting BT-2 by a zone can change its VAT
period. The `time` feature converts to and from
`time::Date`; the default build carries none.

### `Percentage` — per cent, never a fraction

> Percentages are given as fractions of a hundred (per cent) e.g. the value
> 34,78 % in percentage terms is given as 34,78. — §6.5.5

```rust
use en16931::Percentage;
use rust_decimal::dec;

let vat = Percentage::new(dec!(19));       // nineteen per cent, NOT 0.19
assert_eq!(vat.to_string(), "19");
assert_eq!(vat.as_fraction(), dec!(0.19)); // what you multiply by
```

A tax engine stores `0.19`; the standard stores what you print. Convert once, at
the boundary.

`19` and `19.00` are one VAT breakdown group: `Eq`, `Ord` **and `Hash`**
compare by value, and a test pins it.

### `Quantity` — may be negative

Annex A.1.6 (*Example 5 — Negative Invoice line*) invoices 25 cases of pens and
credits 10 returned ones **on the same ordinary invoice**:

| BT-126 | BT-129 | BT-146 | BT-131 |
|---|---|---|---|
| 1 | `25` | `8,50` | `212,50` |
| 2 | **`−10`** | `8,50` | **`−85,00`** |

The sign lives on the **quantity**, never on the price — BR-27 forbids a negative
item net price.

## Code lists — 4 896 values, generated

4 896 values across 18 tables, generated from the CEN artefacts:
ISO 3166-1 countries, ISO 4217 currencies, UNTDID 1001 document types, UNTDID
5305 VAT categories, UNTDID 4451 note subjects, UN/ECE Rec 20 and Rec 21 unit
codes, the EAS scheme list, ISO 6523 ICD, VATEX exemption reasons, and the rest.
`cargo xtask check` re-derives all of them and fails if a committed table
differs.

`contains` answers yes or no; `guard` names the fix, at the point of mapping:

```rust
use en16931::codes::guard;

// `9958` — the scheme every German integrator reaches for. Withdrawn 2023-07-31.
let err = guard::eas("9958").unwrap_err();
assert!(err.to_string().contains("use 0204 instead"));

// The single most common unit-code bug.
assert!(guard::unit("kwh").unwrap_err().to_string().contains("did you mean \"KWH\""));
```

Twelve EAS schemes have left the CEF list since CEN artefact `validation-1.2.0`,
nine of them in 2023, and the table names each successor. A test asserts against
the pinned artefacts that the withdrawn codes are absent and every successor is
present.

`guard` checks the same generated list as the corresponding rule; it only gives
the message earlier.

## Formatting never shortens a value

No `Display` truncates. On the numeric types, **precision is a minimum number of
fraction digits**: `{:.4}` on `1190.00` is `1190.0000`, and `{:.0}` is still
`1190.00`. Width, fill and alignment work as usual. `en16931::fmt` exposes the
two helpers for a downstream `Display`.

## Editions are values, not crate versions

Each profile names its `Edition` of EN 16931-1 (`Profile::edition`, printed in
every report header). Profiles are values, so checking one invoice against two
is two calls in one build.

## See also

- **[Validation](@/docs/validation.md)** — what the rules do with all of this.
- **[Profiles](@/docs/profiles.md)** — restricting the model for XRechnung or Peppol.
