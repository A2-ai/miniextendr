# Developer Workflow

Quick reference for common development tasks. See [CLAUDE.md](../CLAUDE.md) for complete build system documentation.

## Prerequisites

- Rust toolchain (stable)
- R 4.2+ with development headers
- [just](https://github.com/casey/just) command runner (optional if using the CLI)
- autoconf (for regenerating `configure` from `configure.ac`)

> **Tip:** The `miniextendr` CLI (`miniextendr-cli/`) can replace most `just` recipes. Install with [`just cli-install`](https://github.com/A2-ai/miniextendr/blob/main/justfile) or `cargo install --path miniextendr-cli --features dev`. See the [CLI README](../miniextendr-cli/README.md) for full usage.

### One-shot dev bootstrap

```bash
just dev-tools-install
```

Installs the helpers expected by the other recipes:

- `cargo-revendor` from the in-tree `cargo-revendor/` (required by [`just vendor`](https://github.com/A2-ai/miniextendr/blob/main/justfile) and the release builds that run it; neither configure nor `bootstrap.R` vendors).
- `cargo-limit`, which provides the `cargo lcheck` / `lclippy` / `ltest` / `lbuild` aliases that truncate output to the first few errors, recommended for interactive iteration. CI and `just` recipes keep plain `cargo` so `-D warnings` output stays complete.

## Quick Start

```bash
just configure          # Generate build config (REQUIRED first step)
just rcmdinstall        # Build and install the example R package (`rpkg/`)
just devtools-test      # Run R tests
```

## Common Workflows

### Rust-only development (fastest iteration)

```bash
just check              # Type-check all crates
just check-features     # Verify feature combinations compile
just test               # Run Rust unit tests
just clippy             # Lint
just fmt                # Format
```

### Browse dependency sources

Run these optional maintainer recipes from the repository root. Start with
the URL index if you want to estimate the number of repositories before
cloning. The index and clone recipes require `jq`.

```bash
just context-repo-urls  # List upstream repositories without cloning them
just context-crates     # Copy the locked crate sources into vendor-crates/
just context-repos      # Do both, then shallow-clone the upstream repositories
```

Use `vendor-crates/<crate>-<version>/` to check version-specific behavior.
Cargo reads the root workspace and the separate `rpkg/src/rust` bridge with
`--locked` from a temporary directory. This uses the Git revisions pinned
in the lockfiles, independent of the development overrides written by
`just configure`. A stale lockfile fails the recipe. Cargo may download
missing dependencies and keeps older crate versions on repeat runs.

`vendor-repos/workspace.json` and `bridge.json` contain Cargo metadata.
`packages.json` combines external packages by Cargo ID. `repos.txt` lists
distinct HTTPS URLs with trailing slashes and `.git` removed. GitHub names
are lowercased. `crates-without-repos.json` lists packages without a usable
URL, including paths with credentials or traversal components.

`just context-repos` can download hundreds of repositories. It clones each
default branch at depth one into `vendor-repos/<host>/<path>/` for broader
context. Existing checkouts are left alone. If a clone fails, the others
still run and the recipe exits nonzero. Retry to pick up missing clones.
Both directories are gitignored. The recipes leave build configuration and
the CRAN release vendor tree unchanged.

### Using a standard-library API newer than the minimum Rust

The workspace declares its minimum Rust in `[workspace.package] rust-version`.
When a newer standard-library API makes an item simpler or safer, gate that
item with `rustversion` instead of raising the minimum, and keep the existing
code as the fallback:

```rust
#[rustversion::since(1.99)]
pub fn new(slice: Vec<T>) -> Self {
    let (ptr, len, capacity) = slice.into_parts();
    Self { ptr, len, capacity }
}

#[rustversion::before(1.99)]
pub fn new(slice: Vec<T>) -> Self {
    // the pre-1.99 implementation
}
```

Only the selected item is type-checked, so the newer side may call APIs the
minimum compiler lacks. Both sides must behave the same; a test runs whichever
one the compiler picks. Drop the `before` side when the minimum reaches the
threshold. `rustversion` is a private dependency of `miniextendr-api`, not
part of its public API: downstream packages that want the same gates depend
on `rustversion` themselves.

### R package development

```bash
just configure          # 1. Generate Makevars, config files
just rcmdinstall        # 2. Compile Rust + install R package
just devtools-test      # 3. Run R tests
```

### Choosing a local test run

Start at the repository root with the usual rv library populated
(`just worktree-sync` in a fresh worktree). Run one of these commands.

| Command | Coverage | Requirements |
|---|---|---|
| `just test-fast` | Guidance and test layout, lock preservation with fake tools, and focused minirextendr tests for exports, Git attributes and the R version floor | Existing R dependencies, Git and Cargo. Cargo stays offline. This run skips native builds and GC stress. |
| `just test-standard` | The same repository checks, a native install, the reporting regression, `just test`, `just devtools-test` and the full `just minirextendr-test` | Native build tools. Allow network access for uncached dependencies and local scaffold tests. |
| `just test-exhaustive` | Standard coverage with scaffold end-to-end tests enabled, all six targeted GC shards, cross-package install and tests, Docker webR smoke and the full step-100 GC sweep | A working Docker setup, network access, cargo-revendor and the native tools. Allow hours, particularly for the final sweep. |

The full minirextendr suite includes the three fast filters. The exhaustive
run reinstalls after documentation so the shards see the current exports.
It uses the same shard selector as CI, in six separate R processes. The
full sweep then runs all files without an inherited shard filter.

Each command prints step counts and the path to its log. It stops on the
first failed step so a failed installation cannot feed stale results to
later tests. The individual suites keep their usual all-tests behavior.
Use the [smoke process](SMOKE_TEST.md) separately for release packaging
and failure injection.

### Test output and logs

`just test`, `just devtools-test`, `just devtools-test-stress`,
`just minirextendr-test`, `just minirextendr-roundtrip` and the two
`just cross-test` suites save their test output under `$TMPDIR` (or
`/tmp`). Each run prints the log path, elapsed seconds and exit status.
Preparation steps such as configure and documentation still print normally.

The R totals count expectations, with errors included in failures, and
list skips and warnings separately. Rust counts the eight test legs.
Each R suite runs every test before returning a failed status. All Rust
legs run even if an earlier one fails. A startup error can leave the
runner without counts. Failed runs replay their log, including output
from child processes.

To stream the output as well as saving it, set `MINIEXTENDR_TEST_VERBOSE=1`.

```bash
MINIEXTENDR_TEST_VERBOSE=1 just minirextendr-test gitattributes
```

### Browsing the R reference manual

```bash
just doc-r              # → rpkg/rust-target/doc/r/miniextendr.html
just doc-all            # nightly: rustdoc + crate index + the R manual → site/public/rustdoc/
```

Renders `man/*.Rd` into one HTML page with `tools::pkg2HTML()` (base R
4.4+, a few seconds, nothing installed or loaded) after `tools::checkRd()` has
passed over the sources. Internal topics are left out unless a kept page links
to them (`MINIEXTENDR_HTML_INTERNAL=1` keeps them all) — a finding aborts the build (`MINIEXTENDR_HTML_STRICT=0`
renders anyway). Run `just devtools-document`
first when `man/` may be stale. `just doc-all` needs a nightly toolchain: it
documents the workspace crates and the rpkg bridge crate into one tree with
rustdoc's crate index page (`--enable-index-page`), copies it to the site
output, and registers the R manual on that index. `zola build` starts
`site/public/` afresh, so run it after `just site-build`; publishing the tree
from the Pages workflow is tracked in #1573. Scaffolded packages carry the
same script as `tools/build-html-reference.R`, callable from R through
`minirextendr::miniextendr_html_reference()`.

### After changing proc macros or `#[miniextendr]` attributes

```bash
just build-rpkg
```

`just gen-wrappers` runs a temporary install with `--no-R --no-test-load`.
This refreshes the source wrappers even if `NAMESPACE` still exports a
deleted or renamed function. `just build-rpkg` runs that step,
regenerates `NAMESPACE` and `man/` with roxygen2, then installs the package.
For pure R/roxygen changes, `just devtools-document` alone is enough.

### Adding a new `#[miniextendr]` function

1. Add `#[miniextendr]` to your `pub` function in a `.rs` file
2. Run the macro-change workflow above

Registration is automatic via `#[miniextendr]` -- no manual module declarations needed.

### Running R CMD check

```bash
just configure          # 1. Configure
just r-cmd-build        # 2. Build tarball
just r-cmd-check        # 3. Check the tarball
```

### Showcase package

`examples/pigworld/` is the package of the full-project tutorial. Its recipes run
the `minirextendr` functions that the tutorial teaches, from this checkout.

```bash
just showcase-build     # Regenerate wrappers, NAMESPACE and man/, then install
just showcase-test      # Run its tests
just showcase-check     # R CMD check --as-cran on its tarball
just showcase-upgrade   # Bring its scaffold files in line with the templates
just tutorial-check     # Compare the tutorial's snippets with the package
```

Its generated files are tracked. CI's Cross-Package Trait ABI and Showcase job
fails when one of them is out of date, so commit what `showcase-build` and
`showcase-upgrade` change after an edit to the wrapper generator or to the
templates.

### Cross-package tests

```bash
just cross-install      # Build and install producer.pkg + consumer.pkg
just cross-test         # Run cross-package trait ABI tests
```

Both packages install into `tests/cross-package/.r-lib/`, a gitignored library
inside the checkout that the cross-package recipes put first on `.libPaths()`
(inside each R session, which they start in the repo root so that rv supplies
the dependencies). Each checkout and worktree has its own copy, so parallel
checkouts never overwrite each other's installs in the user library.

### CRAN release prep

```bash
just vendor             # Regen Cargo.lock in tarball-shape, vendor deps,
                        # compress to inst/vendor.tar.xz.
just r-cmd-build        # Build tarball (depends on `just vendor`).
just r-cmd-check        # Check tarball (always check the tarball, not source dir).
```

The single signal `[ -f inst/vendor.tar.xz ]` triggers tarball-mode install
automatically; no env var to set. See [docs/CRAN_COMPATIBILITY.md](CRAN_COMPATIBILITY.md).

## Troubleshooting

### "configure: command not found"

Always invoke configure with `bash`:

```bash
cd rpkg && bash ./configure     # Correct
cd rpkg && ./configure          # May fail on some systems
```

Or regenerate from `configure.ac`:

```bash
cd rpkg && autoconf && bash ./configure
```

### "Could not find tools necessary to compile a package"

If running in a sandboxed environment, compilation commands need the sandbox disabled.

### R tests fail with "could not find function"

The function exists in Rust but isn't callable from R. Check:

1. Function is `pub`
2. Function has the `#[miniextendr]` attribute
3. Run [`just build-rpkg`](https://github.com/A2-ai/miniextendr/blob/main/justfile) to refresh and install the exports

Quick fix:

```bash
just build-rpkg
```

### Stale R wrappers after macro changes

Same fix:

```bash
just build-rpkg
```

### Permission errors during install

Use a local library path:

```bash
R_LIBS=/tmp/R_lib just rcmdinstall
```

### Lint warnings

Run [`just lint`](https://github.com/A2-ai/miniextendr/blob/main/justfile) to check source-level attributes for consistency. See [MACRO_ERRORS.md](MACRO_ERRORS.md) for interpreting lint output.

### Transient test failures in parallel runs

Running all test suites in parallel can cause races. Re-run failed suites individually:

```bash
just test               # If this fails, run specific crate tests
just clippy             # May fail during parallel configure
```

## Install modes

| Mode | When | Behavior |
|---|---|---|
| Source | `inst/vendor.tar.xz` absent | Cargo resolves through `[patch."git+url"]` to monorepo siblings, or fetches the git URL when no siblings are detected. |
| Tarball | `inst/vendor.tar.xz` present | Configure unpacks the tarball, writes `[source]` replacement to `vendored-sources`, build runs `--offline`. |

See [docs/CRAN_COMPATIBILITY.md](CRAN_COMPATIBILITY.md) for the full table.

## Sync Checks

```bash
just vendor-sync-check  # Verify vendored crates match workspace
just templates-check    # Verify templates haven't drifted from rpkg
just templates-approve  # Accept current template delta (after intentional changes)
```
