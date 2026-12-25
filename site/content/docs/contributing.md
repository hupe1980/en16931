+++
title = "Contributing"
weight = 10
description = "Set up en16931 for development: fetch the CEN, KoSIT, FeRD and Peppol artefacts, run the CI checks with just, regenerate tables, add a rule and release."

[extra]
head_title = "Contributing to en16931: setup, tests, releasing"
+++

Clone the repository, fetch the reference corpus once, and run `just ci`:

```sh
git clone https://github.com/hupe1980/en16931
cd en16931

just references      # fetch the authorities' artefacts, once
just ci              # what CI runs, except the fuzz targets
```

[`just`](https://just.systems) is the task runner; `just` alone lists every recipe.
`just ci` needs Docker, `xmllint`, [Zola](https://www.getzola.org), `cargo-audit`,
`cargo-deny` and `cargo-semver-checks`.

## Fetching the reference corpus

The reference corpus is **not committed**: the CEN artefacts are EUPL-1.2, a reciprocal
licence, and every crate here is `MIT OR Apache-2.0`. The suites that need it skip without
it. CI sets `EN16931_REQUIRE_SPEC=1`, which turns a skip into a **failure**;
`just test-artefacts` does the same locally.

Every source is pinned in `xtask/src/fetch.rs`. `cargo xtask watch` reports each pin its
source has moved past, and a weekly workflow keeps one issue open per moved source.

## Test-time tools

Some suites drive an external validator. Each skips with a printed line when its tool is
missing, and fails under `EN16931_REQUIRE_SPEC=1`.

| Tool | Suite | What it checks |
|---|---|---|
| `xmllint` (libxml2) | `schema_gate`, `ferd_gate` | every CII and UBL document the suites write against its schema |
| Docker | `kosit_gate`, `ferd_gate` | the verdicts against KoSIT's validator and FeRD's rules, in the pinned `eclipse-temurin` image |
| Docker | `zugferd_embed` | every PDF `zugferd::embed` writes, with veraPDF (PDF/A-3b), in the pinned `verapdf/rest` image (linux/amd64; emulated on Apple silicon) |

## Just recipes

| | |
|---|---|
| `just test` | unit and doc tests, default features — the fast loop |
| `just test-all` | every crate, every feature |
| `just test-doc` | the doc tests, every feature |
| `just test-artefacts` | as `just test-all`, but a missing reference corpus fails |
| `just lint` | Clippy over every target and feature, warnings as errors |
| `just doc` | rustdoc, warnings as errors: a broken link fails |
| `just wasm` | `en16931`, and `en16931-formats` without `zugferd`, still build for `wasm32` |
| `just deps` | every documented dependency-graph size, measured |
| `just codegen-check` | fail if a generated table drifted from the artefacts |
| `just bench` | the criterion benchmarks |
| `just site` | build this site with [Zola](https://www.getzola.org) |
| `just features` | Clippy over every feature combination a consumer can select |
| `just tracked` | fail if a source file is gitignored, or missing from git |
| `just audit` | security advisories over `Cargo.lock` |
| `just deny` | licences, sources and advisories, over every crate and the fuzz workspace |
| `just semver` | fail on an API change the version number does not announce |
| `just msrv` | the workspace builds with the minimum supported Rust version |
| `just ci` | what CI runs except the fuzz targets, plus `deps` and `tracked` |
| `just fuzz <target> [seconds]` | one cargo-fuzz target (`read`, `extract`, `roundtrip`, `embed`); needs nightly and `cargo-fuzz` |
| `just mutants-diff` | mutate the lines your change touches; fails on a survivor the baseline does not record |
| `just mutants` | the full mutation sweep of the rules — optional and slow |

Raising a graph size in `just deps` is a decision: the small graph is why `en16931` builds
for `wasm32`. Mutation testing is local; CI runs each fuzz target for 60 seconds.

## The documentation is tested

- **Figures** — rule counts, check counts, code-list totals, conformance counts — are read
  back out of the READMEs, the source and this site and compared with the code. Reword a
  sentence holding one, and the test names the pattern that no longer matches.
- **Every Rust block** on these pages and in the READMEs is compiled as a reader would type
  it, against the dependencies the page names.

Pages describe the current state only; history belongs in the
[changelog](https://github.com/hupe1980/en16931/blob/main/CHANGELOG.md).

## Security advisories

An advisory or a yanked crate fails `just audit` and `just deny`, and the fix is a
dependency update. An exception is listed with its reason in `deny.toml` and
`.cargo/audit.toml`.

## Regenerating code

The workspace has 8 generated files: the code lists for `en16931`; the element-order,
prohibition and single-occurrence tables for each syntax in `en16931-formats`; and Peppol's
exactly-one table for UBL.

```sh
cargo xtask codegen     # regenerate every generated file
cargo xtask check       # fail if a committed one differs
```

Change the generator, never the output. A generator exits non-zero rather than write a
table it could not derive.

## Adding a rule

Every registered rule needs a fixture that makes it **fire**, or a declaration in
`tests/corpus.rs`: `Why::Retired` (the types make the failure unrepresentable) or
`Why::Undecidable` (CEN binds it to `true()`: `BR-CO-05` … `BR-CO-08`). The coverage gate
fails on a rule that has neither, and on a declaration that no longer holds.

Name a rule of this crate's own `EN-*`, so nobody takes it for CEN's.

## Releasing

All three crates share one version, one tag and one entry in
[`CHANGELOG.md`](https://github.com/hupe1980/en16931/blob/main/CHANGELOG.md):

```sh
# 1. move the Unreleased section of CHANGELOG.md under the new version
# 2. bump `[workspace.package] version`, the two dependency requirements, and the
#    install snippets (both library READMEs and getting-started.md)
git tag "v$(cargo pkgid -p en16931 | sed 's/.*#//')" && git push --tags
```

The tag runs `.github/workflows/release.yml`, which publishes `en16931`,
`en16931-formats` and `en16931-cli` in that order by crates.io Trusted
Publishing; no registry token is stored.

## This site

[Zola](https://www.getzola.org), in `site/`.

```sh
just site-serve      # localhost with live reload
just site            # build into site/public
```

It deploys to GitHub Pages from `main` on every push that touches `site/`.
