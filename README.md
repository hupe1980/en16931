# en16931

**EN 16931 e-invoicing in Rust.** Validate, build, read, write and convert XRechnung,
Peppol BIS Billing 3.0 and ZUGFeRD / Factur-X invoices, as libraries or from the command
line. No Java.

[**Documentation**](https://hupe1980.github.io/en16931) ·
[API reference](https://docs.rs/en16931) ·
[crates.io](https://crates.io/crates/en16931) ·
[Changelog](CHANGELOG.md)

| Crate | For | |
|---|---|---|
| [`en16931`](crates/en16931) | invoices as data: the semantic model, 368 business rules, a typed proof of validity | 2 dependencies · no XML · no I/O · `wasm32` |
| [`en16931-formats`](crates/en16931-formats) | documents: UBL 2.1 and UN/CEFACT CII in both directions, ZUGFeRD / Factur-X PDFs | builds on `en16931` |
| [`en16931-cli`](crates/en16931-cli) | a shell or a CI job | exit codes to branch on |

## Examples

**Build an invoice.** Mandatory terms are arguments, the totals are computed, and a proof
is a type:

```rust
use en16931::{prelude::*, profiles};
use rust_decimal::dec;

let invoice = Invoice::builder(&profiles::EN16931, "R-1", date, "380", "EUR")
    .seller(seller).buyer(buyer).due_in_days(14)
    .line(InvoiceLine::new("1", "Arbeitspreis", Quantity::new(dec!(1000)), "KWH",
        InvoiceAmount::parse("289.00")?, "S", Some(Percentage::new(dec!(19)))))
    .build_reconciled()?;                                   // BG-22 and BG-23 computed
let proof = Validated::<En16931>::new(invoice)?;             // Err carries the report
```

**Validate it.** Findings name business terms:

```rust
let report = profiles::XRECHNUNG.validate(&invoice);
println!("{report}");   // fatal [BR-DE-15] BT-10 — Das Element "Buyer reference" (BT-10) muss übermittelt werden.
```

**Receive a document and decide.** UBL, CII or a ZUGFeRD PDF; accept, reject or undefined,
as KoSIT's validator answers:

```rust
use en16931_formats::Policy;

let policy = Policy { require: Some(&profiles::XRECHNUNG), ..Policy::default() };
let got = en16931_formats::receive(&bytes, &policy);
```

**Convert between UBL and CII**, refusing to lose anything unless told:

```rust
use en16931_formats::{Loss, Syntax};

let converted = en16931_formats::convert(&bytes, Syntax::Cii, Loss::Refuse)?;
```

**Extract or embed the XML of a ZUGFeRD PDF.** You render the PDF/A-3 file:

```rust
use en16931_formats::zugferd::{EmbedOptions, Limits};

let got = en16931_formats::zugferd::extract(&pdf, &Limits::default())?;
let hybrid = en16931_formats::zugferd::embed(&rendered_pdf_a3, &proof, &EmbedOptions::default())?;
```

## The command

```sh
cargo install en16931-cli

en16931 validate   rechnung.xml                # accept, reject or undefined; BT-24 picks the rules
en16931 validate   rechnung.xml -r xrechnung   # …and require a profile
en16931 convert    rechnung.xml --to cii       # refuses to lose anything
en16931 diff       ours.xml theirs.xml         # as invoices, not as XML
en16931 extract    rechnung.pdf -o payload.xml # the embedded XML, verbatim
en16931 embed      rendered.pdf rechnung.xml -o rechnung.pdf  # a ZUGFeRD hybrid
en16931 inspect    rechnung.pdf                # what is this file?
en16931 explain    BR-CO-14                    # what does this rule say, and who runs it?
```

Exit `0` accepted, `1` rejected or undefined, `2` a file that could not be
read. Every command: [the command line](https://hupe1980.github.io/en16931/docs/cli/).

## Status

**Pre-1.0.** A minor release may break the API; the [changelog](CHANGELOG.md) lists every
break and what to do.

- **Measured** against CEN's validation artefacts for EN 16931-1:2017, KoSIT's validator
  with its XRechnung configuration, Peppol BIS Billing 3.0's unit tests, and FeRD's rules and
  samples for ZUGFeRD 2.6, all at pinned versions. See
  [conformance](https://hupe1980.github.io/en16931/docs/conformance/).
- **Not covered:** EN 16931-1:2026, and national rules other than Germany's.
- **Security:** see [SECURITY.md](SECURITY.md).

## Development

```sh
just references      # fetch the authorities' artefacts, once
just ci              # what CI runs, except the fuzz targets
```

See [contributing](https://hupe1980.github.io/en16931/docs/contributing/).

## Attribution

These crates implement the semantic data model of EN 16931-1 and the two
mandatory syntaxes listed in CEN/TS 16931-2. EN 16931-1 and CEN/TS 16931-2 are
made available free of charge by CEN and the European Commission under their
2018 licence agreement, which permits derivative use on condition that
derivative applications carry a statement to this effect. Copyright in the
standard remains with CEN.

## Licence

`MIT OR Apache-2.0`, at your option. See [LICENSE-MIT](LICENSE-MIT) and
[LICENSE-APACHE](LICENSE-APACHE).
