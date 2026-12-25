# en16931-cli

**Validate XRechnung, Peppol and ZUGFeRD / Factur-X invoices from the command line.** UBL,
CII or a hybrid PDF in; *accept*, *reject* or *undefined* out, the three answers of KoSIT's
validator, as text, JSON or SVRL. One binary, no Java, no network.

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
…
semantic   INVALID
  XRechnung 3.0 validation (EN 16931-1:2017+A1:2019) — 283 rule(s) checked, 1 finding(s), INVALID
    fatal        [BR-DE-15] BT-10 — Das Element "Buyer reference" (BT-10) muss übermittelt werden.
    …
$ echo $?
1
```

## Commands

| Command | Does |
|---|---|
| `validate` | validate each document as its BT-24 declares, optionally `--require` a profile, and decide |
| `convert` | convert between UBL and CII; refuses a lossy conversion unless `--allow-loss` |
| `extract` | the XML payload of a ZUGFeRD / Factur-X PDF, verbatim |
| `embed` | put an invoice into a PDF/A-3 file you rendered: a ZUGFeRD / Factur-X hybrid |
| `diff` | compare two documents as invoices, not as XML |
| `inspect` | what a document is, without validating it |
| `explain` | look up any rule id a report prints, with the profiles that run it |
| `profiles` | the profiles, their check counts and the releases they are verified against |
| `categories` | whether VAT categories may share one invoice |
| `rules` | every rule and restriction, or those a profile runs, as text or JSON |
| `generate` | shell completions and a man page |

## Exit codes

| Code | `validate` |
|---|---|
| `0` | every document is accepted |
| `1` | a document is rejected (including bytes that are not an invoice), or undefined (ZUGFeRD MINIMUM / BASIC WL) |
| `2` | a file could not be read (the others are still reported), or the command was misused |

## Documentation

Every command, flag and output format:
[the command line](https://hupe1980.github.io/en16931/docs/cli/).

## Licence

MIT OR Apache-2.0, at your option. The rules and code lists are derived from CEN's
validation artefacts; every report carries the CEN attribution notice.
