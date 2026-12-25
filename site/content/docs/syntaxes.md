+++
title = "Syntaxes: UBL and CII"
weight = 5
description = "Read, write and convert UBL 2.1 and UN/CEFACT CII D16B e-invoices in Rust through the EN 16931 model, with every unmapped or dropped element reported."

[extra]
head_title = "Read, write and convert UBL and CII invoices in Rust"
+++

`en16931-formats` reads and writes both syntaxes EN 16931 requires a receiver to
accept, and converts between them through the semantic model:

- **UBL 2.1** — OASIS, with `<Invoice>` and `<CreditNote>` as two document
  elements.
- **UN/CEFACT CII D16B** — `<rsm:CrossIndustryInvoice>`, one document element for
  both, with the kind in BT-3.

It holds no business rules. [`en16931`](@/docs/validation.md) decides whether an
invoice is correct; this crate, what it looks like on the wire.

## Which Cargo features to enable

| Feature | Default | Graph | What |
|---|---|---|---|
| `ubl` | ✅ | 13 crates | UBL 2.1 `Invoice` / `CreditNote`, both directions |
| `cii` | — | 13 crates | UN/CEFACT CII D16B, both directions |
| `zugferd` | — | **57 crates** | [ZUGFeRD / Factur-X](@/docs/zugferd.md) PDFs: extract, and embed into PDF/A-3; not for `wasm32` |
| `serde` | — | + `serde` | `Serialize` / `Deserialize` on this crate's own types |

The writers need no dependency; only reading pulls in an XML parser.

## Reading a UBL or CII document

```rust
let read = en16931_formats::read(&bytes)?;

read.invoice;          // the semantic model
read.syntax;           // Syntax::Ubl or Syntax::Cii — the document's own
read.entries;          // everything the reader had to say, typed
read.pdf;              // for a ZUGFeRD / Factur-X PDF: profile, XMP, divergences
```

The syntax is detected from the bytes: a PDF signature, else the document element
by name and namespace. Accepted encodings are UTF-8, and UTF-16 with a byte-order
mark; any other is refused by name.

To validate as well and get a decision, call
[`receive`](@/docs/getting-started.md#read-and-write-ubl-or-cii) instead.

### What does the reader report?

Nothing is dropped in silence. Every entry has a kind, the syntax path, the
business term where the binding knows it, with the index of each repeated group
(`BG-25[0]/BG-27[1]/BT-139`), the value, the rule it cites and, where known, a
hint:

```text
malformed    …/ChargeIndicator/Indicator (BG-20[0]) = "yes" — not an xs:boolean [hint: the value must be `true` or `false`]
```

| Kind | Means | Level |
|---|---|---|
| `Unmapped` | an element or attribute no business term holds; one entry a path, with its first value and how often it occurs | information |
| `Malformed` | present and not representable: a third decimal, a timestamp for a date, an amount in another currency than BT-5 | fatal |
| `Missing` | a required term the document lacks; the field holds a placeholder | fatal |
| `Duplicate` | a further occurrence of an element allowed once; the first is read | fatal |
| `Repeated` | the same, where CEN publishes the rule as a warning | warning |
| `Schema` | an element out of place or unknown to the schema, or a breach of a CEN syntax rule; writing, a required element the model lacks | fatal |
| `Unreadable` | not an invoice at all: not well-formed, an encoding refused, nested too deep, a PDF refused | fatal |
| `Container` | a hybrid PDF's metadata disagrees with its payload | warning |
| `Ambiguous` | the PDF's XMP profile and the payload's BT-24 disagree | fatal |
| `Prohibited` | outside the EN 16931 subset by CEN's syntax rules: an element not written, an attribute not read | warning |
| `Dropped` | writing: a term the target document has no place for | warning |
| `Derived` | writing: a value the syntax requires and the model lacked, computed | information |

- **A reader never invents a value.** A number that does not parse is
  `Malformed`, never zero. What is required follows the declared profile: ZUGFeRD
  MINIMUM lawfully has no BT-106.
- **The schema is checked** — order, unknown and missing elements — and so are
  CEN's fatal `UBL-*` and `CII-*` rules. A ZUGFeRD / Factur-X payload is held to
  FeRD's schema instead.
- **Peppol BIS adds 120 "exactly one" rules** for UBL (`PEPPOL-EN16931-R141` …
  `R276`). They run when a document declares Peppol BIS or `receive` requires it.
- **An empty element** (`<cbc:BuyerReference/>`) is an absent term.

`en16931_formats::explain("UBL-SR-43")` looks up the syntax rule an entry cites.

### Is it safe to read untrusted XML? {#the-document-is-hostile-until-it-parses}

Yes, if you bound the size of the input. Reading takes time and memory in
proportion to it, and these are refused before or during parsing:

| Attack | Defence |
|---|---|
| entity expansion (billion laughs), external entities (XXE) | both need a DTD, and any document with one is refused |
| deep nesting | refused past `MAX_DEPTH`, before parsing (`Error::TooDeep`) |
| very many attributes | more than `MAX_ATTRIBUTES` on one element, or namespaces in scope, refused before parsing (`Error::TooManyAttributes`) |
| a small document with a huge report | the report keeps the first 100 entries of each kind and rule, at most 1,000 of a kind that cite none, and counts the rest |

The limit is 64; the deepest of the 501 published
instances is **9**. At most 256 attributes are accepted; no published instance
has more than **54**. The XMP packet of a PDF is held to the same limits, and
[a PDF to its own](@/docs/zugferd.md#limits-for-untrusted-pdfs).

The verdict and the conversion check count every entry, printed or not.

### Dates with a time zone, and booleans

`cbc:IssueDate` is an `xs:date`, which may end with a time zone, as Java's
`XMLGregorianCalendar` writes it:

```xml
<cbc:IssueDate>2026-07-31+02:00</cbc:IssueDate>
```

EN 16931 has no term for a zone, so it is **dropped, not applied**: this is the day
2026-07-31. `cbc:ChargeIndicator`, which decides whether an amount is added or
subtracted, is read in all four `xs:boolean` forms (`true`, `false`, `1`, `0`); any
other value is `Malformed`.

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

`write` takes a **proof** and stamps BT-24 from the profile proved, so a document
cannot claim XRechnung 3.0 after a check against the core model only. A term that
hangs on an absent one is `Dropped`: BT-111 without BT-6, or BT-85 without BT-84 in
CII.

**A model nobody validated**, such as a document you received and pass on, goes
through `write_unchecked`:

```rust
match en16931_formats::write_unchecked(&invoice, Syntax::Cii) {
    Ok(out) => submit(&out.xml),
    Err(e) => eprintln!("{e}"),   // the schema has no form for this model: no BT-1, say
}
```

It refuses a model the target schema cannot express, so no public function emits a
schema-invalid document.

## Terms the two syntaxes carry differently

**BT-9 and BT-11 in a UBL credit note.** `<CreditNote>` has no `cbc:DueDate` and no
`cac:ProjectReference`. BT-9 is `cac:PaymentMeans/cbc:PaymentDueDate` there, which
needs BT-81 beside it, and BT-11 a `cac:AdditionalDocumentReference` of type code
`50`.

**BT-8, the VAT point date code**, is spelt from two code lists. The model holds
the UBL code, and the CII reader and writer translate:

| Meaning | Model and UBL (UNTDID 2005) | CII `ram:DueDateTypeCode` (UNTDID 2475) |
|---|---|---|
| invoice issue date | `3` | `5` |
| actual delivery date | `35` | `29` |
| paid to date | `432` | `72` |

Any other CII value is `Malformed`, and a model value without a CII spelling is
`Dropped`. CII repeats BT-8 in every VAT breakdown; one that disagrees with the
first is a `Duplicate` citing `CII-SR-462`.

## Converting UBL to CII and back

```rust
use en16931_formats::{Loss, Syntax};

let converted = en16931_formats::convert(&bytes, Syntax::Cii, Loss::Refuse)?;
converted.document;   // the CII
converted.report;     // the source, received as it declares itself
converted.written;    // what the writer said — a `Derived` BT-110, say
converted.lost;       // empty under Loss::Refuse
```

Conversion goes through the model, never element by element. Whatever would not
reach the target — an unmapped element, a value the model cannot hold, a duplicate,
a term the target cannot carry — refuses it with `ConvertError::Lossy`, naming the
items, unless the caller passes `Loss::Allow`. An invoice that breaks business rules
is still converted, and the report says so.

On the command line: [`en16931 convert`](@/docs/cli.md#convert).

## Which syntax rules are checked?

CEN's artefacts carry **1 346** syntax rules. **1 218 of them (90 %)** say an element
"shall not be used": they fence off the parts of UBL and CII outside EN 16931. They are
the 90 % a writer cannot reach:

| | Rules that apply | Why |
|---|---|---|
| **Writer** | 128 | It has no way to express a forbidden element: the model has no term for it. |
| **Reader** | all 1 346 | The document came from somewhere else. |

**1 111 of the 1 218 are represented** as data: 664 of UBL's 696 and 447 of CII's 522.
The rest need an XPath engine and are counted, so the suite reports
"1 111 of 1 218 checked".

## Where do the element tables come from?

Element order, prohibitions and occurrences are generated from the authorities'
artefacts, and the writers sort by them:

| Table | Source | Size |
|---|---|---|
| UBL element order | the OASIS UBL 2.1 schemas, over the parents of **325** published UBL instances | 56 parents |
| CII element order | CEN's D16B subset schema, over the parents of **175** published CII instances | 64 parents |
| UBL prohibitions | preprocessed `EN16931-UBL-validation` | 1 548 paths + 21 attributes |
| CII prohibitions | preprocessed `EN16931-CII-validation` | 447 paths |
| UBL single occurrence | the OASIS UBL 2.1 schemas and CEN's `count(…) <= 1` rules | 688 rows |
| CII single occurrence | CEN's D16B subset schema and CEN's `count(…) <= 1` rules | 594 rows |

Every document the test suites write is validated against its schema with `xmllint`.

## See also

- **[ZUGFeRD / Factur-X](@/docs/zugferd.md)** — the hybrid PDF container.
- **[Conformance](@/docs/conformance.md)** — the documents all of this runs on.
