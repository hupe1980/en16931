+++
title = "Profiles"
weight = 4
description = "Validate against XRechnung 3.0, Peppol BIS Billing 3.0 and ZUGFeRD in Rust: what each profile checks, CIUS versus Extension, and the typed Validated proof."

[extra]
head_title = "XRechnung, Peppol BIS and ZUGFeRD profiles in Rust"
+++

A profile is the rule set a document claims in BT-24: a **CIUS** (Core Invoice
Usage Specification) narrows EN 16931, an **Extension** widens it. Five ship for
writing and proving:

| Profile | Checks | Conformant CIUS? | BT-24 |
|---|---:|---|---|
| EN 16931 core | 227 | n/a | `urn:cen.eu:en16931:2017` |
| XRechnung 3.0 | 283 | no | `…#compliant#urn:xeinkauf.de:kosit:xrechnung_3.0` |
| XRechnung 3.0 CVD | 291 | no | `…#compliant#…:xrechnung:cvd_0.9` |
| XRechnung 3.0 Extension | 297 | no | `…#conformant#…:extension:xrechnung_3.0` |
| Peppol BIS Billing 3.0 | 294 | **yes** | `…#compliant#urn:fdc:peppol.eu:2017:poacc:billing:3.0` |

Four more are recognised and checked on receipt, but not written:

| ZUGFeRD / Factur-X | Checks | Runs | An EN 16931 invoice? |
|---|---:|---|---|
| MINIMUM | 22 | the core rules FeRD keeps for its terms | no, it has no lines: *undefined* |
| BASIC WL | 147 | likewise | no, it has no lines: *undefined* |
| BASIC | 227 | every core rule | yes |
| EXTENDED | 204 | the core rules FeRD keeps, and its own `BR-FXEXT-*` | yes |

Any other BT-24, such as a foreign CIUS or an earlier XRechnung, names no profile, and
`receive` rejects the document as KoSIT's validator does. See
[ZUGFeRD](@/docs/zugferd.md#which-zugferd-profiles-are-en-16931-invoices) for its
profiles.

## Selecting a profile

Use the constants in `en16931::profiles`, or parse a slug, a display name, an alias
(`core`, `bis3`, `peppol-bis-3`) or a BT-24. An unknown name lists the slugs:

```rust
use en16931::Profile;

let p: &Profile = "core".parse()?;                      // EN 16931
let err = "xrechung".parse::<&Profile>().unwrap_err();  // unknown profile "xrechung"; known: en16931, …
```

`profiles::classify` says what a received BT-24 declares, and
`examples::for_profile` returns a valid example for each of the five.

## The typed proof

```rust
use en16931::profiles::PeppolBis3;
use en16931::validation::profile::Validated;

let proof: Validated<PeppolBis3> = Validated::new(invoice)?;  // Err carries the report
serialise_peppol(&proof);            // signature demands the CIUS proof
accepts_core(proof.widen());         // free, no re-validation
```

`Validated<P>` can only be constructed by passing profile `P`, so a function that
takes one cannot be handed an unchecked invoice or one checked against another
profile.

### When is an XRechnung not a valid core invoice?

EN 16931-1 §4.4.4 lets a receiver without the CIUS process an invoice that follows a
conformant one. `widen()` exists only where that holds. KoSIT relaxes `BR-CL-21` and
`BR-CL-23`, so a valid XRechnung can break a core rule; validate it again with
`Validated::<En16931>::new(invoice)`. `Profile::is_conformant_cius()` answers for a
profile.

## Profiles are siblings, not levels

No profile is stricter than another in every rule:

- XRechnung permits `BT-3 = 389` (self-billed) and Peppol does not; Peppol permits
  `386` (prepayment) and XRechnung does not.
- CEN's `BR-48` lets VAT category `O` omit the breakdown rate (BT-119); XRechnung's
  `BR-DE-14` requires it always.

## A CIUS is a set of restrictions

A CIUS mostly narrows the model: a term becomes mandatory, or its codes fewer. Such
restrictions are data, and the rules follow from them. XRechnung has twelve:

```rust
use en16931::profiles;
use en16931::validation::profile::Restriction;

let ids: Vec<_> = profiles::XRECHNUNG.restrictions.iter().map(Restriction::id).collect();
assert!(ids.contains(&"BR-DE-3"));    // Seller city (BT-37) is mandatory
assert!(ids.contains(&"BR-DE-17"));   // BT-3 restricted to eight codes
```

Each keeps its published id and KoSIT's text:

```text
[BR-DE-3] BG-4/BT-37 — Das Element "Seller city" (BT-37) muss übermittelt werden.
```

## Pre-flight: which fields will this profile ask me for?

A profile lists the terms it requires before the invoice exists, so master data can
be fetched in one round trip:

```rust
use en16931::invoice::{Party, PartyRole};
use en16931::profiles::XRECHNUNG;

let gaps = Party::default().missing_for(&XRECHNUNG, PartyRole::Buyer);
let terms: Vec<_> = gaps.iter().map(|m| m.term.0).collect();
assert!(terms.contains(&52));   // BT-52 Buyer city      — BR-DE-8
assert!(terms.contains(&53));   // BT-53 Buyer post code — BR-DE-9
```

`XRECHNUNG.missing_terms(&invoice)` does the same for a whole document. Conditional
rules need the document: `BR-DE-23-a` asks for BT-84 only if BT-81 names a credit
transfer. `validate` remains the complete check.

## Which XRechnung rules are warnings?

A rule that says *soll* rather than *muss* does not reject an invoice:

| Rule | Reports |
|---|---|
| `BR-DE-19`, `BR-DE-20` | an IBAN that fails its checksum |
| `BR-DE-26` | a corrected invoice that does not cite the original |
| `BR-DE-27`, `BR-DE-28` | a telephone number or an email address that does not look like one |
| `BR-DE-17`, `BR-DE-21` | an invoice type code outside XRechnung's eight, or another specification identifier in BT-24 |
| `BR-DEX-02` | in the Extension, a line whose sub-invoice lines do not add up to it |
| `BR-DE-TMP-32` | *information*: a suggestion to state a delivery date |

XRechnung also runs `BR-CL-21`, `BR-CL-23` and the merged `R120` as warnings. See
[whose severity applies](@/docs/validation.md#severity-is-the-authority-s-not-ours).

The IBAN hint names what failed — a character, the length, the check digits — and
never the digits that would pass, which would turn a typo into someone else's account.
The `sepa` feature adds each country's length and structure.

## Payment instructions (BG-16)

The model holds accounts (BG-17), a card (BG-18) and a direct debit (BG-19) side by
side, as the standard allows:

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
require it, and `-23-b`, `-24-b` and `-25-b` forbid the other two.

## The XRechnung Extension

`profiles::XRECHNUNG_EXTENSION` **widens** the core model, so a valid Extension
invoice need not be core-valid:

| | Core / CIUS | Extension |
|---|---|---|
| BT-125 mime code | six codes | + `application/xml` |
| scheme identifiers | ISO 6523 ICD / CEF EAS | + `XR01`–`XR03` (DiGA) |
| BT-115 | `BR-CO-16` | `BR-DEX-09`, third-party payments added back |

It adds two groups, both in `en16931::extensions`:

- **`BG-DEX-01` sub-invoice lines**, for positions that decompose. A sub-line may
  state no quantity (BT-129) and no price (BG-29). They are written in UBL invoices
  only; a credit note or CII has no place for them, and the writer says so.
- **`BG-DEX-09` third-party payments**, for German digital health, where a statutory
  insurer settles part of an invoice addressed to the insured.

**XRechnung CVD** calls itself a CIUS and also widens: its BT-158 scheme `CVD` is not
in UNTDID 7143, so core `BR-CL-13` is information there.

## XRechnung merges 21 of Peppol's rules — and rewrites two

That is 21 of the 47 `PEPPOL-EN16931-*` rules here. The 26 left out are
`CL001`…`CL003`, `CL006`…`CL008` (Peppol's narrower code lists), `P0104`…`P0112`
(VATEX codes per category, and the German type-code rule), `P0100`, `P0101`, `F001`,
`R002`…`R004`, `R006`, `R007`, `R051`, `R080` and `R100`. Two differ:

| | Peppol | XRechnung |
|---|---|---|
| `R120` severity | `fatal` | `warning` |
| `R040` / `R120` tolerance | 0.02 always | 0.5 for HUF, 0.02 otherwise |

## Peppol's national rules

Of the **108** national rules in Peppol BIS Billing 3.1.0, the 31 German
`DE-R-*` rules are KoSIT's own under Peppol ids and run under the XRechnung
profiles, and **77 are not implemented** (DK 14, GR 18, IS 10, IT 4, NL 9, NO 2,
SE 13, SK 7; 60 fatal and 17 warning). A Peppol access point in those countries can
reject an invoice that passes here: `NL-R-002`, for example, makes the seller's
address mandatory.

## Can these VAT categories share one invoice?

Two of the ten VAT categories are exclusive: `O` (not subject to VAT) excludes every
other, and `B` (Italy's split payment) excludes `S`. The codes alone decide it:

```rust
use en16931::VatCategory;
use en16931::VatCategory::{OutOfScope, SplitPayment, Standard, ZeroRated};

assert!(VatCategory::can_share_document(&[Standard, ZeroRated]).is_ok());

let err = VatCategory::can_share_document(&[Standard, OutOfScope]).unwrap_err();
assert_eq!(err.rules, ["BR-O-11", "BR-O-12", "BR-O-13", "BR-O-14"]);

assert!(VatCategory::can_share_document(&[SplitPayment, ZeroRated]).is_ok());
assert!(VatCategory::can_share_document(&[SplitPayment, Standard]).is_err());
```

A German municipal invoice that combines a *hoheitliche Abwassergebühr* (`O`) with
drinking water (`S`) must therefore be two invoices. On the command line:
[`en16931 categories S O`](@/docs/cli.md#categories).

## See also

- **[Syntaxes](@/docs/syntaxes.md)** — turning a proof into UBL or CII.
- **[Conformance](@/docs/conformance.md)** — how the profiles are measured.
