---
name: miniextendr-architecture
description: Use when the user asks about the miniextendr codebase structure, crate graph, build pipeline, registration system, the link-then-generate wrapper pass, distributed_slice tables, the install-mode latch, or "how does X get from Rust to R". Also use when the user is navigating the repo for the first time and needs orientation.
---

# miniextendr Architecture

miniextendr is a Rust-R interoperability framework structured as a multi-crate
workspace. Understanding how it fits together is prerequisite knowledge for
working on any subsystem — the build pipeline, the macro system, the type
conversions, and the ALTREP support all interlock at specific seams.

## When to use this skill

- "How does this codebase fit together?"
- "What is the relationship between miniextendr-api and miniextendr-macros?"
- "How does a Rust function end up callable from R?"
- "How are the R wrappers generated from the shared library?"
- "What are distributed_slice / linkme tables and why does miniextendr use them?"
- "What is the install-mode latch and why does it matter?"
- "Where does registration happen?"
- "Where do I look for the build pipeline?"
- "Which crate owns which concern?"

## Key concepts

### Workspace layout

The repository root is a Cargo workspace. The primary crates are:

- `miniextendr-api/` — the runtime library. All R API contact lives here:
  FFI bindings, type conversion traits (`IntoR`, `TryFromSexp`), ExternalPtr
  wrappers, ALTREP infrastructure, GC protection, main-thread checks, and error
  transport.
- `miniextendr-macros/` — procedural macros. `#[miniextendr]` on a function or
  impl block generates C-callable wrappers and R wrapper fragments. Derives for
  `ExternalPtr`, `DataFrameRow`, `Vctrs`, ALTREP structs live here too.
- `miniextendr-engine/` — standalone R-embedding crate (not part of the
  `#[miniextendr]` codegen pipeline). The wrapper-writer entry point
  (`miniextendr_write_wrappers`) and the collector (`collect_r_wrappers`)
  actually live in `miniextendr-api/src/registry.rs`, called by the wrapper
  pass after the link.
- `miniextendr-lint/` — build-time static analysis. Runs via `build.rs` during
  `cargo check`. Enforces MXL-coded rules (MXL301, MXL302, etc.).
- `miniextendr-bench/` — benchmarks (separate workspace member).
- `miniextendr-cli/` — CLI helpers.
- `cargo-revendor/` — standalone cargo subcommand, intentionally excluded from
  the main workspace.

Non-crate directories:

- `rpkg/` — the exemplar R package (`library(miniextendr)`). Its Rust crate
  lives at `rpkg/src/rust/` and depends on the workspace crates above.
- `minirextendr/` — pure-R scaffolding helper for end-user packages.
- `tests/cross-package/` — two R packages (`producer.pkg` / `consumer.pkg`)
  exercising cross-package trait dispatch over ExternalPtr.
- `docs/` — narrative documentation source; `scripts/docs-to-site.sh` syncs
  into `site/content/manual/`.

The dependency direction:

```
miniextendr-macros
(proc macros)
      |
      v
miniextendr-api    (runtime library + write_wrappers / collect_r_wrappers
                    in src/registry.rs)
      |
      v
rpkg/src/rust     (example consumer)
end-user packages (any package using miniextendr)
```

`miniextendr-macros` does not import from `miniextendr-api` at
macro-expansion time. The generated code references `miniextendr_api::`
paths, but the macro crate itself only depends on proc-macro support
crates (`syn`, `quote`, `proc-macro2`). `miniextendr-engine` is a separate
embed-R-in-Rust crate, not part of this pipeline.

### Build pipeline

Wrapper generation needs no separate codegen tool: the build loads the shared
object it just linked and asks it to describe itself.

```
Makevars.in  ->  configure  ->  Makevars
                                   |
                     cargo build --lib   (staticlib)
                                   |
                     R links $(SHLIB) = <pkg>.so
                                   |
                 Rscript ../tools/write-wrappers.R $(SHLIB)
                   dyn.load, then miniextendr_write_wrappers()
                   (reads distributed_slice tables,
                    emits R/<pkg>-wrappers.R + src/rust/wasm_registry.rs)
```

Step by step:

1. `configure` runs from `rpkg/configure.ac`, generating `src/Makevars` from
   `src/Makevars.in` and writing `src/rust/.cargo/config.toml` inline (no
   `.in` template — configure emits the file directly per install mode).
2. R's build system invokes `Makevars`. Cargo compiles the Rust crate as a
   staticlib (`FORCE_CARGO` always invokes it; cargo decides what to rebuild).
3. R links the package's shared object, `$(SHLIB)`, from `stub.o` and the
   staticlib.
4. When `$(SHLIB)` was relinked (or the wrappers file is missing),
   `tools/write-wrappers.R` `dyn.load`s it with `MINIEXTENDR_WRAPPER_GEN=1` and
   calls `miniextendr_write_wrappers()` and `miniextendr_write_wasm_registry()`.
   They use the R wrapper and native routine collectors to rewrite
   `R/<pkg>-wrappers.R` / `src/rust/wasm_registry.rs` only when the content
   changed; the stamp `rust-target/.miniextendr-wrappers` records the pass.
5. `stub.c` provides the minimal C translation unit R's build system requires.
   It declares `extern const char miniextendr_force_link`, which references a
   symbol emitted by `miniextendr_init!()`. With `codegen-units = 1`, this
   pulls the entire user crate out of the staticlib archive — no
   `-force_load` or `--whole-archive` needed.

The wrappers therefore always describe the exact library R installs. wasm32 is
the one exception: its `$(SHLIB)` is a SIDE_MODULE host R cannot load, so a
wasm build uses the files a host install generated.

### Registration via distributed_slice

`miniextendr` uses the `linkme` crate to collect self-registration entries at
link time. Every `#[miniextendr]` item emits entries into one or more of these
static slices, declared in `miniextendr-api/src/registry.rs`:

- `MX_FREE_FUNCTIONS` — one `FreeFunctionEntry` per `#[miniextendr]` free
  function: its direct `.Call` routine, its frame entry if it has one, and its
  R wrapper.
- `MX_CLASS_BLOCKS` — one `ClassBlockEntry` per inherent impl block: its
  native methods and field fallbacks, class identity and field policy (`class`), and its
  share of the R class. The writer builds one name index from these blocks.
  Never use the deduplicated index to decide field access: a second block
  can make the fields read-only.
- `MX_TRAIT_IMPLS`: each impl carries the native routines exposed to R (methods
  and constant getters, or a single coercion). `MX_TRAIT_DISPATCH` still holds
  the independent vtables used across packages.
- `MX_SIDECAR_ACCESSORS`: each derive groups getters and the optional liveness
  check in `readers`. Never register `setters` directly: `registry::call_defs`
  omits them if any impl block makes the class read-only (#2292). Only an S3
  class with field syntax can use the optional bulk reader.
- `MX_ALL_EQUAL`: one native field reader and the comparison method per derive.
  Use `registry::call_defs()` for the complete table used by both `R_init_*`
  and the wasm snapshot.
- `MX_R_WRAPPERS` — the other R wrapper code fragments, with priority ordering.
  `registry::collect_r_wrappers` joins them with free functions and merged classes;
  `miniextendr_write_wrappers()` writes the result to
  `R/miniextendr-wrappers.R` after the link.
- `MX_ALTREP_REGISTRATIONS` — ALTREP class registration functions, called once
  at package init.
- `MX_MATCH_ARG_CHOICES` — placeholder-to-choices map for R formal defaults.
- `MX_MATCH_ARG_PARAM_DOCS` — placeholder-to-@param docs map.
- `MX_S7_SIDECAR_PROPS` — S7 property sidecar entries.
- `MX_TRAIT_DISPATCH` — trait dispatch entries for universal query.

`RWrapperPriority` controls evaluation order in the generated R file: Sidecar
before Class before S7Conversion before Function before TraitImpl before Vctrs
before Reexport. S7 classes are further topologically sorted (after their parent
and the classes of their properties) inside `collect_r_wrappers()` in
`miniextendr-api/src/registry.rs`.

The initialization sequence is consolidated in `miniextendr-api/src/init.rs`.
`package_init()` is called from the `R_init_<pkg>` entry point generated by
`miniextendr_init!(pkg)`. It records the main thread ID, installs the panic hook,
sets the ALTREP package name, registers mx_abi C-callables, and finally
registers all `#[miniextendr]` routines and ALTREP classes. Read
`miniextendr-api/src/init.rs:46` for the authoritative order.

### The install-mode latch

`rpkg/inst/vendor.tar.xz` is the single signal that flips `configure` into
tarball (offline CRAN) mode.

| Mode | Triggered when | What configure does |
|------|---------------|---------------------|
| Source | tarball absent | No vendoring. In monorepo: writes `[patch."git+url"]` → workspace siblings. |
| Tarball | tarball present | Unpacks tarball, writes `[source]` replacement → `vendored-sources`, enables offline build. |

The tarball is gitignored (since 2026-04-18). CI regenerates it per-build via
`just vendor`. Locally, `just r-cmd-build` / `just r-cmd-check` trap-clean the
tarball on exit.

Three layered triggers all converge on this signal:
1. Maintainer's explicit `just vendor` / `miniextendr_vendor()`.
2. `bootstrap.R` (run by pkgbuild during `devtools::build()` / `rcmdcheck`).
3. End-user install of a tarball that arrived without the vendored
   dependencies already bundled.

A leaked tarball causes monorepo workspace-crate edits to be silently ignored
(no `[patch."git+url"]` in effect). Fix: `just clean-vendor-leak`. Detection:
`miniextendr_doctor()`.

## How it works

### A function call from R to Rust

When R calls a miniextendr function, the path is:

1. R evaluates `my_function(x, y)`.
2. The R wrapper (from `R/miniextendr-wrappers.R`) calls `.Call(C_miniextendr__mx_frame_my_function, environment())` (C symbols are crate-prefixed since #1273): it passes its frame to the function's frame entry, which forces `x` and `y` in it and calls the C wrapper (`miniextendr_api::frame`). A wrapper that computes an argument in R (`...`, `Missing<T>`, `NArgs`, an unevaluated argument), reports another call, or belongs to a class calls the C wrapper itself, `.Call(C_miniextendr_my_function, .call = sys.call(), x, y)`.
3. The C wrapper — generated by `#[miniextendr]` in the macros crate — receives
   `(call: SEXP, x_sexp: SEXP, y_sexp: SEXP)` on R's main thread inside
   `with_r_unwind_protect`.
4. `TryFromSexp` converts the incoming SEXPs to Rust types.
5. The user's Rust function runs.
6. `IntoR` converts the return value back to an SEXP.
7. If the function panics, `catch_unwind` intercepts and converts to an R error
   via the tagged-SEXP transport in `miniextendr-api/src/error_value.rs`.

Key safety properties: panics become R errors, `R_UnwindProtect` ensures Rust
destructors run even when R longjmps, and GC protection keeps SEXPs alive while
Rust holds references.

### Which files own which concern

- `#[miniextendr]` attribute processing:
  `miniextendr-macros/src/miniextendr_fn.rs` (standalone functions),
  `miniextendr-macros/src/miniextendr_impl.rs` (impl blocks).
- C wrapper code generation:
  `miniextendr-macros/src/c_wrapper_builder.rs` (`CWrapperContext`).
- R wrapper code generation:
  `miniextendr-macros/src/r_wrapper_builder.rs` (`DotCallBuilder`).
- Return type analysis (strict mode, `-> impl Trait`):
  `miniextendr-macros/src/return_type_analysis.rs`.
- Class system generators (one each for R6/S3/S4/S7/Env/Vctrs):
  `miniextendr-macros/src/r_class_formatter.rs` (shared `MethodContext`).
- Distributed_slice declarations + wrapper writers:
  `miniextendr-api/src/registry.rs`.
- Init sequence:
  `miniextendr-api/src/init.rs`.
- Cross-package ABI (`mx_wrap`/`mx_get`/`mx_query`/`mx_abi_register`):
  `miniextendr-api/src/mx_abi.rs`.
- Build configuration (Makevars template):
  `rpkg/src/Makevars.in`.
- Configure script source:
  `rpkg/configure.ac`.

## Decision trees

### Source mode vs tarball mode

Ask: is `rpkg/inst/vendor.tar.xz` present?

- Yes → tarball mode. `configure` writes
  `[source] ... replace-with = "vendored-sources"` in `.cargo/config.toml`.
  Cargo resolves all dependencies from the unpacked tarball. No network access.
  This is the path CRAN's offline build farm uses.
- No → source mode. In the miniextendr monorepo, `configure` writes
  `[patch."git+url"]` entries so the workspace siblings (miniextendr-api, etc.)
  are resolved from local paths instead of from git. Outside the monorepo
  (end-user package under development), the config is minimal and cargo
  resolves from git or crates.io.

If the tarball is unexpectedly present during local development (latch leak),
monorepo path overrides are missing and edits to workspace crates appear to
have no effect. Always run `just clean-vendor-leak` before iterating on
framework crates.

### Which crate do I change?

- Changing the Rust-side runtime behavior of a conversion, ExternalPtr,
  ALTREP, or error handling? That is `miniextendr-api`.
- Changing how `#[miniextendr]` parses attributes, generates C wrappers, or
  generates R wrapper fragments? That is `miniextendr-macros`.
- Changing the ordering or output format of `R/miniextendr-wrappers.R`? That
  is `miniextendr-api/src/registry.rs` (the `miniextendr_write_wrappers` /
  `collect_r_wrappers` entry points) or `miniextendr-macros` (the fragments
  emitted into `MX_FREE_FUNCTIONS`, `MX_CLASS_BLOCKS` and `MX_R_WRAPPERS`).
- Adding a build-time source-level lint? That is `miniextendr-lint`.
- Changing how end-user packages are scaffolded? That is `minirextendr`.
- Changing the install-mode detection or configure flags? That is
  `rpkg/configure.ac` and `rpkg/src/Makevars.in`.

## Key files

- `miniextendr-api/src/registry.rs` — distributed_slice declarations and the
  wrapper writers.
- `miniextendr-api/src/init.rs` — `package_init()` that consolidates all
  `R_init_*` steps.
- `miniextendr-api/src/mx_abi.rs` — Rust reimplementation of cross-package ABI.
- `miniextendr-macros/src/miniextendr_fn.rs` — `#[miniextendr]` on standalone
  functions.
- `miniextendr-macros/src/miniextendr_impl.rs` — `#[miniextendr]` on impl
  blocks.
- `miniextendr-macros/src/c_wrapper_builder.rs` — `CWrapperContext` for C
  wrapper codegen.
- `miniextendr-macros/src/r_wrapper_builder.rs` — `DotCallBuilder` for R
  wrapper codegen.
- `miniextendr-macros/src/r_class_formatter.rs` — shared `MethodContext` for
  all six class-system generators.
- `miniextendr-macros/src/return_type_analysis.rs` — return type analysis for
  strict mode.
- `miniextendr-api/src/registry.rs` — `miniextendr_write_wrappers` routine
  + `collect_r_wrappers` ordering logic.
- `rpkg/src/Makevars.in` — build pipeline template (link, then generate).
- `rpkg/tools/write-wrappers.R` — loads `$(SHLIB)` and runs the writers.
- `rpkg/configure.ac` — autoconf source for the install-mode latch logic.
- `rpkg/src/stub.c` — minimal C translation unit that pins all distributed_slice
  entries via `miniextendr_force_link`.
- `docs/ARCHITECTURE.md` — high-level overview with crate graph and call-flow
  diagram.
- `docs/CRAN_COMPATIBILITY.md` — vendoring and offline build details.

## Common pitfalls

- **`bash ./configure`, not `./configure`**: the script uses `#!/bin/sh` as
  its shebang, and `AC_CONFIG_COMMANDS` passthrough produces spurious errors
  under that shell. Always invoke as `bash ./configure` or via the
  `just configure` recipe.

- **Latch leak causes silent stale edits**: if `rpkg/inst/vendor.tar.xz` is
  present during local development, configure writes `[source]` vendored mode
  instead of `[patch."git+url"]` monorepo mode. Edits to `miniextendr-api` or
  `miniextendr-macros` appear to have no effect because cargo resolves those
  crates from the tarball, not the working tree. Run `just clean-vendor-leak`
  and `just configure` to repair.

- **`core.hooksPath` does not propagate to worktrees**: git worktrees inherit
  `.git/hooks/` from the common git dir, not the `core.hooksPath` setting from
  the main worktree's config. After creating a worktree, always run
  `git config core.hooksPath .githooks` in the worktree before making commits.

- **Never edit generated files directly**: `rpkg/src/Makevars`,
  `rpkg/src/rust/.cargo/config.toml`, and `rpkg/src/miniextendr-win.def` are
  all generated from `.in` templates. Edit the `.in` template and re-run
  `just configure` (or `autoconf && bash ./configure` if the script itself
  changed).

- **`R CMD build --debug` flag is invalid**: R silently ignores it with a
  warning. The `r-cmd-build` justfile recipe passes it; this is a pre-existing
  harmless quirk, not an intentional debug mode.

- **`configure.ac` must not mutate sources**: rewriting `Cargo.toml`,
  `Cargo.lock`, or `.rs` files during `./configure` dirties the VCS working
  tree. Vendoring belongs in `just vendor`, not in configure.

- **`--all-features` fails on this workspace**: the `r6-default` and
  `s7-default` features are mutually exclusive. CI's `clippy_all` job uses a
  curated feature list, `INTEGRATION_FEATURES` in the top-level `env:` of
  `.github/workflows/ci.yml`. Read it from there before reproducing locally.

## Related skills

- `miniextendr-macros` — deep dive into `#[miniextendr]` attribute parsing and
  codegen.
- `miniextendr-build` — configure.ac, Makevars.in, and the vendor pipeline in
  detail.
- `miniextendr-ffi` — `#[r_ffi_checked]`, `_unchecked` variants, and the
  MXL301 lint rule.
- `miniextendr-getting-started` — walkthrough for new users starting from an
  empty R package.
