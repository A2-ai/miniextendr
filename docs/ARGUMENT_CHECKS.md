# Which argument checks can move to Rust?

[Issue #1661](https://github.com/A2-ai/miniextendr/issues/1661) aims to
avoid checking the same input twice. A generated R check also determines
when an argument is evaluated and which class methods run. Preserve both
behaviors. The two optimizations below are implemented. The
[current controls](FEATURE_DEFAULTS.md#no-preconditions-default) still apply.

## What callers can rely on

**An earlier failed check stops the wrapper.** In
`pcb_two("wrong", stop("later"))` the wrapper must report
`'a' must be integer` without forcing `b`. The same type test in Rust
would run too late: every argument is evaluated before the first is
converted. `.Call` evaluates the arguments it is given, and the frame entry
of a wrapper that
[passes its frame](CALL_ATTRIBUTION.md#wrappers-that-pass-their-frame)
forces every formal, in the same order, before the C wrapper converts the
first. The wrapper for the
[paired fixture](../rpkg/src/rust/precondition_bench_fixtures.rs) needs
this order.

```r
pcb_two <- function(a, b) {
  if (!is.integer(a)) .miniextendr_arg_error("a", "must be integer")
  if (!isTRUE(length(a) == 1L)) .miniextendr_arg_error("a", "must have length 1")
  if (!is.double(b)) .miniextendr_arg_error("b", "must be double")
  if (!isTRUE(length(b) == 1L)) .miniextendr_arg_error("b", "must have length 1")
  .Call(C_miniextendr__mx_frame_pcb_two, environment())
}
```

Preserve the order of the checks a wrapper actually has. The explicit
`no_preconditions` opt-out already allows `stop("later")` to run. A failure
that only native conversion can detect still occurs after argument
evaluation. Moving that conversion ahead of other R checks would also
change which error wins.

**The `Strict` element marker checks only storage before evaluation.**
`Vec<Strict<i64>>` and `Vec<Strict<Option<i64>>>` (also `u64`, `isize` and
`usize`) exist to report every failing element in one error
([#2830](https://github.com/A2-ai/miniextendr/issues/2830)). Their R guard
is the storage test `is.integer(x) || is.double(x)`, without `isTRUE()`:
neither predicate dispatches. Character, logical or raw storage and a
factor (`is.integer` is `FALSE` for one) stop the wrapper before later
arguments are evaluated. The Rust reader checks everything else, after R
has evaluated every argument. It reports fractional, negative,
out-of-range and disallowed `NA` elements together, with their positions.
It also applies R's rule for a double object: the values are read only when
R's own `is.numeric()` returns `TRUE`, so a `Date`, `POSIXct` or
`difftime`, or a class whose `is.numeric` method says `FALSE`, is refused.
The reader calls R only for an object, so a plain vector costs nothing in
R. Both `f(c(1, 2.5), stop("later"))` and `f(Sys.Date(), stop("later"))`
report `later`, and a failed check on a later argument also comes first. A
classed double that R calls numeric is read like a plain one: the reader
tests the stored values, not the class's `trunc` or comparison methods.
When the first refusal must stop the wrapper, use the outer marker
`Strict<Vec<i64>>`. Its R guard refuses a non-numeric object before later
arguments are evaluated. In a function with more than one argument it also
refuses a fractional element, and a negative one for an unsigned type.
[#2834](https://github.com/A2-ai/miniextendr/issues/2834) measured the
alternatives.

**A strict reader's storage is checked in R.** The strict readers refuse
logical and raw input whatever its value. They read `Strict<T>`, a
parameter's `strict`, and a function's, method's or impl's `strict` (or
`strict-default`) on the shapes it covers. Their guards therefore leave
out the logical and raw alternatives of the ordinary numeric checks:
`is.numeric(x)` for a scalar, `is.integer(x) || (is.numeric(x) && ...)`
for a vector, and the storage test above for the element marker.
`f(TRUE, stop("later"))` reports `'x' must be numeric`
without evaluating `stop("later")`. The checks get no longer, and an
optional scalar's plain `NA` still reads as `None`. Rust still reports a
fractional, `NA` or out-of-range scalar after every argument is evaluated.
A function's or impl's `strict` leaves `Option<T>` on its ordinary reader,
so that guard keeps logical and raw. `Missing<T>` has no type guard.

**Objects keep R's rules.** A `length` method can report 2 or `NA` for
one integer. Both must fail the length check above. If it reports 1 for
two integers, Rust must still reject the physical length. A date such as
`as.Date("2024-01-01")` stores a whole double but fails `is.numeric`.
It must still fail a coercing integer guard. Keep dispatch wherever the
existing predicate uses it, including in the whole-number test.
Base storage predicates such as `is.integer` already return one nonmissing
logical. Keep `isTRUE` around checks that can return `NA`.

Keep [normal, strict and coercing conversion](CONVERSION_MATRIX.md)
independent of this change. A double still fails a bare `i32`. Coercion can
accept a whole double for an owned integer. A borrowed integer slice still
needs integer storage. Reject factors as integers. Preserve the distinction
between omission, `NULL`, plain `NA`, typed missing values and `NaN`.

## Two independent optimizations

[PR #2818](https://github.com/A2-ai/miniextendr/pull/2818) targets one
expensive scan. Consider a standalone function with a generated native
wrapper and one signed integer `Vec` whose conversion accepts whole
doubles, such as a coerced `Vec<i32>`. Exclude methods, explicit checks,
coerced references, `check_interrupt`, R hooks, dots policies and RNG setup. No
other user expression may run between the scan and conversion. This
predicate lets Rust check unclassed doubles during conversion.

```r
wide_guard <- function(x) {
  isTRUE(is.integer(x) || is.logical(x) || is.raw(x) ||
    (is.numeric(x) && (!is.object(x) || all(is.na(x) | x == trunc(x)))))
}

stopifnot(
  wide_guard(c(1, 2.5)),
  !wide_guard(as.Date("2024-01-01")),
  !wide_guard(structure(c(1, 2.5), class = "mx_number"))
)
```

A plain double vector reaches Rust without allocating R's `trunc` and
logical vectors. Rust checks every value while converting. In the example,
`wide_guard(c(1, 2.5))` passes, then the conversion rejects element 2. A
classed numeric vector keeps the calls to `is.numeric`, `is.na`,
`trunc`, comparison and logical operators (`Ops`), and `all` where they
apply. Preserve the original short circuits for integer, logical and raw
values. Never strip a class to qualify for the shorter path.

Keep the existing guards for scalars, borrowed slices, unsigned vectors
and multi-argument functions. A scalar has a length check and an unsigned
vector has a sign check. Moving a fractional-value error past either
could change the winning error. A `Vec<i32>` without coercion still
requires integer storage.

[PR #2823](https://github.com/A2-ai/miniextendr/pull/2823) groups
repeated tests within one formal. A supplied double for
`param_no_na_number_opt` needs one `is.null` test instead of three. A
`NULL` input skips all the checks for that formal. On `NA`, `no_na` must
still win before a plain missing value can bypass an optional scalar
type check.

Only share a plain-`NA` test when evaluation is equivalent. For a classed
logical supplied to `Option<bool>`, `length` and `is.na` can dispatch each
time. If `is.na` returns `FALSE` and `length` returns 1, 1, then 2, the
current guards reject the length. Reusing the first result would accept
it. Keep those dispatched tests in order even when sharing `is.null`.

An optional `AsNumeric` or `AsInteger` without additional checks accepts
a logical scalar by construction. For an unclassed input the storage
and length tests therefore cover plain `NA` too. Classed inputs retain
both missing-value tests and all method calls in their original order.

For `H` class hints, test the required class once on success
instead of `H + 1` times. Only on failure try the hints in declaration
order. A value carrying both a required and a hinted class passes.

## Which errors to pin

A failed R guard keeps its message and leaves `e$rust_type` unset.
For example, `param_model_custom(structure(42, class = "mx_model"))`
passes the class check but fails the list check with the author's
message. A future change must preserve that message without masking
a parsing or validation failure. A `Missing<NamedList>` has no implicit
list guard to supply it.

The following messages come from the Rust conversions in the paired
fixtures. Pin these when conversion is responsible for a refusal.
They also show why dropping a guard changes diagnostics even when
both paths reject the same value.

| Type and input | Condition message | `e$rust_type` |
|---|---|---|
| `i32`, `"a"` | `'x' must be a single integer: got character` | `i32` |
| `i32`, `1:2` | `'x' must be a single integer: got length 2` | `i32` |
| `i32`, `factor("a")` | `'x' must be a single integer: got a factor` | `i32` |
| `f64`, `1L` | `'x' must be a single double: got integer` | `f64` |
| `List`, `1` | `'x' must be a list: got numeric` | `List` |
| Coerced `Vec<i32>`, `c(1.5, 2.5, 3)` | `'x' must be integer or whole-number numeric: precision loss (elements 1, 2)` | `Vec<i32>` |

Preserve `class(e)`, `e$kind == "conversion"`, `e$param` (the R formal),
the authored call and any package `conversion_error_class`. Preserve
validation errors' own fields and classes. Keep all failed elements in
one conversion condition, with one-based positions and `e$index` when
provided. A wrapper that moves the whole-number scan must test the new
conversion message and indices explicitly.

## Wrapper order and seed timing

In `miniextendr-macros/src/lib.rs` and `r_class_formatter.rs` keep call
attribution, entry hooks, exit handlers and lifecycle checks in place.
Run the dots policy before the generated argument checks. In
`r_preconditions.rs` walk the checked formals in order. Within each one,
run its applicable `no_na` check, `inherits`, `not_inherits`, then the
type and length checks. Preserve the subsequent choice matching
(`match_arg` parameters first, then literal `choices(...)`, each group in
signature order) and `r_post_checks`. The latter can rely on the preceding
guards. Leave `Quoted`, `Quosure` and lazy dots unevaluated.

A choice parameter with an `option` reads it right before its own first
check: its first guard, or its choice match when it has no guard. The read
evaluates the argument, so reading it earlier would evaluate a later
argument ahead of an earlier parameter's refusal. For
`choices_option_checked(NA, stop("forced tint"))` the wrapper must report
`'level' must not be NA`.

Keep [seed setup](../rpkg/tests/testthat/test-rng-seed.R) after the R
checks. For `simulate(seed_fit, nsim = -1, seed = 42)` a missing
`.Random.seed` must stay absent. `RngSeedContract::prelude` can create
it before `.Call`, and the native RNG guard loads state before conversion.
Keep `set.seed` responsible for validating the seed. Test existing and
absent state, seeded restoration on success, error and panic, and the
draws consumed when `seed = NULL`.

Keep conversion and alias checks in `CWrapperBuilder` and
`RustConversionBuilder` in their current order. Avoid a second borrow,
a second ALTREP materialization or a second call to a user conversion.
Do not call back into R while holding new mutable argument borrows.
Preserve deferred conditions, result wrapping and visibility after
`.Call`.

| Wrapper | What stays around the native call |
|---|---|
| Free function | Keep formals, defaults, formal renames, the selected call slot and hidden arguments. |
| Env | Return the classed external pointer. Bound methods pass `.mx_self` before method arguments. Static methods omit it. |
| R6 | Preserve constructor and existing-pointer paths, public and private methods and active binding read/write selection. Finalizers and deep clones keep their special call slots. |
| S3 | Preserve generic dispatch, replacement formals and attribution to the generic. Check arguments in the selected method. |
| S4 | Preserve signatures, dispatch and pointer extraction. A dispatch failure can precede the wrapper. Keep coercion methods' existing behavior. |
| S7 | Preserve generic registration, property validation and getter/setter conventions. A setter still returns the instance. |
| vctrs | Keep vector construction, restoration and dispatch. Pure R methods generated by the derive have no native conversion to take over a check. |
| Trait methods | Apply the same rule to explicit and inherited methods in every system. Preserve declaration defaults, the receiver, dots policy and ABI. Exercise both packages. |

Keep the [call slot exceptions](CALL_ATTRIBUTION.md#where-it-is-intentionally-absent).
A manually registered `extern "C-unwind"` function and a sidecar accessor
have different signatures. A native conversion failure is a
`rust_condition_value` the C wrapper returns. The R wrapper raises it after
the `.Call`, or the frame entry of a function that passes its frame raises
it before returning.

## How to extend the design

1. Inventory the guards emitted by `build_precondition_checks` for each
   wrapper above. For each candidate, identify what can run between that
   guard and conversion. Retain the guard if a later promise, another
   refusal, a callback or RNG setup can intervene. Decide eligibility
   at wrapper generation time, where the full signature and hooks are
   available. Restrict any shortcut at run time to inputs for which R
   dispatch is preserved.
2. Compare the candidate and the current wrapper on the same fixtures.
   For a single plain scalar without hooks, time the storage and length
   checks separately. Include the cost of the object test. Keep the original
   R checks for objects and any authored messages. If a candidate cannot
   preserve the first failing check with one `.Call`, keep the ordered R
   checks. Any earlier native check needs its own evaluation-order tests
   and timing, including the cost of crossing the boundary again.
3. Revisit the controls only when each supported spelling has a migration
   that accounts for what it changes. Keep `preconditions` and
   `no_preconditions` (including method lists and impl defaults),
   `Checked<T>`, `Unchecked<T>`, the package metadata key and
   `no-preconditions-default` meanwhile. They still select observably
   different behavior. Preserve `conversion_expectation`,
   `strict_conversion_expectation` and the `no_na` wording even on paths
   without a type guard.

If the controls can be retired, replace each marker in the examples with
its inner type and remove the matching dereferences or `into_inner()` calls.
The change must also cover marker peeling, reconstruction, parsing,
exports, feature forwarding and CI. Update `rpkg`, the cross-package
producer's metadata and `producer_ratio`, the feature detection source in
`minirextendr/R/feature-detect-configure.R` and its generated copies. Update
the macro reference, feature defaults, conversion matrix, call attribution,
diagnostics and examples together. Keep strictness, coercion and `NonNa`
independent.

## Costs and regression checks

The [historical benchmark](../miniextendr-bench/BENCH_RESULTS_2026-09-29-preconditions.md)
on `1b2b4a1e` measured a coerced `Vec<i32>` of ten million whole doubles
at 52.1 ms with guards and 11.0 ms under `no_preconditions`. R allocated
190.7 MB versus 0 B. Both paths still allocate the Rust vector. The
wrapper that defers the scan still runs the storage and object tests. Measure its
cost separately on plain, classed and fresh ALTREP inputs.

For a quick comparison, 20,000 calls per expression with `bench::mark`
(`filter_gc = FALSE`) gave median times of 1.68 µs for `pcb_i32(2L)` and
1.23 µs for `pcb_i32_u(2L)`. The corresponding `pcb_two(2L, 3)` and
`pcb_two_u(2L, 3)` times were 2.21 µs and 1.39 µs. Each reported 0 B of R
allocation. These pairs compare enabled and disabled guards. The second
pair changes forcing order, which rules out using that shortcut.

A [106-case comparison](../rpkg/dev/bench-preconditions/errors.R) on the
fixtures from `63edcc19a` with the grouped optional and class guards used
a private native library with `either` enabled. Both paths refused 83 cases.
All 83 agreed on class, call after unifying function names, parameter and kind.
Five cases differed on acceptance. Four compare distinct requirements
(a string arm of `Either`, a class requirement, a data frame with `no_na`
and literal choices). The fifth compares an omitted choice to a formal
without a default. These pairs do not establish equivalence for class methods
or expressions with side effects.

Compare builds in separate R sessions with the same feature flags. Keep the
paired fixtures. Record both generated code and the caller-visible result.

- Check `test-argument-errors.R`, `test-argument-message.R`, the class matrix,
  `test-call-attribution.R` and the producer's `test-conversion-error-class.R`.
  Include an accepted class with multiple hinted classes, the first winning
  hint, storage and length failures with an authored message, a renamed
  formal, an omitted argument and a direct native call.
- Exercise scalar, vector, borrowed, optional, strict and coercing inputs.
  Include factors, raw values, ALTREP, mixed invalid elements, zero length,
  typed NA, plain NA and NaN. Extend the `stop("forced tol")` case in
  `test-precondition-markers.R` with a side effect and a failing default.
  Assert that each stays unforced on an earlier refusal. Exercise a
  dispatched `length` that returns 1, 2 or `NA`, `Date`, and a custom
  numeric class that records calls to `is.numeric`, `is.na`, `trunc` and
  `Ops`. Check the first error, call, method order and side effects.
- Run the macro units, UI diagnostics and snapshot checks. Regenerate
  wrappers and documentation with `just build-rpkg`. Run `just devtools-test`,
  `just cross-install`, `just cross-document` and `just cross-test`. Verify
  the tracked generated files, including the template copies. Compare
  scalar and multi-argument calls, borrowed slices and large owned vectors
  with `bench::mark`, recording allocation and time.

## Explicit checks that remain separate

- A typed `MatchArg` already reads the full default choice vector. Preserve
  the default formal so omission supplies it. Keep `Missing::Absent`, an
  optional scalar, reordered defaults, aliases, literal string choices,
  `several_ok` and layered choices distinct. Trace prefix matching separately
  from constructing a typed value. For `"fa"` the wrapper resolves `"fast"`
  once and the reader calls `from_choice("fast")` once. Raw native calls
  still need their own matching. Literal `choices` on `&str` need an explicit
  native check before their R helper can go.
- Keep `inherits` and `not_inherits` until implicit classes and S4 inheritance
  are covered. Test a valid object's class once, then try ordered hints only
  on failure. `Rf_inherits` alone misses cases accepted by R.
- Keep dispatching `anyNA` for data frames and classes with missingness
  methods. Reuse ALTREP-aware scanning on bare vectors. Preserve the native
  check before conversion so calling `.Call` directly cannot violate
  `NonNa<T>`. Preserve checks on missing values produced by conversion,
  such as text read by `AsNumeric`, and the selected arm's rules for
  `Either`. Count executed predicates on `NULL`, plain NA and present
  values. Drop `isTRUE` only when the remaining predicate guarantees one
  non-missing logical value.
