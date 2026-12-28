# Enums and Factors Guide

How to map Rust enums to R factors and character strings.

miniextendr provides two complementary systems for enum-like types:

| System | R Representation | Partial Match | Default | Use Case |
|--------|-----------------|---------------|---------|----------|
| `RFactor` | Factor (integer + levels) | No | - | Categorical data for `table()`, `lm()`, etc. |
| `MatchArg` | Character scalar | Yes | First choice | Parameter validation (`match.arg()` style) |

Both systems pass the enum **by value** (as a factor/string). If instead you want
the enum to be a methods-bearing **instance** — an `ExternalPtr` wrapped with a
class-system `impl` block — see
[CLASS_SYSTEMS.md § Enums: value vs instance](CLASS_SYSTEMS.md#enums-value-vs-instance).
Note the two are **mutually exclusive**: deriving `ExternalPtr` alongside
`MatchArg`/`RFactor` is a compile error (`E0119`, conflicting `IntoR`).

## RFactor: enum as R Factor

Maps a Rust enum to an R factor with levels. Each variant becomes a level.
Level lookup borrows the enum. Neither `Copy` nor `Clone` is required.

```rust
#[derive(RFactor)]
pub enum Color {
    Red,    // level index 1
    Green,  // level index 2
    Blue,   // level index 3
}
```

Use in functions:

```rust
#[miniextendr]
pub fn describe(color: Color) -> &'static str {
    match color {
        Color::Red => "warm",
        Color::Green => "cool",
        Color::Blue => "cool",
    }
}

#[miniextendr]
pub fn favorite() -> Color {
    Color::Blue
}
```

From R:

```r
describe(factor("Red", levels = c("Red", "Green", "Blue")))
# [1] "warm"

favorite()
# [1] Blue
# Levels: Red Green Blue
```

### Rename Variants

```rust
#[derive(RFactor)]
#[r_factor(rename_all = "snake_case")]
pub enum Status {
    InProgress,   // level: "in_progress"
    Completed,    // level: "completed"
    NotStarted,   // level: "not_started"
}

#[derive(RFactor)]
pub enum Priority {
    #[r_factor(rename = "lo")]
    Low,
    #[r_factor(rename = "med")]
    Medium,
    #[r_factor(rename = "hi")]
    High,
}
```

Supported `rename_all` values: `snake_case`, `kebab-case`, `lower`, `upper`.

### Interaction factors

Use `#[r_factor(interaction = [...])]` when each outer variant wraps the same
inner factor in one tuple field. Give the inner levels in their declared order,
including any renames. The derive checks the labels against the inner type
at compile time. `sep` joins each outer and inner level and defaults to `"."`.

<!-- docs-examples-check -->
```rust
use miniextendr_api::RFactor;

#[derive(RFactor)]
pub enum Dose { Low, High }

#[derive(RFactor)]
#[r_factor(interaction = ["Low", "High"], sep = "_")]
pub enum Treatment { Control(Dose), Treated(Dose) }
```

The levels in R are `Control_Low`, `Control_High`, `Treated_Low` and
`Treated_High`, in that order. `Treatment::Treated(Dose::Low)` maps to the
third level.

### Factor Vectors

With `#[derive(RFactor)]`, `Vec<T>`, `Box<[T]>`, `[T; N]` and `Vec<Option<T>>`
read and return factors with the enum's levels. An array requires exactly
`N` elements. The empty array retains all levels.

`Option<T>` reads a length-one factor, with `NULL`, `NA` or a factor `NA`
read as `None`. Returning `None` gives a length-one factor with an `NA` code
and all levels, just like a missing element of `Vec<Option<T>>`. For an
optional container such as `Option<Vec<T>>` or `Option<[T; N]>`, returning
`None` gives `NULL`.

```rust
#[miniextendr]
pub fn all_colors() -> Vec<Color> {
    vec![Color::Red, Color::Green, Color::Blue]
}

#[miniextendr]
pub fn parse_colors(input: Vec<Option<Color>>) -> Vec<&'static str> {
    input.iter().map(|c| match c {
        Some(Color::Red) => "red",
        Some(Color::Green) => "green",
        Some(Color::Blue) => "blue",
        None => "NA",
    }).collect()
}
```

From R:

```r
all_colors()
# [1] Red   Green Blue
# Levels: Red Green Blue

x <- factor(c("Red", NA, "Blue"), levels = c("Red", "Green", "Blue"))
parse_colors(x)
# [1] "red" "NA"  "blue"
```

An argument has to be a factor with exactly the type's levels, in order, as for
the scalar. A `Vec<T>`, `Box<[T]>` or `[T; N]` argument also refuses `NA`,
naming every refused element in one error.

`FactorVec<T>` and `FactorOptionVec<T>` can also return a factor for a
unit-only `#[derive(DataFrameRow)]` enum or a hand-written `RFactor`.

### Move a vector into ALTREP

Return `Vec<T>` for eager conversion or `Altrep<Vec<T>>` to transfer the
existing vector to R without copying its elements. A derived `RFactor`
produces a factor with its levels attached immediately. A derived `MatchArg`
produces a character vector.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{Altrep, MatchArg, RFactor, miniextendr};

#[derive(RFactor)]
enum Color { Red, Blue }

#[derive(MatchArg)]
enum Mode { Fast, Safe }

#[miniextendr]
fn colors() -> Altrep<Vec<Color>> {
    Altrep(vec![Color::Red, Color::Blue])
}

#[miniextendr]
fn modes() -> Altrep<Vec<Mode>> {
    Altrep(vec![Mode::Safe, Mode::Fast])
}
```

Only the handoff is zero-copy. R reads individual codes or strings on demand.
A request for a contiguous pointer materializes a private R buffer, not a
pointer into Rust enum storage. Reading an R vector back as `Vec<T>` or
`[T; N]` decodes new Rust values. Use plain `Vec<T>` if R will immediately
need the entire converted vector.

### Hand-written factors

When a type already has hand-written `MatchArg` and `RFactor` implementations,
put `#[as_factor]` on the `MatchArg` block to give the type and its
containers the same factor conversions as `#[derive(RFactor)]`. The attribute
goes there because `MatchArg` selects how a `Vec<T>` is returned. It is a
separate attribute from the data-frame field option `#[dataframe(as_factor)]`
(see [data frames](DATAFRAME.md)), which stores one field as a factor column.

```rust
use miniextendr_api::{MatchArg, RFactor, as_factor};

struct Switch(bool);

#[as_factor]
impl MatchArg for Switch {
    const CHOICES: &'static [&'static str] = &["on", "off"];

    fn from_choice(choice: &str) -> Option<Self> {
        match choice {
            "on" => Some(Self(true)),
            "off" => Some(Self(false)),
            _ => None,
        }
    }

    fn to_choice(&self) -> &'static str {
        Self::CHOICES[usize::from(!self.0)]
    }
}

impl RFactor for Switch {
    fn to_level_index(&self) -> i32 {
        if self.0 { 1 } else { 2 }
    }

    fn from_level_index(index: i32) -> Option<Self> {
        match index {
            1 => Some(Self(true)),
            2 => Some(Self(false)),
            _ => None,
        }
    }
}
```

`Switch(false)` returns a length-one factor with code 2 and levels
`c("on", "off")`. The level order comes from `CHOICES`. The scalar reader
checks that order and rejects missing values. Use `Option<Switch>` to accept
a missing value or `Vec<Option<Switch>>` for a vector that can contain `NA`.

The attribute generates `IntoR`, `TryFromSexp`, the container element impls
and the `MatchArg` vector writer. Remove any existing implementations of
those conversions, including an override of `__mx_vec_into_sexp`, before
opting in. Keep both `MatchArg` and `RFactor`. To keep custom scalar
conversions, leave off the attribute. By default `Vec<Switch>` then returns
character choices, and individual functions can still return `FactorVec`
or `FactorOptionVec` for factors.

Use separate wrapper types if you also need `RNativeType`. Its array
implementation reads native R storage directly and conflicts with the
factor implementation, which converts one-based level codes.

### Reading codes when the levels come from R

Use `FactorCodes` for operations that need the stored order of the levels.
It reads the one-based codes without checking the labels. For example,
`factor(c("a", NA, "z"), levels = c("z", "a"))` yields
`[Some(2), None, Some(1)]`. A plain integer vector keeps its values.
Compare the levels separately before comparing codes from two factors.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{FactorCodes, miniextendr};

#[miniextendr]
pub fn level_codes(x: FactorCodes) -> Vec<Option<i32>> {
    x.0
}
```

In a custom reader, use `SexpError::r_reason(false)` for a complete R-facing
diagnostic. If your message already names the expected input, pass `true`
to get just the reason, such as `got character`.

### Caching

The `#[derive(RFactor)]` macro generates a `OnceLock`-cached levels STRSXP. The
levels string vector is allocated once and reused for all subsequent conversions,
giving ~4x speedup for single-value conversions.

### Via `#[miniextendr]`

Instead of `#[derive(RFactor)]`, you can use the attribute macro:

```rust
#[miniextendr]
pub enum Color { Red, Green, Blue }
```

These are equivalent. `#[miniextendr]` on a fieldless enum dispatches to the same
RFactor derive internally.

---

## MatchArg: enum as string parameter

Maps a Rust enum to R character strings with `match.arg()` validation. Supports
partial matching and defaults to the first variant when `NULL` is passed (an
`Option<T>` parameter is the exception; see "Optional Choice" below). Choice lookup borrows the enum; neither `Copy` nor `Clone` is required.

With `#[derive(MatchArg)]`, an `Option<T>` return gives a single choice or
`NA_character_`. A plain `[T; N]` argument matches exactly `N` strings or
factor labels individually. It accepts a typed empty vector for `N = 0`.
Only an explicit `match_arg` parameter with `several_ok` expands `NULL` to
all choices. A returned array contains the canonical choice strings.

```rust
#[derive(MatchArg)]
pub enum Mode {
    Fast,    // choice: "Fast"
    Safe,    // choice: "Safe"
    Debug,   // choice: "Debug"
}
```

Use in functions:

```rust
#[miniextendr]
pub fn run(#[miniextendr(match_arg)] mode: Mode) -> String {
    match mode {
        Mode::Fast => "running fast".into(),
        Mode::Safe => "running safe".into(),
        Mode::Debug => "running debug".into(),
    }
}
```

The generated R wrapper shows the choice list directly as the formal default
and validates through a helper defined once at the top of the wrappers file:

```r
run <- function(mode = c("Fast", "Safe", "Debug")) {
  mode <- .miniextendr_match_arg(mode, c("Fast", "Safe", "Debug"), "mode")
  .Call(C_mypkg_run, mode)
}
```

`.miniextendr_match_arg()` follows `base::match.arg()`: an omitted argument
(or `NULL`) selects the first choice, a single string is matched exactly or as
a unique prefix, and a factor is read as its labels. Unlike `match.arg()` the
message names the argument (`'mode' should be one of "Fast", "Safe", "Debug"`)
and the choice list is spelled out in the call rather than read off the formal
(#1552).

The enum's `CHOICES` are spliced in at wrapper-gen time (not stored in an R
variable), so `?run` and tab-completion both show the real options. If you set
an explicit `default = "\"Safe\""`, the splice rotates that value to position 1
of the vector — `match.arg(arg)` returns `arg[1]` when `arg` matches the formal
default, so the rotated value becomes the effective default while the rest of
the choices remain visible: `function(mode = c("Safe", "Fast", "Debug"))`. The
default value must be one of the enum's choices; otherwise wrapper generation panics
at write time. When another parameter is named `c`, the formal default and the
usage line read `mode = base::c("Fast", "Safe", "Debug")`
([MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md#parameters-named-like-a-base-function)).

From R:

```r
run("Fast")       # exact match
run("F")          # partial match → "Fast"
run()             # NULL → default (first choice: "Fast")
run("Saf")        # partial match → "Safe"
run("X")          # Error: 'mode' should be one of "Fast", "Safe", "Debug"
```

A `MatchArg` enum parameter without `#[miniextendr(match_arg)]` gets no R-side
`match.arg()` check. Its Rust conversion reads the value as the check does
(`NULL` or the whole choice vector selects the first choice, a factor is read as
its labels, a unique prefix matches) and refuses a value with the argument
error the check raises, word for word: `'mode' should be one of "Fast",
"Safe", "Debug"`, `'mode' must be of length 1`, `'mode' must be NULL or a
character vector` (#1767). Only `e$rust_type` tells the two apart.

### Choice from an R option

Use `option = "pkg.mode"` alongside `match_arg` or `choices(...)` to let an
R option supply an omitted or `NULL` argument. The option belongs to just
that parameter. This example uses the `Mode` enum above with `Safe` as the
default when the option is unset.

```rust
#[miniextendr]
pub fn select_mode(
    #[miniextendr(match_arg, option = "pkg.mode", default = "\"Safe\"")] mode: Mode,
) -> Mode {
    mode
}
```

```r
local({
  old <- options(pkg.mode = "De")
  on.exit(options(old))
  select_mode()       # "Debug"
  select_mode(NULL)   # "Debug"
  select_mode("F")    # "Fast"
  options(pkg.mode = NULL)
  select_mode()       # "Safe"
})
```

The R formal stays `mode = c("Safe", "Fast", "Debug")`. Any explicit
non-`NULL` input, including that whole vector, bypasses the option. With
no option set, the ordinary rules for `NULL` and omission apply, including
`Option`, `Missing` and `no_default`. An option that selects the only
choice of a `Missing<T>` parameter supplies a present value.

The option must supply a choice, or choices with `several_ok`. The wrapper
reads it once, right before it first checks that parameter, so an invalid
earlier argument is still refused before a later argument is evaluated.
Factor labels, aliases, prefixes
and explicit class and NA checks work as for a direct choice. For an
`Either<T, R>` parameter, pass a value for the other arm explicitly.

If `pkg.mode` is set to `"bad"`, the choice error reads
`` `options(pkg.mode)` should be one of "Safe", "Fast", "Debug" ``.
The condition keeps the same classes, call and `param = "mode"` as a
direct argument error. A custom check message still wins. The generated
help names `getOption("pkg.mode")` unless you supply your own `@param`.

On a method use `#[miniextendr(match_arg(mode), option(mode = "pkg.mode"))]`
or combine `option(mode = "pkg.mode")` with `choices(mode = "a, b")`.
The latter also works on trait implementations.

### Matching a Raw Argument in the Body

Some arguments are only a choice on some paths: an argument the body hands on
to another function, or one whose meaning depends on another argument. Take
it as `SEXP` and match it in the body with `match_arg_param::<T>(value, "mode")`.
It follows the wrapper's `.miniextendr_match_arg()` exactly, results and
messages alike (#1741), and its error raises as the wrapper's argument error
(`kind = "conversion"`, `e$param`, the crate's `conversion_error_class`, the
wrapper's call):

```rust
use miniextendr_api::{MatchArg, SEXP, match_arg_param, miniextendr};

#[derive(MatchArg)]
#[match_arg(rename_all = "snake_case")]
pub enum Fill {
    Drop,
    Draw,
    Error,
}

#[miniextendr]
pub fn fill_with(fill: SEXP) -> String {
    let fill: Fill = match_arg_param(fill, "fill").unwrap_or_else(|e| e.raise());
    fill.to_choice().to_string()
}
```

| `fill` | Result |
|---|---|
| `NULL`, or the whole choice vector `c("drop", "draw", "error")` | `Drop` (the first choice) |
| `"error"`, `"e"` (a unique prefix), `factor("draw")` | that choice |
| `"dr"` (an ambiguous prefix), `"zzz"`, `""` | `'fill' should be one of "drop", "draw", "error"` |
| `NA_character_`, `factor(NA)`, `NA`, `NA_real_`, `c("drop", NA)` | `'fill' must not be NA` |
| `c("drop", "draw")`, `character(0)` | `'fill' must be of length 1` |
| `1L`, `TRUE`, `list("drop")` | `'fill' must be NULL or a character vector` |

As in `match.arg()`, `NA_character_` is matched as the string `"NA"`, so it
selects a choice spelled `"NA"` or with that prefix; when it matches nothing it
is refused as `NA`, with the wording of a `no_na` parameter, also in a value of
several elements, which would otherwise be refused for its length. A value that is
not character and holds an `NA` (a logical `NA`, `NA_real_`) is refused the
same way. Under `several_ok` an element `NA_character_` that matches no choice
gives `'fill' must not be NA` too. The whole choice
vector selects the first choice only when it has no attributes (a named
vector is a vector of length 3). The returned `ArgError` carries the parameter
name and message (`e.param()`, `e.message()`) for a caller that words its own
error; `arg_error!` raises any other argument error from a body
([CONDITIONS.md](CONDITIONS.md#argument-errors-from-a-body)).

`match_arg_param` matches against `T::CHOICES` in declaration order, the
formal of a plain `match_arg` parameter. A parameter with `default = "..."`
moves the default to the front of its formal and its check
(`c("Safe", "Fast", "Debug")` for `default = "\"Safe\""`), which changes the
first choice, the vector that counts as the whole choice vector, and the order
of the choices in the message. A body that matches a value forwarded from such
a formal passes the same default to `match_arg_param_with_default` (#1767):

```rust
let mode: Mode = match_arg_param_with_default(mode, "mode", Mode::Safe)
    .unwrap_or_else(|e| e.raise());
```

The default is a `T`, not a string, so it is always one of the choices. Both
this function and the wrappers writer order the choices with the same code.

### Optional Choice: `Option<T>`

With a plain `T`, an omitted argument and an explicit `NULL` both resolve to
the first choice, so "no choice was made" cannot be expressed. Declare the
parameter as `Option<T>` for that (#1473):

```rust
#[miniextendr]
pub fn run(#[miniextendr(match_arg)] mode: Option<Mode>) -> String {
    match mode {
        Some(mode) => format!("running {mode:?}"),
        None => "engine decides".into(),
    }
}
```

The R formal defaults to `NULL` instead of the choice vector, the prelude
skips the check for `NULL` and for a plain `NA` (R's untyped missing value, a
logical `NA` of length one, #2305), and the auto-generated `@param` line ends
in ", or NULL for no choice". Both arrive as `None`; any other value is
matched exactly as for the plain type, so `NA_character_` and `c(NA, NA)`
are refused as `NA`:

```r
run <- function(mode = NULL) {
  if (!is.null(mode) && !(is.logical(mode) && length(mode) == 1L && is.na(mode))) mode <- .miniextendr_match_arg(mode, c("Fast", "Safe", "Debug"), "mode")
  .Call(C_mypkg_run, mode)
}

run()             # None
run(NULL)         # None
run(NA)           # None
run("Sa")         # Some(Safe)
run("X")          # Error: 'mode' should be one of "Fast", "Safe", "Debug"
```

The same works for `choices(...)` on an `Option<String>` / `Option<&str>`
parameter, and for a `Nullable<T>` parameter, which reads as `Option<T>`
(#2294). A `default = "..."` on an `Option<T>` choice parameter is a compile
error (the formal is `NULL` by definition; drop the `Option` to make a choice
the default). The generated C wrapper decodes the argument with
`match_arg_option_from_sexp`, so any `MatchArg` type works, derived or
hand-written.

### Omitted Choice

`Option<T>` gives up the choice vector in the usage line: the formal has to be
`NULL`. To keep `mode = c("Fast", "Safe", "Debug")` visible in `?run` and still
learn that the caller made no choice, wrap the type in `Missing<..>`. Omission
and nullability stay separate contracts: `Missing` reports the first, `Option`
the second, and neither turns into the other (#1551).

```rust
use miniextendr_api::Missing;

#[miniextendr]
pub fn run(#[miniextendr(match_arg)] mode: Missing<Option<Mode>>) -> String {
    match mode {
        Missing::Absent => "inherit the mode from elsewhere".into(),
        Missing::Present(None) => "explicitly no mode".into(),
        Missing::Present(Some(mode)) => format!("running {mode:?}"),
    }
}
```

```r
run <- function(mode = c("Fast", "Safe", "Debug")) {
  .mx_absent_mode <- missing(mode) || identical(mode, c("Fast", "Safe", "Debug"))
  if (!.mx_absent_mode && !is.null(mode) && !(is.logical(mode) && length(mode) == 1L && is.na(mode))) mode <- .miniextendr_match_arg(mode, c("Fast", "Safe", "Debug"), "mode")
  .Call(C_mypkg_run, .call = sys.call(), if (.mx_absent_mode) quote(expr=) else mode)
}

run()                               # Missing::Absent
run(c("Fast", "Safe", "Debug"))     # Missing::Absent, the formal passed whole
run(NULL)                           # Missing::Present(None)
run(NA)                             # Missing::Present(None)
run("Sa")                           # Missing::Present(Some(Safe))
run("X")                            # Error: 'mode' should be one of "Fast", "Safe", "Debug"
```

The wrapper skips the check for an omitted argument and forwards R's
missing-argument sentinel to Rust (the same `quote(expr=)` forwarding every
`Missing<T>` parameter uses), so the formal default is only documentation.
Passing that default explicitly means the same as leaving it out (#2152): a
value `identical()` to the formal, such as the usage line pasted back,
skips the check and reaches Rust as `Absent` too. The wrapper makes that
comparison once, before the check, and keeps the answer in
`.mx_absent_mode`, which the `.Call()` argument reads: the matched value is
never compared with the formal (#2182). `identical()` compares
attributes, so a named or classed copy of the vector is not the formal, and
the check reads it as any other value: a named copy is refused for its
length, and a factor of the choices reads as its labels, the whole vector, so
as the first choice. Explicit `NULL` is `Present(None)`, exactly as for any
`Missing<Option<T>>`; collapse the two with `mode.into_option().flatten()`
when the difference does not matter. The auto-generated `@param` line ends in
", or NULL; omitting the argument or passing the whole list means no choice".

Every form follows one rule. Without `Missing`, the whole choice vector reads
the way `match.arg()` reads it, as the first choice. `Missing<X>` behaves like
`X` for every supplied value, and reports `Absent` for an omitted argument and
for its formal passed whole, since passing the formal is the same call as
leaving it out. So in one package, `c("Fast", "Safe", "Debug")` reaches a
`Mode` parameter as `Fast` and a `Missing<Mode>` parameter as `Absent`: the
parameter's type decides, not the call. A `several_ok` list is the
exception: it reads its whole vector as every choice, omittable or not:

| Parameter type | Formal | Omitted | Choice vector | `NULL` | `"Sa"` |
|----------------|--------|---------|---------------|--------|--------|
| `Mode` | choices | `Fast` (first) | `Fast` (first) | `Fast` | `Safe` |
| `Option<Mode>` | `NULL` | `None` | `Some(Fast)` (first) | `None` | `Some(Safe)` |
| `Missing<Mode>` | choices | `Absent` | `Absent` | `Present(Fast)` | `Present(Safe)` |
| `Missing<Option<Mode>>` | choices | `Absent` | `Absent` | `Present(None)` | `Present(Some(Safe))` |
| `Missing<Vec<Mode>>` (`several_ok`) | choices | `Absent` | `Present` (all) | `Present` (all) | `Present(vec![Safe])` |
| `Either<Mode, R>` | choices | `Left(Fast)` (first) | `Left(Fast)` (first) | `Right(..)` (converted to `R`; a `DataFrame` refuses it) | `Left(Safe)` |
| `Missing<Either<Mode, R>>` | choices | `Absent` | `Absent` | `Present(Right(..))` (converted to `R`) | `Present(Left(Safe))` |
| `Missing<Either<Vec<Mode>, R>>` (`several_ok`) | choices | `Absent` | `Present(Left(..))` (all) | `Present(Right(..))` (converted to `R`) | `Present(Left(vec![Safe]))` |

This holds for a choice type with a single variant too. Its formal is
`c("Only")`, so under `Missing<..>` an omitted argument and `"Only"` passed
whole reach Rust as `Absent`, while `"On"`, `factor("Only")` and an alias of
`Only` match the choice and reach Rust as `Present(Only)` (#2182).

To refuse an explicit `NULL` in any of these forms, with your own message, see
[Refusing an Explicit `NULL`](#refusing-an-explicit-null).

`choices(...)` accepts the same wrappers around `String` / `&str`. `Missing<..>`
has to be the outermost wrapper (`Option<Missing<T>>` is a compile error), and
it cannot carry a `default = "..."` (nor `defaults(p = "...")` on a method), a
compile error. Other `Missing<T>` parameters take one (#2161), but here it
would mean nothing: an omitted argument reaches Rust as `Absent`, so a default
picks no choice, and the formal already shows the choices, which the
`identical()` check above compares with. Drop `Missing` to make a choice the
default (`default = "\"Safe\""` on `Mode`), or drop the default. Impl methods of every class system take
the same types through the method-level `match_arg(p)` /
`match_arg_several_ok(p)` / `choices(p = "...")` attributes; trait methods
accept `choices(p = "...")` / `choices_several_ok(p = "...")` only, so they
take the string forms (`Missing<String>`, `Missing<Option<String>>`,
`Missing<Vec<String>>`, and with the `either` feature
`Missing<Either<String, R>>` / `Missing<Either<Vec<String>, R>>`). An omitted
argument crosses the trait ABI of a `#[miniextendr]` trait as R's
missing-argument sentinel, so a cross-package call sees `Absent` too.

A hand-written R function in front of such a wrapper passes omission on if
its own formal has no default: `run <- function(mode) run_impl(mode)`
reaches Rust as `Absent` when called as `run()`. With a default, `run()`
hands that default over as a supplied value (R's `missing()` does not see
through a formal with a default). It still reaches Rust as `Absent` when it
is the wrapper's own formal, the same choices in the same order
(`function(mode = c("Fast", "Safe", "Debug")) run_impl(mode)`), and any other
default (`c("Fast", "Safe")`) is matched as a value. To give the generated
wrapper itself a bare formal, use `no_default` (below).

#### Without a Default: `no_default`

The choice vector in the formal tells an R user that omitting the argument
picks the first choice (every choice under `several_ok`). A function that
refuses an omitted argument has no such default. Add `no_default` and the
formal is the bare name (#1828):

```rust
use miniextendr_api::{arg_error, miniextendr, Missing};

#[miniextendr]
pub fn run(#[miniextendr(match_arg, no_default)] mode: Missing<Mode>) -> String {
    match mode {
        Missing::Absent => arg_error!(param = "mode", "'mode' is required: there is no mode to assume"),
        Missing::Present(mode) => format!("running {mode:?}"),
    }
}
```

```r
run <- function(mode) {
  if (!missing(mode)) mode <- .miniextendr_match_arg(mode, c("Fast", "Safe", "Debug"), "mode")
  .Call(C_mypkg_run, .call = sys.call(), if (missing(mode)) quote(expr=) else mode)
}

run()             # Error: 'mode' is required: there is no mode to assume
run("Sa")         # Missing::Present(Safe)
run("X")          # Error: 'mode' should be one of "Fast", "Safe", "Debug"
```

Only the formal changes, and with it the usage line (`run(mode)`) and
`args(run)`. The prelude, the choice list, partial matching and factor input
stay as they were, since the helpers take the choice list as an argument.
With no vector in the formal, the whole choice vector passed explicitly is
matched like any value (`run(c("Fast", "Safe", "Debug"))` is
`Present(Fast)`, as for a plain `Mode`). An
omitted `Missing<..>` argument still reaches Rust as `Absent`, so the function
words its own refusal (here with `arg_error!`, the argument error the
wrapper's own checks raise; see
[CONDITIONS.md](CONDITIONS.md#argument-errors-from-a-body)). Any other type (`Mode`, `Option<Mode>`, an `Either`, a
`several_ok` list) behaves like any parameter without a default: the prelude's
first use of the omitted argument raises R's `argument "mode" is missing, with
no default`.

The auto-generated `@param` line still lists the choices and the other
accepted values (`, or NULL`, `, or a data frame`), but it drops "omitting the
argument means no choice": what omission means is yours to document. The
keyword works with `choices(...)` and `several_ok` as well
(`#[miniextendr(match_arg, several_ok, no_default)]`). It is a compile error
together with `default = "..."` and on a parameter that is neither `match_arg`
nor `choices`. Impl and trait methods name the parameter at method level,
`no_default(p)` (or `no_default(p, q)`), next to `match_arg(p)` /
`choices(p = "...")`.

### Choice or Another Value: `Either<T, R>`

With the `either` feature, a choice parameter can also take a value of a
different kind: a named route or a data frame of doses, a level name or a
number. Declare it as `Either<T, R>` with the choice type on the left:

```rust
use miniextendr_api::either_impl::Either;
use miniextendr_api::DataFrame;

#[derive(Copy, Clone, Debug, MatchArg)]
#[match_arg(rename_all = "lower")]
pub enum Route { Oral, Bolus, Infusion }

#[miniextendr]
pub fn set_route(#[miniextendr(match_arg)] route: Either<Route, DataFrame>) -> String {
    match route {
        Either::Left(route) => format!("{route:?}"),
        Either::Right(doses) => format!("{} dose rows", doses.nrow()),
    }
}
```

The formal default is `T`'s choice vector, and the prelude matches the
argument only when it is a form `match.arg()` reads (character or factor);
anything else reaches Rust unchanged:

```r
set_route <- function(route = c("oral", "bolus", "infusion")) {
  if (is.character(route) || is.factor(route)) route <- .miniextendr_match_arg(route, c("oral", "bolus", "infusion"), "route")
  .Call(C_mypkg__mx_frame_set_route, environment())
}

set_route()                         # Left(Oral), the first choice
set_route("inf")                    # Left(Infusion)
set_route(data.frame(amt = 1:2))    # Right(<data frame>)
set_route("iv")                     # Error: 'route' should be one of "oral", "bolus", "infusion"
```

The C wrapper decodes with `match_arg_either_or`: character or factor input
becomes `Left(T)` (matched against `MatchArg::CHOICES`), everything else is
converted to `R` with its `TryFromSexp` impl and becomes `Right`. The split
follows the R prelude exactly, so a data frame is never tried as a choice and
a misspelled choice never falls through to `R`. An explicit `NULL` is not a
choice either: it goes to `R` (and fails for `DataFrame`). The auto-generated
`@param` line names the other kind: `One of "oral", "bolus", "infusion", or a
data frame.` A value `R` refuses is refused in the same words:

```r
set_route(1:3)   # Error: 'route' must be one of "oral", "bolus", "infusion", or a data frame: got integer
```

On `Either<T, R>`, `NULL` goes to `R` (a `DataFrame` arm refuses it). To
accept `NULL` as well, declare `Option<Either<T, R>>` (a `NULL` formal) or
`Missing<Option<Either<T, R>>>` (the choice vector stays the formal; omitted
is `Absent`, `NULL` is `Present(None)`).

A plain `NA` is a logical input. Even under `Option<Either<T, R>>` it
goes to the right arm, which may accept logical values. For a choice or
data frame, use `NULL` to leave the choice unset. If your R interface
also treats a single logical `NA` as absent, normalize it at entry to
the generated R wrapper. This example uses the `Route` type above.

```rust
#[miniextendr(r_entry = "if (is.logical(route) && length(route) == 1L && is.na(route)) route <- NULL")]
pub fn route_is_unset(
    #[miniextendr(match_arg)] route: Option<Either<Route, DataFrame>>,
) -> bool {
    route.is_none()
}
```

Both `route_is_unset(NA)` and `route_is_unset(NULL)` return `TRUE`.
Other logical values, logical vectors and typed missing values such as
`NA_integer_` keep their usual conversion rules. This entry code runs
only through the R wrapper. Direct `.Call` and Rust calls bypass it.

When a custom right arm declares an R-facing expectation through
`TryFromSexp`, a conversion error uses that wording in the choice list.
The `rust_type` field still identifies the Rust parameter type.

The layers of the previous sections compose with it, outermost first:
`Option<Either<T, R>>` has a `NULL` formal and turns `NULL` into `None`,
`Missing<Either<T, R>>` and `Missing<Option<Either<T, R>>>` keep the choice
vector and report an omitted argument as `Absent`. `choices("a", "b")` works
the same way on `Either<String, R>`. Impl methods take all of these through
`match_arg(p)` / `choices(p = "...")`, trait methods the `choices` forms
(`choices(p = "...")` on `Either<String, R>` or `Missing<Either<String, R>>`).
The parameter types of a `#[miniextendr]` trait also cross its trait ABI,
which converts each one with `TryFromSexp` / `IntoR`; `Option<Either<..>>`
has a `TryFromSexp` impl (`NULL` → `None`, otherwise the left-first `Either`
conversion, not the choice decoding) but no `IntoR`, so the `Option` layer is
not available on a trait method.
The other arm's name in
the `@param` line comes from its Rust type (`DataFrame` is "a data frame",
`List` "a list", `f64` "a number", `Vec<String>` "a character vector"; a type
R has no name for is shown in code format). A layer inside the left arm
(`Either<Option<T>, R>`) is a compile error: the choice type has to be the left
arm.

The other arm has to read something other than character or factor input,
since every such argument goes to the choice. An arm that reads only strings or
factors could receive at most `NULL`, so it is a compile error that names the
parameter and the arm: `String`, `&str`, `Vec<String>`, `PathBuf`, a type alias
or `#[derive(TryFromSexp)]` newtype of one, your own `MatchArg` or `RFactor`
enum, and any type whose `TryFromSexp::CHARACTER_ONLY` is `true` (see
[Extending miniextendr](EXTENDING_MINIEXTENDR.md#option-2-direct-tryfromsexp-intor-implementation)).
The check reads the arm's conversion, not its name. An `Option<String>` arm is
refused too, since only `NULL` could reach it: for a `NULL` alternative,
declare the parameter as `Option<Either<T, R>>`. `AsCharacter` and
`AsCharacterVec` are allowed, because they also read numbers the way
`as.character()` does (`101L` reaches the arm as `"101"`).

#### Several Choices or Another Value

`several_ok` takes the same split with a list on the left: `Either<Vec<T>, R>`
or `Either<Box<[T]>, R>` accepts one or more choices or a value of another kind
(#1612):

```rust
#[miniextendr]
pub fn set_routes(
    #[miniextendr(match_arg, several_ok)] routes: Either<Vec<Route>, DataFrame>,
) -> String {
    match routes {
        Either::Left(routes) => format!("{} routes", routes.len()),
        Either::Right(doses) => format!("{} dose rows", doses.nrow()),
    }
}
```

```r
set_routes <- function(routes = c("oral", "bolus", "infusion")) {
  if (is.character(routes) || is.factor(routes)) routes <- .miniextendr_match_arg_several(routes, c("oral", "bolus", "infusion"), "routes")
  .Call(C_mypkg__mx_frame_set_routes, environment())
}

set_routes()                        # Left([Oral, Bolus, Infusion]), every choice
set_routes(c("inf", "or"))          # Left([Infusion, Oral]), in the order given
set_routes(data.frame(amt = 1:2))   # Right(<data frame>)
set_routes(c("oral", "iv"))         # Error: 'routes' element 2 ("iv") should be one of ...
set_routes(character(0))            # Error: 'routes' must be of length >= 1
```

Character or factor input is matched element by element, as for a plain
`several_ok` list (see [Multiple Choices with
`several_ok`](#multiple-choices-with-several-ok)), and an omitted argument
selects every choice as `Left`. Anything else goes to `R`, and a value `R`
refuses reads `'routes' must be one or more of "oral", "bolus", "infusion", or
a data frame: got integer`. An explicit `NULL`
goes to `R` too: that is the one difference from `several_ok` on `Vec<T>`,
where `NULL` selects every choice. Only the owned containers decode under
`Either`: `Either<[T; N], R>` and `Either<&[T], R>` are compile errors, and so
is an `R` that reads only character input (`Either<Vec<T>, Vec<String>>`), as
for a scalar choice.

The layers stack as for a scalar `Either`: `Missing<Either<Vec<T>, R>>` keeps
the choice vector and reports an omitted argument as `Absent` (an explicit
`NULL` is `Present` of the `R` conversion), `Option<Either<Vec<T>, R>>` has a
`NULL` formal and reads both an omitted argument and `NULL` as `None`, and
`Missing<Option<Either<Vec<T>, R>>>` keeps the choice vector with `Absent` for
an omitted argument and `Present(None)` for `NULL`. A bare `Option<Vec<T>>`
stays a compile error, since `NULL` already means every choice there.
`choices("a", "b"), several_ok` works the same way on `Either<Vec<String>, R>`.
Impl methods take all of these through `match_arg_several_ok(p)` /
`choices_several_ok(p = "...")`; trait methods take
`choices_several_ok(p = "...")` on `Either<Vec<String>, R>` or
`Missing<Either<Vec<String>, R>>`. The auto-generated `@param` line reads
`One or more of "oral", "bolus", "infusion", or a data frame.`

### Refusing an Explicit `NULL`

A plain choice reads an explicit `NULL` as its first choice, as `match.arg()`
does, and an `Either<T, R>` choice hands it to `R`, which may refuse it in
generic words (`'route' must be one of "oral", "bolus", "infusion", or a data
frame: got NULL`). When the first choice is a setting rather than a neutral
default, or when `NULL` deserves its own hint, refuse it with `not_inherits`:

```rust
#[miniextendr]
pub fn set_rule(
    #[miniextendr(
        match_arg,
        not_inherits("NULL", message = "`rule` can't be NULL; use \"auto\" to reset it.")
    )]
    rule: Missing<Either<Rule, DataFrame>>,
) -> String { /* ... */ }
```

```r
set_rule <- function(rule = c("include", "exclude", "auto")) {
  if (!isTRUE(missing(rule) || !inherits(rule, "NULL"))) .miniextendr_arg_error("rule", message = "`rule` can't be NULL; use \"auto\" to reset it.")
  .mx_absent_rule <- missing(rule) || identical(rule, c("include", "exclude", "auto"))
  if (!.mx_absent_rule && (is.character(rule) || is.factor(rule))) rule <- .miniextendr_match_arg(rule, c("include", "exclude", "auto"), "rule")
  .Call(C_mypkg_set_rule, .call = sys.call(), if (.mx_absent_rule) quote(expr=) else rule)
}
```

`NULL`'s implicit class is `"NULL"`, so `inherits(NULL, "NULL")` is `TRUE`.
The class checks run before the choice is matched, so `NULL` is refused before
it can become the first choice or reach `R`. The refusal raises the same
condition as a failed choice (`rust_error`, `kind = "conversion"`,
`e$param`), and an omitted `Missing<..>` argument still passes as `Absent`.
It works on every form in the table above, `several_ok` included, and on impl
and trait methods through `not_inherits(p(class = "NULL", message = "..."))`.
On an `Option<..>` parameter the check lets `NULL` through, since `NULL` is
that parameter's `None`; drop the `Option` instead. See [Refusing
classes](MINIEXTENDR_ATTRIBUTE.md#refusing-classes) for the attribute itself.

### Rename Variants

Same syntax as RFactor but with `#[match_arg(...)]`:

```rust
#[derive(MatchArg)]
#[match_arg(rename_all = "snake_case")]
pub enum BuildStatus {
    InProgress,    // choice: "in_progress"
    Completed,     // choice: "completed"
}

#[derive(MatchArg)]
pub enum Priority {
    #[match_arg(rename = "lo")]  Low,
    #[match_arg(rename = "med")] Medium,
    #[match_arg(rename = "hi")]  High,
}
```

### Aliases

`#[match_arg(alias = "...")]` on a variant accepts another spelling of its
choice without making it a choice of its own. It is repeatable, and
`rename_all` does not change it:

```rust
#[derive(MatchArg)]
#[match_arg(rename_all = "lower")]
pub enum Color {
    Red,
    #[match_arg(alias = "grey")]
    #[match_arg(alias = "gris", listed = false)]
    Gray,
    Blue,
}

#[miniextendr]
pub fn paint(#[miniextendr(match_arg)] color: Color) -> String { /* ... */ }
```

```r
paint(color = c("red", "gray", "blue"))   # the formal and the usage
paint("grey")   # Gray
paint("gris")   # Gray
paint("gr")     # Gray: a unique prefix of "gray", as before the alias
paint("gre")    # Error: 'color' should be one of "red", "gray", "blue" (or "grey" for "gray")
```

- An alias matches only when typed in full. Prefixes match the choices alone,
  so an alias never makes a prefix ambiguous, and a prefix of an alias is no
  match.
- Matching tries a choice typed exactly, then an alias typed exactly, then a
  unique prefix of a choice.
- Every matcher reads the aliases: the wrapper's check, the `Option`,
  `Missing` and `Either` forms, `several_ok` element by element
  (`c("grey", "red")` is `Gray, Red`), the derived `TryFromSexp`, and
  `match_arg_param()` / `match_arg_param_with_default()`.
- Every error that lists the choices names the aliases after them:
  `(or "grey" for "gray")`, several joined as `(or "oral" for
  "extravascular", "grey" for "gray")`, in the order of the variants, then
  as written on a variant. That is the "should be one of" error of the
  wrapper's check and of `several_ok`, the error of the derived
  `TryFromSexp` and of `match_arg_param()` /
  `match_arg_param_with_default()`, and the `Either` error (`'color' must be
  one of "red", "gray", "blue" (or "grey" for "gray"), or a number: got
  logical`). A `default = "..."` moves its choice to the front of the list,
  not its aliases.
- `listed = false` keeps the aliases of its own `#[match_arg(...)]` out of
  every error; they are matched as before. A type whose aliases are all
  unlisted gets the errors of a type without aliases. `listed` without an
  alias in the same attribute, given twice, or with a value other than
  `true` / `false` is a compile error.
- The formal, the usage and the `@param` line list the choices only.
- The wrapper passes the aliases to its check as `aliases = base::c("grey" =
  "gray")`, and the clause that names the listed ones as `listed = " (or
  \"grey\" for \"gray\")"`, rendered in Rust by the code that words the
  Rust-side errors, so R and Rust word it alike. A type without aliases
  gets the same wrapper as before aliases existed.
- The derive refuses, at the alias, one that is empty, `"NA"`, already a
  choice, given twice, or a prefix of another variant's choice (`alias =
  "re"` on `Gray` would change what `"re"`, today `"red"`, selects). A prefix
  of its own choice is allowed.

For a literal `choices(...)` list, put `aliases(...)` on the same parameter.
Each pair maps a spelling to an existing choice. Rust receives the canonical
string. For example, `paint("grey")`, `paint("light grey")` and `paint("gris")`
all return `"gray"`.

```rust
#[miniextendr]
pub fn paint(
    #[miniextendr(
        choices("red", "gray", "blue"),
        aliases(grey = "gray", "light grey" = "gray"),
        aliases(gris = "gray", listed = false)
    )]
    color: String,
) -> String {
    color
}
```

Write a spelling as an identifier or a quoted string. Quote `"listed"`
when it is a spelling. The flag `listed = false` applies to its own
`aliases(...)` group. Errors list aliases in choice order and then in
declaration order within each choice. The compiler checks the same rules as
for enums and rejects unknown targets. Prefixes, formals and generated help
still use only the canonical choices.

On an inherent or trait method, name the parameter inside `aliases(...)`.
Use the same form with `choices_several_ok` to match each element.

```rust
#[miniextendr(
    choices(color = "red, gray, blue"),
    aliases(color(grey = "gray"))
)]
pub fn paint(&self, color: String) -> String {
    color
}
```

### Via `#[miniextendr]`

```rust
#[miniextendr(match_arg)]
pub enum Mode { Fast, Safe, Debug }
```

### For an Enum You Do Not Own (Newtype)

`#[derive(MatchArg)]` has to sit on the enum's declaration, so it cannot be
attached to an enum from a crate that does not depend on miniextendr (the
usual shape when an R package wraps an existing Rust library). Wrap the
foreign enum in a newtype. Implement `MatchArg` to define the choices and
`TryFromSexp` to read them. Derive `MatchArgIntoR` to return the canonical
string from `to_choice` as an R character scalar.

```rust
use miniextendr_api::{MatchArg, MatchArgIntoR, SEXP, SexpError, TryFromSexp, miniextendr};

// Owned by the wrapped library; no miniextendr types anywhere near it.
use wrapped::Interp;

#[derive(MatchArgIntoR)]
pub struct InterpChoice(pub Interp);

impl MatchArg for InterpChoice {
    const CHOICES: &'static [&'static str] = &["linear", "cubic", "nearest"];

    fn from_choice(choice: &str) -> Option<Self> {
        Some(InterpChoice(match choice {
            "linear" => Interp::Linear,
            "cubic" => Interp::Cubic,
            "nearest" => Interp::Nearest,
            _ => return None,
        }))
    }

    fn to_choice(&self) -> &'static str {
        match self.0 {
            Interp::Linear => "linear",
            Interp::Cubic => "cubic",
            Interp::Nearest => "nearest",
        }
    }
}

impl TryFromSexp for InterpChoice {
    miniextendr_api::owned_sexp!();
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;
    fn try_from_sexp(sexp: SEXP) -> Result<Self, SexpError> {
        miniextendr_api::match_arg_from_sexp(sexp).map_err(Into::into)
    }
}

#[miniextendr]
pub fn interpolate(#[miniextendr(match_arg)] method: InterpChoice) -> f64 {
    wrapped::run(method.0)
}
```

A wrapper around `Option<Interp>` can add `"auto"` to `CHOICES` and map it to
`Self(None)` in `from_choice`. Return `"auto"` from `to_choice` for that value
to preserve the explicit reset token. Omission and `NULL` still select the
first entry in `CHOICES`.

Derived enums and wrappers share the `match.arg()` prelude, the choices
spliced into the formal default
(`function(method = c("linear", "cubic", "nearest"))`), partial matching,
factor input, `several_ok` (`Vec<InterpChoice>`), the `Vec<T>` return path
(via the blanket `IntoRVecElement` bridge), impl-block `match_arg(param)`
attributes, and the auto-injected `@param` choices text. `to_choice` is an
exhaustive `match`, so adding a variant to the wrapped enum requires updating
the newtype before the code will compile.
`CHARACTER_ONLY = true` says the conversion reads only character or factor
input, as a derived enum's does, so `Either<InterpChoice, String>` is refused
like `Either<Route, String>` (see [Choice or Another
Value](#choice-or-another-value-either-t-r)).

[Aliases](#aliases) go in `MatchArg::ALIASES`, not in `from_choice`: the
wrapper's check reads `ALIASES` and never reaches a `from_choice` that maps
`"nn"`, so the two would disagree. `MatchArgAlias::new` makes a listed
alias, `MatchArgAlias::unlisted` one the errors don't name:

```rust
const ALIASES: &'static [MatchArgAlias] = &[
    MatchArgAlias::new("nn", "nearest"),
    MatchArgAlias::unlisted("straight", "linear"),
];
```

The wrappers writer refuses the aliases the derive refuses, plus one whose
choice is not in `CHOICES`, with an error naming the parameter's placeholder.
`rpkg/src/rust/match_arg_foreign_tests.rs` is the reference fixture.

### Inline String Choices

For simple cases where you don't need an enum, use `choices(...)` on a `&str` parameter:

```rust
#[miniextendr]
pub fn correlate(
    x: f64, y: f64,
    #[miniextendr(choices("pearson", "kendall", "spearman"))] method: &str,
) -> String {
    format!("method={}, cor={}", method, x * y)
}
```

### Multiple Choices with `several_ok`

R's `match.arg(..., several.ok = TRUE)` accepts multiple values from the choice
list and returns a character vector. miniextendr exposes this with
`several_ok`, which is valid on both `match_arg` and `choices`:

```rust
// Enum: Vec<Mode> - each element validated against MatchArg::CHOICES
#[miniextendr]
pub fn pick_modes(#[miniextendr(match_arg, several_ok)] modes: Vec<Mode>) -> String { ... }

// Inline: Vec<String> - each element validated against the inline list
#[miniextendr]
pub fn pick_metrics(
    #[miniextendr(choices("mean", "median", "sd", "var"), several_ok)] metrics: Vec<String>,
) -> String { ... }
```

Accepted container shapes: `Vec<T>`, `Box<[T]>`, `&[T]`, and `[T; N]`; under
`Missing<..>` or `Either<.., R>`, `Vec<T>` and `Box<[T]>` only.
`several_ok` without `match_arg` or `choices` is a compile error (no choice
list to validate against). `several_ok` on a scalar type (e.g. `Mode` without
a `Vec`) is also a compile error, and so is `Option<Vec<T>>`.
`Either<Vec<T>, R>` takes one or more choices or a value of another kind (see
[Several Choices or Another Value](#several-choices-or-another-value)).

An omitted argument, and an explicit `NULL`, select the full choice list
(under `Either`, `NULL` goes to the `R` arm instead).
Pass a single string to get partial matching, or a character vector to select
several choices; each element is matched exactly or as a unique prefix.
`Missing<Vec<T>>` (or `Missing<Box<[T]>>`) keeps the choice vector as the
formal and reports an omitted argument as `Missing::Absent` instead; `NULL`
still selects every choice (see [Omitted Choice](#omitted-choice)).

Validation is stricter than `base::match.arg(several.ok = TRUE)`, which keeps
the elements that match and silently drops the rest as long as one element
matched (so `f(c("alpha", "zzz"))` would behave like `f("alpha")`). The
generated prelude routes `several_ok` parameters through an internal helper
that requires every element to match and reports the first that does not,
with its position (#1472):

```r
pick_modes <- function(modes = c("Fast", "Safe", "Debug")) {
  modes <- .miniextendr_match_arg_several(modes, c("Fast", "Safe", "Debug"), "modes")
  .Call(C_mypkg_pick_modes, modes)
}

pick_modes(c("Fast", "zzz"))
#> Error in pick_modes(c("Fast", "zzz")) :
#>   'modes' element 2 ("zzz") should be one of "Fast", "Safe", "Debug"
```

The Rust side (`match_arg_vec_from_sexp`) still checks every element against
`MatchArg::CHOICES`, so a value that bypasses the wrapper is caught too.

### On Impl-Block Methods

An inherent method accepts `match_arg`, `choices` and `several_ok` on the
parameter itself. You can also name the parameter on the method. Keep
each parameter's options in one location. Both forms work for all class
systems (`r6`, `env`, `s3`, `s4`, `s7`, `vctrs`) on constructors and instance
methods. Trait impls support literal `choices` with either spelling.

```rust
#[miniextendr(r6)]
impl Counter {
    // The first choice becomes the constructor's R default.
    pub fn new(#[miniextendr(match_arg)] mode: Mode) -> Self { ... }

    // Equivalent to `#[miniextendr(match_arg_several_ok(modes))]` on reset.
    pub fn reset(&mut self, #[miniextendr(match_arg, several_ok)] modes: Vec<Mode>) -> i32 { ... }

    // Method-level choices use a comma-separated string.
    #[miniextendr(choices(level = "low, medium, high"))]
    pub fn describe(level: String) -> String { ... }
}
```

Each form generates the same R `match.arg` prelude you get on standalone
functions, including the choices vector as the formal default.

The vctrs class system accepts `match_arg` on its `fn new()` constructor
even though vctrs constructors return a data vector (`Vec<T>`) rather than
`Self`. The vctrs generator recognizes a receiverless `new` as the
constructor regardless of return type.

### Auto-Injected `@param` Docs

An undocumented `match_arg` parameter gets a choice list from the enum's
`CHOICES` when miniextendr writes the wrappers. With no variant comments
it gets the same short sentence as a `choices(...)` parameter.

```r
#' @param mode One of "Fast", "Safe", "Debug".
```

Add `///` comments to the variants to explain each choice in the generated
help. For example, the following enum produces a bulleted list.

```rust
#[derive(MatchArg)]
#[match_arg(rename_all = "lower")]
enum Mode {
    /// Skip optional checks.
    Fast,
    /// Check every input.
    Safe,
    Debug,
}
```

- `"fast"` Skip optional checks.
- `"safe"` Check every input.
- `"debug"`

Every choice appears, including those without comments. The list uses the
same names and order as the R formal, so a preferred default comes first
and aliases stay out of the list. Only prose before the first roxygen tag
is used. A hand-written `@param` replaces the entire generated list.

Fieldless `RFactor` enums also supply their variant descriptions when used
as `match_arg` parameters. A manual `MatchArg` implementation can set
`CHOICE_DOCS` to a slice of `(choice, description)` pairs using names from
`CHOICES`. The default is an empty slice.

The generated help also explains other accepted values and what omitting
the argument means (see the sections above). Standalone functions and
inherent methods accept both `match_arg` and `choices(...)`. Trait methods
accept only `choices(...)`, so their generated help uses the short sentence.
For an R6 trait instance method, the call `Type$Trait$method(.mx_self, ...)`
and its choice text appear together in Details. The generator uses a
`\describe` list, not a class-wide `@param` line, because the method is not
one of the generator's public methods.

Env classes have no usage section for
their methods, inherent or trait, and neither do the `Type$Trait$method`
statics of S3 and vctrs classes, so there the text goes into a
`\describe` list under the method's description instead of an `@param`
line. S4 and S7 trait statics are plain functions and get `@param` lines.
Explicit `@param` lines are preserved verbatim. The generator fills in only
missing entries. A block with `@describeIn`, `@inheritParams`, or an `@rdname` naming another
page gets no generated line: the page it joins or the topic it inherits from
documents the parameter. On a file-stem page several functions opt into
(`@rdname <file stem>`) the line is kept only when no function there
documents the parameter (see
[Parameters on shared pages](S3_METHODS.md#parameters-on-shared-pages)).

#### One entry per parameter name on a shared page

Functions documented on one Rd page (a shared `@rdname`, such as the
functions of one source file that opt into its file-stem page, or the methods
of one class) get one `\item` per parameter name. roxygen2 merges the blocks
of a page in file order, and when
two blocks document the same name the later block's line replaces the
earlier one. On a class page that includes a method's generated line
replacing an explicit `@param` written on an earlier method's block. On a
file-stem page the generated line is left out when another function there
documents the parameter, but when none does, every function's generated
line is written. Two functions on one page that take a `mode` of different
types (`Mode` and `Missing<Option<Mode>>`) therefore show only the last
one's text.

miniextendr does not merge the texts into one line. Give such parameters
distinct names, or leave such functions on pages of their own (the default
for a free function without `@rdname`).

---

### Returning `Vec<Enum>`

Functions can return `Vec<T>` for any `MatchArg` enum. Each variant round-trips
to its choice string (an `RFactor` enum's `Vec<T>` is a factor instead, see
[Factor Vectors](#factor-vectors)):

```rust
#[miniextendr]
pub fn all_modes() -> Vec<Mode> {
    vec![Mode::Fast, Mode::Safe, Mode::Debug]
}
```

```r
all_modes()
# [1] "Fast"  "Safe"  "Debug"
```

This is provided by the `impl<T: MatchArg> IntoRVecElement for T` bridge behind
`IntoR for Vec<T>` in `miniextendr-api`. No extra derive is required.

---

## MatchArg as Base Trait

`MatchArg` is the base trait for all enum-like types. `RFactor` requires `MatchArg`
as a supertrait, so any `RFactor` type also has `MatchArg::CHOICES`, `from_choice()`,
and `to_choice()`. It can also be implemented by hand on a newtype (see
[For an Enum You Do Not Own](#for-an-enum-you-do-not-own-newtype)). Use `MatchArg`
as a bound for generic code over both systems:

```rust
use miniextendr_api::MatchArg;

fn describe_choices<T: MatchArg>() -> String {
    T::CHOICES.join(", ")
}

fn lookup<T: MatchArg>(choice: &str) -> Option<T> {
    T::from_choice(choice)
}
```

---

## Comparison Table

| Feature | RFactor | MatchArg |
|---------|---------|----------|
| R storage | `factor(1, levels=c(...))` | `"Fast"` (character) |
| Validation | Type check (is factor with correct levels) | `match.arg()` with partial matching |
| Default on NULL | Error | First choice (`Option<T>`: `None`; `several_ok`: all choices; under `Either`: the `R` arm) |
| Omitted argument | Error | First choice (`Option<T>`: `None`; `Missing<..>`: `Absent`) |
| Vec support | `Vec<T>`, `Box<[T]>`, `Vec<Option<T>>` (factors both ways) | `Vec<T>` return + `several_ok` inputs |
| Partial matching | No | Yes (`"F"` → `"Fast"`) |
| Factor input | Native | Converted to character first |
| Use case | Categorical data | Parameter selection |

## When to Use Which

**RFactor** when:
- Data is categorical (colors, species, status codes)
- Working with R functions expecting factors (`table()`, `lm()`, `ggplot2`)
- Need vector support with NA handling
- Factor level ordering matters

**MatchArg** when:
- Building an API with string-based options
- Want R's `match.arg()` partial matching and error messages
- Want a default value when the argument is omitted
- Validating user input parameters

## See Also

- [MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md): `#[miniextendr]` on enums
- [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md): full type conversion reference
