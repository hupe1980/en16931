+++
title = "ZUGFeRD and Factur-X"
weight = 6
description = "Extract and validate the XML of ZUGFeRD 2.6 and Factur-X PDFs in Rust, from MINIMUM to EXTENDED, and embed a validated invoice into a PDF/A-3 file."

[extra]
head_title = "ZUGFeRD / Factur-X in Rust: extract, validate, embed"
+++

ZUGFeRD (Germany) and Factur-X (France) are one format under two names: a
**PDF/A-3** file with the invoice attached as CII XML. `en16931-formats` extracts and
validates that XML, and embeds a validated invoice into a PDF you rendered.

Enable `features = ["zugferd"]`. It takes the dependency graph from 13 crates to 57
and does not build for `wasm32`.

## Extracting the XML from a ZUGFeRD PDF

```rust
use en16931_formats::zugferd::{self, Limits};

let got = zugferd::extract(&pdf_bytes, &Limits::default())?;

got.xml;               // the payload, byte-identical to what was sent
got.profile;           // what the payload's BT-24 claims
got.xmp;               // what the PDF's own metadata declares
got.divergence;        // where those two disagree
got.relationship;      // the /AFRelationship value found
```

`en16931_formats::read` takes the whole PDF and returns the model as well. To decide
whether to process it, call `receive`, whose `Policy` carries the `Limits`:

```rust
use en16931_formats::{Policy, Recommendation, zugferd::Limits};

let policy = Policy { limits: Limits::default().with_max_stream_bytes(8 << 20), ..Policy::default() };
let got = en16931_formats::receive(&pdf_bytes, &policy);
match got.recommendation {
    Recommendation::Accept => { /* BASIC, EN 16931, EXTENDED, XRechnung — valid */ }
    Recommendation::Undefined => { /* MINIMUM, BASIC WL: lawful, not an invoice */ }
    Recommendation::Reject => eprintln!("{got}"),
}
```

### Limits for untrusted PDFs

A PDF of a few hundred kilobytes can inflate to hundreds of megabytes, so every call
has limits:

| Limit | Default | Bounds |
|---|---|---|
| `max_stream_bytes` | 64 MiB | what any one stream may inflate to: the invoice, the XMP, an object stream |
| `max_total_bytes` | 128 MiB | what one call may inflate in sum |
| `max_objects` | 10 000 | how many objects one walk over the PDF's structure may visit |

The invoice is chosen by name before anything is inflated, so a bomb in another
attachment is never opened. The failures are typed: `Error::LimitExceeded` names the
stream and the limit, `Error::EmbeddedFilesTree` is a cyclic or malformed name tree,
`Error::Undecodable` a stream whose filter does not decode. `receive` rejects such a
PDF. The size of the input is yours to bound.

## Which ZUGFeRD profiles are EN 16931 invoices?

All but **MINIMUM and BASIC WL**. Those two carry no lines, so they cannot satisfy
`BR-16`: they are accounting aids, not invoices. `receive` decides by the payload's
BT-24:

| Profile | Rules that run | Recommendation when none is fatal |
|---|---|---|
| MINIMUM | the 22 core rules FeRD keeps for its terms | *undefined* |
| BASIC WL | the 147 core rules FeRD keeps | *undefined* |
| BASIC | every core rule | *accept* |
| EN 16931 | every core rule | *accept* |
| EXTENDED | the core rules FeRD keeps, and its `BR-FXEXT-*` | *accept* |
| XRECHNUNG | XRechnung 3.0 | *accept* |

After `extract` alone, `is_en16931_invoice` answers it:

```rust
use en16931_formats::zugferd::{self, IsInvoice, Limits};

let got = zugferd::extract(&pdf_bytes, &Limits::default())?;
match got.profile.is_en16931_invoice() {
    IsInvoice::Yes     => { /* every core rule applies, or FeRD's own */ }
    IsInvoice::No(why) => println!("not an invoice: {why}"),  // names BR-16
    IsInvoice::Unknown => { /* unrecognised — do not guess */ }
}
```

Every spelling of BT-24 the specifications published (Factur-X 1.0, ZUGFeRD 2.0 and
2.1+) is recognised. As in FeRD's rules, a missing due date and payment terms
(`BR-CO-25`) is a warning in BASIC WL, BASIC and EXTENDED.

Over the 151 PDFs of the ZUGFeRD community corpus, `receive`
recommends 81 accept, 57 reject and 13 undefined; the rejected ones are ZUGFeRD 1
documents, withdrawn XRechnung identifiers and real errors. The
[verdicts are measured](@/docs/conformance.md#ferd-s-rules-for-zugferd-2-6) against
FeRD's Schematron.

## EXTENDED: line groups and tolerances

EXTENDED is read and checked, not written. `receive` handles what decides the totals:

- **Lines that group or inform** (`BT-X-8` is `GROUP` or `INFORMATION`) are read into
  `Extensions::grouping_lines`, so `invoice.lines` holds exactly the lines the totals
  sum. `Extensions::line_parents` holds the parent of a line (`BT-X-304`).
- **FeRD's tolerance** applies: a cent for each item summed, in `BR-FXEXT-CO-10` …
  `CO-15` and the `-08` rules.
- **Third-party payments and logistics service charges** count in the totals.

What else EXTENDED adds is reported as unmapped.

## Why does a receiver not find the invoice in my PDF?

A hybrid PDF can open, render and show its attachment, and still be invisible to the
counterparty's intake. Every extraction reports how the payload is attached, as
`Divergence` values. Check a file before it leaves with `en16931 inspect invoice.pdf`.

| `Divergence` | What breaks |
|---|---|
| `NotAssociated` | the invoice is absent from the catalogue's `/AF`: attached, but not associated with the document. The commonest defect |
| `NotInEmbeddedFiles` | absent from `/Names/EmbeddedFiles`: readers without PDF/A-3 support never find it |
| `NoRelationship` | no `/AFRelationship`: nothing says whether the XML is the invoice |
| `NotPdfA3` | `pdfaid:part` is not `3`: PDF/A-1 and -2 forbid embedding a file of any type |
| `NoXmp` | no Factur-X metadata: a receiver that reads metadata first sees no e-invoice |
| `Profile`, `Filename` | the metadata and the payload name different profiles or files |
| `Relationship` | `Data` on a profile that carries lines |

None of these stops extraction. `receive` rejects a file whose XMP and BT-24 name
different profiles, since two receivers would process it differently.

A payload is held to the schema of its profile. Factur-X allows several preceding
invoices (BG-3); XRechnung and an unknown profile do not.

## Creating a ZUGFeRD PDF with `embed`

```rust
use en16931::profiles::En16931;
use en16931::validation::profile::Validated;
use en16931_formats::zugferd::{self, EmbedOptions};

let proof = Validated::<En16931>::new(invoice)?;
let hybrid = zugferd::embed(&rendered_pdf_a3, &proof, &EmbedOptions::default())?;
```

From the shell: `en16931 embed rendered.pdf invoice.xml -o invoice.pdf`.

- **You render the PDF**, and it must already declare PDF/A-3. Anything else is refused
  with a typed `EmbedError`: another PDF/A part, an encrypted file, a missing or
  filtered metadata stream, a file that already carries an invoice. `embed` neither
  renders nor converts.
- **`embed` adds the invoice**: the CII payload, `/AF`, `/AFRelationship`, the name
  tree, the Factur-X XMP with its PDF/A extension schema, and a title, subject and
  author from the invoice.
- **The profile decides the names**: `factur-x.xml` and `EN 16931`, or `xrechnung.xml`
  and `XRECHNUNG`. A proof for any other profile does not compile.
- **Your bytes stay unchanged.** The output is your file and one incremental update,
  and every XMP property your renderer wrote is kept.
- **The same invoice gives the same bytes.** `/ModDate` is BT-2 at 00:00 UTC unless
  `EmbedOptions::modified` says otherwise.

`embed` reads the result back and refuses to return a file with a divergence. The test
suite runs [veraPDF](@/docs/conformance.md#the-syntax-corpora) (PDF/A-3b) over every
file it writes.

### Which `/AFRelationship` to use

`Alternative`, the default, for recipients in Germany; PDFlib documents `Source` for
Factur-X elsewhere (`EmbedOptions::relationship`). `Data` is right only for MINIMUM and
BASIC WL, where the pages are the invoice, and `embed` does not offer it.

### Writing the XMP yourself

- The namespace is `urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#`, with the mixed
  case and the trailing `#`.
- `fx:Version` is the version of the XMP schema (`1.0`), not ZUGFeRD's.
- Merge the Factur-X extension schema into the existing `pdfaExtension:schemas` bag. A
  second bag makes veraPDF reject the whole packet.

## Where do the ZUGFeRD facts come from?

FeRD's Schematron, schemas and samples come from the Mustang project, at a pinned
commit. Profile names, attachment filenames and the XMP structure are checked against the
Factur-X reference implementation
([`facturx.py`](https://github.com/akretion/factur-x/blob/master/src/facturx/facturx.py)
and its
[XMP extension schema](https://github.com/akretion/factur-x/blob/master/src/facturx/xmp/Factur-X_extension_schema.xmp)).

## See also

- **[The command line](@/docs/cli.md)** — `extract`, `embed` and `inspect`.
- **[Syntaxes](@/docs/syntaxes.md)** — the CII binding the payload is written with.
