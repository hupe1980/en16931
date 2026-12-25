+++
title = "Conformance and performance"
weight = 9
description = "How en16931 is measured: KoSIT's validator, FeRD's ZUGFeRD 2.6 rules, CEN's and Peppol's unit tests, KoSIT's mutation suite, 59 published invoices."

[extra]
head_title = "Conformance with KoSIT, CEN, Peppol and FeRD validators"
+++

The rules are checked against the authorities' own validators and test suites, at
[pinned releases](#pinned-artefact-versions), on every change. A verdict that differs
is listed with its reason; an unlisted difference fails the build, and so does a listed
one that is gone.

The counts and summaries below are the suites' output, held by the suites themselves.

## KoSIT's validator

KoSIT's validator 1.6.3, with its XRechnung configuration `v2026-08-31`, against
`receive`:

| Documents | Agreement |
|---|---|
| every XRechnung document of the corpus | 195 accepted and 213 rejected by both; 4 differ |
| 1 183 changed copies of a complete UBL invoice, one per element or attribute | none differs |
| 1 172 changed copies of the same invoice in CII | 5 kinds of change are rejected here only |
| 340 documents written from 167 proofs | KoSIT accepts all |

A breach of each of CEN's fatal syntax rules is compared the same way. Copies on which
KoSIT's validator stops with a processing error are not counted.

- The 4 documents are KoSIT's own CII test instances whose BT-112 leaves the VAT out.
  `BR-CO-15` rejects them here; CEN's CII assertion passes when BT-112 = BT-109.
- The 5 kinds of change are an attachment without `@mimeCode` or without `@filename`, a
  date in an unknown format, a preceding invoice's date that is no calendar date, and
  missing payment terms (`BR-CO-25`).

## FeRD's rules for ZUGFeRD 2.6

FeRD's Schematron for ZUGFeRD 2.6 / Factur-X, on every profile from MINIMUM to EXTENDED:

| Documents | Agreement |
|---|---|
| 122 official samples of ZUGFeRD 2.5.2 and 2.6 as XML, and 122 as PDF | accepted, but for 4 that declare XRechnung and break its rules |
| 2 921 copies with one amount, category or line type changed | 2 kinds of change differ; 10 copies sit on the limit |
| 116 PDFs of the ZUGFeRD 2 community corpus | agree, but for 4 rules |
| 370 payloads written by `zugferd::payload` | valid against FeRD's schema; one uses VAT category `B`, which FeRD's list lacks |

FeRD's assertions sum in binary floating point, so a total exactly as far off as the
tolerance allows is refused there and accepted here: the 10 copies.

Not checked: `BR-FXEXT-12`, which `BR-FXEXT-08` implies; `BR-FXEXT-27`, a code list on an
item attribute no term maps; `BR-FXEXT-CII-DT-097a`, whose pattern contradicts its text;
and the `FX-SCH-*` rules on elements EN 16931 has no term for.

## CEN's unit tests

277 files and 1 131 assertions, each a minimal UBL fragment and the rule it must or must
not break. 1 027 CEN unit-test assertions run against the rules, and none disagrees:

```text
CEN conformance suite
  files:                  277
  assertions:            1131
  run:                   1027
  agreed:                1016  (98.9% of run)
  disagreed:                0
  diverged, declared:      11
     6 × an empty <cac:PostalAddress/> is an absent address here
     2 × a <cac:BillingReference/> with no child is an absent BG-3 here
     1 × a <cac:InvoicePeriod/> with no dates is an absent BG-14 here
     2 × two cac:TaxTotal elements cannot both be BT-110
  type-retired, by the reader:   66  (the term reported missing exactly when the suite expects the rule)
  skipped, unevaluated:     0  (undecidable)
  skipped, syntax rules:   32  (UBL-*/CII-*, the formats crate's job)
  skipped, malformed:       6  (a value the model refuses)
  skipped, unreadable:      0
  run, no indicator:        8  (absent cbc:ChargeIndicator, read as an allowance)
  core rules with no CEN expectation: 35 of 227
```

- **Declared divergences.** UBL can carry a group that is present and empty, which the
  model reads as absent. UBL permits two `cac:TaxTotal` in one currency; BT-110 is one
  field, so the reader reports the second as a duplicate, which rejects the document.
- **Type-retired rules** require a term the model cannot lack, so they are judged by
  whether the reader reports the term missing.
- **No expectation.** CEN's files say nothing about 35 of the 227 core rules, most of them
  the decimal checks the amount type retires.

## Peppol's unit tests

Peppol BIS 3.1.0 ships the same kind of suite for UBL and CII. Every fragment is received
with Peppol BIS required:

```text
Peppol conformance suite
  assertions:               529
  agreed:                   417
  agreed, by the reader:      6
  disagreed:                  0
  diverged, declared:        39
    24 × a cbc:CompanyID directly in cac:Party is not UBL
    10 × an empty element is an absent term here (Peppol's R008 reports it)
     2 × the binary object is not at its syntax's BG-24 place
     1 × cac:AccountingSellerParty is not UBL
     1 × an absent BT-129 is reported missing, not read as 1
     1 × a base quantity on the gross price only is not BT-149
  skipped, type-retired:     67
  skipped, unreadable:        0
```

Most divergences are fragments that are not valid UBL: Peppol's Schematron matches an
element wherever it stands, and the reader reports one UBL does not define as unmapped.

## KoSIT's mutation suite

226 *complete, valid* XRechnung invoices, each with changes that must break a named rule,
and an unchanged copy that must break none:

```text
XRechnung mutation suite
  instances:              226
  runnable mutations:     471
  run:                    381
  agreed:                 381  (100.0% of run)
  disagreed:                0
  skipped:                 90  (type-retired, not in the profile, or a value the model refuses)
```

## Published example invoices

The 59 complete invoices CEN and OpenPeppol publish as examples of correct usage. None
may have a fatal finding:

```text
published example invoices
  checked:                 59
  valid:                   59
  skipped:                  2  (each named with its reason)
```

One skipped file reproduces a bug report, the other fails CEN's own `BR-06`. CEN's Swedish
Peppol samples carry placeholder organisation numbers and GLNs, which
`PEPPOL-COMMON-R049` and `R040` reject here as in Peppol's validator; those two findings
are excused for those files by name.

## Rule coverage

Every rule has a fixture that makes it fire, or a declared reason why none can:

```text
conformance corpus
  registered:            368
  retired by the types:   51  (no state can make them fire)
  undecidable:             4  (CEN binds them to true() too)
  checkable:             313
  exercised by a case:   313  (100% of checkable)
  declared uncovered:      0
```

## The syntax corpora

Reading, writing and converting run over **500 published documents**: every UBL and CII
instance in the CEN, KoSIT and OpenPeppol trees.

The tree holds 326 UBL and 175 CII files, one of them deliberately not well-formed. The
round trips run over the 500 that parse; one has no BT-2, which UBL requires, so the
writers refuse it by name. The
[depth guard](@/docs/syntaxes.md#the-document-is-hostile-until-it-parses)
scans all 501 files.

| Suite | What it establishes |
|---|---|
| `roundtrip` | `Invoice → syntax → Invoice` is the identity in both syntaxes, reported per field |
| `fidelity` | the same property over all 500, where a difference is a failure *unless the writer reported it as an entry* |
| `cross_syntax` | read in one syntax, write in the **other**, read back — over the same 500, both directions |
| `order` | every element either writer emits is in schema sequence |
| `subset` | neither writer emits a forbidden element or attribute |
| `writer_absence` | neither writer leaves a term out without an entry |
| `reader_children` | neither reader skips an element without an entry |
| `corpus` | every published UBL and CII instance read; every unmapped element named |
| `schema_gate` | every document the suites write validates with `xmllint`: CII against CEN's D16B schema, UBL against the OASIS UBL 2.1 schemas |
| `zugferd_embed` | every PDF `zugferd::embed` writes passes veraPDF (PDF/A-3b) and reads back with no divergence: both profiles, into blank files and into the ZUGFeRD corpus's PDF/A-3 samples with their own invoice removed |

Crossing the syntaxes finds what a round trip cannot: a binding that is consistently
wrong, such as BT-90 on the seller in UBL and in the payment settlement in CII.

## Reader robustness: malformed and mangled documents

The 500 published documents are all well-formed. `reader_robustness` changes a complete
invoice in both syntaxes and validates, writes and reads back what remains:

| | Covers |
|---|---|
| random mutations | truncation, dropped characters, duplicated elements, renamed tags, deep nesting, an injected doctype |
| a full sweep | every value replaced with each of 16 adversarial strings |

`reader_absence` checks that the reader *reports* what it refuses. Every element of the
complete invoice and credit note, in both syntaxes, gets an unholdable value, an invalid
and a foreign `currencyID`, and is deleted. Each case must keep the value, invent none, or
be reported:

```text
reader sweep
  UBL invoice:            693
  CII invoice:            664
  UBL credit note:        696
  CII credit note:        664
  cases:                 2717  (value, currency and absence of every element)
  excused:                  2  (each with its reason)
  silent:                   0
```

`reader_children` asks the opposite: every child the schema declares is inserted
under every parent the published documents and those two fixtures show — once and
twice, a group with all its leaves and with each alone. Each inserted value is
unique and must be in the model or in an entry for it or its group, and no value
that was there may go missing without one:

```text
children sweep
  UBL:                   6744  (under 160 parents; 1 more reported whole)
  CII:                   3289  (under 85 parents; 1 more reported whole)
  CII, EXTENDED:         3259  (under 83 parents; 0 more reported whole)
  cases:                13292
  excused:                  6  (each with its reason)
  silent:                   0
```

Each exception names why it is no term (for example `cbc:UBLVersionID`, the
version of the syntax); a stale one fails the suite.

`writer_absence` does it to the writers. Each field of the two fixtures is
emptied in turn, and each group hollowed; what is left must read back, or an
entry must say what the syntax could not carry:

```text
writer sweep
  cases:                 1172
  carried:               1121
  reported:                35
  refused:                 16
  silent:                   0
```

A model is refused when the target schema has no form for it, as without a line.

Coverage-guided fuzzing runs in CI on every change: 4 `cargo-fuzz` targets, for reading
any bytes, extracting from a PDF, writing and reading back a generated invoice, and
embedding into a PDF/A.

## The ZUGFeRD corpus

The 151 PDFs of the public ZUGFeRD corpus are extracted one by one:
148 come back with an invoice. The other three have nothing attached, a deliberately
misnamed attachment, and an XML declaring the encoding `UTF-8-W/O-BOM`.

## Pinned artefact versions

| | Pinned at |
|---|---|
| `ConnectingEurope/eInvoicing-EN16931` | tag `validation-1.3.17`, commit `6e35e0ab8b09eb183f7d84b282e24ef95f9f5715` |
| `itplr-kosit/xrechnung-schematron` | tag `v2.6.0`, commit `217c6cbf8ac9a99d780cefb4f044b2c2778d4744` |
| `itplr-kosit/validator-configuration-xrechnung` | tag `v2026-08-31`, commit `b436fc4bf05ad501ab5cbb4a53fdffee3d4e18be` |
| `OpenPEPPOL/peppol-bis-invoice-3` | BIS Billing tag `3.1.0`, commit `35f81dfd97a01043af84e4c546686fd6ff824877` (published 2026-11-23, mandatory from 2027-02-22) |
| `itplr-kosit/validator` | release `v1.6.3`, by the SHA-256 of its jar |
| `ZUGFeRD/mustangproject` | commit `15b7a0b2cdd2d494dbb32f723d553a01d236a513` (Apache-2.0), for FeRD's ZUGFeRD 2.6 Schematron, schemas and samples |
| `ZUGFeRD/corpus` | commit `031269e9c4f15dc1ce79da7e4b3f7dd5d294f059` (Apache-2.0) |
| OASIS UBL 2.1 (`docs.oasis-open.org`) | archive SHA-256 `60b80d76394a8a2add90723ecb8e0e2e9d826775de9749df37a72d60703f86ed` — the schemas the UBL schema gate validates against |

Pins are releases, never a branch, and each names its commit or checksum: the fetch fails
on any other content, and a weekly job reports a tag that has moved. Every report names the
releases its profile is verified against.

This crate runs CEN `1.3.17`, as Peppol BIS Billing 3.1.0 does; KoSIT's configuration
`v2026-08-31` is built on `1.3.16`. A test asserts every code value that differs between the
two.

The artefacts are not in the repository, because CEN's are EUPL-1.2 and the crates are
`MIT OR Apache-2.0`. See
[fetching the reference corpus](@/docs/contributing.md#fetching-the-reference-corpus).

## Validation benchmarks

```text
validate/core/5                      1.53 µs      ← the 5-line invoice
validate/core/1000                 129.6  µs      ← linear in line count
profile/EN 16931/5                   1.55 µs
profile/XRechnung 3.0/5              3.82 µs
profile/XRechnung 3.0 Extension/5    4.23 µs
```

`cargo bench`, on the maintainer's machine: read them as orders of magnitude.

## Read, write and convert benchmarks

```text
read/ubl/5              53.3 µs        write/ubl/5             29.5 µs
read/cii/5              60.4 µs        write/cii/5             26.0 µs
read/ubl/100           543 µs
read/cii/100           702 µs
read/ubl/1000            5.52 ms       write/ubl/1000           3.18 ms
read/cii/1000            6.85 ms       write/cii/1000           2.82 ms
convert/ubl-to-cii      85.0 µs        convert/cii-to-ubl      97.2 µs
```

`cargo bench -p en16931-formats --all-features`, on the same machine. Reading is linear in
line count.

## The generated tables

Code lists, element order, prohibitions and occurrences are derived from the pinned
artefacts, never typed. `cargo xtask check` re-derives all 8 and
fails if a committed file differs.

## See also

- **[Contributing](@/docs/contributing.md)** — running all of this locally.
