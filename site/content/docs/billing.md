+++
title = "Bridging a billing engine"
weight = 8
description = "Convert a billing crate document and a header into an EN 16931 invoice in one call, with no amount recomputed, and render a BT-20 Skonto BR-DE-18 accepts."
+++

Behind `features = ["billing"]`, `en16931` combines a
[`billing`](https://crates.io/crates/billing) 0.21 document with a header into
one semantic invoice. The same division applies to any engine:

- **The engine owns the arithmetic.** A built `billing::Document` holds its
  inputs and every EN 16931 amount derived from them, once.
- **`en16931` owns what the arithmetic means.** Which business term each number is.
- **The caller owns the header.** Number, dates, BT-3 and the document kind,
  BT-24, parties, payment instructions, notes, periods, BT-20 — a tariff engine
  has no business knowing a buyer's postal address.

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

The header is an ordinary `Invoice`. `billing` 0.21 states units as BT-130
codes and a VAT treatment on every line, so the call needs nothing else.

## Every amount is the document's

Each amount is the value of the `Document` accessor that names its business
term, narrowed to two decimals **exactly**. Nothing is recomputed or rounded.

```text
BT-131            ← line_net(i)                 line i is BG-25 line i, BT-126 = i + 1
BG-27 / BG-28     ← line_adjustment_amounts(i)
BG-20 / BG-21     ← adjustment_amount(i)        one per VAT group for an apportioned discount
BG-23             ← vat_groups()
BT-106 … BT-115   ← line_total() … payable()
BT-6 + BT-111     ← vat_accounting_total()      together, as BR-53 needs
BT-5              ← currency()
```

Line *i* of the invoice is line *i* of the document, so terms the engine lacks
(a line period BG-26, an order line reference BT-132, an item identifier) are
set by index after the call.

**Absent is not zero.** BT-107 and BT-108 are stated when an allowance or charge
exists; BT-113 and BT-114 when they are not zero.

A `split` share's VAT can differ by a unit from its own base × rate, because the
engine partitions the group tax exactly across the shares. It crosses as stated;
`BR-CO-17`'s tolerance decides.

## Advance payments and §14c UStG

A final invoice deducting advance payments must, in Germany, state *"die auf sie
entfallenden Steuerbeträge"* — the tax contained in each advance (§14 Abs. 5
Satz 2 UStG). Omit it and the issuer owes that tax **a second time** under §14c
Abs. 1.

Core EN 16931 has only BT-113, one flat figure. Each itemised advance becomes an
entry in `Extensions` (mirroring ZUGFeRD EXTENDED's `BG-X-45`) with its net, tax
and VAT category, and `EN-EXT-01` **warns** when the target profile cannot
represent it:

```text
EN 16931 validation (EN 16931-1:2017+A1:2019) — 227 rule(s) checked, 1 finding(s), valid
  warning      [EN-EXT-01] BG-X-45 — This invoice carries an extension group that the
  target profile cannot represent; a document written for that profile leaves it out.
  [hint: … in Germany that tax is then owed a second time (§14c Abs. 1 UStG) …]
```

A warning, because the invoice is lawful. Set an advance's reference and dates
after the call.

## What is refused

Each refusal is a typed `SeamError` that names the business term:

| Refusal | Why |
|---|---|
| a header carrying a line, an allowance or charge, a VAT breakdown entry, a total, BT-6, an advance payment, or a BT-5 other than the document's | the document derives it; two values for one term would compete |
| a document at more than two decimals | rounding would break the exact equalities `BR-CO-10` … `BR-CO-16`; build it with `AmountScale::EN16931` |
| a VAT-free document | EN 16931 requires a VAT category on every line (`BR-CO-04`) |
| a credit-note header (BT-3 `381`) over a negative BT-115 | the engine's `negated()` already reversed the signs; a credit note over it reverses the document twice |

Send the original amounts under 381, or the negated ones under 380.

Labels, the residual VAT statement and the credit ledger do not cross: they
have no business term.

## The BT-20 Skonto

Germany's early-payment discount (Skonto) has a micro-syntax inside BT-20:

```text
Zahlbar innerhalb 30 Tagen ohne Abzug.
#SKONTO#TAGE=10#PROZENT=2.00#
⏎
```

`BR-DE-18` has **two** halves in one assertion:

```text
every $line in …tokenize(., '(\r?\n)')[starts-with(normalize-space(.), '#')]
  satisfies matches(normalize-space($line), $XR-SKONTO-REGEX)
        and matches(…tokenize(., '#.+#')[last()], '^\s*\n')
```

Everything after the **last** `#…#` must begin with a newline, and the
percentage has exactly two decimals: `PROZENT=3` is invalid. The rule is fatal.

`PaymentTerms` holds the prose and the discounts as values and renders both
correctly. It is part of the model, not of the `billing` feature:

```rust
use en16931::{EarlyPaymentDiscount, PaymentTerms, Percentage};
use rust_decimal::dec;

let terms = PaymentTerms::new("Zahlbar innerhalb 30 Tagen ohne Abzug.")?
    .with_discount(EarlyPaymentDiscount::new(10, Percentage::new(dec!(2)))?);
header.payment_terms = Some(terms.to_string());
```

A zero-day period, a percentage outside 0–100 or with more than two decimals,
and prose with a line starting with `#` are refused with an error naming BT-20.
Every other value renders a field `BR-DE-18` accepts — a property test checks
that against the rule itself. The discount amount is computed by
`billing::EarlyPaymentDiscount::amount`; `PaymentTerms` only renders the terms.

## See also

- **[Validation](@/docs/validation.md)** — what happens to the invoice you built.
- **[Conformance](@/docs/conformance.md)** — how the mapping is held to the artefacts.
