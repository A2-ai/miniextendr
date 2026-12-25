# miniextendr Documentation

Comprehensive documentation for the miniextendr Rust-R interoperability
framework.

## Quick links

| I want to... | Read |
|---|---|
| Choose between two miniextendr APIs that look similar | [API Choice Matrix](API_CHOICE_MATRIX.md) |
| Build my first package | [Getting Started](GETTING_STARTED.md) |
| Use the CLI tool | [miniextendr CLI](../miniextendr-cli/README.md) |
| Use the R scaffolding helper | [minirextendr](MINIREXTENDR.md) |
| Add a Rust function to R | [Type Conversions](TYPE_CONVERSIONS.md) |
| Expose a Rust struct to R | [ExternalPtr](EXTERNALPTR.md) |
| Work with R matrices/arrays | [RArray](RARRAY.md) |
| Generate random numbers | [RNG](RNG.md) |
| Use lazy/compact vectors | [ALTREP](ALTREP.md) |
| Understand the architecture | [Architecture](ARCHITECTURE.md) |
| See what features exist | [Features](FEATURES.md) |
| Look up the generated Rust API surface | [LLM-ready rustdoc digests](../rust-llm-docs/README.md) (`just llm-docs`) |
| Debug a problem | [Troubleshooting](TROUBLESHOOTING.md) |

## Documentation map

### Getting started

- **[Getting Started](GETTING_STARTED.md)** -- End-to-end guide: create a
  package, write Rust, call from R
- **[Developer Workflow](DEVELOPER_WORKFLOW.md)** -- Day-to-day development
  commands and patterns

### Core concepts

- **[API Choice Matrix](API_CHOICE_MATRIX.md)** -- One-page index of every
  place miniextendr offers a strict vs lax / safe vs fast / validated vs raw
  choice, with one-line guidance and links to deep-dives
- **[Architecture](ARCHITECTURE.md)** -- Crate structure, call flow, how Rust
  talks to R
- **[Package Map](PACKAGES.md)** -- Every package-like component in the repo:
  core crates, support tools, R packages, and cross-package fixtures
- **[Type Conversions](TYPE_CONVERSIONS.md)** -- `TryFromSexp` / `IntoR`
  system, `NamedList`, `RValue`
- **[Conditions](CONDITIONS.md)** -- Structured `error!`, `warning!`,
  `message!`, and `condition!` signals with typed data payloads; deferred
  conditions that accompany a returned value; `#[derive(RCondition)]`
- **[Expression Evaluation](EXPRESSION_EVAL.md)** -- `RSymbol`, `RCall`,
  `REnv` for calling R from Rust
- **[Unevaluated Arguments](QUOTED_ARGUMENTS.md)** -- `Quoted` / `Quosure`
  parameters (`subset()`-style and tidy-evaluation arguments) and
  `eval_with_handlers` / `try_eval_with_handlers`, evaluation that keeps the
  caller's condition handlers (the second returns an R error as `Err`)
- **[Error Handling](ERROR_HANDLING.md)** -- Panics, R errors, `Result<T>`,
  tagged-condition transport, backtrace control
- **[ExternalPtr](EXTERNALPTR.md)** -- Box-like owned pointer wrapping R's
  `EXTPTRSXP`
- **[GC Protection](GC_PROTECT.md)** -- RAII-based protect/unprotect
- **[Cached SEXPs](CACHED_SEXPS.md)** -- Safe session-lifetime caches for
  symbols, strings, class vectors, and names
- **[R Allocator](ALLOCATOR.md)** -- R-backed `GlobalAlloc` using `RAWSXP` plus
  preserve lists
- **[FFI Guard & Panic Telemetry](FFI_GUARD.md)** -- Panic boundaries and
  telemetry hooks
- **[Encoding](ENCODING.md)** -- strings in any locale and encoding probing
- **[RNG](RNG.md)** -- R random number generation from Rust
- **[RArray](RARRAY.md)** -- N-dimensional R arrays
- **[Safety](SAFETY.md)** -- Safety invariants and guarantees
- **[Threads](THREADS.md)** -- The main-thread invariant and parallel Rust
  code

### Macro reference

- **[`#[miniextendr]` Attribute](MINIEXTENDR_ATTRIBUTE.md)** -- Complete
  reference for functions, impls, traits, structs, and enums
- **[Visibility](VISIBILITY.md)** -- `pub`, `internal`, `noexport`, and R export
  rules
- **[Call Attribution](CALL_ATTRIBUTION.md)** -- How Rust-origin errors preserve
  the R call
- **[Which argument checks can move to Rust?](ARGUMENT_CHECKS.md)** -- Proposed
  optimizations that preserve evaluation order and R dispatch (#1661)
- **[Track Caller](TRACK_CALLER.md)** -- Panic source locations and generated
  wrapper behavior
- **[Re-exports](S3_METHODS.md#re-exporting-the-generic)** -- `reexport!(pkg::name, ...)`
  exports another package's function, such as the generic of your S3 methods

### Class systems

- **[Class Systems](CLASS_SYSTEMS.md)** -- Env (default), R6, S3, S4, S7
  generation plus S4 helpers
- **[S3 Methods](S3_METHODS.md)** -- Implementing print, format, and dots with
  S3

### Features

| Feature | Guide | What it does |
|---|---|---|
| ALTREP | [ALTREP](ALTREP.md), [Receiving ALTREP](ALTREP_SEXP.md), [Native SEXP-backed ALTREP](NATIVE_SEXP_ALTREP.md), [Examples](ALTREP_EXAMPLES.md), [Quick Ref](ALTREP_QUICKREF.md), [Guards](ALTREP_GUARDS.md), [get_region](ALTREP_GET_REGION.md) | Lazy/compact vectors via `#[derive(Altrep)]` |
| Arrow | [Arrow](ARROW.md) | Arrow arrays, record batches from file readers, R-backed buffers, and zero-copy recovery |
| Jiff | [Jiff](JIFF.md) | Date/time conversion, adapters, ALTREP, and vctrs records |
| OpenMP | [OpenMP](OPENMP.md) | Native dependency and R package build integration |
| Enums & Factors | [Enums & Factors](ENUMS_AND_FACTORS.md) | `RFactor`, `MatchArg`, `FactorVec` |
| Connections | [Connections](CONNECTIONS.md) | Custom R connections from Rust |
| Progress bars | [Progress](PROGRESS.md) | indicatif progress bars routed through the R console |
| rayon | [Rayon](RAYON.md) | Parallel iteration with data-race safety |
| vctrs | [Vctrs](VCTRS.md) | vctrs integration with `#[derive(Vctrs)]` |
| `serde` | [Serde](SERDE_R.md) | Native Rust <-> R serialization |
| `serde_json` | [Serde](SERDE_R.md) | JSON-based serialization helpers |
| DataFrames | [DataFrames](DATAFRAME.md), [Interface](DATAFRAME_INTERFACE.md), [All-None columns](COLUMNAR_OPTION_NONE.md) | `DataFrame` views, rooted `BuiltDataFrame` handles, row derives, and serde helpers |
| Dots | [Dots](DOTS_TYPED_LIST.md) | R's `...` args plus `typed_list!` validation |
| Adapters | [Adapter Traits](ADAPTER_TRAITS.md), [Cookbook](ADAPTER_COOKBOOK.md) | Export external crate traits to R |
| Lifecycle | [Lifecycle](LIFECYCLE.md) | Deprecation badges and runtime warnings |
| Prefer derives | [Prefer Derives](PREFER_DERIVES.md) | Control `IntoR` routing (list, `ExternalPtr`, native) |
| Strict mode | [Strict Mode](STRICT_MODE.md) | Reject lossy `i64` / `u64` conversions |
| Raw conversions | [Raw Conversions](RAW_CONVERSIONS.md) | POD types to/from R raw vectors via bytemuck |
| Feature defaults | [Feature Defaults](FEATURE_DEFAULTS.md) | Project-wide defaults (strict, coerce, class system) |
| All flags | [Features](FEATURES.md) | Complete feature flag reference |

### Cross-package interop

- **[Trait ABI](TRAIT_ABI.md)** -- How cross-package trait dispatch works
- **[Trait as R](TRAIT_AS_R.md)** -- Implementation details

### Build system

- **[R Build System](R_BUILD_SYSTEM.md)** -- How R builds packages with
  compiled code
- **[Native R Packages](NATIVE_R_PACKAGES.md)** -- Calling C APIs from other R
  packages (`cli`, `Matrix`, `vctrs`, ...) via `LinkingTo:` + bindgen shims
- **[`NATIVE_PKG_CPPFLAGS`](NATIVE_PKG_CPPFLAGS.md)** -- How `configure.ac`
  and `Makevars.in` cooperate to pass `LinkingTo:` include paths into C shim
  compilation
- **[Templates](TEMPLATES.md)** -- `.in` template files and configure
- **[minirextendr](MINIREXTENDR.md)** -- Scaffolding, vendoring, and R workflow
  helpers
- **[Entrypoint](ENTRYPOINT.md)** -- R package entry point (`R_init_*`)
- **[CRAN Compatibility](CRAN_COMPATIBILITY.md)** -- Source vs tarball install modes, vendoring, and the maintainer release flow
- **[Cargo.lock Shape](CARGO_LOCK_SHAPE.md)** -- Why the committed R-package
  lockfile uses tarball dependency resolution
- **[DESCRIPTION Fields](DESCRIPTION_FIELDS.md)** -- R package metadata and
  generated dependency fields
- **[Release Workflow](RELEASE_WORKFLOW.md)** -- Release checklist and CI
  release mechanics
- **[Installing miniextendr](RELEASING.md)** -- Install the R package from
  GitHub or a vendored release tarball, or install the CLI
- **[Linking](LINKING.md)** -- Shared library linking strategy
- **[Environment Variables](ENVIRONMENT_VARIABLES.md)** -- Env vars affecting
  build/configure/lint
- **[Non-API Tracking](NONAPI.md)** -- Non-API R symbols used for CRAN
  compliance
- **[Engine](ENGINE.md)** -- `miniextendr-engine` for standalone R embedding
- **[Windows Build Environment](windows-build-environment.md)** -- Reproducing
  the MSYS2 / Rtools environment R uses on Windows
- **[WebR / WASM](WEBR.md)** -- Building for `wasm32-unknown-emscripten`,
  why nightly Rust is required, and the linkme cfg-gating story

### Type system deep dive

- **[Conversion Matrix](CONVERSION_MATRIX.md)** -- R type x Rust type behavior
  reference
- **[Coercion](COERCE.md)** -- Automatic type coercion
- **[as.class() Methods](R_COERCE.md)** -- `as.<class>()` coercion methods
- **[Extending](EXTENDING_MINIEXTENDR.md)** -- Adding custom types to
  miniextendr
- **[Orphan Rule Challenges](ORPHAN_RULE_CHALLENGES.md)** -- Design notes on
  trait coherence constraints

### Testing and debugging

- **[Smoke Tests](SMOKE_TEST.md)** -- Quick/standard/demanding test lanes
- **[GC Torture Testing](GCTORTURE_TESTING.md)** -- Stress-testing protection
  and rooting invariants
- **[Troubleshooting](TROUBLESHOOTING.md)** -- Common issues and solutions
- **[Macro Errors](MACRO_ERRORS.md)** -- All MXL error codes explained
- **[Sparse Iterator ALTREP](SPARSE_ITERATOR_ALTREP.md)** -- Sparse-cache
  iterator ALTREP design and tradeoffs

### Benchmarks

- **[Performance Baseline](BENCHMARKS.md)** -- Benchmarks across subsystems

### CLI

- **[miniextendr CLI](../miniextendr-cli/README.md)** -- Standalone command-line
  tool for build, workflow, vendor, and cargo operations

### Project status

- **[Known Gaps](GAPS.md)** -- Current limitations and behavioral contracts
- **[Archived Feature Backlog](archive/FEATURE_BACKLOG.md)** -- Completed history;
  remaining work is linked to GitHub issues
- **[Maintainer Guide](MAINTAINER.md)** -- Release process and maintenance
  tasks

### Claude Code skills

The `.claude/skills/` directory ships 15 task-focused reference files that
Claude Code auto-loads when working in this repo. They complement the prose
docs above with structured frontmatter ("Use when...") plus per-skill
sections on key concepts, decision trees, common pitfalls, and key files.
Humans can read them too:

| Skill | What it covers |
|---|---|
| [miniextendr-architecture](../.claude/skills/miniextendr-architecture/SKILL.md) | crate graph, build pipeline overview |
| [miniextendr-getting-started](../.claude/skills/miniextendr-getting-started/SKILL.md) | new-user walkthrough |
| [miniextendr-macros](../.claude/skills/miniextendr-macros/SKILL.md) | `#[miniextendr]` proc-macro internals |
| [miniextendr-class-systems](../.claude/skills/miniextendr-class-systems/SKILL.md) | R6 / S3 / S4 / S7 / Env / Vctrs |
| [miniextendr-conversions](../.claude/skills/miniextendr-conversions/SKILL.md) | `TryFromSexp` / `IntoR` / `Coerce` |
| [miniextendr-externalptr](../.claude/skills/miniextendr-externalptr/SKILL.md) | `Box<Box<dyn Any>>` + `TypedExternal` |
| [miniextendr-serde](../.claude/skills/miniextendr-serde/SKILL.md) | R ↔ Rust serde flow |
| [miniextendr-altrep](../.claude/skills/miniextendr-altrep/SKILL.md) | derives, guard modes, manual path |
| [miniextendr-dots](../.claude/skills/miniextendr-dots/SKILL.md) | `Dots`, `typed_list!`, variadic args |
| [miniextendr-connections](../.claude/skills/miniextendr-connections/SKILL.md) | custom R connections from Rust |
| [miniextendr-ffi](../.claude/skills/miniextendr-ffi/SKILL.md) | `r_ffi_checked`, `with_r_unwind_protect`, GC RAII |
| [miniextendr-lint](../.claude/skills/miniextendr-lint/SKILL.md) | MXL rule catalogue |
| [miniextendr-build](../.claude/skills/miniextendr-build/SKILL.md) | `configure.ac`, Makevars, install-mode latch |
| [miniextendr-scaffolding](../.claude/skills/miniextendr-scaffolding/SKILL.md) | minirextendr templates and sync workflow |
