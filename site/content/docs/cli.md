+++
title = "The command line"
weight = 7
description = "Validate, convert, compare, extract, embed and inspect UBL, CII and ZUGFeRD / Factur-X e-invoices with one command, without Java. Exit codes for CI."

[extra]
head_title = "E-invoice validator command line: XRechnung, Peppol, ZUGFeRD"
+++

`en16931 validate` decides whether an e-invoice may be processed: *accept*, *reject*
or *undefined*, the three answers of KoSIT's validator. It reads UBL, CII and
ZUGFeRD / Factur-X PDFs and needs no Java and no network.

```sh
cargo install en16931-cli      # the binary is `en16931`
```

```console
$ en16931 validate rechnung.xml
rechnung.xml
recommendation: REJECT
  because under the declared XRechnung 3.0: 1 fatal finding(s): BR-DE-15
declared: XRechnung 3.0
document: Stadtwerke Musterstadt GmbH — invoice RE-2026-0001 of 2026-07-31
rule set: XRechnung 3.0 (CEN validation-1.3.17, KoSIT v2.6.0, KoSIT v2026-08-31, OpenPeppol 3.1.0)
most severe: fatal
container  valid
syntax     valid
schema     valid
semantic   INVALID
  XRechnung 3.0 validation (EN 16931-1:2017+A1:2019) — 283 rule(s) checked, 1 finding(s), INVALID
    fatal        [BR-DE-15] BT-10 — Das Element "Buyer reference" (BT-10) muss übermittelt werden.
    …
```

## Exit codes for CI pipelines

| Code | `validate` | Other commands |
|---|---|---|
| `0` | every document is **accepted** | done; `diff`: identical; `categories`: may share an invoice |
| `1` | a document is **rejected** (invalid, not an invoice, or a BT-24 no profile matches) or **undefined** (ZUGFeRD MINIMUM / BASIC WL) | `diff`: they differ; `convert`, `embed`: refused; `categories`: may not |
| `2` | a file could not be read, or the command was misused | the same |

A path that cannot be read is named on standard error, the other documents are still
reported, and `2` outranks `1`.

```sh
en16931 validate out/*.xml --quiet || exit 1
```

## The commands

`en16931 help <command>` prints every option with an example. `-` reads standard
input.

### `validate`

```sh
en16931 validate INVOICE...
    [-r|--require <profile>]          # a second check, under the profile you require
    [--relevel RULE=LEVEL]            # report a rule at another severity. Repeatable.
    [--without RULE]                  # skip a rule. Repeatable.
    [--format text|json|svrl]
    [--strict]                        # an accepted document reporting anything fails
    [--max-stream-bytes N] [--max-total-bytes N] [--max-objects N]   # PDF limits
    [-q|--quiet]                      # no report; use the exit code
```

Each document is checked **as it declares itself** in BT-24. One that names no
[profile](@/docs/profiles.md) this build ships — a foreign CIUS, an obsolete
XRechnung, a typo — is rejected, and the core rules run for information.

`--require` also checks the profile you require. Both reports are printed, and either
can reject:

```console
$ en16931 validate rechnung.xml --require peppol
rechnung.xml
recommendation: REJECT
  because under the required Peppol BIS Billing 3.0: 1 fatal finding(s): PEPPOL-EN16931-R004
declared: XRechnung 3.0
…
as required (Peppol BIS Billing 3.0):
…
```

**The report has four layers**, each `valid`, `INVALID` or `skipped`:

| Layer | Reports |
|---|---|
| *container* | a hybrid PDF's disagreements with its payload |
| *syntax* | elements the reader does not map, values it cannot hold |
| *schema* | elements out of place, repeated or absent; breaches of CEN's fatal syntax rules |
| *semantic* | the profile's findings, at business terms (`BT-10`), not XPaths |

`--relevel` takes `fatal`, `warning` or `information`. Like `--without`, it is
recorded in every output format, and takes the ids `en16931 rules` lists.
`--strict` fails documents Germany accepts: KoSIT reports `BR-CL-23`, for example, as
a [warning](@/docs/validation.md#severity-is-the-authority-s-not-ours).

**JSON** is an array with one
[`en16931-report/5`](@/docs/validation.md#report-formats-json-and-svrl) object per
document. **SVRL** is one XML document: an `svrl:schematron-output`, or for several
reports a `<reports>` root with one per report, whose `file` and `role`
(`as declared`, `as required`) say which.

**Hostile input** is rejected before parsing: a document nested more than 64 elements
deep, or with more than 256 attributes on one element. A report keeps the first 100
findings of a rule and counts the rest, in every format. In text output, control and bidirectional characters from a document show as
`\u{…}`. [Reading untrusted XML](@/docs/syntaxes.md#the-document-is-hostile-until-it-parses)
has the details.

### `convert`

```sh
en16931 convert INVOICE --to ubl|cii [--allow-loss] [-r <profile>] [-o OUT]
```

Converts between UBL and CII through the semantic model. Anything that would not
reach the target refuses the conversion and is named; `--allow-loss` converts and
lists it. Notes go to standard error, so standard output is the document alone:

```console
$ en16931 convert rechnung.cii.xml --to ubl > rechnung.xml
en16931: derived      cac:TaxTotal/cbc:TaxAmount (BT-110) = "549.10" — absent beside BG-23, and UBL 2.1 requires cbc:TaxAmount in cac:TaxTotal: written as the sum of BT-117, as BR-CO-14 defines it
```

*derived* is a value the syntax requires and the source did not state; *dropped* is a
term the target has no place for. An invalid invoice is converted, and standard error
says it is invalid; `--require <profile>` refuses one `validate --require` does not
accept.

### `diff`

```sh
en16931 diff LEFT RIGHT [--format text|json]
```

Compares two documents **as invoices, not as XML**. A UBL invoice and its CII
translation are identical, and so are `25.0` and `25`:

```console
$ en16931 convert rechnung.xml --to cii -o rechnung.cii.xml
$ en16931 diff rechnung.xml rechnung.cii.xml
--- rechnung.xml — UBL 2.1
+++ rechnung.cii.xml — UN/CEFACT CII D16B

identical as invoices
```

```console
$ en16931 diff ours.xml theirs.xml
--- ours.xml — UBL 2.1
+++ theirs.xml — UBL 2.1

1 difference(s)
  ~ invoice.seller.address.city  "Musterstadt" → "Nirgendwo"
```

### `extract`

```sh
en16931 extract invoice.pdf [-o payload.xml]
    [--max-stream-bytes N] [--max-total-bytes N] [--max-objects N]
```

Writes the XML payload of a ZUGFeRD / Factur-X PDF **verbatim**, and reports on
standard error where the PDF's metadata disagrees with it. A PDF over one of the
[limits](@/docs/zugferd.md#limits-for-untrusted-pdfs) is refused; lower them for
input from strangers.

### `embed`

```sh
en16931 embed rendered.pdf invoice.xml -o invoice.pdf
    [-p|--profile en16931|xrechnung] [--relationship alternative|source]
```

Makes a ZUGFeRD / Factur-X PDF from a PDF/A-3 rendering and an invoice in UBL, CII or
the model's JSON. The invoice is validated under the profile BT-24 declares, or
`--profile`, and embedded as CII. A PDF that is not PDF/A-3 is refused, never
converted. See
[creating a ZUGFeRD PDF](@/docs/zugferd.md#creating-a-zugferd-pdf-with-embed).

### `inspect`

```sh
en16931 inspect INVOICE... [--format text|json]
```

Says what a file is, without a verdict:

```console
$ en16931 inspect minimum.pdf
minimum.pdf
  syntax        ZUGFeRD / Factur-X (PDF/A-3 + UN/CEFACT CII D16B)
  ZUGFeRD       Minimum
  kind          Invoice
  BT-24 profile urn:factur-x.eu:1p0:minimum
  declares      ZUGFeRD MINIMUM
  …
```

### `categories`

Says whether VAT category codes may share one invoice; it needs no document.
[Which ones may not](@/docs/profiles.md#can-these-vat-categories-share-one-invoice)

```console
$ en16931 categories S O
  S   standard rate
  O   services outside the scope of VAT

REFUSED: VAT categories O and S cannot share one document (BR-O-11, BR-O-12, BR-O-13, BR-O-14) — "Not subject to VAT" is exclusive: an invoice carrying it may carry nothing else. Bill the out-of-scope items as their own document
…
```

### `explain`, `rules` and `profiles`

```sh
en16931 explain BR-CO-14        # or br-co-14; UBL-SR-43 and CII-DT-097 too
en16931 rules [-p <profile>] [--term BT-117] [--format text|json]
en16931 profiles
```

`explain` knows every rule id a report can print, and says which profiles run it and
at what severity:

```console
$ en16931 explain PEPPOL-EN16931-R120
PEPPOL-EN16931-R120  [varies by profile]  the artefacts only — an authority's addition
  …
  run by: XRechnung 3.0 (warning), … , Peppol BIS Billing 3.0 (fatal)
```

`rules` lists every rule and restriction, or exactly the checks of one profile at its
severities. Compare two releases by their JSON:

```sh
en16931 rules --format json > new.json && diff old.json new.json
```

`profiles` lists the nine profiles with their check counts, and the authority releases
this build is verified against. A profile answers to its slug (`xrechnung`), its display
name (`"XRechnung 3.0"`), an alias (`core`, `bis3`, `peppol-bis-3`) or its BT-24.

```console
$ en16931 profiles
PROFILE              NAME                     CHECKS  CIUS?  BT-24
en16931              EN 16931                    227  n/a    urn:cen.eu:en16931:2017
xrechnung            XRechnung 3.0               283  no     urn:cen.eu:en16931:2017#compliant#…
xrechnung-cvd        XRechnung 3.0 CVD           291  no     …#compliant#…:xrechnung:cvd_0.9
xrechnung-extension  XRechnung 3.0 Extension     297  no     …#conformant#…:extension:xrechnung_3.0
peppol               Peppol BIS Billing 3.0      294  yes    urn:cen.eu:en16931:2017#compliant#urn:fdc:peppol.eu:…
…
```

### `generate`: completions and a man page

```sh
en16931 generate bash > /usr/share/bash-completion/completions/en16931
en16931 generate zsh  > ~/.zfunc/_en16931
en16931 generate man  > /usr/share/man/man1/en16931.1
```

Also `fish`, `powershell` and `elvish`.

## What it does not do

No Peppol access point, SMP or VIES lookup: the command never opens a connection. It
does not render PDFs or convert them to PDF/A.

## See also

- **[Validation](@/docs/validation.md)** — the rules, severities and report formats.
- **[ZUGFeRD and Factur-X](@/docs/zugferd.md)** — hybrid PDFs in depth.
