---
name: miniextendr-lint
description: Use when a lint rule (MXL###) fires during cargo build or cargo check, when you want to understand what a specific rule checks and why it exists, when adding a new lint rule, or when diagnosing a build.rs static analysis failure. Also use when MINIEXTENDR_LINT=0 is being considered.
---

# miniextendr-lint

miniextendr-lint is a build-time static analysis tool that runs automatically
during `cargo build` and `cargo check`. It walks your crate's source tree,
evaluates `#[cfg(feature = "...")]` gates, and checks for correctness problems
that would otherwise produce confusing runtime errors, silent misbehavior, or
codegen failures. Every MXL rule has a specific safety or correctness reason;
violations are always bugs to fix, never to silence.

## When to use this skill

- "I'm getting an MXL### error — what does it mean?"
- "Why does MXL305 flag my `Rf_eval` / `R_CheckUserInterrupt` call?"
- "How do I add a new lint rule?"
- "How does the lint walk feature-gated modules?"
- "Can I turn the lint off temporarily?"
- "What is the relationship between the lint and miniextendr-macros?"

## Key concepts

### How the lint runs

The package's `build.rs` calls `miniextendr_lint::build_script()` during
`cargo build` and `cargo check`. It forwards R-version cfgs from
`miniextendr-api` before parsing the package's Rust sources with `syn`.
`MINIEXTENDR_LINT=0 cargo check` temporarily skips the lint checks.
Keep the build-script call so the package still receives the cfgs.

### Module-tree walking and cfg evaluation

The walk starts at the library target's root file: `[lib] path` in the
crate's `Cargo.toml`, else `lib.rs` in `src/` when that directory exists,
else `lib.rs` next to `Cargo.toml` (`miniextendr-lint/src/crate_root.rs`).
`miniextendr-lint/src/crate_index.rs` resolves `mod foo;` declarations into
file paths, following the same rules as `rustc`: a bare `mod foo;` maps to
`foo.rs` or `foo/mod.rs`, next to the crate root (whatever its name), a
`mod.rs` or a `#[path]` target, and in `bar/` for any other `bar.rs`; a
`#[path]` is relative to the declaring file's directory, and inline modules
add their name to the directory. When a module is guarded with `#[cfg(feature = "...")]`,
the walker evaluates whether that feature is active for the current build before
deciding to visit the module. This means linting correctly skips dead code and
only flags live paths. Do not re-implement cfg evaluation in new rules; use the
utilities from `crate_index.rs`.

### Parsing attributes

The lint reads `#[miniextendr]` attributes with `syn` and the helpers in
`miniextendr-lint/src/helpers.rs`. Keep their interpretation in sync with
the macro crate. The wrapper writer checks the class systems of trait
and inherent impls across files (#1777), replacing MXL008.

## MXL rule catalogue

A mistake in the signature, options or tags of one annotated item is a compile
error of `#[miniextendr]`, not a lint rule: an `@export` tag on a private
function, `internal` with `noexport`, a parameter named after an R reserved
word, a doubled `s4_` prefix, a vctrs constructor returning a pointer
(see `docs/MACRO_ERRORS.md`). The rules below read function bodies, the whole
crate or the package's `DESCRIPTION`, or are notes a build shouldn't stop for.

### Class rules

**MXL121** — A class R code can never create.
None of the type's inherent impl blocks has a constructor (a
`#[miniextendr(constructor)]` marker, or the receiver-less `-> Self` the macro
infers), no `#[miniextendr]` fn or method in the crate returns the type
(`T`, `Self`, `ExternalPtr<T>`, bare or inside `Result` / `Option`), and the
crate builds no `ExternalPtr<T>` itself: anywhere, `#[miniextendr]` or not, an
`ExternalPtr::new(T { .. })` / `ExternalPtr::new(T(..))` (`Self` inside
`impl T`), also through a local bound earlier in the same function body
(`let x = T { .. }`, `let x = T(..)`, `let x: T = ..`), or `ExternalPtr<T>`
written as a type or turbofish (return type, `let` annotation, field, generic
argument). A wrapper whose hand-written `IntoR` builds the pointer therefore
counts. Parameters, receivers and the type's own methods taking `self` don't
count; vctrs classes are skipped. Warning. Fix: mark a constructor or add a
`#[miniextendr]` function returning the type. A factory the lint cannot see
(one returning a bare `SEXP` without naming `ExternalPtr<T>`, or
`ExternalPtr::new(value)` of a value from a call whose type isn't written,
as in `let record = make_record(inner); ExternalPtr::new(record)`, or code
inside a macro call such as `vec![..]`) is the case for
`// mxl::allow(MXL121)` on the impl (its `impl` line, attributes, doc
comments, or the line above them).

### Documentation and linking rules

**MXL204** — A doc link `[pkg::topic]` into an R package that `DESCRIPTION`
doesn't declare. Fix: `[text][crate::path]` for a Rust item, or declare the package.

**MXL205** — miniextendr-api's `blas-lapack` feature without the package
feature that makes Makevars link R's BLAS and LAPACK. Checked in
`build_script()` from Cargo's metadata.

**MXL206** — A note: a function link in leading prose loses its brackets
under the default `roxygen_prose_links`. Fix: set the key, either way.

### FFI safety rules (most-commonly-tripped)

**MXL301** — `_unchecked` FFI call outside a known-safe context.
The `#[r_ffi_checked]` attribute generates both checked and `*_unchecked`
variants of each R API entry point. The checked variant asserts that the caller
is on the R main thread. The `*_unchecked` variant skips this assertion.
Calling `*_unchecked` outside a context where the main-thread property is
already established is a logic error.
Safe contexts where `*_unchecked` is valid: ALTREP callbacks, inside
`with_r_unwind_protect`, inside `with_r_thread` blocks.
Fix: either move the call into a safe context, or switch to the checked variant.

**MXL302** — `into_sexp()` inside a `vec!` / array literal.
Each `into_sexp()` result in the literal is an unprotected SEXP; the next
element's allocation can trigger GC and free it (use-after-free). This is the
lint-side guard for the `Vec<SEXP>`-across-allocations class of bugs.
Fix: build the container first, protecting each SEXP as it is created
(`OwnedProtect` / `ProtectScope`), instead of collecting raw `into_sexp()`
results in one literal.

**MXL305** — Raw R evaluation in a `#[miniextendr]` body.
A call to `Rf_eval`, `R_forceAndCall`, `Rf_applyClosure` or
`R_CheckUserInterrupt` (or their
`_unchecked` forms, through any path) inside a `#[miniextendr]` fn, a method of
a `#[miniextendr]` impl block (inherent or trait), or a default method of a
`#[miniextendr]` trait. The generated wrapper runs the body inside one
`R_UnwindProtect` and holds the receiver's borrow guard across it. An R error
from the evaluated code, or a pending interrupt, jumps to that
`R_UnwindProtect` over every Rust frame of the body: no destructor runs, and
the receiver stays borrowed (`miniextendr_borrow_conflict`) for the rest of the
session (#2093). Wrapping the call in `with_r_unwind_protect` does not help (it
resumes the R exit with `R_ContinueUnwind`, over the same frames), so no
context inside a body is exempt.
Fix: run R code through `miniextendr_api::expression`. `RCall::eval` /
`eval_as` / `r_eval_str` return an R error as `Err` and hide the evaluation
from the caller's handlers; `eval_with_handlers` keeps the caller's handlers and
carries the R exit through the Rust frames as an unwind;
`try_eval_with_handlers` keeps the handlers and returns the error as `Err`;
`Quoted::eval()` evaluates an unevaluated argument. For `R_forceAndCall` / `Rf_applyClosure`, build
the call with `RCall::from_sexp(f).arg(..)`. For interrupts,
`#[miniextendr(check_interrupt)]` checks once before the arguments are
converted and the receiver is borrowed. In a long loop, use
`miniextendr_api::check_user_interrupt()`. A fixture that raises over the frame on purpose takes
`// mxl::allow(MXL305)`.

**MXL306** — A raw `SEXP` in a local is still used after another R allocation.
Fix: root it (`ProtectScope` / `OwnedProtect`) when you create it, or insert
it into a rooted container at once.

## How it works

### Adding a new rule

First check that the lint is the right place. A rule about the signature,
options or tags of one annotated item belongs in the macro, as a compile error
with a trybuild case. A rule about the
classes and wrappers of a whole package belongs in the wrapper writer
(`miniextendr-api/src/registry.rs`), which sees every registered item. The lint
is for code neither of them sees.

1. Create a new file under `miniextendr-lint/src/rules/` (e.g., `my_rule.rs`).
2. Register the rule in `miniextendr-lint/src/rules.rs`.
3. Add the `MXL###` code to `miniextendr-lint/src/lint_code.rs`.
4. Use helpers from `miniextendr-lint/src/helpers.rs` for common AST predicates.
5. Do not re-implement cfg evaluation — call into `crate_index.rs` utilities.

## Decision trees

### My lint is firing — silence or fix?

Always fix. The project policy (CLAUDE.md) is "no known issues." Every MXL
rule prevents a real safety or correctness defect. `MINIEXTENDR_LINT=0` is an
exploration escape hatch only; committed code must be clean.

### Which context makes `*_unchecked` calls safe?

- Inside an ALTREP callback registered via the ALTREP bridge? Safe.
- Inside `with_r_unwind_protect { ... }`? Safe.
- Inside `with_r_thread { ... }`? Safe.
- Anywhere else, including global init, background threads, or standalone
  functions? Unsafe — use the checked variant.

## Key files

- `miniextendr-lint/src/lib.rs` — entrypoint and build-script directives
- `miniextendr-lint/src/crate_root.rs` — crate root from `[lib] path`
- `miniextendr-lint/src/crate_index.rs` — module-tree walker: `mod` resolution + cfg evaluation
- `miniextendr-lint/src/rules.rs` — rule dispatcher
- `miniextendr-lint/src/rules/ffi_unchecked.rs` — MXL301
- `miniextendr-lint/src/rules/no_constructor.rs` — MXL121
- `miniextendr-lint/src/rules/doc_pkg_links.rs` — MXL204
- `miniextendr-lint/src/rules/stripped_prose_links.rs` — MXL206
- `miniextendr-lint/src/rules/vec_into_sexp.rs` — MXL302
- `miniextendr-lint/src/rules/raw_r_eval.rs` — MXL305
- `miniextendr-lint/src/rules/transient_sexp.rs` — MXL306
- `miniextendr-lint/src/lint_code.rs` — MXL code registry
- `miniextendr-lint/src/helpers.rs` — shared AST predicates
- `miniextendr-lint/CLAUDE.md` — authoritative rule catalogue

## Common pitfalls

- **There is no lifetime-parameter lint.** Explicit lifetime params on
  `#[miniextendr]` fns/impl blocks are allowed — lifetimes are erased at
  codegen, so the symbol stays monomorphic. Only type/const generic params are
  rejected, and that happens in the proc-macro, not the lint. (The former
  MXL112 rule is retired.)

- **Cfg-gated modules are only linted when the feature is active.** If a rule
  does not fire during normal `cargo check` but fires in CI with a large feature
  set, the affected code is in a feature-gated module that was not active
  locally. Reproduce with the CI feature list from `.github/workflows/ci.yml`.

- **`miniextendr-macros-core` is retired.** The issue tracker (#168) references
  it; that crate no longer exists. Shared parsing now lives inside
  `miniextendr-macros` and is consumed directly.

## Related skills

- `miniextendr-macros` — the proc-macro side of attribute parsing and codegen
  that the lint validates against.
- `miniextendr-ffi` — `#[r_ffi_checked]`, `_unchecked` variants, and the
  threading model that MXL301 enforces.
- `miniextendr-build` — how `build.rs` integration runs the lint at
  `cargo build` / `cargo check` time.
