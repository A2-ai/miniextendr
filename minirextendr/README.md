# minirextendr

minirextendr is an R helper package for scaffolding and maintaining R packages
that use miniextendr for Rust <-> R interop. It provides templates, autoconf /
configure wiring, vendoring helpers, and cargo command wrappers tailored to R
package workflows.

## Installation

From GitHub:

```r
remotes::install_github("A2-ai/miniextendr", subdir = "minirextendr")
```

From a local checkout:

```r
devtools::install("minirextendr")
```

## Requirements

- Rust toolchain (>= 1.88) on `PATH`
- `autoconf`
- A working R build toolchain

## Quick start

Create a new standalone miniextendr package:

```r
library(minirextendr)
create_miniextendr_package("path/to/pkg")
```

Create a monorepo with a Rust workspace and embedded R package:

```r
library(minirextendr)
create_miniextendr_monorepo("path/to/project")
```

To see generated R wrappers and check both Rust projects in VS Code or
Positron, run `use_vscode("path/to/project")` from R. It merges settings into
`.vscode/settings.json`. For a nested R package, pass its relative path with
`rpkg_subdir = "r/bindings"`.

Or add miniextendr scaffolding to an existing package/project:

```r
library(minirextendr)
use_miniextendr()
```

## Use an R system library from Rust

```r
minirextendr::use_r_system_deps("zlib")                 # adds libz-sys
minirextendr::use_r_system_deps(c("blas", "lapack"))    # adds both bindings
minirextendr::use_r_system_deps("zstd", add_crates = FALSE)
```

The selection is saved in DESCRIPTION and used by ordinary package installs.
Use `r_system_libraries()` to list the supported names and bindings.
`use_r_system_deps("all", add_crates = FALSE)` opts into all providers for
the package's existing Rust dependency graph.

## Workflow helpers

Generate build files and run the standard package workflow:

```r
miniextendr_autoconf()
miniextendr_configure()
miniextendr_build()
```

`miniextendr_build()` runs the normal pipeline:

1. `autoconf`
2. `./configure`
3. compile the Rust crate and regenerate `R/<pkg>-wrappers.R` in the source
   tree (`pkgbuild::compile_dll()`, forced wrapper generation)
4. roxygen regeneration (`devtools::document()`), then unloading the
   development namespace it leaves behind so `library()` picks up the install
5. package install (`devtools::install()`)

The R wrapper and wasm registry are written by the compile step (and by every
install), kept out of git, and shipped from disk in the package tarball.
Roxygen2 derives the tracked `NAMESPACE` and `man/*.Rd` files from the
generated wrapper, so they are current before the install ships them.

## Templates

See `inst/templates/README.md` for the standalone-package and monorepo layouts
used by the scaffolder.

The templates are derived from this repo's `rpkg/` example package and checked
with `just templates-check` / `just templates-approve` at the repo root.

Both standalone and monorepo templates use git dependencies for miniextendr
crates. For monorepo development, where you want to use local miniextendr
crates instead of git sources, add a `[patch."https://..."]` section to your
`Cargo.toml`:

```toml
[patch."https://github.com/A2-ai/miniextendr"]
miniextendr-api = { path = "../path/to/miniextendr-api" }
miniextendr-macros = { path = "../path/to/miniextendr-macros" }
miniextendr-lint = { path = "../path/to/miniextendr-lint" }
```

## Diagnostics

```r
miniextendr_doctor()              # Comprehensive project health check
miniextendr_check()               # Full R CMD check workflow (requires cargo)
miniextendr_check_static()        # Fast static check -- no Rust compile, works on un-vendored packages
```

`miniextendr_check_static()` uses `--install=fake` so `./configure` and
`cargo` are never invoked. Use it for fast iteration, sandbox environments,
or pre-vendor sanity checks. Run `miniextendr_check()` for full validation
before a CRAN submission.

After regenerating the wrappers and help, `miniextendr_check_help()`
checks that literal Rust `@examples` blocks reached the wrappers and the
intended help topics. It does not execute examples. It also follows ordinary
`mod name;` declarations from `src/rust/lib.rs` to find documented functions
and impls missing from the wrappers. A missing origin gives `wrapper = FALSE`
and `rd = NA`: the checker cannot infer the R name from a missing wrapper.
This extra scan skips conditional items rather than guessing which features
were compiled.

For a prose review, inspect differences rather than treating all of them as
errors:

```r
report <- miniextendr_check_help(
  tags = c("examples", "param", "return", "details"), error_on_loss = FALSE
)
subset(report, !wrapper | !rd)
```

A shared topic can document the same argument once for several methods.
The checker compares the contents of pipe tables and fenced code without
rendering Markdown or running inline R. Check reported differences against
the rendered page, especially for renamed arguments and shared topics.

## Vendoring

Day-to-day development does **not** need vendoring — `R CMD INSTALL .`
resolves the miniextendr git URL and crates.io deps on first build,
then reuses the cargo registry cache.

For a CRAN submission, run `miniextendr_vendor()` once before
`R CMD build`. It bundles every transitive dep into
`inst/vendor.tar.xz`:

```r
miniextendr_vendor()
```

The presence of `inst/vendor.tar.xz` is the single signal that flips
`./configure` into offline tarball mode. After producing the release
tarball, delete `inst/vendor.tar.xz` to return to source-mode dev —
otherwise subsequent installs stay locked to the vendored snapshot.

## Cargo helpers

These wrappers automatically use `src/rust/Cargo.toml` in the current project.

```r
cargo_add("serde", features = "derive")
cargo_rm("serde")
cargo_update()

cargo_init()
cargo_build()
cargo_check()
cargo_test()
cargo_clippy()
cargo_fmt()
cargo_doc(no_deps = TRUE)

cargo_search("json")
cargo_deps(depth = 2)
```

## What minirextendr generates

- Autoconf scripts and configure wrappers (`configure.ac`, `configure`,
  `configure.win`)
- Rust files (`Cargo.toml`, `lib.rs`, `build.rs`)
- Build templates (`src/Makevars.in`, `src/stub.c`)
- Package docs and ignore files (`.Rbuildignore`, `.gitignore`)
- Vendored miniextendr crates under `vendor/`

## License

MIT (see `LICENSE`).
