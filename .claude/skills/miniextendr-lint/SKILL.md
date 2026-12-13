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
- "Why does the build say MXL300 when I call Rf_error?"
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

### Export and visibility rules

**MXL106** — Non-`pub` function with a hand-written `/// @export` tag.
The macro passes the tag through to the R wrapper, so roxygen exports a
function that Rust keeps private: the two visibilities disagree.
Fix: make it `pub fn` to export it, or drop the tag to keep the R wrapper
internal.

**MXL203** — Redundant `internal` + `noexport`.
Both `internal` and `noexport` appear on the same item. These are not additive;
`noexport` alone is sufficient to suppress R-side export.
Fix: remove the redundant attribute.

### Parameter rules

**MXL110** — Parameter name is an R reserved word.
An argument name to a `#[miniextendr]` function collides with an R keyword or
built-in (`if`, `else`, `for`, `function`, `NULL`, `NA`, etc.). The generated
R wrapper would be syntactically invalid.
Fix: rename the parameter.

### Codegen-compatibility rules

**MXL111** — `s4_*` method name on an `#[miniextendr(s4)]` impl.
The S4 class codegen auto-prefixes generated method names with `s4_`. Writing
`s4_my_method` in Rust produces `s4_s4_my_method` in R.
Fix: drop the `s4_` prefix from the Rust method name; the codegen adds it.

**MXL120** — Invalid vctrs constructor or receiver.
A vctrs constructor returns `Self` or a named type (must return `SEXP`), or a
vctrs impl block includes an instance-method receiver (`&self`, `self: ExternalPtrRef<'_, Self>`, etc.).
Mirrors the hard error in `miniextendr-macros`.
Fix: change the return type to `SEXP` and ensure no instance methods are on the
vctrs impl.

**MXL121** — A class R code can never create.
None of the type's inherent impl blocks has a constructor (a
`<system>(constructor)` marker, or the receiver-less `-> Self` the macro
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

### FFI safety rules (most-commonly-tripped)

**MXL300** — Direct `Rf_error` or `Rf_errorcall` call.
Calling the R error longjmp functions directly bypasses the
`with_r_unwind_protect` transport that runs Rust destructors before jumping.
The tagged-SEXP payload (Box allocated by `make_rust_condition_value`) is
leaked on the R longjmp path when `Rf_error` is called inside
`with_r_unwind_protect` — approximately 8 bytes per error invocation.
The framework converts `panic!()` to R errors correctly.
Fix: replace `Rf_error(...)` / `Rf_errorcall(...)` with `panic!(...)`.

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

## How it works

### Adding a new rule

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
- `miniextendr-lint/src/rules/rf_error.rs` — MXL300
- `miniextendr-lint/src/rules/ffi_unchecked.rs` — MXL301
- `miniextendr-lint/src/rules/fn_visibility.rs` — MXL106
- `miniextendr-lint/src/rules/r_reserved_params.rs` — MXL110
- `miniextendr-lint/src/rules/s4_method_prefix.rs` — MXL111
- `miniextendr-lint/src/rules/vctrs_self_ctor.rs` — MXL120
- `miniextendr-lint/src/rules/no_constructor.rs` — MXL121
- `miniextendr-lint/src/rules/export_attrs.rs` — MXL203
- `miniextendr-lint/src/rules/vec_into_sexp.rs` — MXL302
- `miniextendr-lint/src/rules/raw_r_eval.rs` — MXL305
- `miniextendr-lint/src/lint_code.rs` — MXL code registry
- `miniextendr-lint/src/helpers.rs` — shared AST predicates
- `miniextendr-lint/CLAUDE.md` — authoritative rule catalogue

## Common pitfalls

- **MXL300 fires on `_unchecked` FFI, not just user code.** The lint visits all
  reachable modules, including internal FFI shims. If you see MXL300 on a path
  you didn't write, it is still a bug — the call should go through `panic!()`.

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
