+++
title = "en16931"
description = "EN 16931 e-invoices in Rust: 368 business rules, UBL and CII in both directions, XRechnung, Peppol BIS Billing 3.0 and ZUGFeRD / Factur-X."
template = "index.html"

[extra]
lede = "Validate the invoice, not the document. Findings point at BT-151 on line 3 — never at an XPath — because the rules run against the semantic model instead of a serialised file. Two libraries and a single static binary."
stats = [
  { n = "368", k = "rules registered" },
  { n = "313", k = "rules exercised by a failing fixture" },
  { n = "1 027", k = "CEN unit-test assertions run, none disagreeing" },
  { n = "500", k = "published documents read, written and crossed" },
]
faq = [
  { q = "How do I validate an XRechnung invoice in Rust?", a = "Call `en16931_formats::receive(&bytes, &policy)` with `require: Some(&profiles::XRECHNUNG)`, or run `en16931 validate rechnung.xml -r xrechnung`. The verdict is accept, reject or undefined, as KoSIT's validator answers." },
  { q = "Does it give the same verdict as the KoSIT validator?", a = "Yes, with listed exceptions. The test suite runs KoSIT's validator on every XRechnung document of the corpus and on over 2,000 changed copies, and fails on any difference that is not listed with its reason." },
  { q = "Does it need Java, Saxon or the KoSIT validator?", a = "No. The rules are Rust code that runs on the semantic model. The code lists are generated from CEN's, KoSIT's and OpenPeppol's artefacts, and the test suite checks the verdicts against them; nothing of theirs runs at validation time." },
  { q = "Can it read and write ZUGFeRD / Factur-X PDFs?", a = "It extracts the embedded XML from a hybrid PDF under size limits, and embeds a validated invoice into a PDF/A-3 file you rendered. It does not render PDFs. On receipt it validates every profile of ZUGFeRD 2.6, including EXTENDED and its line groups, with FeRD's own rules." },
  { q = "Which versions does it check against?", a = "EN 16931-1:2017+A1:2019 with CEN validation artefacts 1.3.17, XRechnung 3.0, Peppol BIS Billing 3.0 (release 3.1.0), and ZUGFeRD 2.6 / Factur-X 1.10 on receipt." },
  { q = "Does it run in the browser?", a = "Yes. The `en16931` crate has two dependencies, no XML and no I/O, and builds for `wasm32`." },
]
+++

## What this is

**EN 16931** is the European e-invoice: a semantic data model of business terms
and groups, business rules on it, and two mandatory XML syntaxes, UBL 2.1 and
UN/CEFACT CII. National usage specifications such as XRechnung and Peppol BIS
Billing 3.0 restrict it further.

These crates make the **model** the primary artefact and run the rules against
it, so a finding says `BG-25[2]/BT-151` and an invoice can be validated while it
is still being assembled, before any XML exists.

```rust
let invoice = en16931::Invoice::default();           // nothing filled in yet
let report = en16931::validate(&invoice);

assert!(report.has("BR-16"));                       // no invoice line
assert_eq!(report.fatal().next().unwrap().path.to_string(), "BT-1");
```

## Three crates

| | |
|---|---|
| **`en16931`** | the semantic model, the rules, the typed proof of validity. Two dependencies, no XML, no I/O, builds for `wasm32`. |
| **`en16931-formats`** | UBL 2.1 and UN/CEFACT CII in both directions, ZUGFeRD / Factur-X extraction and embedding. Re-implements none of the 368 rules. |
| **`en16931-cli`** | the same as a command, with exit codes a CI job can branch on. |

## What makes it different

**The authorities' verdict.** The test suite runs KoSIT's validator and FeRD's
Schematron beside this crate, on published documents and on thousands of changed
copies of them. Where a verdict differs, the difference is listed with its
reason, and an unlisted one fails the build. See
[conformance](@/docs/conformance.md).

**Types retire rules.** `InvoiceAmount` holds exactly two decimals, so the 21
`BR-DEC-*` rules cannot fire. Of the 368 rules registered, 51 are retired this
way and 4 are undecidable at the semantic layer, with the remaining 313 exercised
by their own failing fixtures.

**Tables from the source.** Code lists, element order, prohibitions
and severities are generated from or checked against CEN's, KoSIT's and
OpenPeppol's artefacts at pinned releases. 1 027 CEN unit-test assertions run
with no disagreement (11 divergences declared), 381 KoSIT mutations agree, and
59 published invoices validate.

**Severity from the authority.** KoSIT re-levels nine CEN rules for XRechnung;
`BR-CL-23` is a warning there. A validator that reports it as fatal rejects
invoices Germany accepts.

**A proof you cannot forge.** `Validated<XRechnung>` is a type. A serialiser
that demands one cannot be handed an unchecked invoice, or one checked against a
different profile.

**Two documents compared as invoices.** `en16931 diff a.xml b.cii.xml` reads
both into the model, so a UBL invoice and its CII translation compare equal.
