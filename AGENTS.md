@/Users/elea/.codex/RTK.md

# miniextendr

Rust-R interoperability framework for building R packages with Rust backends.

## Principles

- **No backwards compatibility**: unreleased project — remove deprecated code, don't shim around it.
- **Simple over complex**: only make changes directly requested or clearly necessary. Trust the framework — no defensive error handling for internal invariants.
- **Fix warnings you see**: no "known issues". Every warning, lint, or test failure gets fixed, even if pre-existing and unrelated. Leave the code cleaner than you found it.
- **Deferred items = GitHub issues**: any scope cut, known limitation, or partial fix needs `gh issue create` referenced in the PR. No "out of scope" without a tracked issue. Before creating one, run `just issues-refresh`, read `ISSUES/_open-index.json` end-to-end, then search/read the relevant `ISSUES/issue-*.md` bodies and `ISSUES/_closed-index.json` for overlap.
- **`just` is maintainer-only**: end-user packages must build via `configure.ac` / `tools/*.R` / standard R mechanisms. Never require `just` in scaffolded packages.
- **`configure.ac` never mutates sources**: don't rewrite Cargo.toml / Cargo.lock / .rs during `./configure` — dirties VCS. Use `cargo revendor --freeze` at vendor time.
- **`configure.ac` must not call `minirextendr::*`**: put helpers in `tools/` and invoke via `Rscript tools/foo.R`.
- **Edit `.in` templates, not generated files**:
  - `rpkg/src/rust/.cargo/config.toml` ← the `cargo-config` block in `rpkg/configure.ac`
  - `rpkg/src/Makevars` ← `rpkg/src/Makevars.in`
  - `rpkg/src/miniextendr-win.def` ← `rpkg/src/win.def.in`
  - `rpkg/configure` ← `rpkg/configure.ac` (then `autoconf`)
  - `rpkg/src/stub.c` — static, no substitution.
- **Collect all errors in vectorized ops**: don't bail on first failure — give users one batched diagnostic.
- **Flat plans, no phases**: list work in flat priority order, not "Phase 1/2/3".
- **Prefer `From`/`TryFrom` over `as` casts**: propagate the error rather than silently truncating.
- **No run-time panics over the R version**: a feature a user's R lacks must never surface as a panic when their package runs. Use an R-version cfg (`r_4_5`, `r_4_6`) so the build either uses an older API that gives downstream packages the same interface, or fails to compile with a message saying why (a marker-trait bound with `#[diagnostic::on_unimplemented]`, like `CustomConnections`, #2461). Packages get the cfgs through `miniextendr_lint::build_script()`. See `docs/NONAPI.md`, "R-version cfgs".

### Rust/FFI gotchas

- **`DataFrame` (view) vs `BuiltDataFrame` (owned) split (#1128)**: `DataFrame` is a cheap `Copy` **view** over a bare SEXP with no GC root (sound only while an R `.Call` frame or a `ProtectScope` keeps it reachable). Every **Rust-side constructor** returns `BuiltDataFrame`, an owned RAII handle that roots the frame through a `Preserved` (`R_PreserveObject`/`R_ReleaseObject`, `!Send`): `IntoDataFrame::into_dataframe`, `SerdeRowBuilder::finish`, `DataFrame::builder().build()`, serde `*_to_dataframe`, `NamedList::as_data_frame`. It `Deref`s to `DataFrame` and returns to R via `IntoR`. `!Send` means it can't leave R's main thread — build+read+drop it there. The **editing** methods also return rooted handles (#1247): the new-frame producers (`drop`/`select`/`select_rows`/`prepend_column`/`with_column`) return `BuiltDataFrame`, with inherent forwards on `BuiltDataFrame` for the whole editing set, so constructor→edit chains are rooted at every link. `rename` and `strip_prefix` also return rooted frames and preserve the input. Remaining footgun: hand-smuggling the view out of a handle (`*built`) then letting the handle drop. `column: SEXP` args to `with_column`/`prepend_column` must be caller-rooted across the call.
- **Pointer provenance**: cache `*mut T` via a mutable path (`&mut T`, `Box::into_raw`, `downcast_mut`, `ptr::from_mut`). Never write through a `cached_ptr` derived from `&T` / `downcast_ref` — UB under Stacked Borrows.
- **`cargo package` for workspace resolution**: when vendoring, let `cargo package` expand workspace inheritance — never hard-code workspace dependency replacements.
- **m4 in `AC_CONFIG_COMMANDS`**: `$1` is empty (use `$0` or avoid `sh -c`). Escape `[` / `]` in sed/grep as `@<:@` / `@:>@`.
- **Windows paths in TOML**: forward slashes only. Strip `\\?\` prefix from `canonicalize()` output before writing.
- **macOS tar xattrs**: set `COPYFILE_DISABLE=1` when creating tarballs to avoid Apple metadata warnings on Linux/Windows GNU tar.
- **`cargo-revendor`**: standalone workspace (excluded from miniextendr workspace). Build/test via `just revendor-build`/`just revendor-test`. `--freeze` resolves `Cargo.toml` against `vendor/` only.

### `just` vs raw `cargo`

Always use `just check/clippy/test/fmt/vendor/lint` — the recipes iterate every manifest in the multi-crate workspace (root, `rpkg/src/rust`, `tests/cross-package/*`, `examples/pigworld/src/rust`) with the correct `[patch.crates-io]` overrides. Raw `cargo --workspace` only sees the top-level manifest.
If a maintainer task needs a missing recipe, add it to the justfile and use
it rather than falling back to a one-off command.

For focused iteration, use `just test-api` for the runtime or `just test-macros`
for proc-macro unit tests. Both forward Cargo arguments and test filters.
Use `just test-ui` for compiler snapshots and `just test` for the full suite.

Development recipes that can rewrite `rpkg/src/rust/Cargo.lock` use
`[script("bash", "scripts/with-rpkg-lock.sh", "bash")]` to restore their exact
starting file on exit. Never auto-call `cargo-lock-restore`: it is an explicit
reset to the Git index and discards unstaged edits. Put lock-mutating dependency
steps inside the guarded recipe body so its snapshot precedes them (#1992).
Release build and check recipes use
`scripts/with-rpkg-release.sh` to preserve the manifest, lockfile,
pre-freeze snapshot, vendor directory and archive, and run Cargo in release mode.

**Interactive iteration**: prefer `cargo-limit` aliases (`cargo lcheck/lclippy/ltest/lbuild`) — they truncate output to the first few errors. Install with `just dev-tools-install`. CI and `just` recipes keep plain `cargo` (CI needs full output + `-D warnings`).

## Project Structure

```
miniextendr-api/      # Runtime (FFI, ExternalPtr, ALTREP, conversions)
miniextendr-macros/   # Proc macros (#[miniextendr], derives; naming in src/naming.rs)
miniextendr-bench/    # Benchmarks (separate workspace member)
miniextendr-lint/     # Static analysis
miniextendr-engine/   # Standalone R embedding (REngine) for Rust binaries/tests
cargo-revendor/       # Standalone cargo subcommand (not in workspace)
rpkg/                 # Example R package (installed as `miniextendr`)
minirextendr/         # Pure R scaffolding helper
examples/pigworld/    # Showcase R package, the subject of the site's full-project tutorial
tests/cross-package/  # producer.pkg / consumer.pkg — trait ABI tests
site/                 # Zola docs → GitHub Pages
docs/                 # Public manual sources for GitHub Pages
docs-internal/        # Maintainer procedures, excluded from the manual
upstream/             # Tracked notes on other projects' issues that affect us (see Reviews)
background/           # Reference docs (gitignored)
```

Every directory that has a `CLAUDE.md` has a sibling `AGENTS.md`: each
**subdirectory** one is a one-line `@CLAUDE.md` import (codex's include
mechanism), so it inherits that `CLAUDE.md` verbatim with no drift — when a new
`CLAUDE.md` is added, drop a matching `@CLAUDE.md` `AGENTS.md` beside it. This
**root** `AGENTS.md` is a hand-kept mirror of the root `CLAUDE.md`, not an
import: a project-wide rule changed there must be mirrored here by hand. CI
enforces the structural invariant (sibling presence, no orphans, the
`@CLAUDE.md` import line) via `just agents-md-check` (Sync Checks job); prose
parity of this root mirror stays hand-maintained.

## Build Commands

```bash
# Rust
just check / test / clippy / fmt / lint

# rpkg (R package)
just configure           # REQUIRED before any R CMD operation (dev mode)
just gen-wrappers        # Refresh the wrappers and wasm registry in the source tree
just build-rpkg          # Configure, refresh wrappers and docs, then install
just rcmdinstall         # Quick install when NAMESPACE is current
just devtools-document   # roxygen2 → NAMESPACE + man/ (always runs)
just devtools-test       # R tests
just r-cmd-build         # Build tarball
just r-cmd-check         # Check built tarball (save to log — see Capturing Output)
just devtools-check      # Check, preserving output in rpkg-check-output/

# R dependencies (rv): add with `rv add <pkg>`
just r-deps-check        # fails when a tracked R file uses a package rv.lock lacks

# CRAN release prep (only step needed; configure auto-detects tarball mode)
just vendor              # regen Cargo.lock in tarball-shape, vendor deps, compress to inst/vendor.tar.xz

# Cross-package
just cross-install / cross-test   # install and exercise the in-place trait-ABI fixtures

# Showcase package (examples/pigworld): its generated files are tracked, and its code is quoted in the tutorial
just showcase-build / showcase-test / showcase-check   # regenerate + install / test / R CMD check the tarball
just showcase-upgrade    # after a template change, once that is committed
just tutorial-check      # compare the tutorial's snippets with the package

# minirextendr
just minirextendr-install / minirextendr-test / minirextendr-check

# Site
just site-build / site-serve   # http://127.0.0.1:1111

# LLM-ready Rust API corpus
just llm-docs / llm-docs-check
```

**R recipes start R in the repo root.** The root `.Rprofile` activates rv only
for an R started there; an R started in `rpkg/` or `tests/cross-package/` gets
the personal library and its roxygen2. So the cross-package R recipes carry
`[working-directory("../..")]` and take package paths as arguments, and
`just configure` runs `bash ./configure` from a root R, whose `R_LIBS_USER` /
`R_LIBS_SITE` (set by rv's `activate.R`) configure's own Rscript calls inherit.
rv's `activate.R` replaces `.libPaths()` and drops `R_LIBS`, so prepend an extra
library inside the session: `.libPaths(c(lib, .libPaths()))`.

### Configure is mandatory

Always `bash ./configure` (not bare `./configure` — `#!/bin/sh` causes spurious errors in `AC_CONFIG_COMMANDS` passthrough). Configure:
1. Generates `Makevars` from `.in` templates
2. Auto-detects install mode (source vs tarball) from `[ -f inst/vendor.tar.xz ]`
3. Writes `.cargo/config.toml` per mode (source: `[patch."git+url"]` for monorepo siblings or empty; tarball: `[source]` replacement to `vendored-sources`)
4. Does **not** create `inst/vendor.tar.xz` — that's `just vendor`

Package loads as `library(miniextendr)`, not `library(rpkg)`. Always check the **built tarball**, not the source dir (R CMD check on a source dir skips `Authors@R` → `Author/Maintainer` conversion).

### Install modes (source vs tarball)

| Mode | Triggered when | What configure does |
|---|---|---|
| **Source** | `inst/vendor.tar.xz` absent | No vendoring. In monorepo: writes `[patch."git+url"]` → workspace siblings. Otherwise: minimal config, cargo follows git URL. |
| **Tarball** | `inst/vendor.tar.xz` present | Unpacks tarball, writes `[source]` replacement to `vendored-sources`, build is offline. |

That's the entire decision. No `NOT_CRAN`, no `FORCE_VENDOR`, no `PREPARE_CRAN`, no `BUILD_CONTEXT`. Neither configure nor `bootstrap.R` vendors (`bootstrap.R` only stages path dependencies outside the package); only `just vendor` / `miniextendr_vendor()` create the file, run by the release builds (`just r-cmd-build`/`r-cmd-check`, `miniextendr_build_tarball()`/`miniextendr_check()`). See `docs/CRAN_COMPATIBILITY.md`.

## Development Workflow

### After Rust changes (especially macro changes)

```bash
just build-rpkg
```

Run `just build-rpkg` whenever Rust changes the R wrappers, including
proc-macro roxygen edits and added, removed or renamed exports. It configures
the package and runs `gen-wrappers`, a temporary install with
`--no-R --no-test-load`. This refreshes the source wrappers and wasm registry
without loading the old `NAMESPACE`. Then `devtools-document` runs roxygen2 and
`rcmdinstall` installs the package once with its new exports and help.

To update only the generated files, run `just gen-wrappers devtools-document`.
For pure R/roxygen edits use `just devtools-document`. Use `just rcmdinstall`
for a quick install when the namespace and docs are current.

Generated documentation (`NAMESPACE`, `man/*.Rd`) must be committed in sync
with the Rust changes that produced it. `rpkg/R/miniextendr-wrappers.R` and
`rpkg/src/rust/wasm_registry.rs` are gitignored and regenerated during install;
they must be present on disk when building the tarball, not committed.

The pre-commit hook (`.githooks/pre-commit`) guards the tarball-shape Cargo.lock,
runs `scripts/committed-artifacts-check.sh --staged` on the staged files, and
runs `just fmt-check` when a `.rs` file is staged. Format with `just fmt`, not
plain `cargo fmt --all`, which skips rpkg, pigworld and the cross-package crates.
Enable once per clone: `git config core.hooksPath .githooks`.

### Adding a `#[miniextendr]` function

1. `pub fn` with `#[miniextendr]` — registration is automatic via linkme `#[distributed_slice]`, no module macro needed
2. Module must be reachable via `mod` from `lib.rs` (`#[cfg(feature = "foo")]` on `mod` declaration is sufficient for feature-gated modules)
3. `just build-rpkg`

Build sequence: `Makevars` → `cargo build --lib` (staticlib) → R links `$(SHLIB)` → `Rscript ../tools/write-wrappers.R $(SHLIB)` (after a relink or a change to the package’s hand-written R files) → `dyn.load` + `miniextendr_write_wrappers` → `R/miniextendr-wrappers.R` + `src/rust/wasm_registry.rs` (rewritten only on content change; the stamp `rust-target/.miniextendr-wrappers` records the pass).

### Stress-test GC discipline

Any change that adds a path holding an SEXP across allocations (`Vec<SEXP>` / sidecars / generic-list buffers) needs a `gctorture(TRUE)` pass before commit: run `just devtools-test-stress` (or the per-function gctorture harness in `docs/GCTORTURE_TESTING.md`), and pair the feature with a no-arg `gc_stress_<feature>()` fixture in `rpkg/src/rust/gc_stress_fixtures.rs`.

A path that builds a container from n inputs (a list, data-frame, call or serde builder) gets a headroom test. Code that keeps one protect-stack entry per element passes small tests and overflows at R's `--max-ppsize` (50 000 by default) with `protectStackOverflowError`. `miniextendr_api::protect_headroom::with_protect_headroom(free, f)` runs `f` with only `free` entries left, so run the path at ~5 000 elements under 1 000 free entries: `rpkg/tests/testthat/test-protect-headroom.R` (through `miniextendr:::protect_headroom_call(free, f)`) or `miniextendr-api/tests/protect_headroom.rs`. Build the input outside the call under test: R's evaluator takes entries too. See `docs/GC_PROTECT.md`.

The gctorture-heavy testthat blocks are **opt-in**. They run only when
`MINIEXTENDR_STRESS` is true (`true`/`TRUE`/`T` as parsed by `as.logical()`,
so `1` leaves them off, see `rpkg/tests/testthat/helper-gc-stress.R`).
`just devtools-test` skips them. `just devtools-test-stress [FILTER]` turns
them on. After `just build-rpkg`, `just test-installed-stress [FILTER]` runs
against this worktree's installed package without rebuilding it. In CI only the sharded `r-stress-tests` job and the manual full
sweep set the variable. **Label any PR that adds SEXP storage `gc-stress`.**
All six shards run on the weekly schedule, `v*` tags, manual dispatch and
matching R changes on PRs labeled `gc-stress`. Ordinary pushes to `main`
skip them. See `docs/GCTORTURE_TESTING.md`.

For R changes, PRs and pushes to `main` check R 4.4 and release (through
the CRAN-like check, #2343). The weekly schedule, `v*` tags and manual
dispatch add oldrel, devel and three heap-check rounds. PR labels select
individual R versions (`oldrel`, `oldrel/N`, `devel`, `next` as spelled by
rig and `setup-r`). `full-ci` adds oldrel and devel only. Use `heap-check`
for the rounds. Label a PR that touches R-version cfgs (`r_4_5`, `r_4_6`)
`oldrel`. These labels still require an R-path change.

For webR paths, PRs check the image pins. Add `webr` to run the wasm32
checks, install and smoke tests. Pushes to `main` check the pins and wasm32
builds. Weekly, `v*` tag and manual webR runs include the install and smoke
tests. The Windows R CMD check runs only on PRs labeled `windows` and is
non-gating while Windows support is deferred (#1654). The MSRV job
(`cargo check` on the declared `rust-version`) runs only on `v*` tags,
`workflow_dispatch` and PRs labeled `msrv`. Add `msrv` to a PR that raises
the floor or adopts a newer std API.

CI and webR runs read the PR's labels when they start; neither workflow runs
on label events. A label added or removed later re-runs or cancels the head
commit's run (`.github/workflows/pr-labels.yml`, `scripts/pr-label.sh`), so a
run that skipped everything never replaces real results in the check list.

### Reproducing CI clippy before PR

Run `just clippy-ci` before pushing. Unlike `just clippy`, it runs all three
root workspace CI configurations with `-D warnings`:

- `clippy_default`: `cargo clippy --workspace --all-targets --locked -- -D warnings`
- `clippy_all`: same + `full-codegen` and a curated integration feature list — read the list from `INTEGRATION_FEATURES` in the top-level `env:` of `.github/workflows/ci.yml`; hard-coding it here drifts (it already has). The Rust tests job runs `miniextendr-api`'s tests with the same list plus `nonapi,connections,indicatif,arrow,log` (#2394)
- `clippy_all_s7`: same list with `full-codegen-s7` (the `s7-default` mutex side) instead of `full-codegen`

`--all-features` fails (`r6-default` and `s7-default` are mutually exclusive). CI runs a newer toolchain, so lints like `collapsible_match`, `manual_checked_ops` can fire on CI with green local. Reproduce all three before pushing.

The root `clippy.toml` sets `avoid-breaking-exported-api = false`, so the lints clippy normally skips on `pub` items (`wrong_self_convention`, `upper_case_acronyms`, …) fire there too. The root `Cargo.toml`'s `[workspace.lints.clippy]` also turns on the off-by-default lints of that set (`trivially_copy_pass_by_ref`, `needless_pass_by_ref_mut`, `unnecessary_wraps`, `unused_self`, `ref_option`, …) for every workspace crate (`[lints] workspace = true`; rpkg and the cross-package crates are separate workspaces). Fix the item; a deliberate exception carries `#[expect(clippy::<lint>, reason = "...")]` at the item, e.g. an R C-header name keeps its spelling under `upper_case_acronyms` (#2432).

The macros, engine, lint and CLI crates also warn on `clippy::unwrap_used` outside tests, through an attribute in their `lib.rs` / `main.rs`; `miniextendr-api` will follow (#2455). For input a caller controls, return the error or raise a condition with a message the caller can act on; for an invariant, write `.expect("<why it holds>")`. The engine, lint and CLI crates warn on `expect_used` too. `just clippy-unwraps` lists both kinds in the others.

### sccache + `[profile.dev] incremental`

CI uses sccache with `CARGO_INCREMENTAL=0`. Setting `[profile.dev] incremental = false` in a workspace's `Cargo.toml` jumps sccache hit rate to ~100% (incremental builds poison cache keys with per-invocation hashes). Trade-off: loses local incremental compilation — usually worth it for CI and agent worktrees (`cargo clean` often). Not set project-wide currently — flag in PR description if changing.

### `inst/vendor.tar.xz` is not tracked

Gitignored — generated in CI (every R CMD check runs `just vendor` first) and at release time. Tracked tarballs caused binary merge conflicts, 22 MB/commit bloat, and stale-after-rebase drift. Regenerate locally with `just vendor` — cheap and deterministic from `Cargo.lock` + workspace sources.

Never commit it or any other build artifact: CI's Generated Files Check (`just committed-artifacts-check`, `scripts/committed-artifacts-check.sh`) fails when the tree or any commit in a PR or push adds a `vendor.tar.xz`, a `vendor/` or `target/` path, R CMD output, or a file over 5 MiB. Deleting the file in a later commit doesn't pass it, because rebase-merge would still land the adding commit. The CRAN-like check uploads the vendored source package as the `miniextendr-source-package` workflow artifact on non-PR runs that reach it (docs-only pushes skip that job). It is for native installs only: the job does not regenerate `wasm_registry.rs`, so it is not a webR input.

## Generated artifacts (do not hand-edit, do not count toward LoC)

- `rust-llm-docs/generated/*.md` — LLM-ready Rust API digests and trait-impl
  inventories. **Gitignored**: every public-API change rewrote them, so they
  conflicted on almost every open PR. Regenerate on demand with `just llm-docs`;
  `just llm-docs-check` runs the renderer tests and then regenerates, failing
  on any rustdoc item kind the renderer does not cover. Both run
  `cargo +nightly doc` (rustdoc JSON is unstable), so they need an installed
  nightly; `just llm-docs nightly-YYYY-MM-DD` picks a dated one.
- `rust-llm-docs/generated/type-matrix.{json,html,pdf}` + `type-matrix-<page>.svg` —
  every miniextendr type and every std / third-party type it converts, color-coded
  by capability, macro awareness and doc / test coverage. Gitignored like the
  corpus; `just type-matrix` builds it (nightly + typst).
- `rpkg/src/rust/wasm_registry.rs` (~13K lines) — wasm32-target substitute
  for linkme `#[distributed_slice]` tables. Auto-generated by
  `miniextendr_write_wasm_registry` (registered as a C-callable, see
  `miniextendr-api/src/registry.rs`). **Gitignored** (regenerated on every
  host `R CMD INSTALL`) — like `inst/vendor.tar.xz`, it caused constant merge
  conflicts. It ships in the tarball **from disk** (`.Rbuildignore` does not
  exclude it); `just r-cmd-build` regenerates it first so the built tarball is
  complete. wasm-from-tarball has NO regeneration fallback (the wasm module is a
  SIDE_MODULE host R cannot dyn.load), so a missing/stub copy silently breaks it.
- `rpkg/R/miniextendr-wrappers.R` (~32K lines) — the R-callable layer, generated
  by the same host pass. **Gitignored** for the same reason. Every native
  install, tarball installs included, regenerates it from the `.so` it links;
  `just r-cmd-build` ships it for wasm. Regenerate locally with `just gen-wrappers`.
- `rpkg/tools/cargo-features` — the Cargo features the wrappers were generated
  with, written by `tools/write-wrappers.R` in the same pass (not in a release
  tarball install). **Gitignored**, ships in the tarball from disk; a release
  tarball's `configure` builds with it when `CARGO_FEATURES` is unset (#1664).
- `NAMESPACE` + `man/*.Rd` — derived (by roxygen2) from the regenerated
  wrappers.R + hand-written R. **Still tracked** (small, low-conflict). Run
  `just build-rpkg` after macro changes
  and commit them. CI's `just wrappers-sync-check` regenerates wrappers.R then
  git-diffs NAMESPACE + man to catch drift.

## Key Concepts

- **Execution model**: generated Rust runs on R's main thread inside
  `R_UnwindProtect`; there is no worker thread (removed in #2117). R API calls
  happen only on that thread: `with_r_thread` runs its closure inline there and
  panics on any other thread (Rayon, `std::thread`), so parallel code computes
  on plain Rust data and hands the result back to the main thread.
- **ExternalPtr**: Box-like owned pointer over `EXTPTRSXP`. Stores `Box<Box<dyn Any>>` — thin ptr in `R_ExternalPtrAddr` → fat ptr on heap (carries `Any` vtable). Type safety via `Any::downcast`, not R symbols. Non-generic `release_any` finalizer. Handles resolve the current storage when borrowing because a consuming method can replace it. Every read is checked (#2106): a `#[miniextendr]` fn takes `&T` / `&mut T` (or the views `ExternalPtrRef` / `ExternalPtrMut`) and the wrapper borrows the `RefCell` for the call; an `ExternalPtr<T>` handle has no `Deref` and reads through `borrow()` / `borrow_mut()`.
- **TypedExternal**: R-visible type name (`TYPE_NAME_CSTR` display tag, `TYPE_ID_CSTR` errors). Not authoritative for type safety — `Any::downcast` is.
- **ALTREP**: Single-struct pattern, no wrapper. Three paths:
  - *Slice field* — a bare `#[derive(Altrep)]` on a struct with a `[T; N]` / `Vec<T>` / `Box<[T]>` / `&'static [T]` field: the element type picks the vector through the hidden `AltrepElement` (natives in place, `bool`, `String`, `RFactor` enum → factor, `MatchArg` enum → character); a family derive on such a field converts with `Coerce` (#2363). Generic structs get one class per instantiation, registered lazily, no `serialize` (#2364)
  - *Field-based derive* — `#[derive(AltrepInteger)]` with `#[altrep(len = "field", elt = "field", class = "Name")]` generates everything
  - *Manual* — `#[altrep(manual)]` generates lowlevel traits + registration; user writes `AltrepLen` and `Alt*Data`; a bare `#[derive(Altrep)]` with `manual` registers only
  - `AltrepExtract` trait abstracts data extraction (blanket impl for `TypedExternal`; override for custom storage)
  - `#[miniextendr]` on 1-field structs is **removed** — use derives
- **R_UnwindProtect**: catch an R exit at the individual operation with
  `call_unwinding` or `eval_with_handlers` so surrounding Rust values drop.
  A raw longjmp can skip Rust frames before the outer wrapper sees it.
- **GC**: `OwnedProtect` / `ProtectScope` for RAII protect/unprotect
- **Dots (`...`)**: `_dots: &Dots`, or `name: ...` for a custom name; `rest: LazyDots` passes them unforced (`environment()` instead of `list(...)`: empty elements, `expr(i)`, `force(i)`, #1892). See `docs/DOTS_TYPED_LIST.md`.
- **typed_list!**: `#[miniextendr(dots = typed_list!(...))]` validates and creates `dots_typed`
- **`impl Trait`**: return position only (`-> impl IntoR`). Argument position fails type inference (E0283 across `let` bindings for `TryFromSexp + Trait`).
- **S4 helpers**: `slot()`/`slot<-()` live in `methods` — resolve via `getNamespace("methods")`, not `R_BaseEnv`.
- **Several impl blocks per type (#1776)**: each `#[miniextendr]` impl block registers its R wrapper in parts (`ClassBlockEntry` in `MX_CLASS_BLOCKS`, inside an anonymous `const _`), and `registry::merge_class_blocks` merges the blocks of a type (keyed by `core::any::type_name`) into one class at write time: the defining block (constructor, S7 properties) gives the class definition, every block its members, and every block's impl docs (`class_docs`) the class's roxygen block, the defining block's first: exact duplicate tags collapse, a generated `CLASS_DEFAULT_PREFIX` line (`@title`, `@name`, `@rdname`, `@export`, ctor `@param`, R6 `@field`) gives way to the same tag on another block, and two `@title`s or a page tag differing from the defining block's are errors. Blocks must agree on the class settings (`ParsedImpl::class_settings`) and bind no member twice. There is no `label`.
- **Trait class systems (#1777)**: the host wrapper writer matches each trait impl to the inherent impl of its concrete Rust type across source files. S3 trait impls work with every inherent class system. Other trait impls must match when the type has an inherent class.
- **Constructor inference**: the constructor is the method marked `<system>(constructor)`, else a receiver-less `new -> Self` or `new -> ExternalPtr<Self>`, else the type's one receiver-less `-> Self` method (`ParsedImpl::constructor`; `Result`/`Option<Self>` are not candidates). It is decided per type at write time (`registry::resolve_class_constructor`): a block that infers one also registers a `demoted` `ClassBlockEntry` (the method as a static), used when another block declares a constructor; several candidates are E0277 within a block (`ClassConstructor` + `#[diagnostic::on_unimplemented]`) and an install error across blocks. A constructor whose R name isn't `new` is also emitted as a static under its own name (`ParsedImpl::static_methods`, `constructor_keeps_own_name`; not vctrs). A type with no candidate has no constructor and gets none generated: only R6's `initialize` and S7's `constructor`, which exist anyway, refuse a missing `.ptr` (`no_constructor_guard`). Lint MXL121 warns when nothing returns the type either.

### FFI thread checking (`#[r_ffi_checked]`)

On `unsafe extern` blocks, generates both checked and `*_unchecked` variants. Checked routes through `with_r_thread()` (debug assert); unchecked bypasses. Use `*_unchecked` inside ALTREP callbacks, `with_r_unwind_protect`, or `with_r_thread` blocks to skip the debug assertion. Statics pass through unchanged. `^nonapi^` variants require `#[cfg(feature = "nonapi")]`.

### Adding a new conversion type (e.g., `Box<[T]>`)

Modify in order:
1. `miniextendr-api/src/from_r.rs` — `TryFromSexp` impls (native, NA-aware, bool, String variants)
2. `miniextendr-api/src/into_r.rs` — `IntoR` impls (`Box<[T: RNativeType]>` blanket + explicit `Box<[bool]>` / `Box<[String]>`)
3. `miniextendr-api/src/coerce.rs` — `Coerce<Box<[R]>> for Box<[T]>`
4. Serde docs — `src/serde.rs`, `src/serde/de.rs`, `src/serde/traits.rs`
5. rpkg fixtures — `rpkg/src/rust/<type>_tests.rs` + `rpkg/tests/testthat/test-<type>.R`
6. `vendor_miniextendr(path = "rpkg", local_path = ".")` to sync vendor/

`bool` ≠ `RNativeType` (R uses `i32` for logicals) → separate impls. Proc-macro handles `Box<[T]>` generically via `TryFromSexp`/`IntoR` — no macro changes.

## Code Style

- **Never `mod.rs`** — use `foo.rs` + `foo/` directory. Migrate if touched.
- **Section comments**: `// region:` / `// endregion` (IDE-foldable). Migrate `// =====`, `// ──`, `// ---` when touched.
- **Unit tests in `tests.rs`**: `#[cfg(test)] mod tests;` with the body in `foo/tests.rs`
  (beside a crate root: `tests.rs`); a second test module goes in `foo/tests/`,
  declared from `foo/tests.rs`. Never an inline `mod tests { .. }` or a `#[test]` fn
  in library code: path tools (`tokei -e '**/tests.rs'`, `rg -g '!**/tests.rs'`,
  review diffs) must tell tests from library code. `#[cfg(test)]` fns/statics/`use`s that library code swaps in
  for test builds stay inline. `just inline-tests-check` (Sync Checks) enforces it.

## miniextendr-lint

The package's `build.rs` calls `miniextendr_lint::build_script()` during
`cargo build` and `cargo check`. `MINIEXTENDR_LINT=0` disables the lint
checks. Keep the call even then, because it forwards R-version cfgs
from `miniextendr-api` to the package. See `miniextendr-lint/CLAUDE.md`
for the rule catalogue.

- **MXL301**: `_unchecked` FFI outside known-safe contexts

## Common Issues

- **"could not find function"**: check `#[miniextendr]` + `pub`, module reachable from `lib.rs`, then `just build-rpkg`.
- **"configure: command not found"**: `cd rpkg && autoconf && bash ./configure`.
- **Permission errors installing**: `R CMD INSTALL --library=/tmp/codex/R_lib rpkg` (rv drops `R_LIBS`) or `just devtools-install`. `/tmp/codex/` is writable in Codex sandboxes.
- **Stale `.snap.new`**: diff vs `.snap`; if expected, `mv` over the old snapshot. Re-run `just test`.
- **Segfaults**: `R -d lldb -e '…'`; at `(lldb)` type `run`, then `bt` / `frame select` / `p`.
- **Comparing two builds of one package** (main against a branch): one R session can't hold both, and a second `library()` or an `unloadNamespace()` silently keeps the first build or loads two `.so` files. Install each into its own library and run each in its own `Rscript`. Details: "Comparing two builds" in `minirextendr/inst/claude/skills/miniextendr-debugging/SKILL.md`.

## Capturing Command Output

Redirect long-running R/cargo commands to a log, then **Read tool** the log — never `tail` / `head`:

```bash
just <recipe> 2>&1 > /tmp/<name>.log
```

Common: `devtools-doc.log`, `rcmdinstall.log`, `rcmdcheck.log`, `devtools-test.log`, `vendor.log`, `devtools-check.log`, `minirextendr-test.log`. `rpkg-check-output/miniextendr.Rcheck/` has `00check.log`, `00install.out`, `tests/`.

## Sandbox Restrictions

Some agent sandboxes block compilation. For any compiling command (`just devtools-document`, `rcmdinstall`, `cargo build`, `R CMD INSTALL/check`), run with the agent's full-access or unsandboxed mode.

## File Deletion Safety

- **Never `rm`** or permanent-delete in automated workflows.
- Use trash (`trash`, `gio trash`, platform equivalent).
- No trash utility available? Stop and ask.

## Agent Worktrees

- Run agents in worktrees (`isolation: "worktree"`) to avoid collisions.
- **Worktree R library: `rv sync` per worktree, then install** (never symlink to main). `rv/library/` is gitignored, so a fresh worktree's library is empty. Populate it from rv's shared global cache (`~/.cache/rv`, warm from main — same `rproject.toml`), then install the dev packages:
  ```bash
  just worktree-sync   # = RV_LINK_MODE=symlink rv sync — symlinks the ~110 cached deps into this worktree's OWN rv/library (~8s)
  just build-rpkg
  ```
  `RV_LINK_MODE=symlink` (in `just worktree-sync`) links deps as symlinks into `~/.cache/rv` (zero-copy, no recompile/download) instead of the macOS copy-on-write default. Each worktree gets its own real `rv/library` (deps = symlinks to the shared read-only cache; dev packages = real installed dirs), so parallel worktrees never race and main is untouched. rv's native cross-project cache model: https://a2-ai.github.io/rv-docs/concepts/cache/ . **Order matters**: `rv sync` prunes anything not in the lockfile — including `miniextendr`/`minirextendr` (`dependencies_only`) — so sync first, install second; a later `rv sync` wipes the dev packages (re-install). **Never `ln -s rv/library`** to main (the old fix; reintroduces the shared-install race).
- **Merge**: rebase worktree onto current main, *then* merge. Rebase must happen immediately before the merge, not when the agent finishes.
- **Sequential merging** of multiple worktrees: rebase → merge → rebase next → merge. Each rebase must see prior merge commits on main, otherwise changes get silently overwritten.
- **Never copy whole files** worktree → main — rebase/merge is the only correct flow.
- If agent didn't commit, commit in the worktree first.
- Don't delete a worktree until its branch is pushed or merged.
- **Clean up after push**: `git worktree remove -f -f <agent-worktree-path>` + `git worktree prune`. Each worktree holds a full `target/` (2–3 GB/agent).
- **Rebase conflicts**: plain `git rebase origin/main`. NEVER `-X theirs` blanket — drops main's changes to shared files (justfile, lockfiles, etc.). Resolve everything by hand **except regenerated artifacts** — never hand-merge their hunks; take either side (`git checkout --theirs` / `git add`) then regenerate:
  - `patches/templates.patch` (rpkg→templates delta, a generated diff) → `just templates-approve`, then verify with `just templates-check`.
  - `rpkg/NAMESPACE`, `rpkg/man/*.Rd`, `rpkg/configure` (marked `-merge` in `rpkg/.gitattributes` since #1497: on a both-sides change git keeps the current side with no conflict markers and leaves the file unmerged in the index) → `just gen-wrappers devtools-document` (or `autoconf` in `rpkg/` for `configure`), then `git add`.
  - `tests/cross-package/{producer,consumer}.pkg/` `NAMESPACE`, `R/*-wrappers.R`, `man/*.Rd`, `configure` (tracked there, marked `-merge` in each package's `.gitattributes` the same way) → `just cross-install && just cross-document` (or `autoconf` in that package's directory for `configure`), then `git add`.
  - `examples/pigworld/` `NAMESPACE`, `R/pigworld-wrappers.R`, `man/*.Rd`, `configure` (the same) → `just showcase-build`, then `git add`.
  - `rpkg/src/rust/Cargo.lock` pin-only (`#<sha>`) churn → `cargo revendor --manifest-path rpkg/src/rust/Cargo.toml --stamp-lock` after `just configure`.
  - A branch from before `rust-llm-docs/generated/` was untracked hits a modify/delete conflict on those files: `git rm -r --cached rust-llm-docs/generated`, then continue (regenerate locally with `just llm-docs` if you want them).
- **Merge driver for regenerated files (opt-in, once per clone)**: `just merge-drivers-install` defines the `mx-regen` driver (`scripts/merge-driver-regen.sh`) in the repository config and routes the `-merge` paths above (`patches/templates.patch`, rpkg's `NAMESPACE` / `man/*.Rd` / `configure`, and the `NAMESPACE` / `R/*-wrappers.R` / `man/*.Rd` / `configure` of the cross-package packages and of `examples/pigworld`; rpkg's `R/*-wrappers.R` is gitignored, so it is not routed) to it through `$(git rev-parse --git-path info/attributes)`; both are shared by every worktree. The root `.gitattributes` already routes `rpkg/src/rust/Cargo.lock` to it. With the driver, a both-sides change to one of these files no longer stops the rebase: the driver keeps the **current side** (`%A`, which during a rebase is the branch you rebase onto, i.e. main) and appends the path to `$(git rev-parse --git-dir)/mx-regenerate` (per worktree). Your branch's change to such a file is dropped until the regenerate step runs, so the driver says so on stderr, one line per path (`mx-regen: kept rpkg/NAMESPACE from HEAD, dropping the change from <commit>; run ...`, #1896). Cargo.lock is text-merged first; only a conflict that is pure pin churn resolves to the current side's pins (its own `mx-regen: kept the conflicting pins of ...` line), and any other lock conflict stops as usual with markers. `rerere` would record your hand resolution of such a lock conflict and replay it when the same conflict comes back; git has no per-path switch, so the install recipe warns when `rerere.enabled` is true and leaves the setting to you (`git config --local rerere.enabled false` covers this clone and its worktrees). A replayed commit that only touched such files becomes empty and is dropped. After the rebase, run `just regenerate-merged` (it runs the steps above for each listed path, re-stamps the lock last, and clears the list only when every step succeeds), then commit the result. Without the driver installed, git ignores the unknown driver name: Cargo.lock gets the default text merge and the `-merge` paths keep their tracked behaviour. `just test-merge-drivers` (Sync Checks) exercises both cases in scratch repositories.

## Sync Checks

### Vendor sync

`just vendor-sync-check` verifies vendored copies match workspace sources; `just vendor` refreshes.

`cargo revendor --freeze` removes direct dependency paths and records relative
vendor paths in `[patch.crates-io]`. This lets configure redirect them to a
shared `VENDOR_OUT` cache without editing the manifest (#1513). Recover a stale
freeze with `just clean-vendor-leak` or `miniextendr_clean_vendor_leak()`, which
restore the original manifest from `.Cargo.toml.prefreeze`; never edit the
snapshot by hand.

### Template sync (rpkg → templates)

`minirextendr/inst/templates/` are **derived from rpkg** (master source).

1. Apply changes to `rpkg/` first
2. Run `just templates-sync` to update both layouts with their approved differences. New R helpers under `rpkg/tools/` are discovered automatically.
3. For an intentional layout-specific change, edit the template and run `just templates-approve` to record the delta

`just templates-check` verifies no unexpected drift. Approved delta is recorded in `patches/templates.patch` — templates may have extra standalone-project logic (checking for miniextendr-api before using path overrides, running `cargo vendor` for transitive deps).

## Documentation Site

Treat every `docs/*.md` file as public. Put maintainer-only procedures in
`docs-internal/` (for example, `docs-internal/RELEASING.md`) and mark them
with `<!-- maintainer-only -->` beneath the title. The manual generator
rejects this marker in `docs/`. Both directories are visible on GitHub.

Zola static site in `site/` → GitHub Pages at `https://a2-ai.github.io/miniextendr/`. Content pages are TOML-frontmatter markdown (`+++`). `weight` controls sort order.

Pages builds Zola and copies nightly rustdoc into `site/public/rustdoc/`.
Rustdoc includes private and hidden items, type layouts, links to definitions
and macro expansions. The build then adds the R manual from `rpkg/man/` to the
crate index at `rustdoc/`. Pages deploys only from `main`.

To preview both references locally, run `just doc-all` **after**
`just site-build`. Zola replaces `site/public/` on each build.

`site/content/manual/` is **auto-generated from `docs/`** by `scripts/docs-to-site.sh` (1:1 conversion, not curated summaries). Edit `docs/*.md` only — never edit `site/content/manual/*.md` directly. The generator derives frontmatter (title + description) from each doc's `# Heading` and first paragraph. `site/content/_index.md` and anything outside `manual/` are hand-authored and must be edited directly.

**The generated manual (`site/content/manual/*.md`, except the hand-authored `_index.md`) and the Zola build output (`site/public/`) are gitignored** since #593 — so edit `docs/*.md` and commit only that; there is **nothing to commit on the site side**. CI runs `docs-to-site.sh` and rebuilds the site from `docs/` before each deploy, so the live site is always correct. To preview locally, run `just site-docs` (+ `just site-build`); don't `git add` the output.

### Site scripts

| Script | What it does |
|--------|-------------|
| `scripts/docs-to-site.sh` | Converts `docs/*.md` → `site/content/manual/` (frontmatter derived from heading + first paragraph) |
| `scripts/bump-version.sh <version>` | Bumps `version =` / `Version:` across all Cargo.toml and DESCRIPTION files (workspace + rpkg + minirextendr + cross-package) |

### Just recipes

| Recipe | What it runs |
|--------|-------------|
| `just site-docs` | `docs-to-site.sh` — run before `site-build`/`site-serve` when previewing doc changes locally |
| `just site-build` | `zola build` only (output in `site/public/`) |
| `just site-serve` | `zola serve` only (http://127.0.0.1:1111) |
| `just bump-version <v>` | `bump-version.sh <v>` — use before a release commit |

## Reference Docs (`background/`, gitignored)

- **Official R**: `R Internals.html`, `Writing R Extensions.html`, `ALTREP_...html`, `Autoconf.html`, `GNU make.html`
- **R source**: `r-source-tags-R-4-5-2/` — key paths `src/include/Rinternals.h`, `src/include/R_ext/Altrep.h`, `src/main/altclasses.c`, `src/main/memory.c`
- **Reference R packages**: `S7-main/`, `R6-main/`, `vctrs-main/`, `roxygen2-main/`, `mirai-main/`
- **ALTREP examples**: `Rpkg-mutable-master/`, `Rpkg-simplemmap-master/`, `vectorwindow-main/`

**Always check `background/` for R API details before guessing.**

## Skill freshness audit (quarterly)

The Claude Code skills under `.claude/skills/<slug>/SKILL.md` cite file paths,
symbols, and line numbers that drift as the code evolves. Run
`bash scripts/skill-freshness-audit.sh` **once a quarter** (and repair drift in
the same pass — source wins, fix the SKILL.md). It flags, per skill: missing
cited paths (BLOCKING, exits non-zero so it can gate CI), symbols that grep
finds nowhere in the repo (WARN), and out-of-range `file.rs:NNN` line cites
(WARN). The script's header documents its known false-positive modes.

The same quarterly pass also rebases two upstream release pins (folded from
#596): the `r-universe-org/macos-libs` `cranlibs-everything.tar.xz` date
pinned in `minirextendr/inst/templates/r-release.yml` (Gotcha 6) and
`docs/RELEASE_WORKFLOW.md`, and the r-windows rtools release number in
`docs/CRAN_COMPATIBILITY.md`'s Layer 3 table. Also force-rebase both before
any release tag, and smoke-test a bumped tarball URL via a real CI run
(download + extract paths drift upstream).

## Reviews

- **Reviews** (`reviews/*.md`, local and gitignored — never committed): when things go wrong (test/CI failure, runtime error, unexpected behavior), write a short file: *what was attempted*, *what went wrong*, *root cause*, *fix*. Accumulates institutional knowledge on non-obvious failure modes.
- **Forward-looking work lives in GitHub issues**, not plan files. Open a `gh issue create` (with the full design context in the body) for anything that isn't shippable in the current PR. Flat priority order — no phases.
- **Upstream issues** (`upstream/*.md`, tracked): when a problem's cause lives in another project, record it as `upstream/<project>-<number>-<slug>.md` (format in `upstream/README.md`) and link it from our own tracking issue. Don't comment upstream unless the user asks.
- **Vendor audit**: when deps change, audit `vendor/` for crates worth integrating — open an issue per candidate (e.g., R-relevant error types, serialization, data structures) with the integration sketch in the body.

## Using Codex for Reviews

Use `codex exec` for non-interactive (bare `codex` needs a TTY and fails under Bash tool):

```bash
codex exec -m gpt-5.5 --full-auto "prompt"
codex exec -m gpt-5.5 review "review these changes"
```

## Working a plan file end-to-end (worktree → PR)

A plan file (`plans/*.md`) fully specifies one fix: the bug, the exact change,
verification, and deliverable — it is the execution spec for work being done
*now* (deferred or forward-looking work still goes to a GitHub issue, never a new
plan file — see the Reviews rule above). To execute one in isolation, the rule is
**one plan = one worktree = one PR**:

1. **R version** — read `[project].r_version` from `rproject.toml`, run
   `rig default <pinned-version>`, then verify `R --version` matches that exact
   pin (otherwise rv enters safe mode and installs break). Re-read and re-check
   at the start of every fresh shell; never treat a version copied into prose as
   authoritative.
2. **Read the plan first, from the main checkout.** Plan files are
   *untracked* (gitignored), so they will NOT appear in a fresh worktree. Read
   `plans/<plan>.md` (and any journal it cites, e.g.
   `git show <branch>:journal/<file>.md`) before you branch.
3. **Worktree** (never work on `main`; never collide with a sibling agent):
   ```bash
   git worktree add -b <branch-named-in-plan> ../mx-<slug> origin/main
   cd ../mx-<slug>
   just worktree-sync      # populate this worktree's rv/library from ~/.cache/rv (~8s)
   just configure
   ```
4. **Implement exactly what the plan specifies** — it already chose the
   approach; don't redesign. Fix any warning/lint in code you touch.
5. **Verify — `fmt` and `clippy` are SEPARATE gates; run BOTH:**
   ```bash
   just fmt                      # rustfmt; clippy does NOT cover it, CI fails on it separately
   just check && just test 2>&1 > /tmp/plan-check.log   # then Read the log
   # clippy, all -D warnings: clippy_default + clippy_all + clippy_all_s7
   #   read the feature lists from .github/workflows/ci.yml — never guess them
   ```
   For a **new `#[miniextendr]` export**, run `just build-rpkg` followed by
   a **targeted** `testthat::test_file(...)` (full `just devtools-test` can OOM via
   callr fan-out). Commit regenerated `NAMESPACE`/`man` in sync
   (`git config core.hooksPath .githooks` first). Known non-issue: the
   `derive_dataframe_*` UI trybuild `.stderr` snapshots skew when the active
   toolchain carries the `rust-src` component (it renders stdlib spans CI's
   minimal stable does not — issue #1239, **not** a rustc-version difference).
   `just test`/`just test-ui` now isolate the UI suite under a version-named
   minimal-profile toolchain automatically (the workspace leg sets
   `MINIEXTENDR_SKIP_UI=1`; `test-ui` is the final leg of `just test`, and every
   leg runs even when an earlier one fails, with the failures listed at the
   end). Never `TRYBUILD=overwrite` under a rust-src
   toolchain; CI stable is authoritative. See CLAUDE.md "UI test snapshots".
6. **Commit early** — right after the code change compiles — so a mid-run
   disconnect loses nothing; amend/extend as verification completes.
7. **PR** — `git push -u origin <branch>` then `gh pr create --base main` with
   the title from the plan's Deliverable section and a *factual* body (reference
   the hiccup/journal; NEVER leave a literal `TODO: replace this line`). **Do NOT
   merge.** Any scope cut → `gh issue create`, referenced in the PR body.
8. **Cleanup after merge** — `git worktree remove -f -f ../mx-<slug> && git
   worktree prune` (each worktree holds a 2–3 GB `target/`).

## Compaction

Between **200k–400k tokens**, run `/compact` before auto-compaction forces it. Compact sooner during exploration; later during mid-refactor when recent turns are load-bearing.

**Preserve**: current goal, active PRs/branches, file:line for uncommitted in-progress edits, unresolved review comments / test failures, session feedback not yet in `AGENTS.md` or memory.

**Discard**: tool-output dumps, file contents already at their final edited form, search results, anything already in a commit message or memory file.
