# Maintainer Guide

This document covers maintenance tasks for the miniextendr project.

## Version Management

Versions are tracked in two places that must stay in sync:

- `Cargo.toml` (`[workspace.package].version`)
- `rpkg/DESCRIPTION` (`Version:`)

The workspace crates inherit theirs with `version.workspace = true`.

### Bumping Version

The [version bump procedure](../docs-internal/RELEASING.md#version-bumping)
updates the workspace and the R package versions together.

CI compares R development versions such as `0.2.0.9000` with their base
version (`0.2.0`).

## Regenerating Configure Scripts

After modifying `rpkg/configure.ac`, regenerate the configure script:

```bash
cd rpkg
autoreconf -vif
```

Or use the justfile:

```bash
just configure  # runs autoconf + ./configure
```

### When to Regenerate

- After editing `configure.ac`
- After editing `Makevars.in`
- After changing autoconf macros
- Before committing changes to configure.ac

### Dependencies

Requires GNU autotools:

```bash
# macOS
brew install autoconf automake

# Debian/Ubuntu
apt-get install autoconf automake
```

## Development Workflow

### Full Rebuild (after macro changes)

When changing proc-macros, the full sequence is:

```bash
just build-rpkg
```

`just build-rpkg` uses a temporary install to refresh the source wrappers.
It then runs roxygen2 and installs the package with the updated exports.
Use `just gen-wrappers devtools-document` to skip the final install.
Pure R/roxygen changes need only `just devtools-document`.

### Quick Iteration

For most changes:

```bash
just check              # Fast cargo check
just rcmdinstall        # Build and install
```

### Running Tests

```bash
# Rust tests
just test

# R tests
just devtools-test

# Full R CMD check
just r-cmd-check
```

## Rustdoc Maintenance

Public and internal APIs should stay documented as they evolve.

- Run a targeted doc lint snapshot when touching API-heavy modules:

```bash
RUSTFLAGS='-Wmissing-docs' cargo check -p miniextendr-api --lib
```

- Prefer documenting internals in-place with rustdoc comments (`///`) near trait
  constants, enum variants, and error fields so generated docs remain useful.
- For raw header-mirror FFI declarations, document key types and safety model;
  avoid duplicating full upstream header docs verbatim.

## CI and Release Gates

"Blocking" below is maintainer policy: don't merge or tag while an applicable
check is failing or still running. GitHub enforces none of it. As of
2026-10-14, `main` has no branch protection and no ruleset, so no status check
is required and an enabled merge button proves nothing (#1391).

### What `CI Success` covers

`.github/workflows/ci.yml` runs on pull requests, pushes to `main`, `v*` tag
pushes, a weekly schedule (Saturday 06:00 UTC) and `workflow_dispatch`. Its
`CI Success` job is the one check to require. It needs Generated Files Check,
Version Check, Detect changes, Sync Checks, Docs Link Check, Docs Examples
Check, Rust lint, MSRV (`cargo check` on the declared `rust-version`; it runs only on `v*` tags,
`workflow_dispatch` and PRs labelled `msrv`), Rust
tests, R CMD check / Linux, R tests / Linux, the R GC-stress shards,
Cross-Package Trait ABI and Showcase, minirextendr, CRAN-like check and
Bootstrap Vendor Test. A skipped job passes; a failed or cancelled one fails the aggregate. A
green `CI Success` therefore means only that nothing which ran failed:

- **Path filters.** On a pull request or a push to `main`, the `changes` job
  skips jobs whose inputs did not change. The Rust jobs need Rust, Cargo,
  workflow or `justfile` changes; the R jobs need R, package, scaffolding or
  framework-crate changes. Cross-Package Trait ABI and Showcase also runs for
  any change to `examples/pigworld/`. The minirextendr job checks its own inputs,
  including template sources, the CLI, cargo-revendor and the framework
  crates its scaffold tests build from the checkout. Changes confined to
  `rpkg` examples or tests skip that job. Docs Link Check needs docs, README,
  site or rustdoc inputs. Scheduled, dispatched and tag runs skip the filter
  and run every path-filtered job.
- **R versions.** R CMD check / Linux checks R 4.4 on every run, and the
  CRAN-like check covers the current release (it replaced a `release` leg that
  ran the same check, #2343). Tags, the schedule and dispatched runs add
  oldrel and devel. On a pull request, a label named after an R version
  alias (`oldrel` or `oldrel/N`, `devel`, `next`) adds that leg. `full-ci` adds
  only oldrel and devel. The devel and next legs may fail without failing the run.
- **Heap and GC checks.** The three `MALLOC_CHECK_` rounds in R tests / Linux
  run on `v*` tags, the weekly schedule, manual dispatch and pull requests
  labeled `heap-check`. The six GC-stress shards run on `v*` tags, the weekly
  schedule, manual dispatch and R changes on PRs labeled `gc-stress`.
  Ordinary pushes to `main` skip both checks.
  See [GCTORTURE_TESTING.md](GCTORTURE_TESTING.md#how-ci-runs-the-gctorture-tests-opt-in-per-pr).
  A job that runs and fails blocks `CI Success`.
- **Cancellation.** A new push to a pull request cancels the superseded run. A
  run for a push to `main` is never cancelled once it starts, but while it
  runs only the newest waiting run is kept, so a burst of merges does not get
  one run per commit. Scheduled and manual runs each get their own
  concurrency group so a push cannot displace a waiting release check.

### Check the Pages build before merging

Run `gh workflow run pages.yml --ref <branch>` on a pull request branch in
this repository to check nightly rustdoc for the workspace and `rpkg`, then
build the Zola site and add the R manual from the tracked Rd files.
The build checks that both the API Docs page and the crate index link to
the manual. Check that the branch includes the build-only guard
in `pages.yml` before dispatching it. Older branches can still deploy.
Only `main` uploads the site and deploys it, on a matching push or a manual
dispatch. The `full-ci` label controls R versions and does not run Pages.

### Gate table

| Check | Merge | Release |
|---|---|---|
| `CI Success` | Blocking on every pull request. | Blocking on the commit to be tagged, from the dispatched release run. That run checks R 4.4, release, oldrel and devel and the heap-check rounds. It also runs the six GC-stress shards. Feature combos and Windows skip. |
| CRAN-like check (inside `CI Success`) | Blocking when R inputs change. It is also the current-release-R check. Like every R CMD check job except Windows, it fails on a NOTE as well as a WARNING. | Blocking for every `rpkg` release. It builds the vendored source tarball and checks the tarball with `--as-cran`. |
| Docs Link Check (inside `CI Success`) | Blocking when docs inputs change. | Blocking when the release changes docs. `just site-check` runs it locally. |
| Docs Examples Check (inside `CI Success`) | Blocking when docs/rustdoc inputs change. Compiles the marked examples in docs and end-user skills. | Blocking on the dispatched release run. |
| webR (`webr.yml`, not in `CI Success`) | On matching paths, PRs check the image pins and pushes to `main` also run both wasm32 checks. Apply `webr` when a PR touches wasm-specific code (see [WEBR.md](WEBR.md#ci)). A labeled run must pass. Weekly runs, `v*` tags and dispatch run every job. | Blocking when the release changes webR-covered paths: dispatch it and require every job, including the tier-2 install and the tier-3 session. |
| macOS R CMD check, arm64 and x86_64 (`ci.yml`, not in `CI Success`) | Never runs on pull requests or pushes; schedule and dispatch only. | Blocking for every `rpkg` release: both rows of the dispatched release run. |
| Feature runtime legs (`ci.yml`, not in `CI Success`) | Schedule and dispatch only. | Conditional: blocking when feature selection or code generation changed. They run in the dispatched release run. |
| Feature combos (`ci.yml`, not in `CI Success`) | Schedule only; dispatch does not run it. | Conditional, on the same changes: run `just check-features` locally. |
| Standalone round-trip e2e (`ci.yml`, not in `CI Success`) | Schedule, dispatch, or the `run-e2e` label on a pull request. | Conditional: blocking when scaffolding or build plumbing changed. It runs in the dispatched release run. |
| gctorture nightly (`gctorture-nightly.yml`) | Manual dispatch only: the nightly schedule is disabled pending #1751. | Conditional: blocking for FFI, allocation, GC-rooting, conversion or runtime changes. Dispatch it on the release branch; a skipped CI stress job is not stress-test evidence. |
| Miri nightly (`miri-nightly.yml`) | Informational: the test step is `continue-on-error`. | Informational: review the latest report. |
| Windows R CMD check (`ci.yml`, not in `CI Success`) | Runs only on pull requests with the `windows` label, and never blocks. | No gate: Windows support is deferred (#1654, which collects #94, #104 and #594). Say so in the release notes. |
| Pages deployment, webR image mirror | Operational, not gates. | Not gates: a failure affects publishing infrastructure, not the release artifacts. |

## Release Checklist

The [release checklist](../docs-internal/RELEASING.md#release-checklist)
covers checks on the exact commit to tag, the release artifacts and
the evidence to include in the release notes. For installation, see
[Installing miniextendr](RELEASING.md).

## Vendoring for CRAN

R packages submitted to CRAN must be self-contained. The `vendor` recipe (which
calls `cargo-revendor`) produces the offline bundle:

```bash
just vendor
```

This:

1. Regenerates `Cargo.lock` in tarball-shape (git-URL sources for the
   `miniextendr-{api,lint,macros}` workspace crates)
2. Vendors all crates.io dependencies (proc-macro2, quote, syn, etc.) into `rpkg/vendor/`
3. Trims each vendored crate with `--strip-all`, which drops test/bench/example/bin
   targets and dev-dependencies, the same trim `minirextendr::miniextendr_vendor()` applies
4. Compresses the result to `rpkg/inst/vendor.tar.xz`

`just configure` does **no** vendoring in dev mode — it only generates
`Makevars` and `.cargo/config.toml`, and auto-detects tarball mode from the
presence of `inst/vendor.tar.xz`. Once the tarball exists, `configure` unpacks
it and writes the offline `[source]` replacement; delete it with
`just clean-vendor-leak` to return to source-mode dev iteration.

## Useful Commands

```bash
# List all just recipes
just

# Clean build artifacts
just clean

# Check all crates compile
just check

# Format code
just fmt

# Run clippy
just clippy

# Build documentation
just doc

# Expand macros (requires cargo-expand)
just expand

# Run benchmarks
just bench
```

## File Locations

| Purpose | Location |
|---------|----------|
| Workspace config | `Cargo.toml` |
| R package | `rpkg/` |
| Configure script | `rpkg/configure.ac` |
| Makefile template | `rpkg/src/Makevars.in` |
| Vendored crates | `rpkg/vendor/` |
| CI workflow | `.github/workflows/ci.yml` |
| Version bump script | `scripts/bump-version.sh` |
