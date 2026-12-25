+++
title = "Validation"
weight = 3
description = "EN 16931 validation in Rust: 368 business rules, VAT category tables, tolerance regimes, authority severities, suppression, and JSON or SVRL reports."
+++

`validate(&invoice)` runs the core EN 16931 rule set and returns a report.
`profiles::XRECHNUNG.validate(&invoice)` runs core plus XRechnung. Both work on
the model, not a document, and point their findings at business terms.

## Which rules are registered?

368 rules registered: 51 rules retired by the type system — no state of the
model can make them fire — 4 undecidable at the semantic layer (CEN binds them
to `true()` too), and the remaining 313 exercised by their own failing fixture.
**4** of those are this crate's own, namespaced `EN-*`.

The coverage gate fails if a rule is neither exercised nor declared retired or
undecidable, and if a declared rule has since become exercised.

```text
conformance corpus
  registered:            368
  retired by the types:   51  (no state can make them fire)
  undecidable:             4  (CEN binds them to true() too)
  checkable:             313
  exercised by a case:   313  (100% of checkable)
  declared uncovered:      0
```

| Family | Count | What |
|---|---:|---|
| `BR-*` and the nine VAT families | 156 | cardinality, presence, the category tables |
| `PEPPOL-EN16931-*` | 47 | Peppol BIS Billing 3.0 |
| `PEPPOL-COMMON-*` | 20 | Peppol's identifier checks — GLN, national registry numbers, Dutch, Belgian and Luxembourg VAT numbers |
| `BR-DE-*` | 27 | XRechnung |
| `BR-CO-*` | 24 | the totals and derivation chain |
| `BR-CL-*` | 23 | code-list membership |
| `BR-DEC-*` | 21 | decimal places — all 21 retired by `InvoiceAmount` |
| `BR-DEX-*` | 14 | the XRechnung Extension — of KoSIT's 15; `BR-DEX-15` checks a CII element |
| `BR-FXEXT-*` | 28 | FeRD's rules for ZUGFeRD EXTENDED |
| `FX-SCH-*` | 1 | FeRD's cardinality of BT-20 in EXTENDED |
| `UBL-CR-*` | 1 | sub-invoice lines outside the XRechnung Extension |
| `BR-TMP-*` | 2 | temporary CEN rules |
| `EN-*` | 4 | this crate's own, namespaced so they cannot be mistaken for CEN's |

Out of scope: the **1 346 syntax rules** (`UBL-*`, `CII-*`) belong to
[`en16931-formats`](@/docs/syntaxes.md), and most of Peppol's national rules are
not implemented — [Peppol's national rules](@/docs/profiles.md#peppol-s-national-rules)
says which.

### This crate's own four

- **`EN-CURRENCY-01`** — BT-5 is `XXX`, ISO 4217 for *no currency*. `BR-CL-04`
  accepts it, so without this rule an invoice denominated in nothing validates.
- **`EN-EXT-01`** — the invoice carries an extension group the profile in hand
  cannot represent, so writing it out would lose it. One warning per group, at
  the group (`BG-DEX-01`); for advance payments (`BG-X-45`) a hint adds the
  German [§14c consequence](@/docs/billing.md#advance-payments-and-ss14c-ustg).
- **`EN-EXT-02`** — a sub-line group keyed to a BG-25 line that does not exist.
- **`EN-SEPA-01`** — BT-90 is not a SEPA Creditor Identifier (EPC AT-02): its
  length, characters, country or EPC262-08 check digits are wrong. A warning in
  every build; its hint names the part that failed.

## The nine VAT category families

EN 16931-1 §6.4.3 writes these as **nine parallel tables** with the same ten row
headings. One checker per row, parameterised by a table; each category keeps
**its own real id** in reports.

| Row | Taxed (`S`, `L`, `M`) | Zero-tax (`Z`, `E`, `AE`, `K`, `G`, `O`) |
|---|---|---|
| `-01` groups | *at least one* — may repeat per rate | **exactly one** |
| `-05/06/07` rate | `S` > 0; `L`/`M` ≥ 0 | `= 0`, except `O` which must be **absent** |
| `-08` base | grouped by **(category, rate)** | grouped by category alone |
| `-09` tax | `= base × rate`, ±1.00 | `= 0`, exact |
| `-10` reason | **forbidden** | **required** |

**`BR-IG-*` is IGIC (`L`), `BR-IP-*` is IPSI (`M`)**, as in CEN's UBL Schematron
and the category code list. CEN 1.3.17's CII Schematron swaps the two ids:
its `BR-IP-01` tests `L`. Peppol BIS 3.1.0 ships a corrected copy, and this
crate follows the same meaning in both syntaxes. So for an IGIC line missing its
breakdown, the report says `BR-IG-01` where CEN's CII run says `BR-IP-01`.
`tests/artefact_pin.rs` pins the swap and fails once CEN corrects it.

**CEN writes `-01` and `-08` once per syntax, and the two disagree.** For the
taxed categories its UBL artefact allows BT-116 to be up to 1.00 off and its CII
one compares to the cent; for the untaxed ones it is the other way round.
`validate` and `Validated` demand what **both** accept, so a proved invoice can be
written in either syntax. `receive` holds a document to its own syntax, as
KoSIT's validator does; `Check::binding` chooses explicitly:

```rust
use en16931::profiles;
use en16931::validation::{Binding, Check};

let report = Check::new(&profiles::XRECHNUNG).binding(Binding::Ubl).run(&invoice);
```

`BR-*-08` is the only rule tying invoice lines to the VAT breakdown: it is what
turns a mis-attributed line into a reported error.

## Which tolerances apply?

| Regime | Rules | Tolerance | Whose | Where |
|---|---|---|---|---|
| Totals chain | `BR-CO-10` … `BR-CO-16` | **exact** | CEN | core |
| VAT derivation | `BR-CO-17`, `BR-*-08/09` | **±1.00**, on absolute values | CEN artefacts | core |
| Line & allowance derivation | `R120`, `R040` | **±0.02** | Peppol | profile |
| …the same rules, in HUF | `R120`, `R040` | **±0.5** | XRechnung | profile |
| Totals chain, EXTENDED | `BR-FXEXT-CO-10` … `CO-15`, `-08` | **±0.01 per item summed** | FeRD | profile |

None of it is in the standard: §6.4.2 states `BR-CO-17` as a plain equation.
XRechnung rewrites Peppol's constant to `if($documentCurrencyCode = 'HUF') then
0.5 else 0.02` when it merges the rules in; Peppol never widens it. So the same
forint invoice can be a valid XRechnung and an invalid Peppol document, and
tolerance belongs to the **rule instance a profile holds**, not the crate.

```text
// Exact — one cent out is fatal.
BR-CO-14:  BT-110 = 19.01 against Σ BT-117 = 19.00   → fires

// ±1.00 on absolute values, which is what lets credit notes pass.
BR-CO-17:  BT-117 = 18.50 against 100.00 × 19%       → passes
BR-CO-17:  BT-117 = 17.50                            → fires

// ±0.02, Peppol only.
R120:      BT-131 = 100.02 against 1 × 100.00        → passes
R120:      BT-131 = 100.03                           → fires
R120 under the core profile                          → not a rule at all
```

`R120` has **no CEN counterpart**: under core, BT-131 need not equal quantity ×
price. `R046` looks like `R040`'s sibling but has **no slack**.

### How `round` is computed

The artefacts round in XPath:

```text
round(abs(TaxableAmount) * (Percent div 100) * 10 * 10) div 100
```

and pick the zero-rate branch of `BR-CO-17` on `round(Percent) = 0`. **XPath's**
`fn:round` rounds half towards +∞, which no `rust_decimal::RoundingStrategy`
reproduces:

| | `round(0.5)` | `round(2.5)` | `round(-0.5)` |
|---|---|---|---|
| XPath `fn:round` | `1` | `3` | `0` |
| `Decimal::round` — banker's | `0` | `2` | `0` |
| half away from zero | `1` | `3` | `-1` |

The rules use the definition, `floor(x + 0.5)`, computed as `floor(x)` plus one
when the fraction is at least a half (`x + 0.5` would itself round a value with
28 places). A VAT rate of exactly **0.5 %** (Spain's *recargo de equivalencia*)
rounds to `1` for the artefact and to `0` for banker's, which would send
`BR-CO-17` down its zero-rate branch.

## Severity is the authority's, not ours

Severity belongs to a rule **in a profile**, and the authorities publish it in
**two files that cover different rules**. Reading either alone rejects documents
Germany accepts.

**1. The validator configuration** re-levels *CEN's* rules, once per scenario:

```xml
<!-- overwrites CEN severity level "fatal" for codelist values of BT-130 … -->
<customLevel level="warning">BR-CL-23</customLevel>
<!-- overwrites CEN severity level "fatal" to enable use of mime codes per BR-DEX-01 -->
<customLevel level="information">BR-CL-24</customLevel>
```

Nine CEN rules are re-levelled across the three XRechnung scenarios, and the
profiles carry all nine. `BR-CL-21` and `BR-CL-23` are among them: their CEN
tables lag the registries they track (ISO 6523 ICD, UN/ECE Rec 20/21).

**2. The Schematron's own `flag`** carries the severity of *KoSIT's* rules, and
9 of the 55 the XRechnung profiles run are not fatal:

```xml
<assert test="matches(normalize-space(cbc:Telephone), $XR-TELEPHONE-REGEX)"
  flag="warning" id="BR-DE-27">…</assert>
```

| | Why not fatal |
|---|---|
| `BR-DE-26` | *"soll … übermittelt werden"* — a corrected invoice **should** cite the original |
| `BR-DE-27`, `BR-DE-28` | a telephone number with two digits; an address that is not quite one |
| `BR-DE-17`, `BR-DE-21` | scoping, not malformation: a lawful EN 16931 type code, or a BT-24 naming another CIUS |
| `BR-DE-19`, `BR-DE-20` | an IBAN that fails its checksum |
| `BR-DEX-02` | a line whose sub-invoice lines do not add up to it |
| `BR-DE-TMP-32` | information: a suggestion to state a delivery date |

A test reads `scenarios.xml` and both Schematrons, comparing all 121 severities
the three XRechnung profiles run. A finding is re-levelled, never dropped, and
leads with its severity:

```text
XRechnung 3.0 Extension validation (…) — 297 rule(s) checked, 3 finding(s) (1 fatal, 2 information), INVALID
  fatal        [BR-DEX-04] BG-7 — Any scheme identifier in cac:PartyIdentification MUST be …
  information  [BR-DE-TMP-32] BT-72 — Eine Rechnung sollte zur Angabe des Liefer-/…
  information  [BR-CL-10] BG-7 — Any identifier identification scheme identifier MUST be …
```

### Which CEN release each authority built against

A code list that differs between two CEN releases can turn a valid invoice
fatal, so `tests/artefact_pin.rs` reads the CEN release out of each authority's
artefact and fails when one differs from this crate's, unless that skew is
declared with every diverging code value asserted. This crate runs CEN
`1.3.17`, as Peppol BIS Billing 3.1.0 does; KoSIT's `v2026-08-31` configuration
names `1.3.16`, and that skew is declared.

## How do I look up a rule?

Rules are data — id, severity, provenance, the business terms they touch, and the
standard's wording — so the registry is listable, filterable and explainable.

```rust
use en16931::validation::rules::{explain, explain_restriction};

assert_eq!(explain("BR-CO-3").map(|r| r.id.as_str()), Some("BR-CO-03"));   // padding
assert!(explain("BR-AF-8").is_none());                                      // no family mapping
assert!(explain("PEPPOL-EN16931-R120").is_some());
assert!(explain_restriction("br-de-3").is_some());                          // a restriction
```

`touching(BtId(117))` lists the rules that constrain BT-117, `Profile::rules`
those a profile runs. The syntax rules a reader's entry cites (`UBL-SR-43`) are
in `en16931_formats::explain`.

### Hints

The rule text stays the authority's; advice goes in a separate hint, present
only where the crate knows more than the rule text:

```text
[BR-CL-25] BG-7/BT-49 — Endpoint identifier scheme identifier MUST belong to the
CEF EAS code list. [hint: 9958 was DE:LID — the Peppol Leitweg-ID scheme, and has
been withdrawn; use 0204 instead]
```

## How do I suppress a rule?

`Check` allows suppression and prints it on every report:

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

The suppressed ids are printed by `Display` and carried in the JSON;
`rules_checked` drops by the number of checks actually removed.

### How does a receiver re-level a rule?

KoSIT's `customLevel`, on the receiving side:

```rust
use en16931::{Invoice, Severity, profiles, validation::Check};

let report = Check::new(&profiles::XRECHNUNG)
    .relevel("BR-CL-23", Severity::Warning)   // unit codes our ERP still sends
    .run(&Invoice::default());
assert_eq!(report.relevelled(), [("BR-CL-23".to_owned(), Severity::Warning)]);
```

The rule still runs and its finding appears at the new level; the report records
the re-levelling.

### When does `Check::prove` refuse?

`Check::prove` returns a [`Validated<P>`](@/docs/profiles.md) only when the
check runs `P`'s rule set as published and the invoice passes it:

| Refusal | Why |
|---|---|
| `ProveError::Rejected` | the invoice has a fatal finding; it carries the invoice and the report |
| `ProveError::Suppressed` | a rule set with a hole may accept documents the full set rejects |
| `ProveError::Relevelled` | a proof names a profile's rule set as published, at its published severities |
| `ProveError::WrongProfile` | `P` names a profile this `Check` does not run |

`Check::of::<P>()` makes the last one unrepresentable. `Check::new` is for the
runtime case — a CLI resolving `--require`, a service reading BT-24.

## Report formats: JSON and SVRL

A versioned JSON shape, and **SVRL** behind `features = ["svrl"]`.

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
    { "authority": "CEN",        "repo": "ConnectingEurope/eInvoicing-EN16931",
      "gitRef": "validation-1.3.17" },
    { "authority": "KoSIT",      "repo": "itplr-kosit/xrechnung-schematron",
      "gitRef": "v2.6.0" },
    { "authority": "KoSIT",      "repo": "itplr-kosit/validator-configuration-xrechnung",
      "gitRef": "v2026-08-31" },
    { "authority": "OpenPeppol", "repo": "OpenPEPPOL/peppol-bis-invoice-3",
      "gitRef": "3.1.0" }
  ],
  "suppressed": [], "relevelled": [], "leftOut": [],
  "source": null, "identity": null, "declaration": null,
  "recommendation": null, "reasons": [], "layers": [], "required": null,
  "omitted": [], "findings": [
    { "rule": "BR-02", "severity": "fatal", "source": "standard+artefact",
      "location": "BT-1", "text": "An Invoice shall have an Invoice number (BT-1)." }
  ]
}
```

For a received document, `en16931_formats::receive(…).to_interchange()` also
fills:

| Field | Content |
|---|---|
| `layers` | container, syntax, schema, semantic — each `valid`, `invalid` or `skipped`, with entries carrying a kind, a level, a syntax path, the business term, the value and the cited artefact rule; `omitted` counts those past the first 100 of a kind and rule, or 1,000 of a kind that cite none |
| `identity` | seller, BT-1, BT-2 |
| `declaration` | what the document's BT-24 declares, as classified |
| `recommendation`, `reasons` | `accept`, `reject` or `undefined`, and why |
| `required` | the report under the profile the receiver requires, when that is not the declared one |

A rule that fails more than 100 times keeps its first 100 findings; `omitted` states
how many more, by rule and level.

`en16931 validate --format json` prints them. SVRL renders every layer: a fatal
or warning entry is an `svrl:failed-assert` with an id in this crate's namespace
(`en16931:schema:duplicate`), an information entry (an element the reader does
not map) an `svrl:successful-report`. `svrl::reports_to_svrl` writes several
reports as one document.

`ValidationReport` derives `Serialize`, but that shape is internal. `Report` is
the stable one: it changes only by bumping `schema`.

### What a report carries beyond SVRL

Each rule's **provenance** (CEN's, a profile's, or this crate's), the **profile
and edition**, and the **authority releases** the rules were verified against —
per profile, because rules come from different authorities. An XRechnung report
cites four: CEN's model, KoSIT's Schematron, KoSIT's validator configuration
(which decides the severities), and OpenPeppol's, 21 of whose rules XRechnung
merges in.

The SVRL feature **adds no dependencies**: writing it needs escaping, not a
parser. `svrl:text` stays byte-identical to the authority's wording, and this
crate's advice goes in Schematron's supplementary-text element. `location`
carries a business-term path rather than an XPath, and the output says so in a
comment.

## Which language are messages in?

Every message is its authority's assert text, verbatim: CEN and Peppol rules in
English, KoSIT's `BR-DE-*` in German, as the German reference validator prints.
A test holds every text to the pinned Schematrons. Where an assert interpolates
XPath, the message names the business term instead. To show findings in one
language, key your own text on `rule` and `path`, which are stable.

## Can validation panic?

No. A property suite generates structurally valid, semantically absurd documents
— `i64::MAX` amounts that overflow when summed, quantities, prices and rates at
`Decimal`'s limits, zero base quantities that `R120` would divide by, empty
codes, thousands of lines — and asserts that validation terminates, never panics,
is **deterministic and stably ordered**, and never cites a rule id that
`explain()` cannot resolve.

No rule passes because its arithmetic failed. Sums are exact. The slack rules
(`R120`, `R040`) never divide or round: `quantity × price ÷ base` within 0.02 is
decided as two exact comparisons of products. A rule that compares to the digit
and needs a product a `Decimal` cannot hold fails, with a hint saying why.

The property suite runs on every commit, beside coverage-guided fuzzing of the
readers. The readers in `en16931-formats` refuse nesting deeper than
[`MAX_DEPTH`](https://docs.rs/en16931-formats/latest/en16931_formats/constant.MAX_DEPTH.html)
and more than
[`MAX_ATTRIBUTES`](https://docs.rs/en16931-formats/latest/en16931_formats/constant.MAX_ATTRIBUTES.html)
on one element before parsing, and any document carrying a DTD — see
[syntaxes](@/docs/syntaxes.md#the-document-is-hostile-until-it-parses).

## See also

- **[Profiles](@/docs/profiles.md)** — XRechnung, Peppol, and the typed proof.
- **[Conformance](@/docs/conformance.md)** — how all of the above is measured.
