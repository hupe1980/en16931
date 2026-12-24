+++
title = "Profiles"
weight = 4
description = "XRechnung 3.0, Peppol BIS Billing 3.0 and ZUGFeRD as EN 16931 profiles: check counts, CIUS versus Extension, and the typed Validated<P> proof."
+++

A sent invoice is almost always a **CIUS** (Core Invoice Usage Specification),
named by the document's BT-24 customization identifier. Five profiles ship:

| Profile | Checks | Conformant CIUS? | BT-24 |
|---|---:|---|---|
| EN 16931 core | 227 | n/a | `urn:cen.eu:en16931:2017` |
| XRechnung 3.0 | 283 | no | `…#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0` |
| XRechnung 3.0 CVD | 291 | no | `…#compliant#…:xrechnung:cvd_0.9` |
| XRechnung 3.0 Extension | 297 | no | `…#conformant#…:extension:xrechnung_3.0` |
| Peppol BIS Billing 3.0 | 294 | **yes** | `…#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0` |

*Checks* counts what a profile runs; every report states the same number, less
the rules you suppress.

## Selecting a profile

A profile parses from its slug, display name, an alias (`core` for EN 16931,
`bis3` or `peppol-bis-3` for Peppol) or its BT-24; an unknown name lists the
slugs:

```rust
use en16931::Profile;

let p: &Profile = "core".parse()?;                      // EN 16931
let err = "xrechung".parse::<&Profile>().unwrap_err();  // unknown profile "xrechung"; known: en16931, …
```

`en16931::examples::for_profile(&profiles::XRECHNUNG)` returns a valid example
for each.

`en16931::profiles::classify` also recognises a **received** document by the
ZUGFeRD / Factur-X identifiers. These are not among the five (nothing is written
or proved for them) but parse by slug (`zugferd-minimum`, `zugferd-basic-wl`,
`zugferd-basic`, `zugferd-extended`):

| ZUGFeRD / Factur-X | Checks | Runs | An EN 16931 invoice? |
|---|---:|---|---|
| MINIMUM | 22 | the core rules FeRD keeps for its terms | no — no lines; *undefined* on receipt |
| BASIC WL | 147 | likewise | no — no lines; *undefined* on receipt |
| BASIC (`#compliant#`) | 227 | every core rule | yes |
| EXTENDED (`#conformant#`) | 204 | the core rules FeRD keeps, and its own `BR-FXEXT-*` | yes |

[ZUGFeRD](@/docs/zugferd.md#which-zugferd-profiles-are-en-16931-invoices) has the
details.

Any other BT-24 (a foreign CIUS, an earlier XRechnung) names no profile, and a
receiver following KoSIT rejects the document.

## A CIUS is a set of restrictions

Schematron tools model a CIUS as "core rules plus extra rules". EN 16931 does
not: §7.3.2 lists thirteen kinds of change across six axes, and **only one axis
is "add a rule."** The other five restrict the model, so here they are data and
the rules are derived from them:

```rust
use en16931::profiles;
use en16931::validation::profile::Restriction;

// Ten of XRechnung's BR-DE rules are `Mandatory` restrictions and two are
// `CodeValues`: twelve rules that are data, not code.
let ids: Vec<_> = profiles::XRECHNUNG.restrictions.iter().map(Restriction::id).collect();
assert!(ids.contains(&"BR-DE-3"));    // Seller city (BT-37) is mandatory
assert!(ids.contains(&"BR-DE-17"));   // BT-3 restricted to eight codes
```

Each keeps its published id and KoSIT's text, and the path names the business
term:

```text
[BR-DE-3] BG-4/BT-37 — Das Element "Seller city" (BT-37) muss übermittelt werden.
```

The conditional payment-means rules (`BR-DE-23/24/25`), the `BR-DE-16`
identifier requirement and `BR-DE-26` need code, and are code.

### What this buys

**A CIUS can be checked for conformance.** §4.4.2 requires that *"the resulting
invoice document instance shall be fully compliant to the core invoice model"*.
Every restriction is a narrowing, so a profile that loosens something cannot be
expressed as one. Loosening is an **Extension** (§4.3, CEN/TR 16931-5).

**A *conformant* CIUS proof widens to core.** §4.4.4: an instance complying with
one *"can still be received and processed by a party who is not supporting the
CIUS"*. The conversion is infallible.

## The typed proof

```rust
use en16931::profiles::PeppolBis3;
use en16931::validation::profile::Validated;

let proof: Validated<PeppolBis3> = Validated::new(invoice)?;  // Err carries the report
serialise_peppol(&proof);            // signature demands the CIUS proof
accepts_core(proof.widen());         // §4.4.4 — free, no re-validation
```

`Validated<P>` can only be constructed by passing profile `P`, so a serialiser
that takes one cannot be handed an unchecked invoice or one checked against
another profile.

### Widening only where it holds

`widen()` exists only where §4.4.4 holds. `Profile::is_conformant_cius()`
answers `false` if any severity override relaxes a core rule, which is the case
for the three XRechnung profiles: KoSIT relaxes `BR-CL-21` and `BR-CL-23` (CVD
also `BR-CL-13`, the Extension further code-list rules). So a valid XRechnung
can be an invalid core invoice; re-validate with
`Validated::<En16931>::new(invoice)` instead. A property test asserts *if a
conformant CIUS accepts it, core accepts it.*

## Profiles are siblings, not levels

No profile is "more restrictive" than another: **XRechnung permits `BT-3 = 389`**
(self-billed) and Peppol does not; **Peppol permits `386`** (prepayment invoice)
and XRechnung does not.

BT-119: CEN's `BR-48` exempts VAT category `O` from stating a breakdown rate;
XRechnung's `BR-DE-14` requires it **unconditionally**. Suppressing BT-119 for
`O` because of `BR-O-05` (which governs BT-152, a different term) fails the
KoSIT validator.

## XRechnung merges 21 of Peppol's rules — and rewrites two

KoSIT's repository Schematron contains only `BR-DE-*`, `BR-DEX-*` and
`BR-TMP-*`. The build runs `peppol-into-xr.xsl` over it, splicing in every
Peppol assert named in `rule-list.xml`, and the result is what ships.

That is 21 of the 47 `PEPPOL-EN16931-*` rules here. The 26 left out are
`CL001`…`CL003` and `CL006`…`CL008` (Peppol's narrower code lists), `P0104`…`P0112` (the
VATEX-to-category pinning, plus the German-parties type-code rule that would be
circular inside a German CIUS), `P0100`, `P0101`, `F001`, `R002`…`R004`,
`R006`, `R007`, `R051`, `R080` and `R100`.

Two are **rewritten on the way in**, so each profile holds its own instance:

| | Peppol | XRechnung |
|---|---|---|
| `R120` severity | `fatal` | **`warning`** |
| `R040` / `R120` slack | `0.02` always | **`0.5` for HUF**, 0.02 otherwise |

KoSIT's validator configuration lists only CEN's Schematron and KoSIT's own;
the second already contains the merged Peppol rules.

## Peppol's national rules

Of the **108** national rules in Peppol BIS Billing 3.1.0, the 31 German
`DE-R-*` rules are KoSIT's own under Peppol ids and run under the XRechnung
profiles, and **77 are not implemented** (DK 14, GR 18, IS 10, IT 4, NL 9, NO 2,
SE 13, SK 7; 60 fatal and 17 warning). Some check a national registry's identifier
format or check digit; many are ordinary rules scoped by the seller's country —
`NL-R-002` and `IT-R-002`…`004` make the seller's address mandatory, `SE-R-006`
restricts the VAT rate.

## The XRechnung Extension

`profiles::XRECHNUNG_EXTENSION` is §4.3's second mechanism. Where a CIUS
narrows, it **widens**:

| | Core / CIUS | Extension |
|---|---|---|
| BT-125 mime code | six codes | + `application/xml` |
| scheme identifiers | ISO 6523 ICD / CEF EAS | + `XR01`–`XR03` (DiGA) |
| BT-115 | `BR-CO-16` | **`BR-DEX-09`** — third-party payments added back |

It adds two groups the core model has no term for, both in
`en16931::extensions` rather than on `InvoiceLine`:

- `BG-DEX-01` sub-invoice lines, for positions that decompose. A sub-line has
  the terms XRechnung 3.0.2, section 16 gives it; it may state no quantity
  (BT-129) and no price (BG-29), because `BR-22` and `BR-26` hold on
  `cac:InvoiceLine` only, and `SubInvoiceLine::quantity` and `price` are then
  `None`. A UBL credit note has no sub-lines: its line type nests
  `cac:SubCreditNoteLine`, which no authority binds, so the writer drops them
  with a note and the reader reports a `cac:SubInvoiceLine` there as a schema
  fact.
- `BG-DEX-09` third-party payments, for German digital health, where a statutory
  insurer settles part of an invoice addressed to the insured.

Because it widens, an Extension-valid invoice need **not** be core-valid, and
there is no widening from it.

**CVD.** Its identifier says `#compliant#` (§4.3's word for a CIUS), but
`BR-TMP-CVD-01` checks BT-158's scheme against UNTDID 7143 **plus `CVD`**, which
is not in UNTDID 7143. A conforming CVD invoice therefore violates core
`BR-CL-13`. This crate follows the behaviour, not the label: reporting
`BR-CL-13` as fatal would reject documents KoSIT accepts.

## Payment instructions (BG-16)

The standard allows accounts (BG-17), a card (BG-18) and a direct debit (BG-19)
side by side, and the model holds them so:

```rust
use en16931::invoice::PaymentInstructions;

let PaymentInstructions {
    means_code,               // BT-81
    means_text,               // BT-82
    remittance_information,   // BT-83
    credit_transfers,         // BG-17, one per account
    card,                     // BG-18
    direct_debit,             // BG-19
} = payment;
```

XRechnung allows only the group BT-81 names: `BR-DE-23-a`, `-24-a` and `-25-a`
require it, and `-23-b`, `-24-b` and `-25-b` forbid the other two. The readers
read every group a document carries, so both halves report as KoSIT's validator
does.

`BR-DE-19` and `-20` want a *correct IBAN*: ISO 7064 mod-97-10, with no network,
so it runs on `wasm32`; the optional `sepa` feature adds the ISO 13616
registry's length and structure per country. Both are **warnings**, matching
KoSIT's *soll*. The hint names what failed (a character, the length for the
country, the check digits), never check digits that *would* pass: those would
turn a typo into a valid-looking IBAN of someone else's account.

### Which XRechnung rules are warnings?

A rule that says *soll* rather than *muss* does not reject an invoice; KoSIT's
Schematron marks each `flag="warning"`:

| | |
|---|---|
| `BR-DE-19`, `BR-DE-20` | an IBAN that fails its checksum |
| `BR-DE-26` | a corrected invoice that does not cite the original |
| `BR-DE-27`, `BR-DE-28` | a telephone number with two digits; an address that is not quite one |
| `BR-DE-17`, `BR-DE-21` | scoping, not malformation: a lawful EN 16931 type code, or a BT-24 naming another CIUS |
| `BR-DEX-02` | in the Extension, a line whose sub-invoice lines do not add up to it |
| `BR-DE-TMP-32` | *information* — a suggestion to state a delivery date |

`BR-DE-17` and `BR-DE-21` are §7.3.2 **restrictions**, fatal by construction,
so the profile states their published severity explicitly. A test compares each
against the Schematron.

## Pre-flight: which fields will this profile ask me for?

On a half-built invoice `validate` returns a hundred findings about lines and
totals that do not exist yet. Because restrictions are data, a profile can list
what it needs **before** the data is fetched:

```rust
use en16931::invoice::{Party, PartyRole};
use en16931::profiles::XRECHNUNG;

let gaps = Party::default().missing_for(&XRECHNUNG, PartyRole::Buyer);
let terms: Vec<_> = gaps.iter().map(|m| m.term.0).collect();
assert!(terms.contains(&52));   // BT-52 Buyer city      — BR-DE-8
assert!(terms.contains(&53));   // BT-53 Buyer post code — BR-DE-9
```

Master data in a contract service is then fetched in one round trip.
`XRECHNUNG.missing_terms(&invoice)` does the same for a whole document.

Only restrictions are covered, so the answer is exact. Conditional rules
(`BR-DE-23-a` asks for BT-84 only if BT-81 names a credit transfer) need the
document; `validate` remains the complete check.

## Can these VAT categories share one invoice?

Two of the ten VAT categories are **exclusive**, and theirs are the only rules
in EN 16931 that a set of category codes decides on its own:

```rust
use en16931::VatCategory;
use en16931::VatCategory::{OutOfScope, SplitPayment, Standard, ZeroRated};

assert!(VatCategory::can_share_document(&[Standard, ZeroRated]).is_ok());

let err = VatCategory::can_share_document(&[Standard, OutOfScope]).unwrap_err();
assert_eq!(err.rules, ["BR-O-11", "BR-O-12", "BR-O-13", "BR-O-14"]);

// Italy's split payment excludes the standard rate, and nothing else.
assert!(VatCategory::can_share_document(&[SplitPayment, ZeroRated]).is_ok());
assert!(VatCategory::can_share_document(&[SplitPayment, Standard]).is_err());
```

A German municipal invoice combining a *hoheitliche Abwassergebühr* (`O`) with
drinking water (`S`) has no valid EN 16931 rendering.

```console
$ en16931 categories S O
  S   standard rate
  O   services outside the scope of VAT

REFUSED: VAT categories O and S cannot share one document (BR-O-11, BR-O-12, BR-O-13, BR-O-14) — …
$ echo $?
1
```

A test sweeps all **1 024 subsets** of the ten categories and asserts this
refuses exactly when the validator's exclusivity rules report.

The `rules` named are the family that governs the exclusivity, not the ones that
will fire: `BR-O-11` covers a second breakdown group, `-12` a line, `-13` an
allowance and `-14` a charge, and which reports depends on where the other
category appears.

## See also

- **[Syntaxes](@/docs/syntaxes.md)** — turning a proof into UBL or CII.
- **[Conformance](@/docs/conformance.md)** — how the profile claims are measured.
