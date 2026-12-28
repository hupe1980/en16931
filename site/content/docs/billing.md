+++
title = "Bridging a billing engine"
weight = 8
description = "Convert a document of the billing crate and a header into an EN 16931 invoice in Rust, with no amount recomputed, and write a valid Skonto in BT-20."

[extra]
head_title = "From a billing engine to an EN 16931 invoice in Rust"
+++

`billing_adapter::from_billing` combines a
[`billing`](https://crates.io/crates/billing) 0.21 document and a header into one
invoice. Enable `features = ["billing"]`.

- **The engine owns the arithmetic**: every amount derived from its inputs.
- **The caller owns the header**: number, dates, BT-3, BT-24, parties, payment
  instructions, notes, periods and BT-20.

```rust
use en16931::{Date, Invoice, billing_adapter, validate};

let header = Invoice::builder(
        &en16931::profiles::EN16931, "R-2026-0001", Date::parse("2026-07-31")?, "380", "EUR",
    )
    .seller(seller)
    .buyer(buyer)
    .due_in_days(14)
    .build();

let invoice = billing_adapter::from_billing(&document, header)?;
validate(&invoice).into_result()?;
```

The header is an ordinary `Invoice`.

## Where does each amount come from?

Each amount is the value of the `Document` accessor that names its business term.
Nothing is recomputed or rounded.

```text
BT-131            ← line_net(i)                 line i is BG-25 line i, BT-126 = i + 1
BG-27 / BG-28     ← line_adjustment_amounts(i)
BG-20 / BG-21     ← adjustment_amount(i)        one per VAT group for an apportioned discount
BG-23             ← vat_groups()
BT-106 … BT-115   ← line_total() … payable()
BT-6 + BT-111     ← vat_accounting_total()      together, as BR-53 needs
BT-5              ← currency()
```

Line *i* of the invoice is line *i* of the document, so terms the engine lacks (a line
period BG-26, an order line reference BT-132, an item identifier) are set by index
after the call.

An absent term is not zero: BT-107 and BT-108 are stated when an allowance or charge
exists, BT-113 and BT-114 when they are not zero.

## Advance payments and §14c UStG

In Germany a final invoice must state the tax contained in each advance payment it
deducts (§14 Abs. 5 Satz 2 UStG). An issuer who omits it owes that tax a second time
under §14c Abs. 1.

Core EN 16931 has only BT-113, one flat figure. The adapter therefore keeps each
itemised advance in `Extensions` (ZUGFeRD EXTENDED's `BG-X-45`) with its net, tax and
VAT category, and `EN-EXT-01` warns when the profile cannot represent it:

```text
EN 16931 validation (EN 16931-1:2017+A1:2019) — 227 rule(s) checked, 1 finding(s), valid
  warning      [EN-EXT-01] BG-X-45 — This invoice carries an extension group that the
  target profile cannot represent; a document written for that profile leaves it out.
  [hint: … in Germany that tax is then owed a second time (§14c Abs. 1 UStG) — bill the
  residual amount and list no advances]
```

Set an advance's reference and dates after the call.

## What is refused

Each refusal is a typed `SeamError` that names the business term:

| Refusal | Why |
|---|---|
| a header carrying a line, an allowance or charge, a VAT breakdown entry, a total, BT-6, an advance payment, or a BT-5 other than the document's | the document derives it; two values for one term would compete |
| a document at more than two decimals | rounding would break the exact equalities `BR-CO-10` … `BR-CO-16`; build it with `AmountScale::EN16931` |
| a VAT-free document | EN 16931 requires a VAT category on every line (`BR-CO-04`) |
| a credit-note header (BT-3 `381`) over a negative BT-115 | the engine's `negated()` already reversed the signs; a credit note over it reverses the document twice |

Send the original amounts under 381, or the negated ones under 380.

## How do I write a Skonto in BT-20? {#the-bt-20-skonto}

XRechnung states an early-payment discount (Skonto) in a line of its own inside BT-20:

```text
Zahlbar innerhalb 30 Tagen ohne Abzug.
#SKONTO#TAGE=10#PROZENT=2.00#
⏎
```

`PaymentTerms` renders the line and the line break after it, with or without the `billing`
feature:

```rust
use en16931::{EarlyPaymentDiscount, PaymentTerms, Percentage};
use rust_decimal::dec;

let terms = PaymentTerms::new("Zahlbar innerhalb 30 Tagen ohne Abzug.")?
    .with_discount(EarlyPaymentDiscount::new(10, Percentage::new(dec!(2)))?);
header.payment_terms = Some(terms.to_string());
```

A zero-day period, a percentage outside 0–100 or with more than two decimals, and prose
with a line starting with `#` are refused with an error naming BT-20.

### Why does `BR-DE-18` reject my Skonto?

`BR-DE-18` is fatal in XRechnung. The usual causes:

- **No line break** follows the last `#…#` of BT-20.
- **The percentage has not exactly two decimals**: `PROZENT=3` is invalid,
  `PROZENT=3.00` valid. The same holds for `BASISBETRAG`.
- **A line starts with `#` and is not a Skonto**, or has lower-case keywords or text after
  the closing `#`.

A lone `#` within a line of prose, as in `Ref #5`, is allowed.

## See also

- **[Validation](@/docs/validation.md)** — the rules the invoice has to pass.
- **[Profiles](@/docs/profiles.md)** — XRechnung and Peppol BIS Billing.
