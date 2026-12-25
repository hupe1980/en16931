+++
title = "Syntaxes: UBL and CII"
weight = 5
description = "Read, write and convert UBL 2.1 and UN/CEFACT CII D16B e-invoices in Rust through the EN 16931 model, with every dropped or unmapped element reported."
+++

CEN/TS 16931-2 names two mandatory syntaxes, and a receiver must accept both:

- **UBL 2.1** — OASIS, `<Invoice>` and `<CreditNote>` as two different document
  elements.
- **UN/CEFACT CII D16B** — `<rsm:CrossIndustryInvoice>`, one document element for
  both, with the kind in BT-3.

`en16931-formats` binds the semantic model to both, in both directions, and
re-implements none of the 368 business rules: `en16931` decides whether an
invoice is *correct*, this crate what it looks like *on the wire*.

## Which Cargo features to enable

| Feature | Default | Graph | What |
|---|---|---|---|
| `ubl` | ✅ | 13 crates | UBL 2.1 `Invoice` / `CreditNote`, both directions |
| `cii` | — | 13 crates | UN/CEFACT CII D16B, both directions |
| `zugferd` | — | **57 crates** | [ZUGFeRD / Factur-X](@/docs/zugferd.md) hybrid PDFs — reading, and embedding into PDF/A-3 |
| `serde` | — | + `serde` | `Serialize` / `Deserialize` on this crate's own types |

`zugferd` brings AES, ChaCha20, SHA-2, `getrandom` and `libc`, and does not
build for `wasm32-unknown-unknown`. The writers have **no dependency at all**;
only reading pulls in a parser.

## Reading a UBL or CII document

```rust
let read = en16931_formats::read(&bytes)?;

read.invoice;          // the semantic model
read.syntax;           // Syntax::Ubl or Syntax::Cii — the document's own
read.entries;          // everything the reader had to say, typed
read.pdf;              // for a ZUGFeRD / Factur-X PDF: profile, XMP, divergences
```

The syntax is detected from the bytes — a PDF signature, else the document
element by name *and* namespace. Accepted encodings are the ones XML 1.0
obliges: UTF-8, UTF-8 with a byte-order mark, UTF-16 with one. Any other,
declared or detected, is refused by name.

Every entry has a kind, the syntax path, the business term where the binding
knows it, with the index of each repeated group (`BG-25[0]/BG-27[1]/BT-139`),
the value, the artefact rule it cites and, where known, a hint:

| Kind | Means |
|---|---|
| `Unmapped` | an element or attribute no business term holds — another CIUS's addition, an extension, a scheme on an identifier that has none; one entry a path, with its first value and how often it occurs |
| `Malformed` | present, and not representable — a third decimal, a timestamp where a date belongs, `abc` as a quantity, an amount in another currency than BT-5 |
| `Missing` | a term the model requires that the document does not carry — no `ram:CalculatedAmount` in a VAT breakdown; the field holds a placeholder |
| `Duplicate` | a second occurrence of an element the schema (or a CEN syntax rule) allows once; the first is read |
| `Repeated` | the same, where CEN publishes the rule as a warning |
| `Schema` | an element out of place, unknown to the schema or absent from it, or a breach of one of CEN's fatal syntax rules, read anyway; writing, a required element the model lacks |
| `Unreadable` | the bytes are not an invoice at all — not well-formed, an encoding refused, nested too deep, a PDF refused |
| `Container` | a hybrid PDF's metadata disagrees with its payload without changing what it declares |
| `Ambiguous` | the PDF's XMP profile and the payload's BT-24 disagree |
| `Dropped` | writing: a term the target document has no place for |
| `Prohibited` | CEN's syntax rules fence it out of the EN 16931 subset: an element not written, an attribute not read |
| `Derived` | writing: a value the syntax requires and the model lacked, derived |

`Unmapped`, `Malformed` and `Missing` are not errors on their own, and none is silent.

**A reader never invents a value.** A required term the document lacks gets a
placeholder and a `Missing` entry (`BG-23[0]/BT-117`), so `receive` rejects it;
a number that does not parse is `Malformed`, never zero. What is required
follows the declared profile: ZUGFeRD MINIMUM lawfully has no BT-106.

**The schema is checked, not only read past.** The order, the unknown and the
missing elements come from the generated tables, and every fatal `UBL-*` and
`CII-*` rule CEN publishes is checked, except those no document can break. A
Factur-X / ZUGFeRD payload is held to FeRD's schema instead: it may repeat a
preceding invoice, and in EXTENDED a price with a type or a contact.

**Peppol BIS adds 120 "exactly one" rules** for UBL (`PEPPOL-EN16931-R141` …
`R276`, generated from Peppol's Schematron). They run when a document declares
Peppol BIS or `receive` requires it: a missing child is `Missing`, a second one
`Duplicate`, each citing its rule. A repeat UBL's schema already forbids is
reported once, by the schema.

`Display` on an entry is the one text rendering:

```text
malformed    …/ChargeIndicator/Indicator (BG-20[0]) = "yes" — not an xs:boolean [hint: the value must be `true` or `false`]
```

To validate as well and get a decision, read with
[`receive`](@/docs/validation.md) instead.

### The document is hostile until it parses

| | |
|---|---|
| **entity expansion** (billion laughs) | needs a DTD; the parser rejects every document carrying one |
| **external entities** (XXE, file disclosure) | the same DTD refusal |
| **nesting** | refused past `MAX_DEPTH` **before** parsing |
| **attributes** | more than `MAX_ATTRIBUTES` on one element, or as many namespaces in scope, refused **before** parsing |

The readers recurse once per level, and a stack overflow aborts the process
rather than panicking; the parser compares the attributes of one element
pairwise. Both are therefore measured in one linear scan first; a document past a
limit is `Error::TooDeep` or `Error::TooManyAttributes`. The limit is 64;
the deepest of the 501 published instances is **9**, and the corpus suite fails
if an artefact release ships anything within three times the limit. At most 256 attributes
are accepted; no published instance has more than **54**. The XMP
packet of a PDF is read under the same limits.

A report keeps the first 100 entries of each kind and rule, at most 1,000 of a kind
that cite no rule, and states how many it leaves out, so a small document cannot make a large report. The verdict and the
conversion check count every entry.

Time is in proportion to the size of the input, and the size is not bounded here:
the caller reading from a socket owns that decision.

### Time zones and boolean spellings the schema allows

The reader accepts what **UBL's XSD** accepts. `cbc:IssueDate` is `xs:date`,
whose lexical space ends with an optional time zone:

```xml
<cbc:IssueDate>2026-07-31+02:00</cbc:IssueDate>
```

This is schema-valid, passes every Schematron rule, and is what Java's
`XMLGregorianCalendar` writes by default. EN 16931-1 §6.5.9 has no term for a
time zone, so `Date` holds the calendar day and the zone is **dropped, not
applied**: `2026-07-31+02:00` *is* the day 2026-07-31.

`cbc:ChargeIndicator` is `xs:boolean` (`{true, false, 1, 0}`) and decides
whether an amount is **added or subtracted**. Both readers take all four forms;
any other value is `Malformed`, never read as an allowance.

## One business term, two code lists: BT-8

The VAT point date code (BT-8) has three meanings, spelt from different code
lists in the two syntaxes:

| Meaning | Model and UBL (UNTDID 2005) | CII `ram:DueDateTypeCode` (UNTDID 2475) |
|---|---|---|
| invoice issue date | `3` | `5` |
| actual delivery date | `35` | `29` |
| paid to date | `432` | `72` |

The model always holds the UNTDID 2005 code, so `BR-CL-06` is one rule for both
syntaxes. The CII reader and writer translate. A CII value outside `5 29 72` is
`Malformed` and left out of the model (a `3` copied across would pass
`BR-CL-06` in a document CEN's CII rules reject); a model value with no CII
spelling is not written and is reported as `Dropped`. CII repeats BT-8 in every
VAT breakdown group and `CII-SR-462` requires them to agree: a group that
disagrees is a `Duplicate` citing that rule, and the first is read.

## Writing a validated invoice

```rust
use en16931::profiles::XRechnung;
use en16931::validation::profile::Validated;
use en16931_formats::Syntax;

let proof: Validated<XRechnung> = Validated::new(invoice)?;
let out = en16931_formats::write(&proof, Syntax::Ubl);

out.xml;
out.entries;          // what UBL could not carry: none for most invoices
```

`write` takes a **proof** and stamps BT-24 from the profile that was proved, so
an unvalidated invoice cannot be serialised, and a document cannot claim
XRechnung 3.0 after being checked only against the core model. Every written
document comes back with its entries. A term that hangs on another one is
`Dropped` without it: BT-111 without BT-6, whose currency marks it, or BT-85
without BT-84 in CII.

UBL's `<CreditNote>` has no `cbc:DueDate` and no `cac:ProjectReference`: BT-9 is
`cac:PaymentMeans/cbc:PaymentDueDate` there, which needs BT-81 beside it, and
BT-11 a `cac:AdditionalDocumentReference` of type code `50`.

**A model nobody validated** — a document you did not author, on its way to
another syntax — goes through `write_unchecked`:

```rust
match en16931_formats::write_unchecked(&invoice, Syntax::Cii) {
    Ok(out) => submit(&out.xml),
    // The target schema has no form for this model — no BT-1, say. Nothing
    // is emitted that the schema would reject.
    Err(e) => eprintln!("{e}"),
}
```

It is the one way to write without a proof. It refuses a model the target
schema cannot express, listing the `Schema` entries, so no public function
emits a schema-invalid document or returns one without its report.

## Prohibited elements: the 90 % a writer cannot reach

CEN's artefacts carry **1 346** syntax rules. **1 218 of them (90 %)** say some
element "shall not be used" — they fence off the parts of UBL 2.1 and CII D16B
that EN 16931 does not use.

| | Rules that apply | Why |
|---|---|---|
| **Writer** | 128 | It has no way to express `cbc:UUID` — the model has no term for it. The prohibitions are *unreachable*, not cheaply satisfied. |
| **Reader** | all 1 346 | The document came from somewhere else. |

The serialiser still enforces the prohibitions, extracted from CEN's own
Schematron, and a test asserts the writer never needs that safety net.

**1 111 of the 1 218 are represented** — 664 of UBL's 696 and 447 of CII's 522.
The rest need an XPath engine (a predicate, a wildcard,
`ends-with(name(), 'Amount')`) and are *counted*, so a test reports
"1 111 of 1 218 checked" rather than a clean sweep.

**The prohibitions are context-relative.** `CII-DT-076` is `not(ram:ID)`: the
element that rule's context selects may not have one, not that no document may
contain `ram:ID`. Each entry carries `(rule, context, relative path)`, taken
from the **preprocessed** artefacts, where contexts are fully resolved rather
than left as `$Variable` references.

## Element order and occurrence tables

Six tables are **generated from the authorities' artefacts**, never transcribed:

| Table | Source | Size |
|---|---|---|
| UBL element order | the OASIS UBL 2.1 schemas, over the parents of **325** published UBL instances | 56 parents |
| CII element order | CEN's D16B subset schema, over the parents of **175** published CII instances | 64 parents |
| UBL prohibitions | preprocessed `EN16931-UBL-validation` | 1 548 paths + 21 attributes |
| CII prohibitions | preprocessed `EN16931-CII-validation` | 447 paths |
| UBL single occurrence | the OASIS UBL 2.1 schemas and CEN's `count(…) <= 1` rules | 688 rows |
| CII single occurrence | CEN's D16B subset schema and CEN's `count(…) <= 1` rules | 594 rows |

Both syntaxes' content models are XSD `sequence`s: the right elements **in the
wrong order** are schema-invalid, and no Schematron rule says so. Each parent
the corpus shows gets its type's whole sequence from the schemas, so an element
no published instance carries still has its place and its duplicate is still
reported. The generator exits non-zero if an instance carries a child its
parent's schema does not allow. Every document the test suites write is
validated with `xmllint`: CII against the D16B schema, UBL against the OASIS
UBL 2.1 schemas.

The writers hand-sequence nothing: the serialiser sorts by the table, which
also handles UBL's two document elements disagreeing about where
`cbc:TaxPointDate` goes.

## Converting UBL to CII and back

Conversion goes *through the model*, never element by element:

```rust
use en16931_formats::{Loss, Syntax};

let converted = en16931_formats::convert(&bytes, Syntax::Cii, Loss::Refuse)?;
converted.document;   // the CII
converted.report;     // the source, received as it declares itself
converted.written;    // what the writer said — a `Derived` BT-110, say
converted.lost;       // empty under Loss::Refuse
```

Anything that would not reach the target — an element the reader did not map, a
value it could not hold, a duplicate it did not read, a term the target cannot or
may not carry — refuses the conversion with `ConvertError::Lossy`, naming each
item, unless the caller passes `Loss::Allow`. Invalidity under the business
rules is not a refusal: the report travels with the result.

```sh
en16931 convert rechnung.xml --to cii                # refuses a lossy conversion
en16931 convert rechnung.xml --to cii --allow-loss   # converts, and lists the loss
```

An element-by-element transform would need 164 × 2 bindings and could not say
what it lost.

## What crossing the syntaxes proves

A same-syntax round trip cannot see a binding that is *consistently* wrong;
crossing the syntaxes catches:

| | |
|---|---|
| **a term written to one syntax and not the other** | UBL carries BT-90 on the **seller** as `schemeID="SEPA"`, the one place `BR-CL-10` admits a non-ISO-6523 scheme, and CII does not. A reader that hops it into BG-19 and a writer that never hops it back lose it on every direct-debit invoice, and the counterparty reports `BR-DE-30`. |
| **a value one binding normalises and the other does not** | `BR-DE-18` needs BT-20's Skonto block to end with a newline, and XRechnung is carried in CII as well as UBL — a reader that trims the field breaks 36 documents. |
| **a signal read from too narrow a set** | detecting a CII credit note from `381` alone reads `396`, `532` and `83` back as *invoices*, and `BR-CL-01` then reports a violation that is not one. Every published CII credit note uses `381`, so no corpus shows it. |
| **an element that is two terms at once** | BT-111 and BT-110 are one element when BT-6 = BT-5 — which one reader can know and the other not. |

Both readers read an **empty element** (`<cbc:BuyerReference/>`) as an absent
term.

## See also

- **[ZUGFeRD / Factur-X](@/docs/zugferd.md)** — the hybrid PDF container.
- **[Conformance](@/docs/conformance.md)** — the corpora all of this runs against.
