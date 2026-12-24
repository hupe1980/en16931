+++
title = "Contributing"
weight = 10
description = "Contributing to en16931: fetch the CEN, KoSIT, FeRD and Peppol artefacts, run the CI gate locally with just, regenerate tables, add a rule, and release."
+++

Three crates, one workspace, one version. [`just`](https://just.systems) is the
task runner; `just` alone lists every recipe.

```sh
git clone https://github.com/hupe1980/en16931
cd en16931

just references      # fetch the CEN / KoSIT / Peppol artefacts into the reference corpus — once
just ci              # what CI runs, except the fuzz targets
```

`just ci` needs Docker, `xmllint`, [Zola](https://www.getzola.org), `cargo-audit`,
`cargo-deny` and `cargo-semver-checks`.

## Fetching the reference corpus

The reference corpus is **not committed**: the CEN artefacts are EUPL-1.2, a
reciprocal licence, and every crate here is `MIT OR Apache-2.0`.

The suites that need it skip without it. CI sets `EN16931_REQUIRE_SPEC=1`, which
turns a skip into a **failure**;
`just test-artefacts` does the same locally.

Every source is pinned in `xtask/src/fetch.rs`. `cargo xtask watch` reports, as
JSON, every pin its source has moved past, tagged or not; the weekly *Upstream
watch* workflow keeps one issue open per moved source.

## Test-time tools

Some suites drive an external validator, not a crate dependency. Each skips with
a printed line when its tool is missing, and fails under
`EN16931_REQUIRE_SPEC=1`, as in CI.

| Tool | Suite | What it checks |
|---|---|---|
| `xmllint` (libxml2) | `schema_gate`, `ferd_gate` | every CII and UBL document the suites write against its schema |
| Docker | `kosit_gate`, `ferd_gate` | the verdict of KoSIT's validator and of FeRD's rules, in the pinned `eclipse-temurin` image, without network |
| Docker, with a running daemon | `zugferd_embed` | every PDF `zugferd::embed` writes, with veraPDF (PDF/A-3b) — the pinned `verapdf/rest` image, started once per run through `testcontainers` and pulled on first use (linux/amd64; emulated on Apple silicon) |

## Just recipes

| | |
|---|---|
| `just test` | unit and doc tests, default features — the fast loop |
| `just test-all` | every crate, every feature |
| `just test-doc` | the doc tests, every feature |
| `just test-artefacts` | as above, but a missing reference corpus fails |
| `just lint` | Clippy over every target and feature, warnings as errors |
| `just doc` | rustdoc with `-D warnings`, which is what catches a broken intra-doc link |
| `just wasm` | `en16931`, and `en16931-formats` without `zugferd`, still build for `wasm32` |
| `just deps` | every documented dependency-graph size, measured |
| `just codegen-check` | fail if a generated table drifted from the artefacts |
| `just bench` | the criterion benchmarks |
| `just site` | build this site with [Zola](https://www.getzola.org) |
| `just features` | Clippy over every feature combination a consumer can select |
| `just tracked` | fail if a source file is gitignored, or missing from git |
| `just audit` | security advisories over `Cargo.lock` |
| `just deny` | licences, sources and advisories, over every crate and the fuzz workspace |
| `just semver` | API changes the version number does not announce |
| `just msrv` | the workspace builds with the minimum supported Rust version |
| `just ci` | what CI runs except the fuzz targets, plus `deps` and `tracked` |
| `just fuzz <target> [seconds]` | one cargo-fuzz target (`read`, `extract`, `roundtrip`, `embed`); needs nightly and `cargo-fuzz` |
| `just mutants-diff` | mutate the lines your change touches; fails on a survivor the baseline does not record |
| `just mutants` | the full mutation sweep of the rules — optional and slow |

- **`just deps`**: raising a graph size is a decision — the small graph is why
  `en16931` builds for `wasm32`.
- **`just features`**: `--all-features` cannot see code that is dead or does not
  compile without a feature.
- **`just tracked`** runs locally only, since a CI checkout has only tracked
  files. Anchor ignore patterns (`/NOTES.md`, not `NOTES.md`).
- **Mutation testing** is local only, not run in CI.
- **Fuzzing** runs in CI for 60 seconds per target; `just fuzz <target> 3600`
  is a long local run.

## The documentation is tested

Measured figures — rule counts, the coverage split, profile check counts,
code-list totals, conformance counts — are read back out of every README, every
source file and every page of this site, and compared against the code that
produces them (`crates/en16931/tests/documented_numbers.rs`). Reword a sentence
holding one and the test reports that its pattern stopped matching.
Every Rust block on these pages and in the READMEs is compiled as a reader would
type it, against the dependencies the page names (`xtask/tests/doc_examples.rs`).
Documentation describes the current state only; history belongs in the
[changelog](https://github.com/hupe1980/en16931/blob/main/CHANGELOG.md).

## Security advisories

`just audit` runs `cargo audit --deny warnings` over `Cargo.lock`, and `just deny`
also checks the fuzz workspace's lock file, as CI does.
An advisory or a yanked crate fails it, and the fix is a dependency update. The one
exception, an unmaintained crate behind a test-only dependency, is listed with
its reason in `deny.toml` and `.cargo/audit.toml`.

## Regenerating code

The workspace has 8 generated files, derived from the artefacts and none written
by hand: the code lists for `en16931`; the element-order, prohibition and single-occurrence
tables for each syntax in `en16931-formats`; and Peppol's exactly-one table for UBL.

```sh
cargo xtask codegen     # regenerate every generated file
cargo xtask check       # fail if a committed one differs
```

Each generator exits non-zero rather than emit a table it could not derive
cleanly. Change the generator, never the output: a hand-edit is reverted by the
next `codegen` run and caught by CI.

## Adding a rule

Every registered rule must have a fixture that makes it **fire**, or be declared
in `tests/corpus.rs` as `Why::Retired` (the type system makes the failure
unrepresentable) or `Why::Undecidable` (CEN's own Schematron binds it to
`true()` — exactly `BR-CO-05` … `BR-CO-08`). The coverage gate fails if a rule
is uncovered and undeclared, if a declared rule has since become covered, and if
anything else is declared undecidable.

Namespace a rule of this crate's own `EN-*`: a `BR-` id CEN did not publish is
indistinguishable from one it did.

## Releasing

All three crates share one version, so one tag releases all of them, and
[`CHANGELOG.md`](https://github.com/hupe1980/en16931/blob/main/CHANGELOG.md)
carries one entry for the three:

```sh
# 1. move the Unreleased section of CHANGELOG.md under the new version
# 2. bump `[workspace.package] version` and the two dependency requirements
git tag "v$(cargo pkgid -p en16931 | sed 's/.*#//')" && git push --tags
```

The tag runs `.github/workflows/release.yml`, which publishes `en16931`,
`en16931-formats` and `en16931-cli` in that order by crates.io Trusted
Publishing; no registry token is stored. The changelog is the one document the
[documented-number suite](#the-documentation-is-tested) does not scan, because
it records superseded figures on purpose.

## This site

[Zola](https://www.getzola.org), in `site/`.

```sh
just site-serve      # localhost with live reload
just site            # build into site/public
```

It deploys to GitHub Pages from `main` on every push that touches `site/`.
