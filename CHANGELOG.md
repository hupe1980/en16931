# Changelog

All three published crates — [`en16931`], [`en16931-formats`] and
[`en16931-cli`] — share one version and one entry per release.

The format is [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and this
project follows [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
Before 1.0, a minor release may break; every break is listed here.

[`en16931`]: https://crates.io/crates/en16931
[`en16931::fmt`]: https://docs.rs/en16931/latest/en16931/fmt/index.html
[`en16931-formats`]: https://crates.io/crates/en16931-formats
[`en16931-cli`]: https://crates.io/crates/en16931-cli

## [Unreleased]

## [0.16.1] — 2026-12-28

`BR-DE-18` judges a Skonto in BT-20 as KoSIT does.

### Fixed

- `BR-DE-18` accepts a valid Skonto line followed by prose such as `Ref #5`, and prose
  that names a Skonto without starting a line with `#` (#45).
- `BR-DE-18` rejects a Skonto line that ends in a non-breaking space or another blank XML
  does not count as whitespace, also when a valid Skonto line follows (#45).

### Documentation

- The billing guide lists why `BR-DE-18` rejects a Skonto.

## [0.16.0] — 2026-12-25

Nothing is lost in silence, and nothing hostile is expensive: the readers and writers
report every element, attribute and term they do not carry, and a document costs time and
memory in proportion to its size.

### Breaking

- `en16931-report/5`: a report and each of its layers carry `omitted`. A rule keeps its
  first 100 findings; a layer the first 100 entries of each kind and rule, and at most
  1,000 of a kind that cite none. Accept `/5`, and add `omitted` where you count findings.
- `Read::entries`, `Written::entries`, `Unwritable::entries`, `Converted::written` and
  `lost`, `ConvertError::Lossy::lost` and `Layer::entries` are `report::Entries`, not
  `Vec<Entry>`. It derefs to a slice; `total()` counts what was left out too.
- The readers report every unmapped element and identifier attribute, so `convert` with
  `Loss::Refuse` refuses documents it converted before. Pass `Loss::Allow` to accept the
  loss listed.
- More than 256 attributes on one element, or namespaces in scope, are refused
  (`Error::TooManyAttributes`). The XMP packet of a PDF is held to this and to the nesting
  limit.
- UBL credit notes: BT-9 is `cac:PaymentMeans/cbc:PaymentDueDate`, and BT-11 a
  `cac:AdditionalDocumentReference` of type code `50`. In an invoice, `PaymentDueDate` is
  reported as unmapped; use `cbc:DueDate`.
- The writers report as `Dropped` a scheme version on any identifier but BT-158, and a term
  whose companion is absent: BT-111 without a BT-6 other than BT-5, BT-82 without BT-81 (UBL),
  BT-85 without BT-84 (CII), BT-150 without BT-149, BT-7 and BT-8 without BG-23 (CII).
- Attributes CEN forbids in UBL are `Prohibited` entries on reading, and all `Prohibited`
  entries belong to the schema layer.
- Terms in entries carry the index of every repeated group: `BG-20[0]`, `BG-17[0]/BT-84`.
  Adjust code that matches on them.
- `EN-EXT-01` reports each extension group the profile cannot hold at that group
  (`BG-X-45`, `BG-DEX-01`, `BG-DEX-09`, `BT-X-8`), not once at BT-113. `BR-DEX-10` to `-12`
  report at `BG-DEX-09[n]`, not BG-22.
- `Received::reasons`, and `reasons` in the JSON, name each fatal rule once; the count
  before them is still that of the findings.
- `Profile::severity_of` is `None` for a check the profile does not run.
- Text output escapes control characters, line separators and bidirectional controls of a
  document or file name. JSON and SVRL carry them verbatim; read values from there.
- Command: SVRL for several files, or with `--require`, is one `<reports>` document with a
  `svrl:schematron-output` per report. A single report is unchanged.
- Command: `--without` and `--relevel` refuse an id no profile runs. `diff` and `inspect`
  take `--format text|json` only.
- Command: `rules` lists the profile restrictions too, and in the JSON a restriction of a
  whole group has no `terms`; `restricts` names it.

### Added

- `en16931_formats::explain` and `en16931 explain` look up every rule id a report can
  cite, syntax rules included. An unknown id is answered with the
  closest one, where there is one.
- `Profile::rules`; `en16931 rules --profile` lists exactly what each of the nine profiles
  runs.
- `svrl::reports_to_svrl` writes several reports as one document.
- `fmt::Escaped`, `ValidationReport::omitted` and `count`, and `Group::extension` with the
  groups `AdvancePayment`, `SubInvoiceLine` and `ThirdPartyPayment`.
- The limits as constants: `MAX_ATTRIBUTES`, `MAX_PER_GROUP` and `MAX_WITHOUT_RULE`.
- The man page documents every command, its options and the exit codes.

### Fixed

- `validate` and `inspect` report the readable documents when a path cannot be read, and
  exit 2. A closed standard error no longer makes the command panic.
- `en16931 rules --profile xrechnung` states `BR-DE-17` and `BR-DE-21` as the warnings they
  are (#43).
- An entry for an incomplete item attribute names its line: `BG-25[1]/BG-32[0]/BT-161`
  (#41).
- The list version of an item classification (BT-158 `@listVersionID`) is read in both
  syntaxes and written in CII (#40).
- The readers keep the first value of a term that occurs again and report each further one
  with its value. In CII a second accounting account (BT-19, BT-133), tax registration
  (BT-31, BT-32, BT-48), price or line total replaced the first or was lost; in UBL a
  repeated reference, payment terms or trading name emptied the term.
- What a UBL sub-line repeats is reported.
- A credit transfer without an account is reported at its payment means
  (`PaymentMeans[2]`, BG-16), not under the index of another BG-17.
- A line's document reference other than BT-128 is reported by its identifier.
- CII: a second `CountrySubDivisionName`, item `Name`, ship-to identifier or payee
  `GlobalID` is reported; it replaced the first or was lost.
- UBL: a note that holds only a subject code reads as BT-21 without an empty BT-22.
- Where BT-6 equals BT-5, the writers emit one tax total, not two; a BT-111 that differs
  from BT-110 is reported as dropped.
- SVRL leaves out U+FFFE and U+FFFF, which XML forbids.
- `codes::guard::vatex` and `vat_point_date` name the rules that check them, `BR-CL-22` and
  `BR-CL-06`.
- `zugferd::extract` reports `NoXmp` for a PDF whose metadata declares PDF/A but no invoice.

### Performance

- Reading takes about 40 % less time than in 0.15.0, converting about 45 % less, and writing
  less than half the time; the output is the same.
- `zugferd::extract` skips large streams, such as scanned pages, several times faster.

### Security

- Reading is linear in the size of the input for repeated elements, VAT categories, tax
  totals, attributes and namespaces; a few megabytes of them could take minutes.
- A small document cannot make a huge report or conversion: entries are bounded, element
  names in a path are cut at 64 bytes, and an overlong BT-5 is written once, not on every
  amount.
- No text of a document or file name can add a line to a report or send the terminal a
  control sequence.
- `roxmltree` 0.21.3, which resolves namespaces in linear time and refuses malformed
  character references, and `lopdf` 0.48.

### Documentation

- Every Rust example in the READMEs and on the site is compiled. Corrected: XRechnung
  merges 21 of Peppol's rules, not 31; 9 of KoSIT's 55 rules are not fatal, not 5.

### Tests

- Two sweeps hold the bindings: every child the schemas declare under every published
  parent, and every field of a complete invoice emptied.
- `xmllint` runs in batches that fit a Windows command line (#39), and dependency counts
  are measured for one fixed target (#38).

## [0.15.0] — 2026-12-23

The authorities' own validators decide: the test suite runs KoSIT's validator and
FeRD's ZUGFeRD 2.6 rules beside this crate and fails on any difference that is not
listed with its reason.

### Breaking

- `PaymentInstructions` holds BG-17, BG-18 and BG-19 side by side:
  `credit_transfers`, `card` and `direct_debit` replace `means:
  Option<PaymentMeans>`, and `PaymentMeans` is gone. The JSON shape of an invoice
  changes with it.
- `validate`, `Profile::validate` and `Validated` demand what CEN's UBL **and** CII
  artefacts accept in `BR-*-01`, `BR-*-08` and `BR-53`; the two disagree. An
  invoice within one syntax's tolerance only is now rejected. `receive` holds a
  document to its own syntax; `Check::binding` chooses.
- `receive` rejects a document its schema does not admit (order, unknown or
  missing elements, blank values), one that breaks a fatal `UBL-*` or `CII-*` rule
  of CEN's, and one with a second tax total in a currency.
- ZUGFeRD EXTENDED runs FeRD's `BR-FXEXT-*` rules in place of the core rules they
  replace. MINIMUM and BASIC WL run every core rule FeRD keeps for them, where only
  totals rules ran.
- In EXTENDED, a line that groups or informs (`BT-X-8`) is read into
  `Extensions::grouping_lines`, not `Invoice::lines`.
- `Core::Except`; `Group::GroupingLine`. The ZUGFeRD profiles' display names begin
  with `ZUGFeRD`.
- The readers no longer map a buyer's non-VAT tax registration (BT-32) or legal
  form (BT-33), which are the seller's; the writers report one on a buyer as
  `Dropped`.
- `sepa` 0.12 for the `sepa` feature.

### Added

- `tests/kosit_gate.rs` and `tests/ferd_gate.rs`: published documents, thousands
  of changed copies, and everything this crate writes, judged by both sides.
- ZUGFeRD 2.6 on receipt: EXTENDED's line groups, tolerances, typed prices,
  several contacts, third-party payments; `Extensions::line_parents`.
- `BR-DE-23-b`, `BR-DE-24-b` and `BR-DE-25-b` report the payment groups BT-81 does
  not name; `UBL-CR-646` reports sub-invoice lines outside the XRechnung Extension.
- `Binding` and `Check::binding`.
- `en16931 profiles` counts the checks of the ZUGFeRD profiles and names FeRD's
  release.

### Changed

- A report's text states how many core rules a profile leaves out; the JSON lists
  them. `inspect` leaves out breaches of rules the declared profile does not run.
- A Factur-X / ZUGFeRD XML document is read against FeRD's schema, as the payload
  of a PDF is.
- `zugferd::payload` writes a VATEX code in capitals, as FeRD's list has it.

### Fixed

- `BR-49` no longer asks for BT-81 where only the remittance information (BT-83)
  is stated.
- `application/xml` attachments are accepted in EXTENDED.
- `cargo xtask watch` no longer announces Peppol QA branches already merged
  into the pinned release.
- The CII writer names a preceding invoice it cannot carry by its own index: the
  second is `BG-3[1]`.

## [0.14.0] — 2026-12-15

One verdict per creditor identifier in every build, and SEPA findings that say
what is wrong.

### Breaking

- `billing` 0.21 for the `billing` feature; call sites are unchanged.
- `sepa` 0.10 for the `sepa` feature; IBAN verdicts are unchanged over 20 408
  generated inputs.
- `EN-SEPA-01` and `is_valid_creditor_identifier` are one in-crate check with
  or without `sepa`: 8 to 35 letters and digits, an ISO 3166-1 alpha-2 country
  (or `XK`), EPC262-08 check digits. `ZZ31ZZZ09999999999` is now refused in
  both builds; a differential test holds the check to `sepa` 0.10.

### Added

- Findings of `EN-SEPA-01`, `BR-DE-19` and `BR-DE-20` carry a hint naming the
  failing part: length, character, country, BBAN structure or check digits.
  A hint never states check digits that would pass, and escapes control
  characters.
- `SECURITY.md`; a Status section in the README.
- Site: a FAQ with `FAQPage` structured data, `llms.txt`, and both licences in
  the structured data.

### Changed

- The SEPA identifier checks read at most 36 significant characters and
  allocate nothing in proportion to the input.
- Releases publish by crates.io Trusted Publishing; no registry token is
  stored. Every GitHub Action is pinned by commit (`just pins` enforces it),
  and workflow tokens are read-only by default.
- Docs and READMEs tightened.

### Fixed

- `serde_json` 1.0.157 (RUSTSEC-2026-0649, -0650, -0659); `serde` 1.0.230
  (1.0.229 was yanked).
- The site claimed `EN-SEPA-01` ran only with the `sepa` feature.
- The ZUGFeRD hostile-input tests bound thread CPU time instead of wall time,
  so a busy machine no longer fails them; the watchdog still caps wall time.

### Tests

- A property test checks that `billing` refuses an adjustment basis
  (`AdjustmentBasis`) exactly when `PEPPOL-EN16931-R040` fires, at and around
  ±0.02 and with amounts finer than a cent.

## [0.13.0] — 2026-12-05

The rules with a slack are decided exactly, at every scale.

### Breaking

- The `billing` feature depends on `billing` 0.20. Call sites are unchanged.

### Fixed

- `PEPPOL-EN16931-R120` (line net amount) and `R040` (allowance or charge
  basis), and XRechnung's merges of both, decided their ±0.02 (±0.5 in HUF) on
  a product or quotient rounded to 28 places, and were wrong in both
  directions near the boundary. `0.0000000000000000002 × −8512733.89852706914
  ÷ −0.0000000000000000000000000001` is 17025467797054138.28 exactly, so a
  stated .30 passes; it fired. Both are now two exact comparisons of products,
  so nothing is rounded and no line is left unchecked by an overflow.
- Such a finding whose expected amount exceeds a decimal says so in its hint,
  instead of "cannot be checked".

## [0.12.0] — 2026-12-03

Peppol BIS Billing 3.1.0, measured against Peppol's own unit tests.

### Breaking

- **Peppol BIS Billing 3.1.0** (published 2026-11-23, mandatory 2027-02-22)
  replaces 3.0.21-hotfix under Peppol BIS and XRechnung:
  - `PEPPOL-COMMON-R054`, `R055`, `R056-1`, `R056-2` and `R057` are fatal.
  - `PEPPOL-COMMON-R040` requires a 13-digit GLN; `R043` requires `[01]`, nine
    digits and mod 97.
  - `PEPPOL-EN16931-P0100` admits `389`; `P0112` still confines it to German
    parties.
  - New warnings: `PEPPOL-COMMON-R058` (Luxembourg VAT), `R059` (Luxembourg
    matricule, scheme `0240`) and `R062` (Belgian VAT).
  - Rule texts are 3.1.0's.
- Under Peppol BIS, the UBL reader reports Peppol's 120 "exactly one" rules
  (`PEPPOL-EN16931-R141` … `R276`): a missing child as `Missing`, a second as
  `Duplicate`. They apply when the document declares Peppol BIS or `receive`'s
  `Policy.require` is Peppol BIS.
- `PEPPOL-EN16931-P0100` and `P0101` pick their code list by document kind
  (Invoice or CreditNote), not by type code.
- `PEPPOL-EN16931-R061` fires for payment means `59` as well as `49`.
- The `billing` feature depends on `billing` 0.19. Call sites are unchanged.

### Added

- `zugferd::payload`: the CII payload `zugferd::embed` writes, on its own.
- `PEPPOL-EN16931-R006` is registered (retired by the type: BT-18 cannot
  repeat). 338 rules are registered, 294 run under Peppol BIS.

### Fixed

- A Factur-X / ZUGFeRD hybrid names every preceding invoice (BG-3), as the
  Factur-X schema has allowed since 1.0.07 / ZUGFeRD 2.3, and a French final
  invoice needs for its advance-payment invoices. `embed` dropped all but the
  first, and `read` reported a second as a duplicate. A hybrid's payload is
  read against its declared profile's schema; plain CII, XRechnung and an
  unknown profile keep D16B's single reference.

### Changed

- CEN 1.3.17's CII Schematron swaps the ids `BR-IG-01` and `BR-IP-01`; findings
  keep the UBL meaning (IGIC `L`, IPSI `M`), as Peppol 3.1.0 does.
- Pins: every tag pin names its commit and the fetch fails if the tag moved;
  veraPDF 1.30.4 by digest; ZUGFeRD corpus `02d4b56`.

## [0.11.0] — 2026-11-29

Findings say what the authority says, about the term that is wrong, and an
invoice starts from its profile. Prompted by a consumer's feedback on 0.10.1.

### Breaking

- `Invoice::builder` takes a `&Profile` instead of a BT-24 string:
  `Invoice::builder(&profiles::XRECHNUNG, "R-1", date, "380", "EUR")`. BT-24 is
  the profile's; BT-23 is `profiles::PEPPOL_BILLING_PROCESS` for every profile
  that runs `PEPPOL-EN16931-R001` (XRechnung and Peppol BIS). An unregistered
  BT-24 is set on the built invoice.
- `PaymentInstructions::sepa_direct_debit` requires the debited account
  (BT-91, `BR-DE-31`): `debited_account: impl Into<String>`.
- `Restriction`'s variants carry `text`, the KoSIT assert; a restriction's
  finding message is that text.
- Every rule and restriction message is its authority's assert text, verbatim,
  in the authority's language — KoSIT's `BR-DE-*` in German. The VAT category
  rows, the Peppol VATEX rules (`P0104` … `P0111`) and several KoSIT and CEN
  texts were paraphrases. Where an assert interpolates XPath, the message names
  the business term.
- The `-02/-03/-04` rows of every VAT category report the side that fails:
  a missing buyer identifier at `BG-7/BT-48`, not at the seller's BT-31. `O`
  reports each identifier it forbids. `BR-B-01` reports the non-Italian party's
  country, `BR-CL-24` the attachment's BT-125, `PEPPOL-EN16931-R061` BT-89, and
  `R041`/`R042` a line's own base or percentage term.
- `zugferd::embed`'s default `/ModDate` is BT-2 at 00:00 UTC, not the time of
  the call: the same invoice embeds to the same bytes.
- The `billing` feature depends on `billing` 0.17.
- The `chrono` feature is removed: `chrono` is unmaintained with no safe
  release (RUSTSEC-2026-0543). Use the `time` feature, or `Date::new` and
  `year()` / `month()` / `day()`.

### Added

- `profiles::PEPPOL_BILLING_PROCESS`, `Profile::runs(rule)` and
  `Identifier::email(address)` (EAS `EM`).
- `PEPPOL-EN16931-R001` names the value it wants in its hint; `BR-DEX-01` names
  the inadmissible MIME code in its hint.
- Every category rule declares the terms it reads, so `rules --term BT-48` and
  `explain` find `BR-AE-02` and its siblings.

### Fixed

- No library reads the clock; a workspace lint holds it.
- `url` 2.5.9 (RUSTSEC-2026-0592) and `rustix` 1.1.6 (RUSTSEC-2026-0486) in
  the test harness; dev-only, via `testcontainers`.

## [0.10.1] — 2026-11-07

No rule passes or panics any more because its arithmetic left the `Decimal`
range ([#22]). Contributed by Andreas Isaak.

### Fixed

- `PEPPOL-EN16931-R120`, `R040` and `R046` panicked when the expected amount
  minus the stated one overflowed, so `receive` aborted on such a document
  instead of rejecting it. They now fail, with a hint.
- `BR-CO-10` … `BR-CO-16`, the category `-08` rows, `BR-DEX-02` and
  `BR-DEX-09` passed when a sum overflowed `InvoiceAmount`; sums are now exact.
  `BR-CO-17` and the category `-09` rows fail on a tax beyond the `Decimal`
  range instead of skipping it.
- `rust_decimal` rounds a product beyond 28 places silently, which turned a tax
  just below half a cent into a cent. `BR-CO-17`, the category `-09` rows,
  `R046` and the reconciler's BT-117 keep every digit or say they cannot.
  XPath's `round` no longer rounds `x + 0.5` first. `R120` and `R040`, which
  compare within 0.02, still accept the rounding.
- A finding that cannot be checked says why: beyond the `Decimal` range, or
  more than 28 decimal places.

### Added

- `ReconcileError::Precision`: BT-117 needs more than 28 decimal places. An
  overflow stays `Overflow`.

[#22]: https://github.com/hupe1980/en16931/pull/22

## [0.10.0] — 2026-11-06

The bindings place and check every element the schemas allow, not only what
published documents happen to carry. Sub invoice lines follow XRechnung's own
model ([#17]), CII payment means and BT-89 survive ([#18], [#19]), and every
number is read by one `xs:decimal` rule ([#20]). Contributed by Andreas Isaak.

### Breaking

- `en16931::SubInvoiceLine` has its own fields (XRechnung 3.0.2, section 16)
  instead of an embedded `InvoiceLine`: `sub.line.net_amount` is
  `sub.net_amount`. Its quantity (`SubLineQuantity`, unit optional) and price
  are `Option`s; `vat` is its only VAT information.
- `invoice::JSON_VERSION` is `"0.10"`; a `"0.8"` envelope is refused.
- Report entries count occurrences from zero, as `bt::Path` and every finding
  do: the first line is `BG-25[0]`. A sub-line's term starts with its line's
  (`BG-25[0]/BG-DEX-01[1]/BT-129`).
- `Percentage` and `Quantity` parse with `numeric::parse_decimal`: `FromStr::Err`
  is the new `ParseDecimalError` (malformed, out of range, too precise), and
  `1_000` or `1e3` is refused.
- Beneath a sub-line no line rule applies: an absent BT-129, BT-130, BT-146 or
  BT-151 is not reported, and an absent BT-126, BT-131, BT-136 or BT-141 is
  `Missing` because UBL's schema requires it, not BR-21 … BR-43.

### Fixed

- The UBL and CII element-order and single-occurrence tables are read from the
  schemas: each parent the corpus shows gets its type's whole sequence. The
  writers dropped elements no published document carries (a sub-line's note,
  BT-128, BT-132, BT-133, period, allowances, charges), a duplicate of one was
  read without a report, and UBL put `cbc:DocumentTypeCode` after
  `cac:Attachment` in a document reference.
- The UBL reader rejected a lawful XRechnung Extension sub-line without
  quantity, unit or price (BR-22, BR-23 and BR-26 hold on lines only).
- A credit note's sub-lines: a `cac:SubInvoiceLine` under `cac:CreditNoteLine`
  is reported as `Schema`, as is a `cbc:CreditedQuantity` in a sub-line; the
  writer drops credit-note sub-lines with a note naming BG-DEX-01, since no
  authority binds them.
- The CII writer dropped BT-89 when the invoice had neither BT-20 nor BT-9.
- The CII reader keeps the first card, debited or creditor account it reads,
  as UBL does, and reports later ones; it used to replace the first silently.
  A BIC (BT-86) with no credit transfer to hold it is reported too.
- `InvoiceAmount::parse` accepts every `xs:decimal` spelling (`.5`, `5.`): CEN's
  BR-CO-12 and BR-CO-17 fixtures write `.00`, and now run (1 027 assertions).
- Both readers refuse `1e1`, `1_000` and digits a decimal cannot hold, and
  keep a percentage's stated digits; CII rounded a rate below 10^-26 to zero.
- The UBL reader reports a date with an impossible time zone (`+99:99`).

## [0.9.0] — 2026-11-04

The readers no longer invent values or drop them silently ([#14], [#15]), and
every pin is at its authority's current release.

### Breaking

- `report::Kind::Missing` (fatal): a required term the document lacks. The
  field holds a placeholder; the entry names the term (`BG-23[1]/BT-117`).
- `receive` rejects, and `convert` refuses without `Loss::Allow`, documents
  0.8.0 accepted on a guess: an absent required term, a number that does not
  parse, an amount in another currency than BT-5 or outside ISO 4217, a CII
  price-level charge, an unknown CII reference type code.
- A tax total in a third currency is `Malformed`, not `Unmapped`.
- `profile::Core::runs` is public. A term is required only when the declared
  profile runs the rule requiring it (ZUGFeRD MINIMUM lacks BT-106 lawfully).
- The IGIC and IPSI rules are `BR-IG-*` and `BR-IP-*`, as CEN names them since
  `validation-1.3.17` and EN 16931-1 always did; `BR-AF-*` / `BR-AG-*` are gone.

### Fixed

- [#14]: an unparseable or out-of-range quantity read as 0; now `Malformed`.
  Likewise unit prices, base quantity, percentages and VAT rates.
- [#15]: an absent BT-117 read as 0.00, so `BR-46` never fired; now `Missing`.
  Likewise every term the type-retired rules require, in both readers, and a
  whole absent group.
- A CII price-level charge was read as a BT-147 discount.
- A UBL tax scheme written `vat` moved BT-31 into BT-32.
- Non-base64 attachment content decoded into garbage.
- Values with no term (a non-VAT tax scheme, a supporting document's type code)
  were dropped without an entry; they are `Unmapped`.
- The writers wrote required elements empty without a `Derived` entry.
- `receive` reasons and `en16931 explain` name the business term.

### Changed

- Pins: CEN `validation-1.3.17` (code lists: ISO 4217 `STN` for `STD`, ICD
  0249–0251, Spanish VATEX codes, EAS 9960 added and 0219 / 0220 withdrawn),
  Peppol BIS 3.0.21-hotfix (`PEPPOL-EN16931-P0112`: 389 is German-only like
  326; 384 is allowed between two Slovak parties too), veraPDF `v1.30.3`, the
  ZUGFeRD corpus at `82e886f`. KoSIT and Peppol still build on CEN 1.3.16; the
  skew is declared.
- The single-occurrence tables read more of CEN's syntax rules: conjunctions,
  `count(…) = 1` and guarded counts (UBL 83 rule rows, was 69; CII 49, was 40);
  every counting rule they cannot express is listed with its reason. A second
  `ram:Name` in one supporting document cites CEN's corrected `CII-SR-475`;
  KoSIT raises `CII-SR-454` to fatal.
- CEN's 66 cases for the type-retired rules are judged by the reader's report
  instead of skipped; all agree. A per-element sweep (2 646 cases) checks that
  the readers report what they refuse.
- Reading costs 2–7 % more (measured), for checking every value and currency.
- The stored JSON envelope stays `"0.8"`: the model did not change.

[#14]: https://github.com/hupe1980/en16931/issues/14
[#15]: https://github.com/hupe1980/en16931/issues/15
[#17]: https://github.com/hupe1980/en16931/pull/17
[#18]: https://github.com/hupe1980/en16931/pull/18
[#19]: https://github.com/hupe1980/en16931/pull/19
[#20]: https://github.com/hupe1980/en16931/pull/20

## [0.8.0] — 2026-10-11

Everything under Removed is breaking.

`en16931-formats` gets one façade (`read`, `receive`, `write`,
`write_unchecked`, `convert`), a layered report and a ZUGFeRD / Factur-X writer;
the pinned authorities move to their current releases.

### Added

- `en16931_formats::read(&bytes)` for UBL, CII and ZUGFeRD / Factur-X PDFs
  (UTF-8, or UTF-8 / UTF-16 with a byte-order mark; other encodings refused).
- `en16931_formats::read_with(&bytes, &Limits)`: `read` under the caller's PDF
  extraction limits.
- `en16931_formats::receive(&bytes, &Policy) -> Received`: validate as declared
  and as required, and recommend `Accept`, `Reject` or `Undefined` as KoSIT's
  validator does.
- `en16931_formats::write(&proof, syntax)`, `write_unchecked(&invoice, syntax)`
  (refuses a model the target schema cannot express) and `convert(&bytes,
  syntax, Loss)` (refuses any loss unless `Loss::Allow`).
- A layered report, `en16931_formats::report::Report` (container, syntax,
  schema, semantic), and typed `report::Entry { kind, path, term, value, rule,
  message, hint }` for everything a reader, the container or a writer reports.
- Duplicate detection: the readers read the first occurrence of every element
  the schema or a CEN syntax rule allows once, and report each further one as
  `Duplicate` (or `Repeated` where CEN's rule is a warning). Generated tables
  `ubl::once` and `cii::once`; `cii::KOSIT_RAISED` names the two CII rules
  KoSIT raises to error under XRechnung.
- `zugferd::embed(pdf_a3, &proof, &EmbedOptions)`: embeds a validated
  EN 16931 or XRechnung invoice into a PDF/A-3 file as one incremental update,
  reads the result back, and refuses with a typed `EmbedError`.
- `zugferd::Limits`: 64 MiB per stream, 128 MiB per call and 10 000 objects per
  walk by default. New `zugferd::Error` variants `LimitExceeded`,
  `EmbeddedFilesTree` and `Undecodable`.
- `en16931::profiles::classify(bt24) -> Declaration` (`Known`, `Unknown`,
  `WrongProcess`), and `profiles::ZUGFERD`: `ZUGFERD_MINIMUM`,
  `ZUGFERD_BASIC_WL`, `ZUGFERD_BASIC` and `ZUGFERD_EXTENDED`.
  `Profile::is_en16931_invoice` and `Profile::left_out`.
- `FromStr` for `&'static Profile` (slug, display name, alias or BT-24, over
  `profiles::ALL` and `profiles::ZUGFERD`) and for `Severity`. `Check::relevel(rule, Severity)`, recorded on the report.
- `en16931-report/4`: the interchange report carries `layers`, `identity`,
  `declaration`, `recommendation`, `reasons`, `required`, `relevelled`,
  `leftOut` and `source`. Filled by `Received::to_interchange()`,
  `en16931_formats::report::Report::to_interchange()` and
  `en16931_formats::Read::report()`; `en16931::report::Report::unchecked()`.
  SVRL renders every layer.
- Constructors: `PostalAddress::new`, `Party::new` with `with_vat_identifier`,
  `with_electronic_address` and `with_contact`, `Contact::new`,
  `PaymentInstructions::sepa_credit_transfer` and `sepa_direct_debit`.
- `en16931::examples`: `annex_a()`, the eight worked examples of EN 16931-1
  Annex A, and `for_profile(&profile)`, a valid invoice for each profile in
  `profiles::ALL`.
- `PaymentTerms` and `EarlyPaymentDiscount` render BT-20 with XRechnung's
  `#SKONTO#` lines (`PaymentTermsError` names BT-20).
- CLI: `en16931 embed`; `validate --relevel RULE=LEVEL`; the three PDF limits
  as flags on `validate` and `extract`.
- `ProveError::Relevelled` (the enum is `#[non_exhaustive]`): a re-levelled
  check never yields a proof.
- `en16931_formats::Syntax` and `en16931_formats::Error` are
  `#[non_exhaustive]`; their variants depend on the enabled features.
- `#![forbid(unsafe_code)]` in `en16931-formats` and `en16931-cli`.
- For contributors: cargo-fuzz targets (`just fuzz`), local mutation testing
  (`just mutants-diff`, `just mutants`), a veraPDF PDF/A-3b gate for
  `embed`, and an OASIS UBL 2.1 schema gate beside the CII D16B one.

### Changed

- **Breaking:** the pinned authorities move to their current releases: KoSIT
  XRechnung Schematron `v2.6.0` (was `v2.5.0`), validator configuration
  `v2026-08-31` (was `v2026-01-31`), Peppol BIS Billing 3.0.21 at commit
  `806866bd` (was 3.0.20). CEN stays at `validation-1.3.16`.
- **Breaking:** with them, `BR-TMP-2` is fatal under every XRechnung profile
  (was a warning); 17 `PEPPOL-COMMON-*` identifier rules run under Peppol
  (290 checks, was 273; 334 rules registered, was 317); `PEPPOL-EN16931-R007`
  accepts exactly 3.0.21's four BT-23 values, `R004` rejects a BT-24 containing
  `::`, and `CL008` holds 83 EAS schemes (was 94).
- **Breaking:** BT-24 is classified exactly: an XRechnung identifier with an
  unknown suffix is `Unknown`, as it is for KoSIT.
- **Breaking:** rule ids no longer map `BR-IG-*` to `BR-AF-*` or `BR-IP-*` to
  `BR-AG-*` (in `explain`, `Check::without`, overrides and the CLI). Use the ids
  the reports print.
- **Breaking:** `Identifier::eas` checks the value where the scheme's format is
  checkable (the GLN, `0088`).
- **Breaking:** `Date` converts from `chrono::NaiveDate` by `TryFrom` (was
  `From`), refusing a year outside `0000..=9999` as `time::Date` does.
- **Breaking:** `Profile` has two new fields, `aliases` and `core`.
- **Breaking:** `validation::profile::Rejected` is a struct with `invoice()`,
  `report()` and `into_parts()`, displayed as its report; it and
  `ValidationReport` implement `std::error::Error`, so `Validated::new(invoice)?`
  and `report.into_result()?` convert into `Box<dyn Error>`.
- **Breaking:** `en16931::report::Report` has nine new public fields
  (`relevelled`, `left_out`, `source`, `identity`, `declaration`,
  `recommendation`, `reasons`, `layers`, `required`); `SCHEMA` is
  `en16931-report/4` (was `/3`).
- **Breaking:** `svrl::to_svrl` takes the interchange `&report::Report`: use
  `to_svrl(&Report::of(&report))`.
- **Breaking:** `Invoice` JSON is a versioned envelope, `{"en16931": "0.8",
  "invoice": {…}}`; the bare 0.7 body is refused. Omitted list fields read as
  empty.
- **Breaking:** BT-8 read from CII is held as the UNTDID 2005 code (`5`, `29`,
  `72` become `3`, `35`, `432`), and the CII writer writes CII's code. A lawful
  CII invoice no longer fails `BR-CL-06` (#1).
- **Breaking:** the `billing` feature requires `billing` 0.16; the adapter is
  `billing_adapter::from_billing(&Document, header) -> Result<Invoice,
  SeamError>`.
- **Breaking:** `zugferd::extract` and `zugferd::embedded_files` take
  `&Limits`. `Extracted::xml` is `Vec<u8>`; `zugferd::Error::Pdf` carries a
  message and `Error::Encoding { found }` replaces `FromUtf8Error`. A corrupt
  stream is now `Undecodable` instead of truncated or still-encoded bytes.
- **Breaking:** no `roxmltree` or `lopdf` type in the public API;
  `Error::Xml { message, line, column }`.
- **Breaking (CLI):** `validate` checks each document as its BT-24 declares
  it; `--require <profile>` adds a second report. Exit `0` accept, `1` reject
  or undefined (including bytes that are not an invoice, hostile documents and
  PDFs over a limit, which were `2`), `2` only for an unreadable file or a
  misused command. `--format json` is an array of `en16931-report/4` reports;
  `--format svrl` renders every layer.
- **Breaking (CLI):** `convert` refuses a lossy conversion unless
  `--allow-loss`, and writes every entry to stderr by its kind.
  `inspect --format json` is `en16931-report/4` with no rules run.
- An element's text includes the text around comments, and a whitespace-only
  element is an absent term in both readers.
- The CII element order is read from CEN's D16B schema; the UBL order table is
  derived from 325 UBL instances (was 319).
- `write_unchecked` writes the extension groups the invoice's declared profile
  defines.
- The CII reader reports a BT-7 written as `udt:DateTimeString` as a schema
  entry, and still reads it.
- The `zugferd` feature adds the optional dependency `flate2`.
- `rust_decimal` 1.43; `chacha20` 0.10.2. `just audit` ignores no advisory.
- For contributors: `just spec` is `just references`; the reference corpus
  location is `EN16931_REFERENCE` in `.cargo/config.toml`. `cargo xtask fetch`
  pins by tag or commit and also fetches the ZUGFeRD corpus and the OASIS UBL
  2.1 schemas (needs `curl` and `unzip`). `cargo xtask watch` reports every
  pin behind its source; a weekly workflow keeps one issue per moved source.

### Removed

Each with its replacement:

- `profiles::lookup(name)` → `name.parse::<&Profile>()`.
- `profiles::for_specification_id`, `xrechnung::detect`, `xrechnung::Flavour`
  and their re-exports `en16931_formats::{detect, Flavour}` →
  `profiles::classify`.
- `InvoiceBuilder::coded_note` → `InvoiceBuilder::note`, which takes
  `impl Into<InvoiceNote>`. `Identifier::eas_checked` → `Identifier::eas`.
- `ubl::from_str`, `cii::from_str`, `ubl::Reader`, `cii::Reader`, `ubl::Read`,
  `cii::Read`, `ubl::Error`, `cii::Error`, `sniff` → `read`, `Read`, `Error`.
- `ubl::to_string`, `cii::to_string`, `ubl::write`, `cii::write`,
  `ubl::Written`, `cii::Written` → `write_unchecked`, `Written`.
- `ubl::write_validated`, `cii::write_validated` → `write(&proof, syntax)`.
- `ubl::to_string_for`, `cii::to_string_for`, `ubl::write_for`,
  `cii::write_for`, `NotValid` → `Validated::<P>::new` and `write`, or
  `Check::new(profile).run`.
- `ubl::MAX_DEPTH`, `cii::MAX_DEPTH` → `MAX_DEPTH`.
- The modules `ubl::read`, `ubl::write`, `cii::read` and `cii::write` are
  private → `read`, `write`, `write_unchecked`.
- `zugferd::Extracted::{invoice, syntax_findings}` → `read(&pdf)`.
- `Read::unmapped`, `Read::malformed`, `Written::dropped` → the typed
  `entries`.
- `billing_adapter::FromBilling`, `UnitResolver`, `ConversionError` →
  `from_billing`, `SeamError`.
- CLI `--profile` / `-p` on `validate` and `convert` → `--require` / `-r`;
  `--profile auto` is gone (each document is checked as its BT-24 declares);
  the JSON wrapper
  `{schema, valid, documents}` → an array of `en16931-report/4` reports.
- Types that served only a removed item go with it.

### Fixed

- `zugferd::extract` reads the XMP by namespace: the ZUGFeRD / Factur-X fields
  only from their schemas, `pdfaid:` only from PDF/A's. A malformed packet reads
  as `Divergence::NoXmp`.
- `InvoiceAmount::parse` accepts the rendering of `InvoiceAmount::MIN`.
- The UBL reader reports an amount, decimal or date it cannot hold as
  `Malformed` instead of dropping it silently.
- The writers report characters XML cannot represent as `Dropped`, and write
  a carriage return (and a tab or line feed in an attribute) as a reference.
- BT-110 with a blank or padded `@currencyID` is read as BT-110; a UBL VAT
  total in a third currency, or a further one in a currency already read, is
  reported as `Unmapped`.
- The UBL writer derives BT-110 from BT-117 (reported as `Derived`) when BG-23
  is present without it, as the UBL schema requires, and reports instead of
  panicking when that sum overflows.
- A CII invoice with two `ram:SpecifiedTradePaymentTerms` is invalid under
  XRechnung (`CII-SR-452`/`453` at error, as KoSIT configures); a second,
  different BT-8 in CII is a `Duplicate` citing `CII-SR-462`.
- The CII writer writes BT-7 once (`CII-SR-461`) and follows the D16B element
  order on every parent.
- The UBL writer writes one buyer identifier (`UBL-SR-16`) and reports the
  rest, gives a sub-invoice line its own VAT category, and keeps BT-8 on an
  invoice without an invoicing period.
- `BR-DE-17` and `BR-DE-21` fire on an absent BT-3 / BT-24.

### Security

- `zugferd::extract` (and everything built on it: `read`, `receive`, `embed` and
  the CLI) is bounded by `Limits`. A 572-byte PDF whose embedded-files tree lists
  itself no longer hangs it: each object is visited once and cycles are refused.
  Nothing is inflated until the invoice is chosen by name, and then only the
  invoice and the XMP, each cut off at the limit; object streams are measured
  before the PDF parser inflates them. A 522 KB PDF can no longer make it
  allocate over 1 GB.
- An 840-byte PDF no longer aborts the process: a cross-reference stream's
  `/W`, `/Size` and `/Index` are checked before the PDF parser allocates for
  them, and an impossible one is refused as `zugferd::Error::Pdf`.
- Input size and parse time remain the caller's to bound.

## [0.7.3] — 2026-10-10

A ZUGFeRD EXTENDED release: the CII reader now keeps the logistics service
charge that EXTENDED counts in its totals, so four correct invoices in the
ZUGFeRD corpus validate and convert to valid UBL.

### Fixed

- **The CII reader lost EXTENDED's logistics service charge.** ZUGFeRD /
  Factur-X EXTENDED may put a header-level `ram:SpecifiedLogisticsServiceCharge`
  (freight, packing) in `ApplicableHeaderTradeSettlement`. FeRD's
  `BR-FXEXT-CO-12` counts it in BT-108, and its VAT rules count it in BT-116.
  The reader listed it as unmapped and kept the totals, so the model had a
  charge total with no charge behind it. Validation failed `BR-CO-12` and
  `BR-S-08` on four correct invoices in the ZUGFeRD corpus, and a conversion
  to UBL wrote an invoice that was itself invalid. Under an extension
  (`#conformant#` in BT-24), the charge is now read as a document-level charge
  (BG-21): amount, VAT category and rate, and the description as the reason.

  A core document keeps the old behaviour. CEN's CII rules only warn about
  the element (`CII-SR-396`) and do not count it in `BR-CO-12`, so mapping it
  there would accept a document CEN rejects. The line-level element
  (`CII-SR-195`) is unchanged.

## [0.7.2] — 2026-10-10

A ZUGFeRD extraction release: 86 of the 151 PDFs in the public ZUGFeRD corpus
could not be read, because file names were decoded as UTF-8 and indirect
references were not followed.

### Fixed

- **`zugferd::extract` could not read 86 of the 151 PDFs in the public
  ZUGFeRD corpus**, 78 of them valid samples. Two causes:

  - **File names were read as UTF-8.** PDF text strings are UTF-16BE behind a
    `FE FF` mark, or PDFDocEncoding. `/UF` is normally the former, so
    `factur-x.xml` came out as `"\u{FFFD}\u{FFFD}\0f\0a…"`, matched nothing,
    and the usable `/F` was never tried. The name-tree keys behind the
    `NotInEmbeddedFiles` check were read the same way. (67 files.)
  - **Indirect objects were not followed.** `/AF 21 0 R`, an `/EF` or `/UF`
    behind a reference, and a name tree whose `/Names` or `/Kids` is a
    reference are all lawful. Each was read as absent, so the invoice was
    not found (19 files) or was reported as `NotAssociated` (20 more).

  Names are now decoded strictly. A `/UF` that does not decode falls back to
  `/F`. A name with a byte PDFDocEncoding leaves undefined does not decode at
  all, rather than losing that byte and matching an invoice file name it is
  not. `lopdf::decode_text_string` alone would have padded an odd UTF-16
  length, kept a UTF-8 byte-order mark, and dropped undefined bytes. Over the
  corpus, the failures go from 88 to 2: one PDF with no invoice in it, and one
  that deliberately uses the wrong file name.

## [0.7.1] — 2026-10-08

A schema-conformance release for CII: three ways the writer produced documents
the D16B XSD rejects, each found because nothing here checked written CII
against it.

### Fixed

- **Every CII document with a preceding invoice date (BT-26) failed the
  schema.** The writer wrapped all dates in `udt:DateTimeString`, but D16B types
  `ram:InvoiceReferencedDocument/ram:FormattedIssueDateTime` as
  `qdt:FormattedDateTimeType`, whose child is `qdt:DateTimeString`. That hit
  nearly every credit note (BT-25 with BT-26), in the EN 16931 / Factur-X and
  the XRechnung CII profile alike: KoSIT rejected them at the schema step with
  `cvc-complex-type.2.4.a`. BT-26 is written with the `qdt:` prefix now, and the
  reader, which matches on local names, needs no change.

  It got through because nothing here checks written CII against the XSD: the
  model validator sees the semantic model, and the round-trip tests read the
  document back by local name, so a wrong namespace survives both.
  `the_preceding_invoice_date_is_a_qualified_date` pins the element.

- **Every CII document with a VAT point date (BT-7) failed the schema too.**
  D16B types `ram:TaxPointDate` as `udt:DateType`, whose child is
  `udt:DateString`; the writer put a `udt:DateTimeString` there, which KoSIT
  rejects with `cvc-complex-type.2.4.a`. BT-7 is written as `udt:DateString`
  now. It is the only CII date of that type — every other one is a
  `udt:DateTimeType` and was right. The reader, which matched only
  `DateTimeString`, would have silently dropped a conformant BT-7 from anyone
  else's document; it now accepts either child, so documents written by 0.7.0
  still read. `the_vat_point_date_is_a_date_string` and
  `the_vat_point_date_survives_both_cii_forms` pin both sides.

- **A CII document with more than one preceding invoice (BG-3) failed the
  schema.** The model allows any number, but D16B allows a single
  `ram:InvoiceReferencedDocument`, and the writer emitted one per reference.
  The first is written now and the rest are reported in `Written::dropped`
  (and by `en16931 convert`), the same way other terms CII cannot carry are.
  UBL still carries them all. Found by converting every UBL sample under
  `spec/` to CII and checking the output against the D16B XSD; all 42 now
  pass.

## [0.7.0] — 2026-09-04

An audit release: one reachable panic, one measurement that never reached the
reader, one divergence from the German reference validator that nothing was
watching, and a writer that was two orders of magnitude slower than it looked.

**Breaking:** `Finding`'s and `ValidationReport`'s `Display` now carry severity.
Anything matching on that text needs updating; nothing else changed shape.

### Fixed

- **`en16931 explain 'BR-Ié'` aborted the process.** Rule-id matching compares
  canonically without allocating, and to test for the renamed `BR-IG-*` /
  `BR-IP-*` families it sliced the prefix at a byte index. Only one side of that
  comparison is a rule id — the other is **whatever a user typed**, at `explain`,
  at `--without`, or through `ValidationReport::has` — and slicing a `&str` at a
  byte index inside a character panics. So a rule name with an accent in it
  killed the process where the answer is "no rule by that name", in a crate
  whose stated invariant is that validation does not panic.

  The prefix is matched on bytes now, which cannot panic and also proves the
  slice after it is sound: every byte of the prefix is ASCII, so matching all of
  them means the next index begins a character.

  Two gaps let it through, and both are closed. Every string strategy in
  `tests/robustness.rs` generated `[A-Za-z0-9 ]`, so "validate never panics"
  meant "never panics on ASCII" — on a crate whose business is invoices between
  German, French and Spanish companies; they now generate multi-byte characters
  at every width, combining marks, a right-to-left mark, an astral-plane
  character and control characters. And the **query surface had no property at
  all**: `a_rule_query_is_user_input_and_never_panics` now drives `explain`,
  `explain_restriction`, `lookup`, `has` and `Check::without` with arbitrary
  strings, and it fails on the old code — finding it unaided, with an
  astral-plane character rather than the accent that first showed it.

- **A Bulgarian-lev XRechnung is rejected here and accepted by KoSIT.** Not
  fixed — *found, decided and asserted*, which is the honest outcome. A profile's
  authority is not always CEN: KoSIT's pinned `v2026-01-31` configuration
  declares in its own changelog that it was built against **CEN 1.3.15**, while
  this workspace derives CEN's rules from **1.3.16**. Between the two, CEN
  removed `BGN` and `ANG` from ISO 4217 (Bulgaria adopted the euro; `ANG` became
  `XCG`), added `XCG`, moved document type codes `502` and `503` from the
  invoice list to the credit-note list in `BR-CL-01`, and added ISO 6523 ICD
  `0245`–`0248`.

  So the German profiles run code lists Germany's reference validator does not,
  and the direction of the error is the bad one: a false positive on a document
  that would have been accepted. Following CEN's newest release stays — it is
  the defensible choice for a crate whose conformance suite runs CEN's own
  1.3.16 test files, and downgrading would make the core profile stale to fix
  four code values in a national one. What changed is that the skew can no
  longer be held by accident: `tests/artefact_pin.rs` reads the CEN version out
  of KoSIT's changelog and fails when it is not the release the crate has been
  told about, a second test pins the three affected currency codes directly, and
  the declaration **deletes itself** the day KoSIT catches up, because the test
  asserts the two differ.

### Added

- **`VatCategory::can_share_document` and `en16931 categories` — the pre-flight
  that needs no document.** Two of the ten VAT categories are exclusive, and
  they are the only rules in EN 16931 that a set of category codes decides on
  its own: no amounts, no lines, no parties. So the question is answerable while
  a biller is still deciding what to put on the invoice, rather than after
  assembling one they then throw away.

  ```console
  $ en16931 categories S O
    S   standard rate
    O   services outside the scope of VAT

  REFUSED: VAT categories O and S cannot share one document (BR-O-11, BR-O-12,
  BR-O-13, BR-O-14) — "Not subject to VAT" is exclusive: an invoice carrying it
  may carry nothing else. Bill the out-of-scope items as their own document
  ```

  The case that forced it is German municipal billing. A *hoheitliche
  Abwassergebühr* is `O`, drinking water is `S`, and `BR-O-11` … `BR-O-14`
  forbid `O` from sharing a document with anything — so the combined invoice
  **over 90 % of municipalities issue has no valid EN 16931 rendering**. That is
  the standard's decision and no implementation can change it; what one owes is
  a refusal naming the reason *before* the work, and a clause the biller can
  quote back.

  **It agrees with the validator**, which is the only property that makes a
  pre-flight worth having: a sweep over **all 1 024 subsets** of the ten
  categories asserts it refuses exactly when the exclusivity rules report. That
  sweep earned its keep on its first run — the refusal originally claimed all
  four `BR-O-*` rules would fire, and `BR-O-13` and `BR-O-14` govern *allowances*
  and *charges*, which a set of category codes cannot know about. The family is
  the clause; which member reports depends on where the other category appears.

  `VatCategory::name()` comes with it, because `O` is not "other" and only the
  name shows that. Exit codes match `validate`: `0` may share, `1` may not, `2`
  not a category.

### Performance

- **Writing a document was two orders of magnitude slower than reading one, and
  nothing said so.** `en16931-formats` had no benchmark — the model crate has
  one because its README makes a speed claim, and this crate made none, which
  turned out to be worse: an absent number cannot be wrong and cannot be relied
  on either.

  The first run: **3.96 ms** to write a five-line UBL invoice against **22 µs**
  to read the same document, and **424 ms** for a thousand lines. Isolating it
  by stubbing the check out rather than by reading the code, `forbidden_path`
  was **97 %** of write time — a linear scan of all 1 548 UBL prohibitions,
  calling a matcher that built two `String`s per entry, **once per element
  emitted**. A thousand-line invoice emits around 20 000 elements.

  This is the defect 0.6.0's rule-id comparison had, in the other crate: a small
  helper on a hot path that nobody measured because there was nothing to measure
  it with.

  Fixed in two steps, measured after each. The matcher compares in place instead
  of building the needle (1.7–3.4×, and not enough, which is what said the
  problem was elsewhere); then the tables are **indexed** by the last segment of
  each relative path — a prohibition can only match a path whose final element
  name is its own, and the largest of 275 buckets holds 42 of the 1 548 entries.

  | | Before | After | |
  |---|---|---|---|
  | `write/ubl/5` | 3.96 ms | **67 µs** | 59× |
  | `write/cii/5` | 2.42 ms | **66 µs** | 37× |
  | `write/ubl/1000` | 424 ms | **21 ms** | 20× |
  | `write/cii/1000` | 409 ms | **10 ms** | 41× |
  | `convert/ubl-to-cii` | 2.40 ms | **158 µs** | 15× |

  Built once through `OnceLock`, so no dependency is added to a crate whose
  graph size is one of its claims, and the generated tables are untouched.

  **The prohibitions are what make "the writer cannot emit a forbidden element"
  a property**, so the old scan is kept as a reference implementation and
  `the_index_agrees_with_a_full_scan` compares the two over every path the
  tables describe — including where two prohibitions match one path and the
  reported id must not depend on how a hash bucket filled. Keying the index
  wrongly makes it fail.

### Added — testing

- **`reader_robustness`: the readers, over documents somebody else's tooling
  mangled.** The 486 published documents this crate is measured against are all
  *well-formed by construction* — the authorities publish invalid **documents**,
  not broken **files** — so a truncated stream, a duplicated element or a value
  no producer would emit was in no corpus and every one of them arrives from a
  real counterparty.

  The suite mutates this crate's own fixture in both syntaxes and presses on
  through validate, write and read-back. Its shape was **decided by
  measurement**: a slicing bug deliberately reintroduced into the date reader
  survived the random mutation properties entirely, and dies in about a second
  under a dense deterministic sweep that replaces **every** value in the
  document with each of sixteen adversarial strings. A complete invoice has
  around a hundred value nodes, so random targeting reaches any given converter
  a few per cent of the time; the dense sweep reaches all of them, and is
  faster.

  Two figures are asserted, because a fuzz suite passing for the wrong reason
  looks exactly like one that passes: how many mutations **reach** the reader
  (unweighted, four in five died at the parser — duplicating an *open tag*
  rather than a whole element was most of it), and whether the reader
  **recorded** what it refused, which is the contract `unmapped` and `malformed`
  exist to keep.

### Changed

- **The CII writer said "yet" about a group it will never write.** BG-DEX-01 and
  BG-DEX-09 were dropped with one shared note — *"the CII binding does not write
  the XRechnung Extension groups **yet**; use UBL, where it does"* — and they
  are not the same case. `BR-DEX-15` asserts `not(exists(//ram:ParentLineID))`
  and says why in words: *"XRechnung does not support this."* Omitting sub
  invoice lines from CII is **conformance**, not an unfinished feature, and a
  reader of that note goes looking for a flag to enable.

  The notes are separate now and BG-DEX-01's names its rule. BG-DEX-09 is the
  genuinely unfinished one — KoSIT ships a CII Extension scenario and no rule
  forbids it. A test pins both, and pins the contrast that makes the advice
  real: `UBL-CR-646` forbids the same group in a **core** UBL document, and the
  Extension profile permits it.

- **`billing` 0.15.** No signature changed, so this is a version bump — but
  `maximum_charge` is new and it crosses this seam, so the seam is now tested.
  A cap settles as a **credit invoice line**, and a credit line is where
  EN 16931's sign conventions bite from both directions: `BR-27` forbids a
  negative BT-146, and `PEPPOL-EN16931-R120` requires `BT-131 = BT-129 × BT-146`,
  so the negative can go neither on the price nor nowhere. It goes on the
  **quantity** — BT-129 = −1, BT-146 = +140, BT-131 = −140 — and both rules
  hold. Two tests pin it, because either crate could change its sign convention
  without the other's fixtures noticing, and the failure would be a document a
  counterparty rejects for a rule neither repository runs alone.

- **Every finding now leads with its severity, and the header counts them.**
  Breaking: `Finding`'s `Display` gains a leading padded severity, and
  `ValidationReport`'s header gains ` (1 fatal, 2 information)` when more than
  one severity is present.

  The crate compares **121 published severities** against KoSIT's own
  Schematrons on every run — the work that release 0.6.0 was largely about — and
  then discarded every one of them at the only place a person reads the result.
  Three findings, one fatal and two that the authority publishes as
  *information*, printed as three indistinguishable lines under the word
  `INVALID`. The honest reading of that page is "fix all three", two of which
  Germany never objected to, which is the same defect as reporting a warning as
  fatal arriving from the other end.

  ```text
  XRechnung 3.0 Extension validation (…) — 296 rule(s) checked, 3 finding(s) (1 fatal, 2 information), INVALID
    fatal        [BR-DEX-04] BG-7 — Any scheme identifier in cac:PartyIdentification MUST be …
    information  [BR-DE-TMP-32] BT-72 — Eine Rechnung sollte zur Angabe des Liefer-/…
    information  [BR-CL-10] BG-7 — Any identifier identification scheme identifier MUST be …
  ```

  The documentation sample that shows the same document under XRechnung and
  under the core model used to print two byte-identical lines; it now differs in
  one word, `warning` against `fatal`, which was the entire point the sample was
  making.

- `ValidationReport::absorb` sorts through `sort_findings` rather than through a
  second copy of its comparator. The stable order is a documented property that
  CI diffs are compared against, and two transcriptions of one ordering is the
  shape of a difference nobody notices.

### Documentation

- **486 and 487 are both right**, and the two appeared a page apart with nothing
  saying so — which reads as a typo, and invites a reader to "correct" one. The
  tree holds 320 UBL and 167 CII files; the reader rejects one UBL file as not
  well-formed, correctly, because it is a deliberately malformed instance. The
  round-trip, fidelity and cross-syntax suites run over the **486 that parse**;
  the depth guard scans all **487 files**.
- The `:2026` transition is stated with its measured shape rather than as a
  general intention: EN 16931-1:2026 was published in **May 2026** with **216
  business terms in 39 groups**, up from 164 in 32, with nothing removed —
  including structured payment terms for cash discount and late-payment
  interest, and a delivery date mandatory on every invoice. **ZUGFeRD 2.5**
  shipped on 10 June 2026 implementing it; **XRechnung 4.0 had not shipped** as
  of September 2026, so there is still nothing to implement against.

## [0.6.0] — 2026-08-25

A correctness release, and every fix in it belongs to one of two families.

**Stricter than the authorities it implements** — rejecting documents everyone
else accepts, which stops invoices nobody else would have stopped: five KoSIT
checks reported as fatal that Germany publishes as warnings, `BR-CO-17` on a
0.5 % VAT rate, and a UBL date carrying the time zone `xs:date` allows.

**Silently wrong about what a document says** — the worse family, because there
is nothing to notice: a charge written `1` read as an allowance, a price-level
charge read as a discount, a ZUGFeRD metadata check that was dead for the
commonest profile, and a catalogue reporting one profile's severity for
another's rule.

None of it was reachable by the existing suites, which is its own finding. The
conformance suites measure whether a rule *fires*, not what firing means; the
round-trip suites read what this crate writes, and this crate never wrote `1`
for a boolean or an offset on a date. Four new tests close those gaps against
the artefacts rather than against our own output.

### Fixed

- **Five XRechnung checks ran as fatal that KoSIT publishes as warnings.**
  Severity has two sources and only one was being read. `scenarios.xml`'s
  `<customLevel>` re-levels *CEN's* rules and was checked against; KoSIT's own
  rules carry their severity in the Schematron's `flag` attribute, and nothing
  compared that. So `BR-DE-26` (a corrected invoice *should* cite the original),
  `BR-DE-27` / `BR-DE-28` (a telephone number with two digits, an address that
  is not quite one) and the `BR-DE-17` / `BR-DE-21` scoping restrictions all
  rejected invoices the German reference validator merely warns about. The
  conformance suite could not see it: it measures whether a rule *fires*, not
  what firing means. `every_kosit_check_runs_at_the_severity_kosit_publishes`
  now compares all **121** severities the three XRechnung profiles run against
  both of KoSIT's Schematrons.

- **`BR-CO-17` rejected a VAT rate of exactly 0.5 %.** The artefacts pick the
  zero-rate branch on `round(Percent) = 0`, and that `round` is **XPath's** —
  ties go towards +∞, so `round(0.5)` is `1`. This crate used
  `Decimal::round`, which is banker's rounding, so `round(0.5)` was `0`: the
  rule took the zero-rate branch, demanded a tax amount of nothing, and failed
  a correct invoice. Spain's *recargo de equivalencia* on reduced-rate goods is
  0.5 %, so the rate is ordinary rather than exotic. XPath's `fn:round` is now
  implemented as `floor(x + 0.5)` — its definition, which no
  `rust_decimal::RoundingStrategy` reproduces — and shared by `BR-CO-17` and
  the `-08` / `-09` rows of all nine category tables, along with the ±1.00
  tolerance that had been declared twice.

- **A charge written as `1` was read as an allowance.** `cbc:ChargeIndicator`
  and CII's `udt:Indicator` are `xs:boolean`, whose lexical space is
  `{true, false, 1, 0}`; the UBL reader knew only the two words. A schema-valid
  `<cbc:ChargeIndicator>1</cbc:ChargeIndicator>` therefore read as *false*, and
  this is the one element that decides whether an amount is **added to or
  subtracted from** the invoice — so a handling fee arrived as a discount, the
  same money on the other side of the total, with nothing in the reader's
  output to say so. `en16931 convert` then wrote the inversion into the target
  syntax. Both readers now accept all four forms, and an indicator that is not
  a boolean at all is recorded in `malformed` rather than folded into
  "allowance": there is no safe default, so the answer is to say the document
  could not be read.

- **A price-level *charge* was read as a BT-147 discount.** UBL hides BG-29
  inside `cac:Price/cac:AllowanceCharge`, and EN 16931 gives that group only a
  discount — `PEPPOL-EN16931-R044` forbids a charge there outright. The reader
  ignored the indicator entirely and mapped the amount, so a price *increase*
  was filed as a *reduction*, under the core profile where no rule objects. It
  is now reported in `malformed` and not mapped: the model has no term for it,
  and inventing one from the wrong sign is worse than saying so.

- **A UBL date carrying the time zone `xs:date` allows lost its business term.**
  `<cbc:IssueDate>2026-07-31+02:00</cbc:IssueDate>` is schema-valid, no
  Schematron rule objects to it, and Java's `XMLGregorianCalendar` — which a
  great many UBL producers are built on — writes the offset by default. The
  reader refused the value, so BT-2 came back absent and `BR-03` fired on an
  invoice that states its issue date perfectly well. The zone is now dropped
  rather than applied (`2026-07-31+02:00` **is** the day 2026-07-31), because
  EN 16931-1 §6.5.9 has no term for one. A date that is merely wrong still
  fails and is still reported in `malformed`.

- **`zugferd::Profile::parse("EN 16931")` answered `Unknown`** — the exact
  string a conforming PDF's `fx:ConformanceLevel` carries, and the one
  `Profile::as_str` produces. A URN cannot contain a space and the XMP writes
  one, and the parser only knew the URN spelling. The consequence was worse
  than the lookup: `extract`'s profile-mismatch check compares XMP against
  BT-24 *through* `parse`, so it was silently dead for the commonest ZUGFeRD
  profile — a PDF whose metadata claimed EN 16931 over a MINIMUM payload was
  reported as agreeing with itself. Comparison is now on letters and digits
  only, `COMFORT` (ZUGFeRD 1.0's name for the same profile) resolves, and
  `every_profile_name_parses_back_to_its_profile` pins the round trip that was
  missing. The test that claimed to cover this put a URN in the XMP, where no
  producer writes one, and so asserted nothing; it now uses the real spelling.

- **A `/Filespec` was named by its `/Desc`** when it carried no `/F` or `/UF`.
  `/Desc` is a human-readable description, not a name, and falling back to it
  meant an attachment *described* as `factur-x.xml` was extracted as the
  invoice however it was actually named — name confusion in the one place where
  the name decides which bytes a receiver treats as the document.

- **`Profile::severity_of` answered with another profile's rule.** An id can
  name two rules: `PEPPOL-EN16931-R120` is Peppol's, *fatal*, and it is also
  XRechnung's, which KoSIT's build rewrites to *warning* on the way in. The
  method went through the global registry and returned whichever instance it
  met first, so `PEPPOL_BIS_3.severity_of("PEPPOL-EN16931-R120")` answered
  *warning* — the German instance, for a Peppol document, in the one method
  whose entire job is to say what a *particular* profile does about a rule.
  Validation was never wrong (it reads the rule it holds), but
  `en16931 rules --profile peppol` printed `warning` beside a rule Peppol
  rejects on, and the catalogue is what a person consults instead of reading
  the Schematron. It now looks in the profile's own `extra_rules` first, then
  the core set, and never elsewhere. `en16931 explain` says
  `[varies by profile]` where instances differ and annotates every profile's
  severity, rather than stating one authority's answer as if it were the
  answer. A new test compares all 46 Peppol severities against OpenPeppol's
  Schematron and reads the R120 rewrite out of `peppol-into-xr.xsl`.

- **`Profile::severity_of` answered `None` for restrictions.** Twelve German
  narrowings are checks XRechnung runs on every document, and every caller that
  pairs `severity_of` with `check_ids` — `en16931 explain`'s "run by" line among
  them — dropped all twelve.

- **`en16931 explain <restriction>` did not say what a restriction costs.** It
  printed the narrowing and stopped, so *"why did `BR-DE-17` not reject my
  invoice?"* had no answer — and the answer is that KoSIT publishes it at
  warning. Restrictions now carry the same `run by:` line rules do.

- **`en16931 profiles` printed one column out of true.** The `verified against`
  block hard-coded a width of 44 and the longest repository name is 45. Widths
  are measured now, so the next authority to rename a repository does not break
  the table.

### Added

- **BG-3 crosses the `billing` seam** — `billing` 0.14 models
  `DocumentMeta::preceding`, and `reverse` fills it in from the document being
  reversed, so a credit note arrives already knowing which invoice it credits.
  The number used to live in `meta.labels`, which the adapter deliberately does
  not map, so a caller had to copy it back by hand; a credit note that does not
  say what it credits is an unexplained payment. `BR-55` is satisfied by the
  *type* — BT-25 is not an `Option` upstream and its constructor refuses a blank
  string — so nothing is checked here. BT-26 is parsed like every other date
  rather than carried as text.

- **Every profile carries a `slug`** — `xrechnung`, `xrechnung-cvd`, `peppol` —
  and `--profile` takes it. The only spelling that worked was
  `--profile "XRechnung 3.0"`: a selector every shell needs quoted, and one
  every person gets wrong once. `profiles::lookup` accepts slug, display name
  or BT-24, and `en16931 profiles` prints the first two side by side.
  `--profile` also has a short form, `-p`, on `validate`, `convert` and `rules`.

- **Four structural checks on inbound hybrid PDFs.** Getting the invoice out is
  the easy half; a ZUGFeRD file can be wrong in ways that nothing complains
  about, and the failure arrives at the counterparty weeks later with no error
  to search for. `extract` now also reports `NotAssociated` (the invoice is not
  in the catalogue's `/AF` array — the commonest defect, because every PDF
  library can *attach* a file and fewer can *associate* one),
  `NotInEmbeddedFiles`, `NoRelationship` and `NotPdfA3`. None stops extraction;
  the payload still comes back verbatim. `en16931 inspect invoice.pdf` prints
  them, and `Xmp` now carries `pdfa_part` and `pdfa_conformance`.

- **XMP properties are read in both RDF shapes.** A simple property may be an
  element or an attribute, and the Factur-X reference implementation writes
  `fx:*` as elements while most producers write the PDF/A identification as
  attributes. Reading one shape means reading only some producers' files.

- **KoSIT's CII Schematron is now measured too.** The coverage suite read one
  of KoSIT's two files, so `BR-TMP-3` and `BR-DEX-15` — which exist only in the
  CII one — were never counted: "55 / 55" was 55 of 57. Both are checks on the
  *shape of a CII document* that a syntax-independent model cannot express, and
  they are now out of scope by decision, named with their reasons in
  `CII_ONLY_SYNTAX_RULES`, rather than by oversight.

### Changed

- **`billing` is now `0.14`.** The dependency-graph claim is unchanged — the
  engine still costs nothing beyond `rust_decimal` and `thiserror`, which this
  crate already has — and `just deps` still measures it. The release also fixes
  a rounding bias in `DynamicPricing::calculate` and two panics reachable from
  deserialised input, none of which the adapter could have worked around.
- **Breaking: `Profile` gained a `slug` field.** Anyone constructing a custom
  `Profile` must supply one; `profiles::lookup` asserts uniqueness.
- **Breaking: `Divergence` gained four variants.** It is `#[non_exhaustive]`, so
  a `match` with a fallback arm is unaffected.
- **Breaking: `Xmp` gained two fields.** Also `#[non_exhaustive]`.
- `BR-DE-26`, `BR-DE-27` and `BR-DE-28` are warnings, so documents that used to
  be rejected now pass. `--strict` still fails on them.

### Documentation

- The severity section of both READMEs and the site now shows **both** files
  that publish severity, with the five KoSIT rules and why each is not fatal.
- The tolerance section gained the rounding regime — XPath's `fn:round` against
  banker's and half-away-from-zero, with the midpoint table that shows why
  neither will do.
- The reader documentation gained a section on the schema being wider than the
  model, with `xs:date`'s time zone as the case in point.
- `en16931-formats`' architecture diagram claimed EDIFACT among the inbound
  formats. Nothing in this workspace reads EDIFACT.
- The adapter's "deliberately not mapped" list gained the **late-payment
  penalty** `billing` 0.14 models, with the reason: `BR-DE-18` gives a Skonto a
  micro-syntax inside BT-20 and gives a penalty none, so a field with no
  representation in the syntax would vanish on the way out, silently.
- The ZUGFeRD example built a PDF with no `/AF` and no XMP — a demonstration of
  a file that would not be detected as an e-invoice — and printed divergences
  through a `match` that duplicated their `Display` sentences. It now builds a
  conforming file and prints the type's own prose.

## [0.5.0] — 2026-08-10

### Fixed

- **A second credit-transfer account no longer vanishes between two systems.**
  BG-17 is 0..n, and both schemas put the account at **0..1 per payment-means
  element** — several accounts are several `cac:PaymentMeans` /
  `ram:SpecifiedTradeSettlementPaymentMeans` elements, which is how CEN's own
  `guide-example1.xml` spells two accounts. Both writers packed every account
  into one element (schema-invalid output for two or more), and both readers
  assigned instead of accumulating, keeping only the **last** element's
  accounts. The two defects were mirror images, so the round-trip suite could
  not see either: an invoice with two bank accounts survived its own round
  trip and lost an account at any counterparty. The writers now emit one
  element per account, repeating BT-81 and BT-83 as CEN's example does; the
  readers merge repeated elements into the one BG-16. New round-trip and
  wire-shape tests pin both directions in both syntaxes.

- **Reading one of `BR-DE-23/24/25`'s forbidden combinations now reports the
  loss — and reaches KoSIT's verdict.** `PaymentMeans` is deliberately an
  enum, so a document carrying BG-17 *and* BG-18 (KoSIT ships these as
  mutation instances) cannot be held whole. Both readers used to let the last
  group win silently — which could satisfy the `-a` rule the document is built
  to fail. The first kind read now wins, the later kind is recorded in
  `unmapped`, and the `-a` rule fires on the mismatch, agreeing with the
  German reference validator on these files.

- **`Identifier::eas_checked`'s too-short-GLN message carried two
  fourteen-space runs** — the same collapsed-literal defect class documented
  on `ATTRIBUTION`, recurring in a new place. Fixed, and a tripwire test now
  asserts no registered rule text and none of `codes::guard`'s generated
  advice contains a run of spaces.

### Documentation

- **The ZUGFeRD writer guidance gained the second XMP pitfall**, reported back
  by the downstream team whose PDF/A-3 writer the guidance already served, and
  found only by veraPDF: the Factur-X extension-schema block is not a
  self-contained fragment. XMP allows each property once per packet and
  `pdfaExtension:schemas` is a property, so a generator that already writes
  extension schemas of its own (Typst/krilla does) already carries the bag, and
  pasting the fx description in as a second `rdf:Description` makes
  Adobe-lineage parsers and veraPDF reject the whole packet — the file silently
  stops being PDF/A, and neither an XML parser nor `en16931 validate` can see
  it. The fx `rdf:li` must merge into the existing `pdfaExtension:schemas` bag.
  In `zugferd`'s module documentation and the site's ZUGFeRD page.

- **The empty `ram:ApplicableHeaderTradeDelivery` is now defended at the code,
  with the authorities' own evidence.** An external validator run reported
  `PEPPOL-EN16931-R008` ("document MUST not contain empty elements") against
  the CII writer's output and proposed omitting the element. That proposal is
  wrong twice over, and the writer comment now says why so the next report can
  be answered from source: the D16B XSD gives the element no `minOccurs`, which
  defaults to **1** — omitting it fails schema validation outright — and
  Peppol BIS publishes no CII Schematron at all, so R008 reaches CII only
  through KoSIT's translation (`peppol-into-xr.xsl`), which authors the rule
  with a hand-written carve-out of exactly this element — under the comment
  "add R008 to CII", the context reads
  `//*[not(name() = 'ram:ApplicableHeaderTradeDelivery') and not(*) and
  not(normalize-space())]`. A validator flagging it is applying Peppol's
  UBL-targeted rule to CII without the authority's carve-out. Re-verified
  end-to-end: the 0.4.0 writer emits `<ram:ApplicableHeaderTradeDelivery/>`
  for a delivery-less invoice, exactly as the report observed — and that is
  the only output that satisfies both the XSD and the authority.

### Audited

- A full external audit pass on 2026-08-10 found the four artefact pins —
  CEN `validation-1.3.16`, Peppol `v3.0.20`, KoSIT Schematron `v2.5.0` and
  KoSIT validator configuration `v2026-01-31` — are each the **latest published
  release** of their repository, so nothing is stale. The next upstream move is
  XRechnung 4.0 (announced for late 2026, implementing EN 16931-1:2026), which
  per the pinning policy in `xtask/src/fetch.rs` will be a **new profile**, not
  a newer pin on the old one.

## [0.4.0] — 2026-08-10

The first release with a changelog, and the reason it needed one: **eight
defects, four of which produce a wrong answer rather than an error.** If you
upgrade one thing on this list, make it the formatting fix — it was reachable
from `{:.2}`.

### Security

- **A deeply-nested document aborted the process.** `roxmltree::Document::parse`
  recurses once per level of XML nesting and overflows the stack at a few
  hundred; a stack overflow is not a panic, so Rust cannot unwind it and cannot
  catch it. `en16931 validate theirs.xml` exited `134` instead of `2`, and any
  service embedding `ubl::from_str` or `cii::from_str` simply died. Two lines of
  XML from a counterparty were a denial of service on a library whose entire job
  is reading documents somebody else wrote.

  It cannot be handled after the fact, so it is refused before: both readers now
  measure nesting in one linear scan and return `Error::TooDeep` past
  `MAX_DEPTH`. The limit is 64; the deepest of the 487 published instances in the
  artefact tree is **9**, and `the_depth_limit_clears_every_published_document`
  measures that rather than assuming it.

  Two neighbouring attacks were already closed and are now pinned by tests so a
  future parser swap cannot re-open them: billion-laughs entity expansion and XXE
  file disclosure both need a DTD, and the parser rejects any document carrying
  one.

### Fixed

- **`{:.2}` on an amount of `1190.00` printed `11`.** Every `Display` in both
  crates went through `Formatter::pad`, which — because that is what precision
  means for a *string* — truncates to N **characters**. A caller writing `{:.2}`
  to get two decimal places got eleven euros; `{:>12.4}` got a wrong number
  neatly right-aligned in a column. Fifteen types were affected, including
  `Date` (`{:.4}` → `2026`) and `Path` (a truncated `BG-25[2]/BT-151` is a
  different location, not a shorter one).

  This crate refuses to round an amount at a boundary because a plausible wrong
  number is worse than an error. Printing one at a hundredth of its value is the
  same failure with a wider blast radius, and it was reachable from ordinary
  formatting syntax. Nothing truncates now: the new [`en16931::fmt`] module has
  the two helpers every `Display` here uses, and **precision on the numeric
  types is a minimum number of fraction digits** — `{:.4}` on `1190.00` is
  `1190.0000`, `{:.0}` is still `1190.00`. Padding is lossless; rounding for
  display would put a number on an invoice that differs from the one the invoice
  states.

  Found while acting on a downstream report that there was *no* way to ask these
  types for a decimal scale. There was — it just gave the wrong answer.

- **`Xmp::version` was documented as the ZUGFeRD version.** It is the version of
  the Factur-X **XMP schema**, and it has been the constant `1.0` since
  Factur-X 1.0 — a ZUGFeRD 2.3 file still carries `1.0`. Code comparing it
  against `"2.3"`, which the old comment invited, rejects every conforming file
  it is given. Reported downstream and confirmed against the reference
  implementation, which hardcodes it beside the producer string.

- **`Date` did not bound its year, so it disagreed with itself.** §6.5.9 cites
  ISO 8601's *calendar date complete representation* — four digits — and
  `Date::parse` enforced that while `Date::new` did not. `Date::new(50_000, 1, 1)`
  succeeded, printed `50000-01-01`, and `Date::parse` then rejected that value's
  own `Display` output. The year is now `0000..=9999`, with `Date::MIN` /
  `Date::MAX`.

- **`Check::prove` ignored the profile it was built for.** `prove::<P>()` read
  only its type parameter, so `Check::new(&profiles::XRECHNUNG).prove::<En16931>(inv)`
  announced an XRechnung run, evaluated the bare core rule set, and handed back a
  proof — and the mirror image silently ran the *stricter* set. The profile the
  caller named and the profile that ran were unrelated choices, in the one method
  whose entire job is to say which rule set a document passed. It now returns
  [`ProveError::WrongProfile`] instead, and `Check::of::<P>()` makes the mismatch
  unrepresentable.

- **Every documented per-profile check count was one higher than the tool
  printed.** `EN-EXT-01` was filtered out of the rule sequence whenever the
  target could represent the extension data an invoice carried — which, for an
  invoice carrying none, is every profile and every document. So five files
  quoted 282 checks for XRechnung and a report read `281 rule(s) checked`. The
  rule now runs like any other and its *finding* is withdrawn where a profile can
  hold the data, which is the only place the distinction was ever load-bearing.
  `ValidationReport::rules_checked()` is now exactly `Profile::check_ids().count()`
  — 227 / 282 / 290 / 296 / 273 — on every document.

- **`sniff` read the contents of an XML comment as markup.** A document opening
  `<!-- exported from <ERP> 4.2 -->` sniffed as `ERP` and came back `None`, so a
  perfectly ordinary UBL invoice was reported as not an e-invoice at all.
  Comments, processing instructions and doctypes are now each skipped by their
  own terminator.

- **Two of the seven documentation-number patterns had been matching nothing.**
  `check()` compared the *total* number of matches against the number of claims,
  which one popular pattern matching a dozen times satisfies on its own — so a
  claim whose sentence had been reworded stopped checking anything and the suite
  stayed green. Every pattern must now find its own sentence. Separately, the
  word-boundary rule was applied even to patterns that end in punctuation or a
  space, which made `"Code lists — <N> "` dead by construction.

- The deviations sample in `crates/en16931/README.md` showed `280 rule(s)
  checked` beside prose saying the count drops to 281, and neither was what the
  code printed. Pasted sample reports are now regenerated and matched against the
  documentation by `the_pasted_sample_reports_are_the_ones_the_code_prints`.

- **`en16931 rules --profile <name>` dropped the profile's restrictions.** It
  listed 270 of the 282 checks XRechnung declares, and the twelve missing were
  the `BR-DE-*` narrowings every German counterparty quotes. The text output at
  least said so in a footnote; the JSON — the shape people diff across releases —
  did not mention them at all. Both now list them, marked `profile` in the SOURCE
  column and carrying a `restriction` kind in the JSON, and the catalogue's total
  is now the same number `en16931 profiles` prints and a report prints.

- **`en16931 diff` reported two different invoices as identical.** Numbers
  serialise as strings — a JSON number is an `f64` in most readers — so the diff
  folds `25` and `25.0` together, which is right: the model does not think a VAT
  rate changed. It did that by comparing *parsed decimals*, which is a much wider
  claim, and going through `serde` means the type is gone by then. So **every**
  string term was compared as a number if it looked like one, and `"0001"` and
  `"1"` were the same invoice number — as were the post codes `01067` and `1067`,
  the line ids `01` and `1`, and the order reference `007`. The command printed
  *"identical as invoices"* and exited `0` on a conversion that had eaten a
  leading zero. A scale difference is a difference in *trailing fractional*
  zeros, and that is now what is compared.

- **The family table on the site did not add up.** It listed 47
  `PEPPOL-EN16931-*` where the registry holds 46 distinct ids — the duplicate is
  real (`R120` exists twice, once fatal for Peppol and once rewritten to a
  warning for XRechnung), which is exactly why counting it by hand went wrong —
  so the composition of 317 rules summed to 318. It is now derived as a
  **partition**: every registered rule is classified into exactly one bucket, the
  buckets are asserted to sum to the registry, and a family nobody documented
  fails the build.

- **A whole-group restriction invented a business-term id.** `BtId(0)` is the
  sentinel for *"this accessor stands for a group"*, and it was formatted like a
  term, so `BR-DE-1` reported *"PAYMENT INSTRUCTIONS (BG-16) **(BT-0)** shall be
  present"* — an id nobody can look up, in the text of a finding. The new
  `TermAccessor::label` is the one place a term is rendered, so a finding and the
  catalogue cannot describe the same narrowing two different ways.

- The benchmark module documented two benchmark ids — `core/5-lines` and
  `xrechnung/5-lines` — that have never existed, in the one file whose subject is
  measuring rather than asserting.

### Added

- `Check::of::<P>()` — start a run against the profile a marker type names, so
  the profile that is checked and the profile a proof claims are the same by
  construction. `Check::new` remains, for the runtime case a CLI or a service
  has.
- `Check::profile()`, for the profile a runtime-constructed `Check` will run.
- `TryFrom<Date> for time::Date`, under the `time` feature. The feature was
  documented as *"convert to and from `time::Date`"* and only ever went one way;
  its `chrono` twin had both directions from the start.
- `XRechnungCvd` and `XRechnungExtension` are re-exported from the crate root and
  the prelude, alongside the three markers that already were. They are the two
  profiles a German integrator reaches for after the CIUS, and being reachable
  only as `profiles::XRechnungCvd` read as though they were second-class.
- **[`en16931::fmt`]** — `padded` and `number`, the two `Display` helpers that
  replace `Formatter::pad` throughout both crates. Public because
  `en16931-formats` needs the same guarantee and one implementation is better
  than two, and because anyone writing a `Display` for a value that must not be
  silently shortened wants it too.
- **`Identifier::eas_checked`** and `codes::guard::eas_value`, which check the
  electronic address **value** against its EAS scheme — for the schemes whose
  format is fixed, published and self-verifying. Today that is `0088` GS1 GLN
  (13 digits, mod-10 check digit) and nothing else, and
  `guard::CHECKED_EAS_SCHEMES` / `guard::eas_value_is_checkable` say so, because
  `Ok` from a partial check means "verified" for one scheme and "nothing to
  verify" for the other hundred, and those are very different claims to build
  on.

  `Identifier::eas` validates the *scheme* and never the content — and neither
  does `BR-CL-25`. A downstream user put an eleven-digit BDEW
  Marktlokations-ID through `eas(malo, "0088")`; it returned `Ok`, validation
  passed, and the document went out asserting that an eleven-digit German
  metering identifier was a thirteen-digit GLN. Its doc comment now says what
  the call asserts, which is the half that was missing.
- `From<Date> for time::Date` and `From<Date> for chrono::NaiveDate`, both
  **infallible**. The `time` direction did not exist at all — its feature was
  documented as *"to and from"* and only ever went one way. The `chrono`
  direction was a `TryFrom` whose error arm no caller could reach. Bounding the
  year (above) is what made both total.
- `ubl::MAX_DEPTH` / `cii::MAX_DEPTH` and `Error::TooDeep` on both readers — see
  **Security** above.
- `TermAccessor::label()`, the one place a business term is rendered for a
  reader.
- A property that **every finding points somewhere that can exist**:
  `Group::repeats` says which groups may occur more than once, and an occurrence
  index means nothing in the others — `BG-4[3]` claims a fourth seller. Until
  this, `repeats` was public API whose only caller was its own unit test: a
  documented invariant with nothing enforcing it, which is how it came to
  disagree with the paths four rules were already emitting.
- Five new documentation claims covering the per-profile check counts, so the
  comparison table in `README.md`, `lib.rs`, the CLI's README and the site's
  profile page cannot drift from `check_ids()` again — and
  `the_pasted_sample_reports_are_the_ones_the_code_prints`, which regenerates
  sample terminal output and asks the documentation whether it still contains it.
- **The documented-number scan now reads every source file**, not the two crate
  roots. This project puts as much explanatory prose in module headers as in its
  READMEs — the twenty-one `BR-DEC-*` in `amount.rs`, the withdrawn-scheme table
  in `codes/guard.rs` — and rustdoc publishes all of it, so the most detailed
  prose in the workspace was the least checked. Scanning source turned up two
  scanner bugs of its own: a twenty-two-digit IBAN fixture *panicked* the parser,
  and a figure written with a non-breaking space was silently invisible — one
  character nobody can see switching off a check nobody would miss, in a helper
  whose own comment claimed the opposite.
- A **Deviations** section on the site's validation page. `Check` had no
  documentation outside rustdoc, which is a strange place to leave the API that
  decides whether a proof can be made.
- This file.

### Changed

- `ProveError` is `#[non_exhaustive]` and carries a new `WrongProfile` variant.
  An exhaustive `match` over it no longer compiles; add a `_` arm.
- `TryFrom<Date> for chrono::NaiveDate` is gone, replaced by an infallible
  `From`. `d.try_into()` becomes `d.into()`; a `?` on it no longer compiles.
- The `zugferd` feature is documented as **reading only** in the feature table,
  on crates.io and on the site. A downstream user read the one-word name,
  assumed a writer, found none in the summary, and reimplemented the extractor
  by hand before discovering `zugferd::extract` already did more than their
  version. The module docs always said this; the feature list is what people see
  first.
- The ⚠ provenance markers on the ZUGFeRD values now mean *"corroborated against
  the reference implementation, not against CEN"* rather than *"unchecked"* —
  see **Corroborated** below.
- **Performance.** Two allocations that bought nothing are gone.

  `validate()` built a 226-element `Vec<&Rule>` on the heap for every call on the
  common path, purely to drop one rule from the sequence; the iterator overload
  it needed already existed.

  The XML serialiser cloned `node.children` at every level so that
  `order_children` had something mutable to sort — and `Node` is recursive, so
  each clone was a deep copy of the subtree. Rendering a thousand-line invoice
  therefore copied the whole document, every string in it, once per level of
  nesting before writing a byte.

  The benchmark figures in the READMEs and on the site were re-measured on the
  machine this was done on, so they are not a before-and-after of these two
  changes and should not be read as one; `validate/core/5` is 1.50 µs there.

### Corroborated

- Every ⚠ value in `zugferd::{profile, extract}` was independently checked
  against the Factur-X reference implementation by a downstream user building a
  writer, and all but one are correct: the five level names (including the space
  in `EN 16931`), `FILENAMES` and their preference order, the four `fx:` XMP
  properties, and the observation that published guidance genuinely disagrees on
  `/AFRelationship` — so declining to pick a default is right rather than
  evasive. The exception is `Xmp::version`, fixed above.

  The two artefacts they used are now cited in the module docs, along with the
  XMP namespace URI (`urn:factur-x:pdfa:CrossIndustryDocument:invoice:1p0#`,
  whose mixed case and trailing `#` are both load-bearing) — a value a writer
  needs and this crate does not currently hold.

  They also built a PDF/A-3 writer under the constraints this crate declines to
  work around, and report that the composition described in *"What composes
  today"* holds: delegate conformance to a generator that guarantees PDF/A-3,
  and add only the XMP afterwards. The decision not to ship a writer stands.

### Internal

- `tests/ubl.rs`, the test-only UBL reader the conformance suite parses the
  authorities' fixtures with, moved to `tests/common/ubl.rs`. Cargo makes every
  `tests/*.rs` an integration-test binary, so as a sibling file it was compiled
  twice and reported `0 passed; 0 failed` on every run — a suite that has never
  contained a test printing a green result line, which is the exact shape of the
  failure the conformance gate exists to prevent.

## [0.3.0] — 2026-08-10

### Added

- The documentation site (Zola, in `site/`), published to GitHub Pages, and
  `just site` / `site-serve` / `site-check` to build, serve and link-check it.
- `just tracked` and a CI job behind it: a source file that is gitignored, or
  present on disk and missing from git, now fails the build. A crate that
  compiles locally and not from a fresh clone is the failure this catches.
- `just audit` and `cargo audit` in CI, with every ignore in
  `.cargo/audit.toml` re-checked rather than accumulating.
- `just features`, running Clippy over every feature combination a consumer can
  actually select, rather than only the two ends of the range.

## [0.2.0] — 2026-07-31

### Changed

- **`en16931-formats` moved into this repository as a workspace member.** The two
  crates derive their tables from the same four upstream artefact repositories at
  the same pinned revision; split across two repositories that meant two
  `xtask/src/fetch.rs`, two `spec/` trees of the same 136 MB, and two `CEN_REF`
  constants kept in step by hand and by a comment. `every_artefact_pin_in_the_workspace_agrees`
  now checks it instead.
- The crate boundary is unchanged and still load-bearing: `en16931-formats`
  depends on `en16931`, so rustc forbids the reverse and *"the semantic rules do
  not depend on a syntax"* is enforced rather than requested.
- Coordinated breaking changes no longer need a `[patch.crates-io]` block, and
  `cargo publish` derives the release order from the dependency graph.

## [0.1.0] — 2026-07-31

First release. The EN 16931 semantic data model as Rust types, its
syntax-independent business rules, the UBL 2.1 and UN/CEFACT CII bindings in both
directions, ZUGFeRD / Factur-X extraction, and the command.

- The ten semantic data types of EN 16931-1 §6.5, one Rust type each, with the
  normative constraints in the type rather than in a rule: `InvoiceAmount` cannot
  hold a third decimal, and 21 `BR-DEC-*` assertions are retired by that alone.
- All 223 syntax-independent rules of CEN's pinned validation artefacts, plus
  this crate's own four `EN-*`, checked against the authorities' conformance
  suites rather than against their rule lists.
- Five profiles — EN 16931 core, XRechnung 3.0 and its CVD and Extension
  variants, Peppol BIS Billing 3.0 — modelled as §7.3.2 *restrictions* where the
  standard says restriction, at the severities the authorities publish.
- `Validated<P>`, the typed proof, with widening only where §4.4.4 actually
  grants it.
- `en16931-formats`: UBL and CII in both directions, element order and the 1 339
  syntax rules derived from CEN's own artefacts rather than transcribed, and a
  serialiser that cannot emit a prohibited element.
- `en16931-cli`: `validate`, `convert`, `diff`, `extract`, `inspect`, `explain`,
  `rules`, `profiles`, and CI-shaped exit codes.

[Unreleased]: https://github.com/hupe1980/en16931/compare/v0.16.0...HEAD
[0.16.0]: https://github.com/hupe1980/en16931/compare/v0.15.0...v0.16.0
[0.15.0]: https://github.com/hupe1980/en16931/compare/v0.14.0...v0.15.0
[0.14.0]: https://github.com/hupe1980/en16931/compare/v0.13.0...v0.14.0
[0.13.0]: https://github.com/hupe1980/en16931/compare/v0.12.0...v0.13.0
[0.12.0]: https://github.com/hupe1980/en16931/compare/v0.11.0...v0.12.0
[0.11.0]: https://github.com/hupe1980/en16931/compare/v0.10.1...v0.11.0
[0.10.1]: https://github.com/hupe1980/en16931/compare/v0.10.0...v0.10.1
[0.10.0]: https://github.com/hupe1980/en16931/compare/v0.9.0...v0.10.0
[0.9.0]: https://github.com/hupe1980/en16931/compare/v0.8.0...v0.9.0
[0.8.0]: https://github.com/hupe1980/en16931/compare/v0.7.3...v0.8.0
[0.7.3]: https://github.com/hupe1980/en16931/compare/v0.7.2...v0.7.3
[0.7.2]: https://github.com/hupe1980/en16931/compare/v0.7.1...v0.7.2
[0.7.1]: https://github.com/hupe1980/en16931/compare/v0.7.0...v0.7.1
[0.7.0]: https://github.com/hupe1980/en16931/compare/v0.6.0...v0.7.0
[0.6.0]: https://github.com/hupe1980/en16931/compare/v0.5.0...v0.6.0
[0.5.0]: https://github.com/hupe1980/en16931/compare/v0.4.0...v0.5.0
[0.4.0]: https://github.com/hupe1980/en16931/compare/v0.3.0...v0.4.0
[0.3.0]: https://github.com/hupe1980/en16931/compare/v0.2.0...v0.3.0
[0.2.0]: https://github.com/hupe1980/en16931/compare/v0.1.0...v0.2.0
[0.1.0]: https://github.com/hupe1980/en16931/releases/tag/v0.1.0
