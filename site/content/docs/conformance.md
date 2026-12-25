+++
title = "Conformance and performance"
weight = 9
description = "EN 16931 conformance, measured: KoSIT's validator, FeRD's ZUGFeRD 2.6 rules, CEN's and Peppol's unit tests, KoSIT's mutation suite, 59 published invoices."
+++

The hand-written rules are checked against the authorities' own test suites, at
pinned releases, on every change. Every suite summary below is the suite's
output, and every count in the prose is asserted by the suite that measures it;
benchmark timings are measured, not asserted.

## KoSIT's validator

`tests/kosit_gate.rs` runs KoSIT's validator 1.6.3 with its XRechnung
configuration `v2026-08-31` in a container without network, and compares its
verdict with `receive`'s:

| Documents | Agreement |
|---|---|
| every XRechnung document of the corpus | 195 accepted and 213 rejected by both; 4 differ |
| 1 183 changed copies of a complete UBL invoice, one per element or attribute | none differs |
| 1 172 changed copies of the same invoice in CII | 5 kinds of change are rejected here only |
| 340 documents written from 167 proofs | KoSIT accepts all |

Copies on which KoSIT's validator stops with a processing error are not counted.
A breach of each of CEN's fatal syntax rules is compared the same way.

The 4 documents are KoSIT's own CII test instances whose BT-112 leaves the VAT
out. `BR-CO-15` rejects them here; CEN's CII assertion passes when
BT-112 = BT-109. The 5 kinds are an attachment without `@mimeCode` or without
`@filename` (CEN's rules are newer than the artefact KoSIT ships), a date in an
unknown format, a preceding invoice's date that is no calendar date, and missing
payment terms, which `BR-CO-25` asks for and CEN's CII binding tests only on
terms that exist.

An unlisted difference fails the build, and so does a listed one that is gone.

## FeRD's rules for ZUGFeRD 2.6

`tests/ferd_gate.rs` does the same with FeRD's Schematron for ZUGFeRD 2.6 /
Factur-X, on every profile from MINIMUM to EXTENDED:

| Documents | Agreement |
|---|---|
| 122 official samples of ZUGFeRD 2.5.2 and 2.6 as XML, and 122 as PDF | accepted, but for 4 that declare XRechnung and break its rules |
| 2 921 copies with one amount, category or line type changed | 2 kinds of change differ; 10 copies sit on the limit |
| 116 PDFs of the ZUGFeRD 2 community corpus | agree, but for 4 rules |
| 370 payloads written by `zugferd::payload` | valid against FeRD's schema; one uses VAT category `B`, which FeRD's list lacks |

FeRD's assertions sum in binary floating point, so a total exactly as far off as
the tolerance allows is refused there and accepted here: the 10 copies.

Three of FeRD's fatal EXTENDED rules are not checked: `BR-FXEXT-12`, which
`BR-FXEXT-08` implies; `BR-FXEXT-27`, a code list on an item attribute no term
maps; and `BR-FXEXT-CII-DT-097a`, whose pattern contradicts its text. FeRD's
`FX-SCH-*` rules on elements EN 16931 has no term for are not checked either.

## CEN's unit tests

277 files and 1 131 assertions, each a minimal UBL fragment with an explicit
expectation. 1 027 CEN unit-test assertions run against the rules; 66 more test
rules the model's types retire, and are judged by what the reader reports
instead; the rest are syntax rules or values the model refuses:

```xml
<test>
  <assert><error>BR-01</error></assert>
  <Invoice> … no CustomizationID … </Invoice>
</test>
```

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

Every expectation a test states is checked against the report of the **full**
rule set — a test may state several (`BR-29` and `BR-30` must both stay silent).
CEN's files say nothing about 35 of the 227 core rules, most of them the
`BR-DEC-*` decimal checks the model's amount types retire. What *other* rules do
on CEN's minimal fragments is not an expectation.

**Type-retired rules are checked through the reader.** Sixteen rules (`BR-12`
… `BR-46`, `BR-CL-03`) require a term the model cannot lack, so no invoice built
in code breaks them; a document can. CEN's 66 cases for them are judged by
whether the reader reports the term `missing` (or a currency `malformed`), and
all agree.

**Zero disagreements.** Each divergence is declared by file and rule with a
reason, and the list is asserted exactly: a divergence that starts agreeing
fails the build as a new one would. Two causes:

- UBL can carry a group that is present and empty — `<cac:PostalAddress/>`,
  `<cac:BillingReference/>`, `<cac:InvoicePeriod/>`. The model has no third
  state: an address with no fields is an absent address.
- UBL permits two `cac:TaxTotal` elements in the same currency with different
  amounts. BT-110 is one field: the rules see the first, and the reader reports
  the second as a duplicate, which makes the document invalid.

## Peppol's unit tests

Peppol BIS 3.1.0 ships its own suite in the same format, for UBL and CII.
`tests/peppol_conformance.rs` receives every fragment as a Peppol access point
would, with Peppol BIS required. A rule from the registry is judged by its
findings; one of Peppol's 120 "exactly one" cardinality rules (`R141` … `R276`)
by what the UBL reader reports. The test reads every file, including the one
Peppol names `PEPPOL-COMMON-R048.xm`.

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

Divergences are declared by file, rule and case count. Most are fragments that
are not valid UBL: Peppol's Schematron matches an element wherever it stands,
while the reader reports an element UBL does not define as unmapped.

## KoSIT's mutation suite

226 *complete, valid* XRechnung invoices with mutations embedded as processing
instructions:

```xml
<?xmute mutator="remove" schematron-invalid="xrubl:BR-DE-15" ?>
<cbc:BuyerReference>90000000-03083-12</cbc:BuyerReference>
```

Remove BT-10 and `BR-DE-15` must fire. The `identity` mutation asserts the
*unmutated* invoice is clean, which catches rules that are too **eager**.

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

The 59 complete invoices CEN and OpenPeppol ship as examples of correct usage.
The authority publishes them as valid, so **nothing fatal may fire**.

```text
published example invoices
  checked:                 59
  valid:                   59
  skipped:                  2  (each named with its reason)
```

One skipped file is a bug-report reproduction rather than an example; the other
fails CEN's own `BR-06`.

CEN's 2017 Swedish Peppol samples carry
placeholder organisation numbers and GLNs whose check digits do not hold, so
Peppol's own `PEPPOL-COMMON-R049` and `R040` reject them, here as in Peppol's
validator. Those two findings are excused for those files by name; everything
else in them is checked.

## The syntax corpora

The formats crate runs three properties over **500 published documents** — every
UBL and CII instance in the CEN, KoSIT and OpenPeppol trees.

The tree holds 326 UBL and 175 CII files; one UBL file is deliberately not
well-formed and is correctly refused. The properties run over the 500 that parse;
the [depth guard](@/docs/syntaxes.md#the-document-is-hostile-until-it-parses)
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
| `schema_gate` | every document the suites write — fixtures, profile-scoped writes, every published document rewritten or converted — validates with `xmllint`: CII against CEN's D16B schema, UBL against the OASIS UBL 2.1 `Invoice` or `CreditNote` schema; skipped with a printed line without it, a failure in CI |
| `zugferd_embed` | every PDF `zugferd::embed` writes — both profiles, into blank PDF/A-3b files of four shapes and into the ZUGFeRD corpus's PDF/A-3 samples with their own invoice removed — passes veraPDF PDF/A-3b and reads back with no divergence; skipped with a printed line without Docker, a failure in CI |

Each finds a class the one before it cannot: `roundtrip` works on a fixture this
crate wrote, `fidelity` on documents it did not, and `cross_syntax` on a binding
that is *consistently* wrong — see [what crossing the syntaxes
proves](@/docs/syntaxes.md#what-crossing-the-syntaxes-proves). `schema_gate`
catches what the round trips cannot: they read back by local name, so a
permitted element with the wrong child type or namespace survives all of them.

## Reader robustness: malformed and mangled documents

The 500 published documents are all well-formed; a truncated stream, a
duplicated element or a value no producer would emit is in no corpus.
`reader_robustness` mutates this crate's own complete fixture in both syntaxes
and runs everything a caller does next — validate, write, read back:

| | Covers |
|---|---|
| random single and triple mutations | truncation, dropped characters, duplicated elements, renamed tags, deep nesting, an injected doctype — **structural** corruption |
| a dense deterministic sweep | **every** value replaced with each of 16 adversarial strings |

Random targeting reaches a given converter a few per cent of the time; the
dense sweep guarantees each converter meets each input.

That the reader *reports* what it refuses is checked one element at a time by
`reader_absence`: every
element of the complete invoice and credit note, in both syntaxes, gets an
unholdable value, an invalid and a foreign `currencyID`, and is deleted. Each
case must keep the value, invent none, or be reported:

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
  cases:                10033
  excused:                  3  (each with its reason)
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

Coverage-guided fuzzing runs beside it in CI: 4 `cargo-fuzz` targets, 60
seconds each on every change — any bytes through `read`; a PDF through
`extract` under small limits, asserting what comes back stays within them; a
generated invoice written as UBL and as CII and read back, which must be
**unchanged unless the writer or the reader reported something**; and a fuzzed
PDF/A through `embed`. Every defect they find becomes a named regression test.

## The ZUGFeRD corpus

The 151 PDFs of the public ZUGFeRD corpus are extracted one by one, and the
outcome is asserted **per file**: 148 come back with an invoice, and each one
that does not is named with its reason — a PDF with nothing attached,
Mustang's deliberately misnamed `factur-y.xml`, and Mustang's sample declaring
the encoding `UTF-8-W/O-BOM`, which is refused rather than decoded on a guess.
A change that loses a file, or makes a refused one extract, fails naming it.

## Pinned artefact versions

| | Pinned at |
|---|---|
| `ConnectingEurope/eInvoicing-EN16931` | tag `validation-1.3.17`, commit `6e35e0ab8b09eb183f7d84b282e24ef95f9f5715` |
| `itplr-kosit/xrechnung-schematron` | tag `v2.6.0`, commit `217c6cbf8ac9a99d780cefb4f044b2c2778d4744`. Its changelog says *"compatible with XRechnung 3.0"* |
| `itplr-kosit/validator-configuration-xrechnung` | tag `v2026-08-31`, commit `b436fc4bf05ad501ab5cbb4a53fdffee3d4e18be` |
| `OpenPEPPOL/peppol-bis-invoice-3` | BIS Billing tag `3.1.0`, commit `35f81dfd97a01043af84e4c546686fd6ff824877` (published 2026-11-23, mandatory from 2027-02-22) |
| `itplr-kosit/validator` | release `v1.6.3`, by the SHA-256 of its jar |
| `ZUGFeRD/mustangproject` | commit `15b7a0b2cdd2d494dbb32f723d553a01d236a513` (Apache-2.0), for FeRD's ZUGFeRD 2.6 Schematron, schemas and samples |
| `ZUGFeRD/corpus` | commit `031269e9c4f15dc1ce79da7e4b3f7dd5d294f059` (Apache-2.0) |
| OASIS UBL 2.1 (`docs.oasis-open.org`) | archive SHA-256 `60b80d76394a8a2add90723ecb8e0e2e9d826775de9749df37a72d60703f86ed` — the schemas the UBL schema gate validates against |

Pins are releases — the tag where there is one, the commit otherwise — never a
branch: an authority's `master` is its next release. **A tag pin names the
commit it resolves to**: the fetch fails unless every checkout is its pinned
commit, and the weekly watch reports a tag that has moved. OASIS publishes UBL
2.1 as a download, so its pin is the archive's SHA-256. A KoSIT release that
moves to XRechnung 4.0 is a new profile, not a newer pin.

Each profile declares which of these its rules were checked against, and every
report carries that list. A test asserts every declared ref is one the fetch
clones.

## Why the artefacts are not committed

The CEN artefacts are EUPL-1.2, a reciprocal licence; every crate here is
`MIT OR Apache-2.0`. The suites that need them skip without them, and CI sets
`EN16931_REQUIRE_SPEC=1` so a skip *there* is a **failure**.

## The documentation is tested too

A test walks every README, every source file and every page of this site, finds
each measured figure in its sentence, and compares it against the value the code
produces. See [contributing](@/docs/contributing.md#the-documentation-is-tested).

## Validation benchmarks

```text
validate/core/5                      1.53 µs      ← the 5-line invoice
validate/core/1000                 129.6  µs      ← linear in line count
profile/EN 16931/5                   1.55 µs
profile/XRechnung 3.0/5              3.82 µs
profile/XRechnung 3.0 Extension/5    4.23 µs
```

`cargo bench`, on the maintainer's machine — the order of magnitude matters, not
the digits.

`en16931` builds for `wasm32-unknown-unknown`, so validation can run in the
browser.

## Read, write and convert benchmarks

```text
read/ubl/5              92.5 µs        write/ubl/5             72.7 µs
read/cii/5              99.7 µs        write/cii/5             57.3 µs
read/ubl/100           940 µs
read/cii/100             1.23 ms
read/ubl/1000            9.78 ms       write/ubl/1000           8.38 ms
read/cii/1000           12.1 ms        write/cii/1000           6.18 ms
convert/ubl-to-cii     155 µs          convert/cii-to-ubl     184 µs
```

`cargo bench -p en16931-formats --all-features`, on the maintainer's machine —
the order of magnitude matters, not the digits. Reading is linear in line count.
The prohibition tables are indexed by the last segment of each path, and a test
compares the index against a linear scan over every path the tables describe.

## The generated tables

The workspace has 8 generated files, none written by hand: the code lists for
`en16931`; the element-order, prohibition and single-occurrence tables for
each syntax in `en16931-formats`; and Peppol's exactly-one table for UBL.
`cargo xtask check` re-derives all 8 and
fails if a committed one differs, so a table cannot drift from its artefact.

The generators refuse to guess. `BR-CL-01`'s test is a *disjunction* of two
lists, so the table declares which branch it wants and the generator fails if
the shape changes. `BR-CL-08`'s UNCL 4451 is bound differently by each of
CEN's three syntaxes — EDIFACT 381 codes ⊂ UBL 383 ⊂ CII 401, three frozen UNTDID
directory revisions — so the generator checks that they still form a chain, takes
the union, and stops outright if one binding ever gains a code another dropped.

## See also

- **[Contributing](@/docs/contributing.md)** — running all of this locally.
