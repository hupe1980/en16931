+++
title = "Validation"
weight = 3
description = "Validate an EN 16931 e-invoice in Rust: which business rules run, their severities and tolerances, how to suppress or re-level one, and JSON or SVRL reports."

[extra]
head_title = "EN 16931 validation in Rust: rules, severities, reports"
+++

`validate(&invoice)` runs the core EN 16931 rules and returns a report.
`profiles::XRECHNUNG.validate(&invoice)` runs core plus XRechnung. Both work on
the model, not a document, and point their findings at business terms. To validate
a file, use [`receive`](@/docs/getting-started.md#read-and-write-ubl-or-cii) or the
[command](@/docs/cli.md#validate).

## Which rules are registered?

368 rules registered, in these families. **4** of those are this crate's own.

| Family | Count | What |
|---|---:|---|
| `BR-*` and the nine VAT families | 156 | cardinality, presence, the category tables |
| `PEPPOL-EN16931-*` | 47 | Peppol BIS Billing 3.0 |
| `PEPPOL-COMMON-*` | 20 | Peppol's identifier checks: GLN, national registry numbers, Dutch, Belgian and Luxembourg VAT numbers |
| `BR-DE-*` | 27 | XRechnung |
| `BR-CO-*` | 24 | totals and derivation |
| `BR-CL-*` | 23 | code lists |
| `BR-DEC-*` | 21 | decimal places, all retired by `InvoiceAmount` |
| `BR-DEX-*` | 14 | the XRechnung Extension; KoSIT's `BR-DEX-15` checks a CII element |
| `BR-FXEXT-*` | 28 | FeRD's rules for ZUGFeRD EXTENDED |
| `FX-SCH-*` | 1 | FeRD's cardinality of BT-20 in EXTENDED |
| `UBL-CR-*` | 1 | sub-invoice lines outside the XRechnung Extension |
| `BR-TMP-*` | 2 | KoSIT's temporary rules |
| `EN-*` | 4 | this crate's own |

Some never fire: 51 rules retired by the type system, because no state of the model
can break them, and 4 that CEN itself binds to `true()`.
[Every other one](@/docs/conformance.md#rule-coverage) has a failing fixture.

The 1 346 syntax rules (`UBL-*`, `CII-*`) belong to
[`en16931-formats`](@/docs/syntaxes.md#which-syntax-rules-are-checked). Most of
[Peppol's national rules](@/docs/profiles.md#peppol-s-national-rules) are not
implemented.

### Which rules does this crate add?

| Rule | Severity | Reports |
|---|---|---|
| `EN-CURRENCY-01` | fatal | BT-5 is `XXX`, ISO 4217 for *no currency*, which `BR-CL-04` accepts |
| `EN-EXT-01` | warning | an extension group the profile cannot represent, one finding per group; for advance payments a hint adds the [§14c consequence](@/docs/billing.md#advance-payments-and-ss14c-ustg) |
| `EN-EXT-02` | fatal | a sub-line group keyed to a line that does not exist |
| `EN-SEPA-01` | warning | BT-90 is not a SEPA Creditor Identifier: length, characters, country or check digits |

## The nine VAT category families

EN 16931-1 §6.4.3 gives each VAT category the same ten rules under its own ids:

| Row | Taxed (`S`, `L`, `M`) | Zero-tax (`Z`, `E`, `AE`, `K`, `G`, `O`) |
|---|---|---|
| `-01` groups | at least one, may repeat per rate | exactly one |
| `-05/06/07` rate | `S` > 0; `L`/`M` ≥ 0 | `= 0`; for `O` it must be absent |
| `-08` base | grouped by category and rate | grouped by category |
| `-09` tax | `= base × rate`, ±1.00 | `= 0`, exact |
| `-10` reason | forbidden | required |

**`BR-IG-*` is IGIC (`L`) and `BR-IP-*` is IPSI (`M`)**, as in CEN's UBL
Schematron. CEN's CII Schematron 1.3.17 swaps the two ids, so for an IGIC line
without its breakdown it says `BR-IP-01` where this crate says `BR-IG-01`.

**CEN's UBL and CII artefacts disagree on `-01` and `-08`.** For taxed categories UBL
allows BT-116 to be up to 1.00 off and CII compares to the cent; for the others it is
the other way round. `validate` and `Validated` demand what both accept, so a proved
invoice can be written in either syntax. `receive` holds a document to its own
syntax. `Check::binding` chooses:

```rust
use en16931::profiles;
use en16931::validation::{Binding, Check};

let report = Check::new(&profiles::XRECHNUNG).binding(Binding::Ubl).run(&invoice);
```

## Which tolerances apply?

| Check | Rules | Tolerance | Whose |
|---|---|---|---|
| Totals | `BR-CO-10` … `BR-CO-16` | **exact** | CEN |
| VAT amounts | `BR-CO-17`, `BR-*-08/09` | **±1.00**, on absolute values | CEN |
| Line and allowance amounts | `R120`, `R040` | **±0.02** | Peppol |
| …for an invoice in HUF | `R120`, `R040` | **±0.5** | XRechnung |
| Totals in ZUGFeRD EXTENDED | `BR-FXEXT-CO-10` … `CO-15`, `-08` | **±0.01 per item summed** | FeRD |

The tolerance belongs to the profile: the same forint invoice can be valid
XRechnung and invalid Peppol. `R120` (BT-131 = quantity × price) has no CEN
counterpart, so the core profile does not check it.

```text
BR-CO-14:  BT-110 = 19.01 against Σ BT-117 = 19.00   → fires
BR-CO-17:  BT-117 = 18.50 against 100.00 × 19%       → passes
BR-CO-17:  BT-117 = 17.50                            → fires
R120:      BT-131 = 100.02 against 1 × 100.00        → passes
R120:      BT-131 = 100.03                           → fires
```

**Rounding is XPath's.** The artefacts use `fn:round`, which rounds a half towards
+∞: `round(2.5)` is `3` and `round(-0.5)` is `0`. Banker's rounding would turn a VAT
rate of 0.5 % into 0 and pick the zero-rate branch of `BR-CO-17`.

## Severity is the authority's, not ours

Severity belongs to a rule *in a profile*, and the authorities publish it in two
places:

1. **KoSIT's validator configuration** re-levels nine CEN rules across the three
   XRechnung scenarios. In XRechnung 3.0, `BR-CL-21` and `BR-CL-23` are warnings,
   because CEN's tables lag the registries (ISO 6523 ICD, UN/ECE Rec 20/21).
2. **The Schematron's `flag`** carries the severity of KoSIT's own rules:
   9 of the 55 the XRechnung profiles run are not fatal. See
   [which XRechnung rules are warnings](@/docs/profiles.md#which-xrechnung-rules-are-warnings).

A test reads both, comparing all 121 severities. A finding is re-levelled, never
dropped, and leads with its severity:

```text
XRechnung 3.0 Extension validation (…) — 297 rule(s) checked, 3 finding(s) (1 fatal, 2 information), INVALID
  fatal        [BR-DEX-04] BG-7 — Any scheme identifier in cac:PartyIdentification MUST be …
  information  [BR-DE-TMP-32] BT-72 — Eine Rechnung sollte zur Angabe des Liefer-/…
  information  [BR-CL-10] BG-7 — Any identifier identification scheme identifier MUST be …
```

## How do I look up a rule?

Rules are data: id, severity, provenance, business terms and the authority's
wording.

```rust
use en16931::validation::rules::{explain, explain_restriction};

assert_eq!(explain("br-co-3").map(|r| r.id.as_str()), Some("BR-CO-03"));   // case and padding
assert!(explain("PEPPOL-EN16931-R120").is_some());
assert!(explain_restriction("BR-DE-3").is_some());                         // a profile restriction
```

`rules::touching(BtId(117))` lists the rules on BT-117, `Profile::rules` those a
profile runs, and `en16931_formats::explain` the syntax rules. On the command line:
[`explain` and `rules`](@/docs/cli.md#explain-rules-and-profiles).

### Which language are messages in?

The authority's, verbatim: CEN and Peppol rules in English, KoSIT's `BR-DE-*` in
German. To show findings in one language, key your own text on `rule` and `path`,
which are stable. Advice this crate adds stands apart, as a hint:

```text
[BR-CL-25] BG-7/BT-49 — Endpoint identifier scheme identifier MUST belong to the
CEF EAS code list. [hint: 9958 was DE:LID — the Peppol Leitweg-ID scheme, and has
been withdrawn; use 0204 instead]
```

## How do I suppress a rule?

`Check::without` skips a rule and says so on every report:

```rust
use en16931::profiles::XRechnung;
use en16931::{Invoice, validation::Check};

let report = Check::of::<XRechnung>()
    .without("BR-DE-15")             // the buyer will not send BT-10
    .run(&Invoice::default());

assert_eq!(report.suppressed(), ["BR-DE-15"]);
assert!(report.to_string().contains("suppressed and NOT checked"));
```

```text
XRechnung 3.0 validation (EN 16931-1:2017+A1:2019) — 282 rule(s) checked, 29 finding(s) (26 fatal, 2 warning, 1 information), INVALID
  ⚠ 1 rule(s) suppressed and NOT checked: BR-DE-15
```

### How does a receiver re-level a rule?

`Check::relevel` runs the rule and reports it at your severity, as KoSIT's
`customLevel` does. The report records it:

```rust
use en16931::{Invoice, Severity, profiles, validation::Check};

let report = Check::new(&profiles::XRECHNUNG)
    .relevel("BR-CL-23", Severity::Warning)   // unit codes our ERP still sends
    .run(&Invoice::default());
assert_eq!(report.relevelled(), [("BR-CL-23".to_owned(), Severity::Warning)]);
```

### When does `Check::prove` refuse?

`Check::prove` returns a [`Validated<P>`](@/docs/profiles.md#the-typed-proof) only
when the check runs `P`'s rules as published and the invoice passes:

| Refusal | Why |
|---|---|
| `ProveError::Rejected` | the invoice has a fatal finding; it carries the invoice and the report |
| `ProveError::Suppressed` | a rule was skipped |
| `ProveError::Relevelled` | a rule ran at another severity than published |
| `ProveError::WrongProfile` | the check runs another profile than `P`; `Check::of::<P>()` rules this out |

## Report formats: JSON and SVRL

`Report::of` turns a validation report into a stable, versioned shape. With the
`serde` feature it is JSON; the `svrl` feature renders it as SVRL.

```rust
use en16931::{Report, Invoice, profiles};

let report = profiles::XRECHNUNG.validate(&Invoice::default());
let out = Report::of(&report);
assert_eq!(out.schema, "en16931-report/5");
assert_eq!(out.profile.as_deref(), Some("XRechnung 3.0"));
assert!(out.layers.is_empty());   // a bare model: there was no document
```

```json
{
  "schema": "en16931-report/5",
  "valid": false,
  "profile": "XRechnung 3.0",
  "edition": "EN 16931-1:2017+A1:2019",
  "rulesChecked": 283,
  "artefacts": [
    { "authority": "CEN", "repo": "ConnectingEurope/eInvoicing-EN16931", "gitRef": "validation-1.3.17" }
  ],
  "suppressed": [], "relevelled": [], "leftOut": [],
  "source": "rechnung.xml", "declaration": "XRechnung 3.0",
  "identity": { "seller": "Stadtwerke Musterstadt GmbH", "number": "RE-2026-0001", "issueDate": "2026-07-31" },
  "recommendation": "reject",
  "reasons": ["under the declared XRechnung 3.0: 1 fatal finding(s): BR-DE-15"],
  "layers": [
    { "name": "container", "validity": "valid", "reason": null, "entries": [], "omitted": [] }
  ],
  "required": null,
  "findings": [
    { "rule": "BR-DE-15", "severity": "fatal", "source": "profile", "location": "BT-10",
      "text": "Das Element \"Buyer reference\" (BT-10) muss übermittelt werden.",
      "expected": null, "actual": null, "hint": null }
  ],
  "omitted": []
}
```

This is `en16931 validate --format json`, shortened: an XRechnung report lists four
`artefacts` and four `layers`, and an `attribution`. `artefacts` names the releases
the profile is verified against: CEN's model, KoSIT's Schematron and validator
configuration, and OpenPeppol's, 21 of whose rules XRechnung merges in.

These fields are filled for a received document
(`en16931_formats::receive(…).to_interchange()`) and empty for a bare model:

| Field | Content |
|---|---|
| `layers` | container, syntax, schema, semantic: each `valid`, `invalid` or `skipped`, with [entries](@/docs/syntaxes.md#what-does-the-reader-report) |
| `identity` | seller, BT-1, BT-2 |
| `declaration` | what the document's BT-24 declares, as classified |
| `recommendation`, `reasons` | `accept`, `reject` or `undefined`, and why |
| `required` | the report under the profile the receiver requires, when that is not the declared one |

A rule keeps its first 100 findings; `omitted` counts the rest by rule and level, as
a layer's does for its entries. The verdict counts all of them.

**In SVRL**, a fatal or warning entry is an `svrl:failed-assert` with an id in this
crate's namespace (`en16931:schema:duplicate`), and an information entry an
`svrl:successful-report`. `location` is a business-term path, not an XPath.
`svrl::reports_to_svrl` writes several reports as one document.

Store `Report`, not `ValidationReport`: any change to `Report` changes `schema`.

## Can validation panic?

No. A property suite feeds it absurd documents — amounts that overflow when summed,
quantities and rates at `Decimal`'s limits, zero base quantities, thousands of lines
— and asserts that validation terminates, never panics and gives the same findings
in the same order.

No rule passes because its arithmetic failed: sums and products are exact, and a rule
that needs a product a `Decimal` cannot hold fails with a hint saying why. For hostile
files, see
[reading untrusted XML](@/docs/syntaxes.md#the-document-is-hostile-until-it-parses).

## See also

- **[Profiles](@/docs/profiles.md)** — XRechnung, Peppol, and the typed proof.
- **[Conformance](@/docs/conformance.md)** — how the rules are measured.
