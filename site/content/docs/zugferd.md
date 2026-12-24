+++
title = "ZUGFeRD and Factur-X"
weight = 6
description = "Extract and validate the XML of ZUGFeRD 2.6 and Factur-X PDFs in Rust, MINIMUM to EXTENDED, and embed a validated invoice into PDF/A-3."
+++

ZUGFeRD (Germany) and Factur-X (France) are one format under two names: a
**PDF/A-3** document with a CII payload embedded as an attachment. The pages are
for a human, the XML for a machine, and they must say the same thing.

Enable `features = ["zugferd"]`; the PDF layer takes the dependency graph from
13 crates to 57 and does not build for `wasm32`.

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

To read the payload into the model as well, pass the whole PDF to
`en16931_formats::read`, or to `read_with(&pdf_bytes, &limits)` under your own
`Limits`. To decide whether to process it, use `en16931_formats::receive`,
whose `Policy` carries the `Limits`:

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

A PDF over a limit is a rejected document whose container layer names the
limit; the payload is never read.

### Limits for untrusted PDFs

A PDF amplifies: a 522 KB file can carry a stream that inflates to 512 MiB, and
a 572-byte file can carry an embedded-files tree whose `/Kids` lists itself.
Capping the input bounds neither, so every call states its `Limits`:

| Limit | Default | Bounds |
|---|---|---|
| `max_stream_bytes` | 64 MiB | what any one stream may inflate to — the invoice, the XMP, an object stream |
| `max_total_bytes` | 128 MiB | what one call may inflate in sum |
| `max_objects` | 10 000 | how many objects one walk over the PDF's structure may visit |

The invoice is chosen by name **before** anything is inflated, so a bomb in
another attachment is never opened. Over a limit, the call returns
`Error::LimitExceeded` naming the stream and the limit; a cyclic, oversized or
malformed name tree is `Error::EmbeddedFilesTree`; a stream whose filter does
not decode is `Error::Undecodable` — never its still-encoded bytes. Input size
and parse time stay the caller's to cap.

## XMP metadata versus the payload

Receivers use the XMP to discover an invoice and its profile *before parsing
anything*. A PDF whose metadata says BASIC while the payload says EN 16931
passes every schema, yet a receiver routing on the XMP and one routing on BT-24
process it differently. Both are read and compared; `Divergence::NoXmp` flags a
file a metadata-first receiver will not recognise as an e-invoice.

The metadata is read **by namespace**. `DocumentFileName` and `ConformanceLevel`
come only from the ZUGFeRD / Factur-X schemas — Factur-X, ZUGFeRD 2, ZUGFeRD 1
and its release candidate, the newest winning field by field — and the PDF/A
part only from the PDF/A identification schema. The ZUGFeRD community's
additional-data schema uses the same property names for a *further* attachment,
and old release-candidate metadata survives re-stamping; neither is mistaken for
the invoice's. A packet that is not well-formed XML counts as no metadata.

## Structural defects reported on every read

A hybrid PDF can open, render and show its attachment in every viewer, and
still be invisible to the counterparty's intake. Every extraction reports how
the payload is wired in, as `Divergence` values:

| | What breaks |
|---|---|
| `NotAssociated` — absent from the catalogue's `/AF` | a PDF/A-3 receiver asking what is associated with this document is told nothing. The commonest defect: every PDF library can *attach* a file, fewer can *associate* one |
| `NotInEmbeddedFiles` — absent from `/Names/EmbeddedFiles` | readers without PDF/A-3 support never find it |
| `NoRelationship` — no `/AFRelationship` | nothing says whether the XML *is* the invoice or accompanies one |
| `NotPdfA3` — `pdfaid:part` is not `3` | parts 1 and 2 of ISO 19005 forbid embedding a file of arbitrary type at all, so the file contradicts itself and veraPDF will say so |
| `Relationship`, `Profile`, `Filename`, `NoXmp` | the metadata and the payload disagree |

None of these stops extraction: the payload still comes back verbatim. Senders
can check a file before it leaves with `en16931 inspect invoice.pdf`.

The payload is read against the schema of the profile it declares. Where the
Factur-X / ZUGFeRD schema allows more than D16B — several preceding invoices
(BG-3), since Factur-X 1.0.07 / ZUGFeRD 2.3 — a document in a Factur-X profile
is read whole. XRechnung, and a payload whose profile is not known, are held to
D16B: a second BG-3 is a duplicate there.

## Which ZUGFeRD profiles are EN 16931 invoices?

**MINIMUM and BASIC WL carry no lines**, so they cannot satisfy `BR-16`. They
are accounting aids, not invoices.

```rust
use en16931_formats::zugferd::{self, IsInvoice, Limits};

let got = zugferd::extract(&pdf_bytes, &Limits::default())?;
match got.profile.is_en16931_invoice() {
    IsInvoice::Yes     => { /* every core rule applies, or FeRD's own */ }
    IsInvoice::No(why) => println!("not an invoice: {why}"),  // names BR-16
    IsInvoice::Unknown => { /* unrecognised — do not guess */ }
}
```

An unrecognised profile is `Unknown`, never the core model by default.

`receive` draws the same line from the payload's BT-24, through
`en16931::profiles::classify`:

| Profile | Rules that run | Recommendation when none is fatal |
|---|---|---|
| MINIMUM | the 22 core rules FeRD keeps for its terms | *undefined* |
| BASIC WL | the 147 core rules FeRD keeps | *undefined* |
| BASIC (`#compliant#`) | every core rule | *accept* |
| EN 16931 | every core rule | *accept* |
| EXTENDED (`#conformant#`) | the core rules FeRD keeps, and its `BR-FXEXT-*` | *accept* |
| XRECHNUNG | XRechnung 3.0 | *accept* |

BASIC and EXTENDED are lawful EN 16931 e-invoices in Germany, recognised in
every spelling their specifications published (Factur-X 1.0, ZUGFeRD 2.0 and
2.1+). As in FeRD's rules, a missing due date and payment terms (`BR-CO-25`) is a
warning in all of them.

Over the 151 PDFs of the ZUGFeRD community corpus, `receive`
recommends 81 accept, 57 reject and 13 undefined; the rejections are ZUGFeRD 1 documents (not
EN 16931), withdrawn XRechnung identifiers, and genuine findings.

## EXTENDED: line groups and tolerances

EXTENDED adds what EN 16931 has no term for. `receive` reads and checks what
decides the totals:

- **Lines that group or inform** (`BT-X-8` is `GROUP` or `INFORMATION`) are no
  invoice lines. They are read into `Extensions::grouping_lines`, and the parent
  of an ordinary line (`BT-X-304`) into `Extensions::line_parents`, so
  `invoice.lines` holds exactly the lines the totals sum.
- **FeRD's tolerance**: a cent for each item summed, in `BR-FXEXT-CO-10` …
  `CO-15` and the `-08` rules, where the core is exact.
- **Third-party payments** and **logistics service charges** count in the totals
  as FeRD counts them.

What else EXTENDED adds is reported as unmapped, never dropped in silence. In
any other profile, a line that says `GROUP` is an ordinary line. EXTENDED is read,
not written.

The verdicts are [measured against FeRD's
Schematron](@/docs/conformance.md#ferd-s-rules-for-zugferd-2-6), which lists the
rules this crate leaves out.

## Creating a ZUGFeRD PDF with `embed`

```rust
use en16931::profiles::En16931;
use en16931::validation::profile::Validated;
use en16931_formats::zugferd::{self, EmbedOptions};

let proof = Validated::<En16931>::new(invoice)?;
let hybrid = zugferd::embed(&rendered_pdf_a3, &proof, &EmbedOptions::default())?;
```

From the shell: `en16931 embed rendered.pdf invoice.xml -o invoice.pdf`.

A file that is no longer valid PDF/A is no longer a valid ZUGFeRD invoice. The
work splits as in factur-x, Mustang, drafthorse and ZUGFeRD-csharp:

- **The rendering is yours**, and it must already be PDF/A-3. `embed` reads the
  declaration in the XMP and refuses anything else — PDF/A-1 or -2, no PDF/A at
  all, an encrypted file, a missing or filtered metadata stream, a file that
  already carries an invoice — with a typed `EmbedError`. It never converts a
  PDF to PDF/A and never renders.
- **The rest is `embed`'s.** The CII payload comes from `zugferd::payload` —
  `write`'s CII, naming every preceding invoice where the Factur-X schema
  allows it — so only a validated invoice gets in. The profile decides the
  filename and `fx:ConformanceLevel` — `factur-x.xml` and `EN 16931`, or
  `xrechnung.xml` and `XRECHNUNG`; a proof for any other profile does not
  compile. It writes `/AF`, `/AFRelationship`, the embedded-files name tree, the
  Factur-X XMP with its PDF/A extension schema, and a title, subject and author
  derived from the invoice ("Seller: Invoice 123", the factur-x convention), in
  the XMP and the Info dictionary alike.
- **It appends; it does not rewrite.** The output is your file followed by one
  incremental update: your bytes are an unchanged prefix, and a signature can
  still follow. Every XMP property your renderer wrote is kept byte for byte.
- **The same invoice gives the same bytes.** The embedded file's `/ModDate` is
  BT-2 at 00:00 UTC unless `EmbedOptions::modified` says otherwise; `embed`
  never reads the clock.

Before it returns, `embed` reads the result back with `extract` and refuses to
return a file with any divergence.

### PDF/A-3 conformance: veraPDF

The test suite runs **veraPDF** (PDF/A-3b, in its official Docker image) over
every file `embed` writes in it: both profiles, into blank PDF/A-3b files of
every shape — with and without an existing extension-schema bag, with a
cross-reference table and a stream — and into every PDF/A-3 sample of the
ZUGFeRD community corpus with its own invoice removed. Any failed rule fails the
build.

### Which `/AFRelationship` to use

The relationship says whether the XML **is** the invoice or accompanies one, and
the published guidance disagrees:

| Profile | Guidance |
|---|---|
| MINIMUM, BASIC WL | `Data` — no lines; the pages are the invoice |
| BASIC, EN 16931, EXTENDED | German sources say `Alternative`; PDFlib documents `Source` for Factur-X to non-German recipients |

`embed` writes `Alternative` and offers `Source` (`EmbedOptions::relationship`).
`Data` is not offered: for the profiles it writes, every source agrees it is
wrong. The reader raises `Divergence::Relationship` only for `Data` on a
profile that carries lines.

## Provenance

FeRD's Schematron, schemas and samples come from the Mustang project's release
and are pinned. The ZUGFeRD and Factur-X specifications themselves are not in the
reference corpus: the profile names, attachment filenames and XMP structure are checked against the
Factur-X reference implementation
([`facturx.py`](https://github.com/akretion/factur-x/blob/master/src/facturx/facturx.py)
and its [XMP extension schema](https://github.com/akretion/factur-x/blob/master/src/facturx/xmp/Factur-X_extension_schema.xmp)),
and the crate marks them ⚠. **`fx:Version` is the Factur-X XMP schema's version
(`1.0`), not ZUGFeRD's.**

## Two XMP details `embed` handles

**The XMP namespace URI** is
`urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#`. The mixed case and the
trailing `#` are both required; the sample PDFs in the Factur-X 1.0 info package
spell it in lowercase, which is wrong.

**The Factur-X extension schema must be merged, not appended.** XMP allows each
property once per packet, and `pdfaExtension:schemas` is a property: a second
bag beside the generator's own makes Adobe-lineage parsers and veraPDF reject
the whole packet, ending the file's PDF/A conformance. `embed` merges the fx
schema's `rdf:li` into the existing bag. No XML parser sees the defect, which is
why the writer is checked against veraPDF.

## See also

- **[The CLI](@/docs/cli.md)** — `en16931 inspect rechnung.pdf`.
