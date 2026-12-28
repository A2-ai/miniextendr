# Dots and typed_list! Validation

This document describes miniextendr's support for R's `...` (dots) arguments and the `typed_list!` macro for structured validation.

## Overview

When an R function accepts `...`, miniextendr converts it to a `&Dots` parameter. The `typed_list!` macro provides compile-time specification of expected list structure, with runtime validation.

## Basic Dots Usage

When you use `name: ...` in a function signature, miniextendr replaces it with a `name: &Dots` parameter (see [Named Dots](#named-dots)):

```rust
#[miniextendr]
pub fn count_args(args: ...) -> i32 {
    // `args: &Dots` is created from `args: ...`.
    // Access the underlying list:
    let list = args.as_list();
    list.len() as i32
}
```

Write `_: ...` (or `_args: ...`) when the function accepts dots it ignores:

```rust
#[miniextendr]
pub fn first_only(x: i32, _: ...) -> i32 {
    x
}
```

`_: ...` binds the synthetic name `__miniextendr_dots`, which is not meant for your code; name the dots when the body reads them. The R formal is plain `...` either way.

Don't write a bare `...` with no pattern. rustc rejects it before `#[miniextendr]` runs (the `varargs_without_pattern` lint, deny by default, [rust-lang/rust#145544](https://github.com/rust-lang/rust/issues/145544)) and suggests `_: ...`.

### Dots Methods

- `as_list(&self) -> List` - Fast unchecked conversion to List
- `try_list(&self) -> Result<List, SexpTypeError>` - Type-checked conversion (a list; a pairlist is refused, as `List` refuses one). Names are not checked: `f(a = 1, a = 2)` reaches the body, and `List::first_duplicate_name` finds the repeat
- `typed<'spec>(&self, spec: &'spec TypedListSpec<'_>) -> Result<TypedList<'spec>, TypedListError>` validates the list and borrows the spec.

### Named Dots

For standalone functions, write `@param ...` or name the Rust dots binding
in the tag, for example `@param sources Input files.` for `sources: ...`.
The generated help uses `...`. Document it once. When another argument has
the R formal `sources`, use `@param ...` for dots and `@param sources` for
that argument. Undocumented dots get a default description on their own
page. Use `@inheritDotParams` to take their description from another function.

You give dots a name with the `name: ...` syntax, which becomes a `name: &Dots` parameter:

```rust
#[miniextendr]
pub fn my_func(args: ...) -> i32 {
    args.as_list().len() as i32
}
```

Writing the parameter yourself, `args: &Dots`, is the same thing. The name stays on the Rust side: the R formal is always plain `...`.

### Formals after `...`

The parameter of type `&Dots` is R's `...` at its own position, so formals can follow it. Rust's `...` syntax only parses as the last parameter; spell a formal after the dots with an explicit `&Dots` parameter:

```rust
/// @param x A number.
/// @param ... Values to write.
/// @param overwrite Whether to overwrite.
#[miniextendr]
pub fn write_all(
    x: i32,
    rest: &Dots,
    #[miniextendr(default = "FALSE")] overwrite: bool,
) -> String {
    format!("x = {x}, {} values, overwrite = {overwrite}", rest.len())
}
```

```r
write_all <- function(x, ..., overwrite = FALSE) {
  # ...
  .Call(C_pkg_write_all, .call = sys.call(), x, list(...), overwrite)
}
```

The R formals and the `.Call()` arguments follow the Rust order. R matches a formal after `...` by its exact name only:

```r
write_all(1L, 2, 3, overwrite = TRUE)   # the dots hold 2 and 3
write_all(1L, over = TRUE)              # `over` is a dot; overwrite stays FALSE
write_all(1L, TRUE)                     # a positional extra is a dot too
```

The same holds for methods in every class system: `fn collect(&self, n: i32, rest: &Dots, flag: bool)` has the R formals `n, ..., flag` (after the receiver for S3, S4 and S7), with no second dispatch `...`.

- A function takes at most one `...`. A second `&Dots` parameter, Rust `...` next to an explicit `&Dots`, or a `&Dots` next to a [`LazyDots`](#dots-left-unforced-lazydots), is a compile error.
- Rust `...` with another parameter after it is a compile error that names the `&Dots` spelling, and `miniextendr-lint`'s "failed to parse" warning for that file ends with the same hint.
- The dots parameter takes no default, `match_arg` or check; `Missing<&Dots>` is refused. The dots are always present.
- On a `call = caller` or `call_arg` wrapper, `.call` goes last, after the dots and after any formal that follows them: `function(x, ..., overwrite = FALSE, .call = NULL)`.
- `#[miniextendr(dots = typed_list!(...))]` reads an explicit `&Dots` the same way it reads `...`.

## Dots left unforced: `LazyDots`

A `&Dots` parameter receives `list(...)`, which R evaluates before the Rust body runs: every element is forced, and an empty argument (`f(a = )`, the empty positions of `x[1, , , ]`) stops the call with `argument is missing, with no default`. A parameter of type `LazyDots` is R's `...` at its position too, but the wrapper passes its own frame, `environment()`, and evaluates nothing on the way in (#1892). The body counts and names the dots, sees which are empty, reads what was written, and forces the elements it wants, each in its own environment.

```rust
use miniextendr_api::{LazyDots, Missing, Quoted, SEXP, miniextendr};

/// @export
#[miniextendr(s3(generic = "subset", class = "mx_lazy"))]
pub fn mx_lazy_subset(
    x: SEXP,
    subset: Missing<Quoted>,
    rest: LazyDots,
) -> Result<SEXP, LazyUnsupportedArgs> {
    if !rest.is_empty() {
        // Names the extra arguments; none of them is evaluated.
        return Err(unsupported("subset", &rest));
    }
    // ... keep the rows where `subset` is TRUE
}
```

```r
subset.mx_lazy <- function(x, subset, ...) {
  .Call(C_pkg_mx_lazy_subset, .call = environment(), x,
        if (missing(subset)) quote(expr=) else list(substitute(subset), parent.frame()),
        environment())
  # ...
}
```

`subset(x, TRUE, select = ID)` then raises the method's own `mx_lazy_unsupported_args` error naming `select`, where `list(...)` would have stopped on `object 'ID' not found`.

| Method | R equivalent | Forces |
|---|---|---|
| `len()` / `is_empty()` | `...length()` | nothing |
| `names() -> Vec<Option<&str>>` | `...names()`; `None` for an unnamed element | nothing |
| `get(name) -> Option<LazyDot>` | the element `list(...)[[name]]` picks: the first named exactly `name` | nothing |
| `iter() -> LazyDotsIter` / `for dot in &rest` | each element in order, as a `LazyDot` | nothing |
| `is_missing_arg(i) -> bool` | element `i` of `substitute(list(...))` is the empty argument | nothing |
| `expr(i) -> SEXP` | element `i` of `substitute(list(...))` | nothing |
| `state(i) -> DotState<'_>`, R >= 4.6 only | `R_GetDotType()`, with the environment of an unforced promise | nothing |
| `force(i) -> SEXP` | `..k`, with `k = i + 1` | element `i` |
| `try_force(i) -> Result<SEXP, REvalError>` | `..k`, an R error returned as `Err` | element `i` |
| `forward(call) -> SEXP` | `f(<args>, ...)`, evaluated in the frame | what `f` forces |
| `try_forward(call) -> Result<SEXP, REvalError>` | the same, an R error returned as `Err` | what `f` forces |
| `next_method() -> SEXP` | `NextMethod()` | what the next method forces |
| `enquos(&scope) -> Vec<(Option<&str>, Quosure)>` | `rlang::enquos(...)` | only what `!!` and `!!!` inject |
| `enquos_with(&scope, IgnoreEmpty::None)`, same return type | `rlang::enquos(..., .ignore_empty = "none")` | only what `!!` and `!!!` inject |
| `list2() -> BuiltList` | `rlang::list2(...)` | every element |

- **Indices are 0-based**, as in `List::get_index`: element `i` is R's `..k` with `k = i + 1`. An index past the end panics before anything is forced, as slice indexing does.
- **Elements by name and in order** (#2460). A `LazyDot` is one element (the `LazyDots` and an index) with `index()`, `name() -> Option<&str>`, `is_missing_arg()`, `expr()`, `force()` and `try_force()` (and, built against R 4.6 or later, `state()`), each the `LazyDots` method for its index. `iter()` (also `for dot in &rest`) gives one per element in order, an `ExactSizeIterator`; iterating forces nothing. `get(name)` gives the first element with exactly that name, as `[[` picks it from `list(...)`: no partial matching (`get("w")` doesn't find `width = 1`), `""` matches nothing, and of a repeated name (`f(a = 1, a = 2)`) the first. `get` forces nothing either. To refuse repeated names, check `names()`, or take `&Dots` with `typed_list!`, which refuses them after forcing every element.

```rust
use miniextendr_api::{LazyDots, SEXP, miniextendr};

/// `update()` with a step per named argument; an empty `select = ` runs the
/// step without its argument. `verbose = ` is an option, not a step.
/// @export
#[miniextendr(s3(generic = "update", class = "my_obj"))]
pub fn my_obj_update(object: SEXP, rest: LazyDots) -> SEXP {
    let verbose = rest.get("verbose").map(|dot| dot.force());
    for dot in rest.iter().filter(|dot| dot.name() != Some("verbose")) {
        let arg = if dot.is_missing_arg() { None } else { Some(dot.force()) };
        // ... run step `dot.name()` with `arg`, logging if `verbose`
    }
    object
}
```
- **Forwarded dots.** Each element keeps the environment it was written in, also when another function passed its own dots on (`g <- function(...) f(x, ...)`): `force(i)` forces the element's promise there, and `expr(i)` gives what the caller of `g` wrote.
- **Empty and missing elements.** `is_missing_arg(i)` is `true` only for a literally empty slot, the element R stores as the missing argument: `f(a = )`, `update(x, select = )`, the empty positions of `x[1, , , ]`. That is what R 4.6's `R_GetDotType()` reports as missing. An element forwarded from a missing argument is not empty: in `g <- function(a) f(1, a)` called as `g()`, element 1 is the promise of `a`, so `is_missing_arg(1)` is `false`, and forcing it raises R's own `argument "a" is missing, with no default`, as `list(...)` would.
- **Forcing an empty element** raises `argument "..k" is missing, with no default` (classes `evalError`, `missingArgError` from R 4.6, `simpleError` before), with the generated function's own call as its call. A body that accepts empty arguments checks `is_missing_arg(i)` first.
- **Conditions.** `force(i)` evaluates through `eval_with_handlers` (see [QUOTED_ARGUMENTS.md](QUOTED_ARGUMENTS.md)): the caller's `withCallingHandlers()` / `suppressWarnings()` see what forcing signals, and an error, or the exit of a `tryCatch()` handler, unwinds through the Rust frames (running their destructors) and carries on in R as the original condition. `try_force(i)` evaluates through `try_eval_with_handlers`: warnings and messages still reach the caller's handlers, any other exit unwinds as under `force(i)`, and an R error comes back as `Err(REvalError)` for the body to handle (an empty element included).
- **Caching.** Forced values are not cached in Rust: R stores a promise's value in the promise, so forcing an element twice evaluates it once. The count and the names are read once per `LazyDots` value: the first `names` / `get` / `LazyDot::name` call reads the names (`...names()`, or `R_DotsNames()` built against R 4.6 or later) and the value keeps them, so a loop over the elements, or `get` in one, reads them once. Built against R 4.4 or 4.5, so are the expressions: the first `is_missing_arg` / `expr` call evaluates `substitute(list(...))` in the frame and the value keeps the list, so a loop over the elements copies the expressions once. Built against R 4.6 or later, each call reads element `i` from the frame, copying nothing (except for an element of a dot type the build doesn't know; see R versions below).
- **Passing the dots on.** `forward(call)` evaluates an `RCall` in the wrapper's frame with `...` added last, or where `RCall::dots()` put it (`RCall::new("f").dots().named_value("na.rm", true)` is `f(..., na.rm = TRUE)`). R hands the callee each element as the promise it matched: unevaluated, with the environment it was written in. A data-masking function such as `dplyr::group_by()` then evaluates the expressions against its own data, as when R code writes `f(x, ...)`. The function is looked up from the frame (the package namespace, its imports, base, the search path); name one from a suggested package with `RCall::namespaced("dplyr", "group_by")`. Arguments added with `arg_value` / `named_value` are values; a symbol or call added with `arg` is evaluated in the frame, where the wrapper's formals are bound, so pass a language object with `quoted_arg`. Conditions behave as under `force(i)` / `try_force(i)`.
- **Tidy dots.** `enquos(&scope)` gives the dots as quosures, ready for `Quosure::eval_tidy(data)`, and `list2()` gives their values. Both take rlang's syntax (`!!x`, `!!!xs`, `"{name}" := x`), so they can return more elements than `len()` says. The package lists rlang in `Imports`.
- **Empty arguments in tidy dots.** `enquos` drops an empty last argument, so a trailing comma is allowed, and keeps any other. `enquos_with(&scope, IgnoreEmpty::None)` keeps them all, and `IgnoreEmpty::All` drops every unnamed one; a named one (`f(a = )`) is always kept. One that is kept is a quosure whose `expr()` is `SEXP::missing_arg()`. `list2()` has no such choice, as in rlang: it drops an empty last argument and raises an error for any other.
- **The next S3 method.** `next_method()` evaluates `NextMethod()` in the frame, which is the S3 method's own: R finds the dispatch it is in and calls the next method with the method's arguments as R matched them, the dots passed on unevaluated. Only an `s3(...)` function or an S3 / vctrs impl-block method has a dispatch to continue; anywhere else R raises its own `NextMethod` error.

```rust
use miniextendr_api::{LazyDots, SEXP, expression::RCall, miniextendr};

/// `group_by()` on the plain data frame inside the object.
/// @export
#[miniextendr(s3(generic = "group_by", class = "my_results"))]
pub fn my_results_group_by(data: SEXP, rest: LazyDots) -> Result<SEXP, String> {
    let plain = plain_frame(data); // the data frame inside the object
    let group_by = unsafe { RCall::namespaced("dplyr", "group_by") }
        .map_err(|e| e.to_string())?;
    Ok(rest.forward(group_by.arg(plain)))
}
```

`group_by(results, ID, ANALYTE)` reaches `dplyr::group_by(plain, ID, ANALYTE)` with `ID` and `ANALYTE` unevaluated, so dplyr resolves them as columns of `plain`.

- **R versions.** Built against R 4.6 or later (`miniextendr-api`'s `r_4_6` cfg, set from the R the package installs into; see [NONAPI.md](NONAPI.md#r-version-cfgs)), `len`, `names`, `is_missing_arg` and `expr` read the frame's `...` through R's dots C API (`R_DotsLength()`, `R_DotsNames()`, `R_GetDotType()`, `R_DotDelayedExpression()`, `R_DotForcedExpression()`, `R_DotsElt()`), each call run through `call_unwinding`, so an R error raised there unwinds through the Rust frames. Built against R 4.4 or 4.5, which lack that API, they evaluate `...length()`, `...names()` and `substitute(list(...))` in the frame through `eval_with_handlers` (#1892, #1898). The signatures and the answers are the same on both. `force` / `try_force` / `forward` / `next_method` evaluate `..k` and the calls through the handler-keeping evaluators on every R. Neither path uses the non-API promise accessors. R marks the dots API experimental (`tools:::funAPI()` lists its entry points as `eapi`), so a later R may report a dot type this build doesn't know: then `is_missing_arg(i)` and `expr(i)` answer for that element through `substitute(list(...))`, as on R 4.4, and `state(i)` is `DotState::Unrecognized(code)`. Nothing panics. `len` and `names` don't depend on the type.

Where it is accepted:

- Standalone functions, `s3(...)` functions, and the impl-block methods of every class system: env, R6, S3, S4 (also through S4's `.local` rewrite), S7 (dispatch and the `<Class>_<method>` shortcut) and vctrs (static methods and protocol methods such as `format()`). The R formals are the same as for `&Dots`; the `.Call()` passes `environment()` at the position of `...`.
- The parameter is taken by value with the whole type `LazyDots` (optionally `LazyDots<'_>` or a path ending in it). `&LazyDots`, `Option<LazyDots>` and `Missing<LazyDots>` are compile errors: the dots are always present (`len()` is 0 when the call passes none).
- It takes no per-parameter option (`default`, `coerce`, `match_arg`, `no_na`, ...) and no `dots = typed_list!(...)`, which validates a forced list.
- Trait methods and `extern "C-unwind"` functions refuse it: a trait method's arguments cross the trait ABI as values, and the frame is none (a trait method takes `&Dots`, which crosses as its list, #2134), and `.Call()` reaches an `extern` function without a generated wrapper.
- A `LazyDots` value is `!Send`: it stays on R's main thread.
- A function without one keeps its wrapper byte for byte.

`rpkg/src/rust/lazy_dots_tests.rs` has the fixtures (the readers and forcers, `subset.mx_lazy`, `update.mx_lazy`, `` `[.mx_lazy_grid` ``, the `forward` / `next_method` fixtures, one class per class system, and the `lazy_dots_iter_*` / `lazy_dots_get*` fixtures for the iterator and `get`), and `rpkg/tests/testthat/test-lazy-dots.R` tests them. The `state` fixtures (`lazy_dots_states`, `_force_states`, `_envs`, `_eval_masked`) and `gc_stress_lazy_dots_state` are built against R >= 4.6 only, under `#[cfg(r_4_6)]`; `rpkg/tests/testthat/test-lazy-dots-state.R` tests them and skips on older R.

### The state of an element: `state(i)`, R >= 4.6

Built against R 4.6 or later, `state(i)` reads whether element `i` is empty, a value, an unforced promise or a forced one, as a `DotState` (#1898):

| `DotState` | the element | forcing it |
|---|---|---|
| `Missing` | an empty slot (`f(a = )`); `is_missing_arg(i)` is `true` | raises R's missing-argument error |
| `Value` | a value, not a promise; a byte-compiled caller passes constants this way | returns it, evaluates nothing |
| `Delayed { env }` | a promise not yet forced; `env: &SEXP` is where it will be forced | evaluates `expr(i)` in `env` |
| `Forced` | a promise already forced | returns the stored value, evaluates nothing |
| `Unrecognized(code)` | a dot type a later R added, with `R_GetDotType()`'s code | whatever that R does |

`DotState` is `#[non_exhaustive]`, so a `match` on it needs a `_` arm: a later miniextendr may give a newer R's dot type a variant of its own.

**`Value` against `Delayed` is how R passed the element, not what the caller wrote.** A byte-compiled caller passes a constant such as `f(1)` as a value, and an interpreted one passes it as a promise. Functions in an installed package are byte-compiled, and R's JIT compiles other closures as they run: at the default JIT level (3), an uncompiled `w <- function() f(1)` passes `1` as a promise on its first call and as a value from its second, and with the JIT off (`R_ENABLE_JIT=0`, `compiler::enableJIT(0)`) as a promise on every call. Don't branch on `Value` against `Delayed` to learn what the caller wrote; use `expr(i)`.

A forwarded element is a chain of promises, and `state(i)` reports the innermost: `Forced` once the forwarding function forced it, and otherwise `Delayed` with the frame where the element was first written, the environment `expr(i)` (the innermost expression too) evaluates in. So `expr(i)` and `env` together evaluate an element against data without forcing it, as `eval(expr, data, env)` does:

```rust
use miniextendr_api::{DotState, LazyDots, SEXP, expression::RCall, miniextendr};

#[miniextendr]
pub fn eval_first(data: SEXP, rest: LazyDots) -> SEXP {
    let DotState::Delayed { env } = rest.state(0) else {
        panic!("`..1` is not an unforced promise");
    };
    unsafe {
        RCall::new("eval")
            .quoted_arg(rest.expr(0))
            .arg(data)
            .arg(*env)
            .eval_with_handlers(miniextendr_api::sys::R_BaseEnv)
    }
}
```

R clears a promise's environment when it forces the promise, so after `force(i)` the frame no longer reaches the `env` that `state(i)` reported. The `LazyDots` value roots every environment `state` hands out until it drops, and `state(&self, i)` returns a `DotState<'_>` borrowing the value: `env` is a `&SEXP` that can't outlive the root. Copying the `SEXP` out (`*env`) to hand it to an R call is fine; keeping the copy past the `LazyDots` is not.

R 4.4 and 4.5 have no way to ask for an element's state or environment, and a package that referenced R 4.6's entry points would fail to load there, so `state` and `DotState` exist only in builds against R 4.6 or later, as extendr's `Dots` does (extendr/extendr#1166). A package compiles against the R it installs into, so code that calls `state` has to be absent from a build against older R. There are two ways:

- **Declare `Depends: R (>= 4.6)`** in `DESCRIPTION`. The package never builds against older R, and the code needs no gate.
- **Gate the code with `#[cfg(r_4_6)]`**, `miniextendr-api`'s own cfg, which a package's `build.rs` sets for its crate too (`miniextendr_lint::build_script()`; see [NONAPI.md](NONAPI.md#r-version-cfgs)). A fallback is the same item under `#[cfg(not(r_4_6))]`:

  ```rust
  #[cfg(r_4_6)]
  fn runs_code(dots: &LazyDots, i: usize) -> Option<bool> {
      Some(matches!(dots.state(i), DotState::Delayed { .. }))
  }

  #[cfg(not(r_4_6))]
  fn runs_code(_: &LazyDots, _: usize) -> Option<bool> {
      None
  }
  ```

  A `#[miniextendr]` function under `#[cfg(r_4_6)]` exists only on R >= 4.6, and so does its R wrapper. Make it `noexport`: an exported one puts an `export()` in the `NAMESPACE` written on R 4.6 that an install on older R can't satisfy.

On R 4.6, run [`minirextendr::cargo_check(r_floor = TRUE)`](NONAPI.md#checking-the-minimum-r-version) to catch an ungated call when `DESCRIPTION` also supports R 4.4 or 4.5.

## Refusing unused arguments: the `dots` role

An S3 method takes `...` because its generic does, and R puts every argument the method has no formal for into it. A method that reads none of them loses a misspelt argument without a word: `confint(fit, levle = 0.9)` returns the 95% interval, and `predict(fit, nwedata = nd)` predicts at the observed points. `#[miniextendr(dots = ...)]` says which arguments `...` takes. The generated wrapper refuses the others before it evaluates anything, all in one error, each with the name it most likely meant:

| `dots =` | `...` takes | The Rust function |
|---|---|---|
| `empty` | nothing | reads no dots |
| `empty(allow = ["row.names", "optional"])` | the listed names | ignores them |
| `forward(allow = ["digits"])` | the listed names | passes them on to another R function |
| `data` | anything (no check) | reads them |

An argument the function reads is a parameter, not a name in `...`: R then matches it by name or by position, as for any function. A dotted R name such as `row.names` is a parameter that declares its R name with `r_name` ([MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md#declared-r-formals)): `#[miniextendr(r_name = "row.names", default = "NULL")] row_names: Option<String>` on a function, `r_name(row_names = "row.names")` on an impl method. `dots = data` is for names the function can't know in advance.

```rust
/// @param x A `fit`.
/// @param digits Significant digits.
/// @param ... Must be empty.
/// @export
#[miniextendr(s3(generic = "format", class = "fit"), dots = empty)]
pub fn format_fit(x: List, #[miniextendr(default = "3L")] digits: i32, _dots: ...) -> String {
    /* ... */
}

/// `data.frame()` calls `as.data.frame(x, optional = TRUE, stringsAsFactors = ...)`,
/// and from R 4.7 also passes `validRN = FALSE`.
/// @param x A `fit`.
/// @param ... `row.names`, `optional`, `stringsAsFactors` and `validRN`, ignored.
/// @export
#[miniextendr(
    s3(generic = "as.data.frame", class = "fit"),
    dots = empty(allow = ["row.names", "optional", "stringsAsFactors", "validRN"])
)]
pub fn as_data_frame_fit(x: List, _dots: ...) -> DataFrame { /* ... */ }
```

```r
format(fit, digts = 2)
#> Error in format(fit, digts = 2) :
#>   unused argument 'digts' (did you mean 'digits'?)
format(fit, digts = 2, zzz = 1)
#> Error in format(fit, digts = 2, zzz = 1) :
#>   unused arguments 'digts' (did you mean 'digits'?), 'zzz'
```

- **Where the check runs.** First in the wrapper body, after the lifecycle notice and before the argument checks, so a misspelt argument is reported before the missing one it was meant to be. It reads `...length()` and `...names()` only, so no argument is forced: `format(fit, digts = stop("boom"))` reports `digts`. When `...` is empty the cost is one `...length()` call.
- **Names.** Every name not in `allow` is refused. Partial matching does not apply: `opt = TRUE` is not `optional`.
- **Unnamed arguments.** A method whose only formal is `x` receives the generic's later arguments in `...`, unnamed, when the caller passes them by position.
  - Under `forward` they pass, as they are. The function the dots go on to matches them by position itself.
  - Under `empty` nothing reads them, so only their number counts. Up to one unnamed argument is taken for each allowed name not given by name, and the rest are refused. With the `as.data.frame` method above:

    ```r
    as.data.frame(fit, NULL, TRUE)              # row.names and optional, by position
    as.data.frame(fit, NULL, TRUE, FALSE, 1)
    #> Error in as.data.frame(fit, NULL, TRUE, FALSE, 1) :
    #>   unused argument '..4' (unnamed)
    ```

  - `empty` with no `allow` takes none.
- **The suggestion.** It is taken from the wrapper's formals and the allowed names. It is the one name the argument is a prefix of. Otherwise it is the first closest name by edit distance, where swapping two neighbouring characters counts as one edit. The distance must be at most a third of the argument's length, but at least one edit, and fewer edits than the argument has characters. If no name qualifies, there is no suggestion.
- **The condition** is an argument error ([CONDITIONS.md](CONDITIONS.md#argument-errors-from-a-body)), carrying:
  - **Classes:** `miniextendr_error_unused_argument`, then the crate's `conversion_error_class`, `rust_error` and the base classes. `class = "pkg_unused_argument"` (or `class = ["a", "b"]`) in `empty(..)` / `forward(..)` puts the package's own classes in front. A class in both the package's and the crate's classes keeps only its first place.
  - **Fields:**
    - `kind = "conversion"`;
    - `param = "..."`;
    - `argument`: each refused argument, `..<i>` for an unnamed one at position `i` of `...`;
    - `suggestion`: one entry per argument, `NA` where there is none.
  - **Call:** the wrapper's call, the generic's for an S3 method, `.mx_call` under `call = caller`, or none under `call = none`.
- **Which `...`.**
  - A standalone function's `...` is its own dots parameter (`_: ...`, `&Dots` or `LazyDots`), so every role needs one. An S3 method takes one anyway.
  - An impl-block method of an S3, S4 or S7 class gets the generic's dispatch `...` without one, and `empty` checks that `...` (unless `s3(no_dots)` / `s7(no_dots)` removes it). So does a vctrs protocol method.
  - R6 and env methods, and static methods, have only the formals of the Rust signature.
  - `forward` and `data` hand the arguments to the function, so they need its dots parameter.
  - [Trait impl methods](TRAIT_ABI.md#argument-types) accept `dots = empty` and `empty(allow = [...], class = ...)`. The check uses the dispatch `...` or an explicit `&Dots`. Without the attribute, the wrapper leaves `...` unchecked.
- **Scope.** The attribute applies to one function or method. There is no crate-level default. The `[[`, `as.list()` and `[[<-` field methods that `s3(r_data_accessors)` generates make the same check on a bare pointer, always, with no attribute, and so does an env class's `[[`. The `[[` method takes `exact` as a formal (see [CLASS_SYSTEMS.md](CLASS_SYSTEMS.md#field-syntax-on-s3-s4-and-env-classes)).

`rpkg/src/rust/dots_policy_tests.rs` has the fixtures (standalone S3 methods, a plain function with a required argument, `forward` with a package class, an impl-block S3 method and an R6 method), and `rpkg/src/rust/trait_abi_tests.rs` has the S3 trait methods. The tests are in `rpkg/tests/testthat/test-dots-policy.R`.

## typed_list! Macro

Each `typed_list!` invocation returns a reference to one static
`TypedListSpec`. Repeated calls reuse the same table of entries. Pass the
result directly to `Dots::typed`, `DataFrame::validate` or `validate_list`.
Each call still checks the names and values of its own input.

### Basic Syntax

```rust
typed_list!(
    field_name => type_spec,
    another_field => type_spec,
    optional_field? => type_spec,  // ? marks optional
)
```

### Type Specifications

| Syntax | Description |
|--------|-------------|
| `numeric()` | Real/double vector, any length |
| `numeric(4)` | Real/double vector, exactly 4 elements |
| `integer()` | Integer vector |
| `logical()` | Logical vector |
| `character()` | Character vector |
| `raw()` | Raw vector |
| `complex()` | Complex vector |
| `list()` | List (VECSXP) or `NULL`; a pairlist is refused, as `List` refuses one |
| `"data.frame"` | Object inheriting from class |
| `"my_class"` | Any class name as string literal |

### Strict Mode

By default, extra fields are allowed. Use `@exact;` for strict validation:

```rust
typed_list!(@exact;
    x => numeric(),
    y => numeric()
)
// Extra fields like `z` will cause an error
```

## Manual Validation

Call `.typed()` explicitly in your function body:

```rust
use miniextendr_api::typed_list;

#[miniextendr]
pub fn validate_args(dots: ...) -> Result<String, String> {
    let args = dots.typed(typed_list!(
        alpha => numeric(4),
        beta => list(),
        gamma? => character()  // optional
    )).map_err(|e| e.to_string())?;

    let alpha: Vec<f64> = args.get("alpha").map_err(|e| e.to_string())?;
    let gamma: Option<String> = args.get_opt("gamma").map_err(|e| e.to_string())?;

    Ok(format!("alpha has {} elements", alpha.len()))
}
```

### Runtime specifications

When the set of fields depends on a runtime option, build the entries in
an array or vector and pass a slice to `TypedListSpec::new` (extra fields
allowed) or `TypedListSpec::strict`. The field names and class names must
be static strings.

```rust
use miniextendr_api::{TypeSpec, TypedEntry, TypedListSpec};

let mut entries = vec![TypedEntry::required("x", TypeSpec::Numeric(None))];
if require_label {
    entries.push(TypedEntry::required("label", TypeSpec::Character(Some(1))));
}
let spec = TypedListSpec::strict(&entries);
let checked = dots.typed(&spec)?;
let x: Vec<f64> = checked.get("x")?;
```

The validated list borrows the spec, so keep the spec and its entries in
scope while using the result. The input list also needs to stay reachable
from R, as it does during a call with `...`.

## Attribute Sugar (Recommended)

Use `#[miniextendr(dots = typed_list!(...))]` for automatic validation:

```rust
#[miniextendr(dots = typed_list!(x => numeric(), y => numeric()))]
pub fn my_func(_: ...) -> String {
    // `dots_typed` is automatically created and validated
    let x: f64 = dots_typed.get("x").expect("x");
    let y: f64 = dots_typed.get("y").expect("y");
    format!("x={}, y={}", x, y)
}
```

This injects validation at the start of the function body, over the dots binding (`__miniextendr_dots` for `_: ...`, otherwise the name of the `name: ...` or `name: &Dots` parameter, at any position):
```rust
let dots_typed = __miniextendr_dots
    .typed(typed_list!(...))
    .unwrap_or_else(|e| miniextendr_api::arg_error!(
        param = "...", "dots validation failed: {e}"
    ));
```

Validation failures use the same argument-error condition as wrapper checks:
`kind = "conversion"`, `param = "..."`, and the package's configured
`conversion_error_class` ahead of `rust_error`. The message keeps the
typed-list error's human-readable text.

### With Optional Fields

```rust
#[miniextendr(dots = typed_list!(
    name => character(),
    greeting? => character()
))]
pub fn greet(_: ...) -> String {
    let name: String = dots_typed.get("name").expect("name");
    let greeting: Option<String> = dots_typed.get_opt("greeting").expect("greeting");
    let greeting = greeting.unwrap_or_else(|| "Hello".to_string());
    format!("{}, {}!", greeting, name)
}
```

## TypedList Methods

After validation, `TypedList` provides typed accessors:

- `get<T>(&self, name: &str) -> Result<T, TypedListError>` - Get required field
- `get_opt<T>(&self, name: &str) -> Result<Option<T>, TypedListError>` - Get optional field
- `get_raw(&self, name: &str) -> Result<SEXP, TypedListError>` - Get raw SEXP
- `as_list(&self) -> List` - Get underlying List

`get::<T>()` and `get_opt::<T>()` accept **both** scalar and vector/collection
target types. `T` can be a scalar (`f64`, `i32`, `String`, `bool`, …) **or** a
vector (`Vec<f64>`, `Vec<i32>`, `Vec<String>`, `Vec<Option<T>>`, …) — anything
implementing `TryFromSexp` with a `Display` error type:

```rust
let survive: Vec<i32> = args.get("survive")?;       // integer() field -> Vec<i32>
let weights: Vec<f64> = args.get("weights")?;       // numeric() field -> Vec<f64>
let labels: Option<Vec<String>> = args.get_opt("labels")?;  // optional character()
```

## Error Types

`TypedListError` variants:

| Variant | Description |
|---------|-------------|
| `NotList` | Input was not a list |
| `Missing { name }` | Required field is missing |
| `WrongType { name, expected, actual }` | Field has wrong type |
| `WrongLen { name, expected, actual }` | Field has wrong length |
| `ExtraFields { names }` | Extra fields in strict mode |
| `DuplicateNames { name }` | Duplicate field names |

## R Usage

From R, call functions with named arguments:

```r
# Valid
validate_args(alpha = c(1.0, 2.0, 3.0, 4.0), beta = list(1, 2))

# Missing required field -> error
validate_args(beta = list(1, 2))
# Error: missing required field: "alpha"

# Wrong type -> error
validate_args(alpha = 1:4, beta = list())  # integer instead of numeric
# Error: field "alpha" has wrong type: expected numeric, got integer

# Wrong length -> error
validate_args(alpha = c(1.0, 2.0), beta = list())  # 2 elements instead of 4
# Error: field "alpha" has wrong length: expected 4, got 2
```
