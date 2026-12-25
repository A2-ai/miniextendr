---
name: miniextendr-debugging
description: Use when a miniextendr-backed R package misbehaves — "could not find function" after adding Rust code, library() exposes nothing, configure or autoconf errors, cargo/link failures, dyn.load symbol-not-found, segfaults, suspected garbage-collector bugs, MXL lint failures, a build that suddenly ignores your Rust edits, or two builds of one package (say main and a branch) that need comparing.
---

# Debugging a miniextendr package

Work through the section that matches the symptom. When in doubt, start with:

```r
minirextendr::miniextendr_doctor()
```

It checks the Rust toolchain, `src/rust/Cargo.toml`, stale
`inst/vendor.tar.xz`, missing `src/rust/.cargo/config.toml`, stale generated
files, `NAMESPACE`, and git hooks — most "weird" states show up here.

## "could not find function" / new function invisible in R

Check in order:

1. The function is `pub` **and** has `#[miniextendr]`.
2. Its module is reachable from `lib.rs` (`mod my_module;` present —
   unreachable modules are silently skipped).
3. Rebuild the whole chain: `minirextendr::miniextendr_build()`. A new export
   needs wrappers regenerated *and* `NAMESPACE` updated *and* an install;
   `miniextendr_build()` does all three, in that order.
4. Restart R. An already-loaded package image doesn't pick up the new `.so`.

## `library(pkg)` exposes nothing (empty namespace)

Usually the namespace was never documented: every install regenerates
`R/<pkg>-wrappers.R`, but only roxygen2 writes the `export()` lines into
`NAMESPACE`. Run `minirextendr::miniextendr_build()`, which documents and then
installs, and restart R.

Check the install log too. `Generating R wrappers from <pkg>.so` means the
wrappers were written; its absence on a Rust change means the shared library
was not relinked.

## Rust edits silently ignored

Almost always the **vendor latch**: `inst/vendor.tar.xz` is present in the
source tree, so `./configure` selected offline *tarball* mode and the build
compiles the vendored copies, not your tree. Only `miniextendr_vendor()`
creates the file (`miniextendr_build_tarball()` removes it again when it
finishes), so a leftover comes from a standalone vendor step or an interrupted
release build. Fix:
`minirextendr::miniextendr_clean_vendor_leak()`, then
`minirextendr::miniextendr_build()`.

## configure problems

- `configure: command not found` → generate it: `autoconf` (or
  `minirextendr::miniextendr_autoconf()`), then `bash ./configure`.
- Always invoke as **`bash ./configure`** — bare `./configure` runs under
  `#!/bin/sh` and produces spurious errors in the config-command passthrough.
- autoconf missing → `brew install autoconf automake` /
  `apt-get install autoconf automake`.
- `src/Makevars` or `src/rust/.cargo/config.toml` missing → run
  `bash ./configure` again; they are generated per install mode.
- `configure: error: inst/vendor.tar.xz has no vendor/.cargo-config.toml` →
  the vendor archive was not made by cargo-revendor (for example a plain
  `cargo vendor` packed by hand), so configure cannot map the vendored sources.
  Rebuild it with `minirextendr::miniextendr_vendor()`, then rebuild the
  package tarball.

## clangd cannot find Rinternals.h in src/r_shim.h

Run `R CMD config --cppflags` with the R used to build the package. A
compilation database can omit the header when no C file includes it.
Add the returned include flag to your **local** clangd configuration for
this package. For example, if R prints `-I/path/to/R/include`, use this
in `src/.clangd` (merge with any existing settings).

```yaml
CompileFlags:
  Add: ["-I/path/to/R/include"]
```

Keep machine-specific paths local. Exclude `src/.clangd` from Git and
add `^src/\.clangd$` to `.Rbuildignore` if you use the project file.
Run `clangd --check=src/r_shim.h` from the package directory to verify.

## Cargo build / link failures

- A `path = "../../../core"` dependency outside the package fails once an
  installer copies the package directory alone: configure stops with
  `bootstrap.R did not run for this build` and names the missing path (an older
  `configure.ac` lets cargo fail with `failed to load manifest for dependency`).
  Keep the relative path; `bootstrap.R` stages the crate into the package while
  the repository is present. Install with rv 0.23.0 or later (git source plus
  `directory`), pak with a repository ref and a subdirectory
  (`pak::pak("owner/repo/rpkg")`), or `devtools::build()` in the checkout and
  install that tarball. An absolute path resolves only on your machine.
- `Cargo.lock` shape errors in tarball mode →
  `minirextendr::miniextendr_repair_lock()`.

### dyn.load: "symbol not found in flat namespace" (macOS) / "undefined symbol" (Linux)

R links the Rust staticlib into `<pkg>.so` with `-undefined dynamic_lookup`,
and `dyn.load()` resolves *every* referenced symbol eagerly (`RTLD_NOW`).
A symbol that a dependency references but never calls (e.g. a C API removed
by a newer toolchain) passes `cargo test` yet breaks `dyn.load`.

Diagnose — symbols undefined in the archive and provided by nothing you link:

```sh
LIB=$(find . -name 'lib*.a' -path '*rust*' | head -1)
comm -23 <(nm -u "$LIB" | awk '{print $NF}' | sort -u) \
         <(nm -g --defined-only "$LIB" | awk '{print $NF}' | sort -u)
```

Fix: add abort-on-call stubs to `src/stub.c` for the genuinely unreachable
symbols:

```c
#include <stdlib.h>
void TheMissingSymbol(void) { abort(); }
```

The `.so` then loads; if the "impossible" path is ever hit, it aborts loudly.
Remove the stub when the upstream dependency drops the reference.

## Segfaults

```sh
R -d lldb -e 'mypkg::crashing_fn(args)'
# at the (lldb) prompt: run
# after the crash: bt          — backtrace
#                  frame select N / p variable
```

On Linux use `R -d gdb`. If the backtrace lands in R's garbage collector or
in allocator corruption (frames mentioning gc, SET_VECTOR_ELT on a freed
object, or `malloc` internals), suspect a protection bug — next section.

## GC bugs (use-after-free of R objects held in Rust)

Signature: crashes that appear "sometimes", only under load, or only on CI
(`malloc(): unsorted double linked list corrupted`, `caught segfault`).
Cause: an SEXP held in Rust state (a `Vec<SEXP>`, cached field, builder)
without R protection, collected when a later allocation triggers GC.

Deterministic reproduction with GC torture — **load the package first, then
enable torture** (enabling first crashes unrelated package-load paths):

```r
library(mypkg)
gctorture(TRUE)
mypkg::suspect_fn(args)   # repeat a few times
gctorture(FALSE)
```

For a whole-suite sweep use `gctorture2(step = 100)` (≈100× slowdown, still
catches most bugs) around `testthat::test_dir()`. In Rust, fix by rooting the
value: `OwnedProtect` / `ProtectScope` from `miniextendr_api` (RAII
protect/unprotect), never a raw unprotected SEXP across allocations.

## MXL lint failures (from `build.rs`)

The framework lints your crate during `cargo build`. Each finding is a cargo
`warning:` line naming the rule; the build still succeeds. The rules you will
actually meet:

- **MXL301** — `_unchecked` FFI call outside a known-safe context (ALTREP
  callback, `with_r_unwind_protect`, `with_r_thread`). Use the checked
  variant, or move the call into one of those contexts.
- **MXL305** — raw R evaluation (`Rf_eval`, `R_CheckUserInterrupt`, …) in a
  `#[miniextendr]` body: an R error there jumps over your Rust frames.
  Evaluate through `RCall::eval` or `eval_with_handlers` instead.
- **MXL306** — a raw `SEXP` still in use after another R allocation. Root it
  with `ProtectScope` / `OwnedProtect` when you create it.

Mistakes in a single annotated item are compile errors instead: a parameter
named after an R reserved word (`repeat`, `next`, `TRUE`, …), an `@export` tag
on a function that isn't `pub`, `internal` next to `noexport`.

Escape hatch for exploration only: `MINIEXTENDR_LINT=0 cargo check`.
Violations are real defects — fix before committing.

## Panics show the wrong location / errors look generic

Rust panics become classed R conditions (`rust_condition_value` →
`.miniextendr_raise_condition`). Use `tryCatch(..., error = function(e) ...)`
normally; `conditionMessage(e)` carries the panic message. If you see a raw
pointer or corrupted object instead of an error, you are calling a generated
wrapper that was hand-edited — regenerate (`miniextendr_build()`), never edit
`R/<pkg>-wrappers.R`.

## R CMD check hangs at "checking tests" (Windows)

A dependency spun up a multi-threaded Tokio runtime; worker threads keep
Rterm's stdout pipe open forever. Build a `current_thread` runtime instead:

```rust
let rt = tokio::runtime::Builder::new_current_thread().enable_all().build()?;
rt.block_on(async { /* ... */ });
```

## Comparing two builds of the same package

Two builds of a package, such as one from `main` and one from a branch, share
its name, so one R session cannot hold both.

- Install each build into its own library: `R CMD INSTALL -l <lib> <pkg-dir>`.
- Run each build in its own R process:
  `Rscript -e 'library(pkg, lib.loc = "<lib>"); ...'`. Print
  `getNamespaceInfo("pkg", "path")` so the output shows which build ran.
- Once `pkg` is loaded, `library(pkg, lib.loc = "<other lib>")` does nothing
  and gives no warning. The first build stays loaded.
- `unloadNamespace("pkg")` leaves the package's shared object loaded. Loading
  the other build then loads a second `pkg.so` next to it, so two copies of the
  Rust code and its statics (logger, thread pools, registries) live in one
  process, and `getLoadedDLLs()[["pkg"]]` names the first one.
- A plain `library(pkg)` takes the first library on `.libPaths()` that has the
  package. A stale copy in the user library shadows a fresh build installed
  elsewhere, such as an rv project library.
- In a checkout whose `.Rprofile` activates rv, `R CMD INSTALL` of an exported
  copy can fail at lazy loading ("there is no package called 'cli'") when that
  rv library is empty. Run it with `R_PROFILE_USER=/dev/null` and `R_LIBS` set
  to a library that has the dependencies.

## Escalation checklist

Before filing an issue against miniextendr:

1. `minirextendr::miniextendr_doctor()` output attached.
2. Reproduced after `miniextendr_clean_vendor_leak()` + fresh
   `miniextendr_build()`.
3. For crashes: `lldb`/`gdb` backtrace and, if GC-shaped, a
   `gctorture(TRUE)` minimal repro.

Full manual: https://a2-ai.github.io/miniextendr
