+++
title = "en16931"
description = "Validate, build, read, write and convert EN 16931 e-invoices in Rust: XRechnung, Peppol BIS Billing 3.0, ZUGFeRD / Factur-X, UBL and CII. No Java."
template = "index.html"

[extra]
head_title = "EN 16931 e-invoicing in Rust: XRechnung, Peppol, ZUGFeRD"
lede = "Validate, build and convert XRechnung, Peppol BIS and ZUGFeRD / Factur-X invoices, as two Rust libraries and one command. No Java, no network, and findings that name the business term."
stats = [
  { n = "368", k = "rules registered" },
  { n = "313", k = "rules exercised by a failing fixture" },
  { n = "1 027", k = "CEN unit-test assertions run, none disagreeing" },
  { n = "500", k = "published documents read, and written back or refused by name" },
]
faq = [
  { q = "How do I validate an XRechnung invoice in Rust?", a = "Call `en16931_formats::receive(&bytes, &policy)` with `require: Some(&profiles::XRECHNUNG)`, or run `en16931 validate rechnung.xml -r xrechnung`. The verdict is accept, reject or undefined, as KoSIT's validator answers." },
  { q = "Does it give the same verdict as the KoSIT validator?", a = "Yes, with listed exceptions. The test suite runs KoSIT's validator on every XRechnung document of the corpus and on over 2,000 changed copies, and fails on any difference that is not listed with its reason." },
  { q = "Does it need Java, Saxon or the KoSIT validator?", a = "No. The rules are Rust code on the semantic model. The authorities' validators run only in this project's test suite." },
  { q = "Can it read and write ZUGFeRD / Factur-X PDFs?", a = "Yes. It extracts the XML of a hybrid PDF, validates every profile of ZUGFeRD 2.6 on receipt, and embeds a validated invoice into a PDF/A-3 file you rendered. It does not render PDFs." },
  { q = "How do I convert UBL to CII?", a = "Run `en16931 convert rechnung.xml --to cii`, or call `en16931_formats::convert`. The conversion goes through the semantic model and refuses to lose anything unless you allow it." },
  { q = "Which versions does it check against?", a = "EN 16931-1:2017+A1:2019 with CEN validation artefacts 1.3.17, XRechnung 3.0, Peppol BIS Billing 3.0 (release 3.1.0), and ZUGFeRD 2.6 / Factur-X 1.10 on receipt." },
  { q = "Does it run in the browser?", a = "Yes. The `en16931` crate has two dependencies, no XML and no I/O, and builds for `wasm32`; so does `en16931-formats` without its `zugferd` feature." },
]
+++

## What is EN 16931?

**EN 16931** is the European standard for e-invoices: a semantic data model of business
terms and groups, business rules on it, and two mandatory XML syntaxes, UBL 2.1 and
UN/CEFACT CII. XRechnung and Peppol BIS Billing 3.0 restrict it further.

These crates run the rules on the **model**, not on XML. A finding says
`BG-25[2]/BT-151`, and an invoice can be validated before any document exists:

```rust
let invoice = en16931::Invoice::default();           // nothing filled in yet
let report = en16931::validate(&invoice);

assert!(report.has("BR-16"));                       // no invoice line
assert_eq!(report.fatal().next().unwrap().path.to_string(), "BT-1");
```

## Which crate do I need?

| Crate | For |
|---|---|
| **`en16931`** | invoices that exist as data: the model, the rules, the typed proof of validity. Two dependencies, no XML, no I/O, builds for `wasm32`. |
| **`en16931-formats`** | documents: UBL 2.1 and UN/CEFACT CII in both directions, ZUGFeRD / Factur-X extraction and embedding. |
| **`en16931-cli`** | a shell or a CI job: the same as [one command](@/docs/cli.md), with exit codes to branch on. |

## Why trust the verdict?

**It is tested against the authorities' own.** KoSIT's validator and FeRD's Schematron
run beside this crate, on published documents and on thousands of changed copies. Where a
verdict differs, the difference is listed with its reason. See
[conformance](@/docs/conformance.md).

**Severities are the authority's.** KoSIT re-levels nine CEN rules for XRechnung;
`BR-CL-23` is a warning there. A validator that reports it as fatal rejects invoices
Germany accepts.

**Every rule is accounted for.** Of the 368 rules registered, 51 are retired by the types
(an amount cannot hold a third decimal) and 4 cannot be decided on the model, with the
remaining 313 exercised by their own failing fixtures.

**A proof cannot be forged.** A writer takes `Validated<XRechnung>`, so it cannot be handed
an unchecked invoice, or one checked against a different profile.
