# Conversion Behavior Matrix

This document describes R-to-Rust (`TryFromSexp`) and Rust-to-R (`IntoR`) conversions. The `coerce` option extends input conversion; `strict` adds input and output checks for lossy integer types.

**See also**: `miniextendr-api/src/from_r.rs`, `miniextendr-api/src/into_r.rs`, `miniextendr-api/src/strict.rs`, `miniextendr-api/src/coerce.rs`

---

## Conversion Modes

### Normal Mode (default)

Native Rust types use their corresponding R storage: `i32` accepts a non-factor `INTSXP`, `f64` accepts `REALSXP`, and `bool` accepts `LGLSXP`. The argument's type check says the same (a borrowed scalar such as `&i32` or `&mut f64` is checked as the scalar is) and runs before the next argument is evaluated, so `f(3)` on an `i32` parameter fails with "'x' must be a single integer: got numeric". A wrapper that keeps [R guards](ARGUMENT_CHECKS.md#guards-that-stay-in-r) tests `is.integer()` for `i32` / `Vec<i32>` and `is.double()` for `f64` / `Vec<f64>`, and says "'x' must be integer". A non-optional numeric vector (`Vec<i64>`, `Vec<f32>`, ...) rejects `NA` at its index; bind `Vec<Option<T>>` when the caller may pass NA. Non-native numeric types (`i8`, `i16`, `u16`, `u32`, `i64`, `u64`, `isize`, `usize`, `f32`) and their `Vec<T>` forms already accept integer, double, logical, and raw inputs through checked conversion. No attribute is needed.

### Coerce Mode (`#[miniextendr(coerce)]`)

Coercion preserves every input type accepted in normal mode. Non-native numeric scalars and vectors use the same checked multi-source converters. The native `i32` / `Vec<i32>` additionally accept whole-number doubles, logicals, and raws (`3` reaches an `i32` parameter as `3L`; `3.5`, `NA`, and out-of-range values are errors), and the native `f64` / `Vec<f64>` additionally accept integers, logicals, and raws. NA follows `as.integer()` / `as.numeric()`: it propagates where the declared type can carry it (`f64` and `Vec<f64>` receive `NA_real_` for an integer or logical `NA`; `Vec<i32>` receives `NA_integer_` for `NA_real_` or a logical `NA`), while a scalar `i32` keeps rejecting `NA` as it does without coerce. A free function taking one signed integer vector can let Rust check plain doubles for fractional values while converting them. For example, a coerced `Vec<i32>` reports both the fractional value and the out-of-range value in `c(1, 2.5, 2^31)`. Classed inputs retain R's whole-number predicate, including its method dispatch. The wrapper also keeps the scan when another argument, a hook, RNG setup or a subsequent check could change which error comes first. Borrowed slices (`&[i32]`, `&[f64]`) stay single-type because they cannot allocate a converted copy. `bool` and `Vec<bool>` additionally accept integer `0` and `1`, while retaining logical inputs; NA and other integers are errors. Eager vector conversion reports all failing indices in one diagnostic.

The NA-carrying forms widen the same way (#2274). `Option<i32>`, `Option<f64>` and `Option<bool>` read `NULL` as `None`, convert any other value as their plain coerced type does, and read an `NA` of any accepted R type as `None`: `NA_real_` or a logical `NA` into `Option<i32>`, an integer `NA` into `Option<bool>`. `NaN` stays an error for `Option<i32>` and a value for `Option<f64>`, as without coerce. `Vec<Option<i32>>`, `Vec<Option<f64>>` and `Vec<Option<bool>>` convert element-wise, read each `NA` element as `None`, and report every failing element in one diagnostic; like `Vec<T>`, they refuse `NULL`. The R precondition of an `Option<T>` is its scalar's widened check behind `is.null()` and the plain-`NA` test of every optional scalar ("must be NULL or integer or whole-number numeric"), that of a `Vec<Option<T>>` its vector's. The `Option<T>` and `Vec<Option<T>>` forms of the non-native numeric types already read every numeric source, so `coerce` keeps their conversion.

| Parameter type under `coerce` | Accepts | Reads `None` |
|-------------------------------|---------|--------------|
| `Option<i32>` | `NULL`, integer, whole-number double, logical, raw (length 1) | `NULL`, `NA_integer_`, `NA_real_`, `NA` |
| `Option<f64>` | `NULL`, double, integer, logical, raw (length 1) | `NULL`, `NA_real_`, `NA_integer_`, `NA` |
| `Option<bool>` | `NULL`, logical, integer `0` / `1` (length 1) | `NULL`, `NA`, `NA_integer_` |
| `Vec<Option<i32>>` | integer, whole-number double, logical, raw vector | each `NA` element |
| `Vec<Option<f64>>` | double, integer, logical, raw vector | each `NA` element |
| `Vec<Option<bool>>` | logical vector, integer vector of `0`, `1` and `NA` | each `NA` element |

For `i32`, `f64` and `bool`, `RVector<T>` and `RVector<Option<T>>` accept the
same storage types as the corresponding `Vec` forms, but validate individual
values [on access](TYPE_CONVERSIONS.md#coercion-on-access). For example,
`RVector<Option<i32>>` can read `-2147483648` as `Some(i32::MIN)` and an
adjacent `NA_real_` as `None` without checking an unrelated fractional value.
Returning this vector to R preserves the checks, not the original attributes.

`Missing<T>` of any coerced form (`Missing<i32>`, `Missing<Vec<f64>>`, `Missing<Option<bool>>`, ...) reads an absent argument as `Missing::Absent` and converts a supplied one as `T` does under coerce. Like every `Missing<T>`, it has no R type precondition, so the coerced conversion is its only check.

`no_na` on a coerced parameter checks the argument with `anyNA()`'s rules before the coerced conversion runs, in the C wrapper as well as in the R guard, and raises the guard's condition ("'x' must not be NA", `e$param`). A `.Call()` that skips the R wrapper therefore cannot pass an `NA` that an `Option<T>` or `Vec<Option<T>>` form would read as `None`.

The option can apply to a function, one parameter, or every function through `coerce-default`. `no_coerce` opts out of the feature default. A function-wide or feature-default `coerce` leaves every type it has no mapping for (`String`, `Option<Vec<i32>>`, the borrowed slices `&[i32]` / `&[f64]`, ...) with its ordinary conversion. A per-parameter `#[miniextendr(coerce)]` names its parameter, so on such a type it is a compile error rather than a silent no-op. When `strict` and `coerce` are both enabled, strict conversion takes precedence for the types it checks.

### Strict Mode (`#[miniextendr(strict)]`)

Only `INTSXP` and `REALSXP` are accepted. `RAWSXP` and `LGLSXP` are rejected before later arguments are evaluated, whether [Rust or an R guard](ARGUMENT_CHECKS.md) makes the check, and by the Rust reader. A `REALSXP` object (a `Date`, `POSIXct`, `difftime`, any classed double) is read only when R's `is.numeric()` returns `TRUE`. Additionally, wide integer outputs (`i64`, `u64`, `isize`, `usize`) outside R's integer range cause a panic (R error) instead of silently widening to `REALSXP` (`f64`).

---

## R-to-Rust Conversions (Input: TryFromSexp)

### Native Scalar Types (Normal Mode)

These types require an exact R type match. Length must be 1.

| Rust Type | Accepted R Type | On NA | On Type Mismatch |
|-----------|----------------|-------|------------------|
| `i32` | non-factor INTSXP | Error (`SexpError::Na`): use `Option<i32>` for NA | Error |
| `f64` | REALSXP | Returns NA_real_ (specific NaN) | Error |
| `u8` | RAWSXP | No NA concept in raw | Error |
| `Rcomplex` | CPLXSXP | Returns `Rcomplex { r: NA_real_, i: NA_real_ }` | Error |
| `bool` | LGLSXP | Error (NA is not true/false) | Error |
| `Rboolean` | LGLSXP | Error (NA not representable) | Error |
| `RLogical` | LGLSXP | Returns `RLogical::Na` | Error |
| `String` | STRSXP | `""` (lossy): use `Option<String>` for NA | Error |
| `&str` | STRSXP | `""` (lossy): use `Option<&str>` for NA | Error |

### Option Wrappers (Normal Mode)

`Option<T>` of a scalar maps `NULL`, the type's own NA and a plain `NA` to `None`:

| Rust Type | Accepted R Type | On NA | On plain `NA` | On NULL |
|-----------|----------------|-------|---------------|---------|
| `Option<i32>` | non-factor INTSXP | `None` | `None` | `None` |
| `Option<f64>` | REALSXP | `None` | `None` | `None` |
| `Option<u8>` | RAWSXP | `Some(val)` (raw has no NA) | `None` | `None` |
| `Option<Rcomplex>` | CPLXSXP | `None` | `None` | `None` |
| `Option<bool>` | LGLSXP | `None` | `None` (it is the logical NA) | `None` |
| `Option<Rboolean>` | LGLSXP | `None` | `None` (it is the logical NA) | `None` |
| `Option<String>` | STRSXP | `None` | `None` | `None` |
| `Option<Cow<str>>` | STRSXP | `None` | `None` | `None` |

A plain `NA` is R's untyped missing value: a logical vector of length one
holding `NA`, which `c(NA, 1L)` turns into `NA_integer_`. R users write `f(NA)`
to mean "no value", so an optional scalar reads it as `None`, as it reads
`NULL` (#2305). The type check passes it next to `NULL` (as `is.logical(x) &&
length(x) == 1L && is.na(x)`, attributes not looked at), and the conversion
reads it as `None` too, so a `.Call()` that skips the wrapper agrees. Every other value
keeps its check, and the messages keep naming the type: a double for an
`Option<i32>` is still refused without `coerce` (`'x' must be NULL or a single
integer: got numeric`), and so are `c(NA, NA)` and `TRUE`. The same holds for the other
optional scalars: the multi-source numerics (`Option<i64>`, `Option<u32>`,
`Option<f32>`, ...), the other string forms (`Option<&str>`,
`Option<Box<str>>`, `Option<PathBuf>`, `Option<OsString>`, the
`try_from_sexp_via_str_parse!` types), `Option<Complex<f64>>`, the optional
date-time scalars, a `#[derive(TryFromSexp)]` newtype over one of these (its
`validate` check does not see the `NA`), and a `match_arg` `Option<Mode>`
(see "Optional Choice" in [ENUMS_AND_FACTORS.md](ENUMS_AND_FACTORS.md)). A
`no_na` parameter still refuses a plain `NA`. The native element borrows
(`Option<&i32>`, `Option<&f64>`, ...) read only `NULL` as `None`: they point at
an element, `NA` included.

Under `coerce`, `Option<i32>`, `Option<f64>` and `Option<bool>` (and their `Vec<Option<T>>` forms) also accept the other numeric sources, with every `NA` read as `None`; see "Coerce Mode" above.

A `Nullable<T>` argument reads as `Option<T>` in every row here, `coerce`, `no_na` and `match_arg` included (#2294). Only `e$rust_type` names the type as written.

### Optional Containers, Data Frames and `Either` (NULL Only)

`Option` around a value with no NA of its own reads only `NULL` as `None`.
Any other value converts as the inner type and becomes `Some`, with the inner
conversion's error (the R-side message prefixes the expectation with `NULL or`).
A plain `NA` is such a value: for an optional vector it is a logical vector of
length one, not "no value", so `Option<Vec<i32>>` refuses it (`'x' must be NULL
or an integer vector`) and `Option<Vec<Option<bool>>>` reads it as
`Some(vec![None])`:

| Rust Type | On NULL | Otherwise | On failure |
|-----------|---------|-----------|------------|
| `Option<Vec<T>>`, `Option<HashMap<String, V>>`, `Option<BTreeMap<String, V>>`, `Option<HashSet<T>>`, `Option<BTreeSet<T>>` | `None` | `Some(..)` of the inner conversion | The inner error |
| `Option<DataFrame>` | `None` | `Some(DataFrame)`: a rooted handle to the same object, so class, attributes, row names and `NA` cells are untouched | `DataFrame`'s error: `'x' must be NULL or a data frame: got numeric` |
| `Option<Either<L, R>>` (feature `either`) | `None`, before either arm is tried | `Some(Either)`: `L` first, then `R`, exactly as `Either<L, R>` | `Either`'s error, both arms' reasons: `'x' must be NULL or a single double or a single string: got integer` |

Neither `DataFrame` nor `Either` has an R-side type check, so neither optional
form has one. Under `#[miniextendr(no_na)]`, `Option<DataFrame>` keeps the R
guard `is.null(x) || !anyNA(x)` and refuses a frame with an `NA` cell, as a
`DataFrame` parameter does. `Option<Either<L, R>>` has no R guard: as for
`Either<L, R>`, the C wrapper asks the arm the value converted to, so `NULL`
passes, a number arm refuses `NA` (and what a reading marker reads as `NA`),
and a data frame arm keeps its `NA` cells. A `match_arg` / `choices`
`Option<Either<T, R>>` decodes through the choice path instead
([ENUMS_AND_FACTORS.md](ENUMS_AND_FACTORS.md#omitted-choice)).

### Coerced Scalar Types (Multi-Source)

These types accept `INTSXP`, `REALSXP`, `RAWSXP`, and `LGLSXP`:

| Rust Type | INTSXP | REALSXP | RAWSXP | LGLSXP | STRSXP |
|-----------|--------|---------|--------|--------|--------|
| `i8` | Narrow i32->i8 | f64->i8 (reject frac/NaN) | u8->i8 | logical->i32->i8 | Error |
| `i16` | Narrow i32->i16 | f64->i16 (reject frac/NaN) | u8->i16 | logical->i32->i16 | Error |
| `u16` | i32->u16 (reject neg) | f64->u16 (reject frac/neg/NaN) | u8->u16 | logical->i32->u16 | Error |
| `u32` | i32->u32 (reject neg) | f64->u32 (reject frac/neg/NaN) | u8->u32 | logical->i32->u32 | Error |
| `f32` | i32 as f32 | f64 as f32 | u8 as f32 | logical as f32 | Error |
| `i64` | Widen i32->i64 | f64->i64 (reject frac/NaN/Inf) | u8->i64 | logical->i32->i64 | Error |
| `u64` | i32->u64 (reject neg) | f64->u64 (reject frac/neg/NaN) | u8->u64 | logical->i32->u64 | Error |
| `isize` | Widen i32->isize | f64->i64->isize (reject frac) | u8->isize | logical->isize | Error |
| `usize` | i32->usize (reject neg) | f64->u64->usize (reject frac/neg) | u8->usize | logical->i32->usize | Error |

**Notes on coercion checks**:
- **Fractional check**: `f64` values with a non-zero fractional part are rejected (e.g., `3.14` fails)
- **NaN/Inf**: Both are rejected when converting `f64` to integer types
- **Range check**: Values outside the target type's range are rejected (e.g., 300 fails for `i8`)
- **NA propagation**: NA_integer_ and NA_real_ produce errors for non-Option types; `Option<i64>` etc. map NA to `None`

### Strict Mode Scalar Types

Only `INTSXP` and `REALSXP` accepted; `RAWSXP` and `LGLSXP` are rejected. They are refused before the next argument is evaluated (`'x' must be a single whole number: got logical`); a rejected value is an argument error (`kind = "conversion"`), not a panic:

| Rust Type | INTSXP | REALSXP | RAWSXP | LGLSXP |
|-----------|--------|---------|--------|--------|
| `i64` (strict) | Widen i32->i64 | f64->i64 (reject frac/NaN) | **Rejected** | **Rejected** |
| `u64` (strict) | i32->u64 (reject neg) | f64->u64 (reject frac/neg) | **Rejected** | **Rejected** |
| `isize` (strict) | Delegates to i64 | Delegates to i64 | **Rejected** | **Rejected** |
| `usize` (strict) | Delegates to u64 | Delegates to u64 | **Rejected** | **Rejected** |

An explicitly strict `Option<T>` (`Strict<Option<T>>`, or `strict` on the parameter) reads `NULL` and a plain `NA` as `None` and rejects every other logical.

### 128-Bit Integers

R has no type for `i128` and `u128`, so they travel as decimal text (`character`), and no feature is needed. Reading takes that text, or whole numbers under the rules of the strict `i64` and `u64` readers above:

| Rust Type | STRSXP | INTSXP | REALSXP | RAWSXP | LGLSXP |
|-----------|--------|--------|---------|--------|--------|
| `i128` | Decimal digits with an optional sign, in the type's range | Widen i32->i128 | f64->i128 (reject frac/NaN/Inf) | Error | Error |
| `u128` | As `i128`, without a minus sign | i32->u128 (reject neg) | f64->u128 (reject frac/neg/NaN/Inf) | Error | Error |

A double is read as the integer it is, as for `i64`: above 2^53 it may already have been rounded in R, so pass text there. A factor is refused, and so is a double object for which R's `is.numeric()` returns `FALSE`, such as a `Date`.

`Option<T>` reads `NULL`, a plain `NA` and an `NA` of any of the three accepted types as `None`. `Vec<T>` refuses `NA`, `Vec<Option<T>>` reads it as `None`, and both list every failing element in one error (`invalid integer: invalid digit found in string (elements 2, 4); NA is not allowed (element 3)`). `Box<[T]>` and `[T; N]` read as `Vec<T>` does.

`strict` and `coerce` on a function change nothing for these types: the reader already refuses logical and raw input, and the output is exact. On the parameter itself both are compile errors.

### Fractions (`num-rational`)

`Ratio<i32>`, `Ratio<i64>` and, with `num-bigint`, `BigRational` read as the 128-bit integers do, in the same shapes and from the same R types, with this text:

| Input | Read as |
|-------|---------|
| `"6/-4"` | `-3/2`: reduced, with a positive denominator |
| `"5"`, `5L`, `5` | `5/1` |
| `0.5` | Error: `not a whole number, write a fraction as text such as "1/3"` |
| `"1/0"` | Error: `invalid fraction: zero denominator` |
| `"1/-9223372036854775808"` into `Ratio<i64>` | Error: `invalid fraction: value out of range`, since the reduced denominator is 2^63 |
| `"0.5"`, `"1 / 2"`, `""` | Error: `invalid fraction: expected "p/q" or "p" with whole numbers` |

### Vector Types

Vector conversions (`Vec<T>`) follow the same source-type rules as scalars:

| Rust Type | Accepted R Type(s) | Element Behavior |
|-----------|--------------------|------------------|
| `Vec<i32>` / `&[i32]` | INTSXP only, not a factor | Direct memcpy |
| `Vec<f64>` / `&[f64]` | REALSXP only | Direct memcpy |
| `Vec<u8>` / `&[u8]` | RAWSXP only | Direct memcpy |
| `Vec<bool>` | LGLSXP only | Each logical->bool; NA causes error |
| `Vec<String>` | STRSXP only | Each CHARSXP->String; NA becomes `""` (lossy) |
| `Vec<Box<str>>` / `Vec<Rc<str>>` / `Vec<Arc<str>>` / `Vec<PathBuf>` / `Vec<OsString>` | STRSXP only | As `Vec<String>`: NA becomes `""` |
| `Vec<Option<Box<str>>>` / `Vec<Option<Rc<str>>>` / `Vec<Option<Arc<str>>>` / `Vec<Option<PathBuf>>` / `Vec<Option<OsString>>` | STRSXP only | NA_character_ -> None |
| `Vec<HashMap<String, V>>` / `Vec<BTreeMap<String, V>>` | VECSXP only | Each element is a named list; a duplicate name is refused |
| `Vec<&T>` / `Vec<Option<&mut T>>` (`T` a native type) | VECSXP only | Each element is a length-one vector of `T`'s own type, borrowed in place; under `Option` a NULL element -> None. Two mutable elements may not share storage |
| `Vec<Option<&mut [T]>>` (`T` a native type) | VECSXP only | Each element is a vector of `T`'s own type, borrowed in place; a NULL element -> None |
| `Vec<Option<i32>>` | INTSXP only | NA_integer_ -> None |
| `Vec<Option<f64>>` | REALSXP only | NA_real_ -> None |
| `Vec<Option<bool>>` | LGLSXP only | NA_logical -> None |
| `Vec<Option<String>>` | STRSXP only | NA_character_ -> None |
| `Vec<i64>` (strict) | INTSXP (not a factor) or REALSXP | Per-element checked coercion; RAWSXP/LGLSXP rejected in R |
| `Vec<u64>` (strict) | INTSXP (not a factor) or REALSXP | Per-element checked coercion; RAWSXP/LGLSXP rejected in R |
| `Vec<Option<i64>>` (strict) | INTSXP or REALSXP | Same input-type gate as `Vec<i64>` (strict); NA -> None |
| `Vec<Option<u64>>` (strict) | INTSXP or REALSXP | Same input-type gate as `Vec<u64>` (strict); NA -> None |
| `(A, B, ...)` (arity 1–12) | VECSXP only | Positional (names ignored); exact length required; all failing elements reported in one batched error. Borrowed fields (`&mut i32`, `&[f64]`, ...) join the pre-conversion alias check, against each other and against other parameters; owned fields don't |
| `Option<(A, B, ...)>` | VECSXP or NULL | `None` ↔ NULL; `Some` uses the same positional list. |
| `Vec<(A, B, ...)>`, `Vec<Option<(A, B, ...)>>` | VECSXP only | A list of positional lists; optional missing rows are NULL. Field and row errors are batched. `Box<[(A, B, ...)]>` and enclosing collections reuse these conversions. |
| `List` / `NamedList` / `ListMut` | VECSXP only | A view of the argument list, no copy. A pairlist (`formals(f)`, `pairlist(...)`) is refused with a type error, `got pairlist, convert it with as.list()`: R's `is.list()` is `TRUE` for it, but a coerced copy would be a new object nothing roots (#1866). Call `as.list()` on the R side |
| `Option<List>` / `Option<NamedList>` | VECSXP or NULL | NULL -> None; anything else as for `List` |
| `Vec<List>` | VECSXP only | Each element must be a list (VECSXP; a pairlist is refused, not coerced); all failing elements reported in one batched error |
| `Vec<Option<List>>` | VECSXP only | NULL element -> None; any other element as for `Vec<List>` |
| `NamedVec<T>` | What `Vec<T>` accepts, without a `dim` or `class` attribute | Values as `Vec<T>` reads them, so NA follows `T`; names in order, duplicates and `""` kept, `None` without a `names` attribute, an NA name refused with every position listed. A matrix or array and a classed object (factor, `Date`, ...) are refused, saying why (#1945). Returned, it gives the values with their names |
| `Option<NamedVec<T>>` | The same, or NULL | NULL -> None; anything else as for `NamedVec<T>` |
| `RFunction` | CLOSXP, BUILTINSXP, SPECIALSXP (what `is.function()` accepts) | A view of the function, no copy, not rooted past the call (#1947). Refused otherwise: `'f' must be a function: got integer`. Returned, it is the function |
| `Option<RFunction>` | A function or NULL | NULL -> None; a plain `NA` is refused (`'f' must be NULL or a function: got logical`) |

### Parsing and Reading Markers

Argument markers that read a value the way an R function would (`as.numeric()`,
`as.integer()`, `as.character()`), or parse it from its text. Their `IntoR` hands back the inner
value (`AsFromStr` its `Display` text), which the marker reads back unchanged:
that is how a `#[miniextendr]` trait method takes a marker parameter through the
trait ABI. A function returning `AsNumeric*` / `AsInteger*` / `AsCharacter*` gives the same R
value as returning `.0`; for these, returning `.0` stays the idiom.
`AsFromStr`'s `IntoR` exists for the trait ABI: to return text, use
`AsDisplay<T>` / `AsDisplayVec<T>`.

| Rust Type | Accepted R Type(s) | Element Behavior | On failure |
|-----------|--------------------|------------------|------------|
| `AsNumericVec` (`.0: Vec<Option<f64>>`) | REALSXP, INTSXP, LGLSXP, STRSXP, factor | Like `as.numeric()`: doubles as is (`NaN` stays `Some(NaN)`), integer/logical widened, character parsed with R's `R_strtod` (surrounding blanks, `Inf`, `NaN`, `1e3`, hex), factor read by its labels, never its codes. NA of any type, blank strings and the token `"NA"` → `None` | One `InvalidValue`: `non-numeric value(s): "n/a", "<0.1" (elements 2, 5)`, 1-based, at most 10 listed then `and N more`. Other types: `SexpError::Type` |
| `AsDenseNumericVec` (`.0: Vec<f64>`) | Same as `AsNumericVec` | Converts directly to owned doubles and requires every value to be present | `NA` and `NaN` (including text and factor labels) raise `'x' must not contain NA`. Invalid text gets the same batched error as `AsNumericVec` |
| `AsNumeric` (`.0: Option<f64>`) | Same, length 1 | Same | Same wording for the one value; wrong length: `SexpError::Length` |
| `AsIntegerVec` (`.0: Vec<Option<i32>>`) | REALSXP, INTSXP, LGLSXP, STRSXP, factor | Like `as.integer()`, read as `AsNumericVec` reads (text and factor labels included), then stored as `i32`: integer/logical as is, a whole double in R's integer range as is, `NaN` → `None` (as `as.integer(NaN)`). NA of any type, blank strings and the tokens `"NA"` / `"NaN"` → `None`. Refused where `as.integer()` would truncate (`3.5`, `"2.5"`) or give `NA` with a warning (`Inf`, `1e10`, `-2^31`, which is `NA_integer_`'s bit pattern) | One `InvalidValue` naming every refused value, text as given and doubles as `as.character()` shows them: `non-integer value(s): "n/a", "3.5", "3e+10" (elements 2, 3, 5)`, 1-based, at most 10 listed then `and N more`. Other types: `SexpError::Type` |
| `AsInteger` (`.0: Option<i32>`) | Same, length 1 | Same | Same wording for the one value; wrong length: `SexpError::Length` |
| `AsCharacterVec` (`.0: Vec<Option<String>>`) | Any atomic: LGLSXP, INTSXP, REALSXP, CPLXSXP, STRSXP, RAWSXP (incl. factor, `Date`, `POSIXct`) | Like `as.character()`, with R making the text: a plain vector through `coerceVector()` (`0.1 + 0.2` → `"0.3"`, `1e6` → `"1e+06"`, `TRUE` → `"TRUE"`, `as.raw(255)` → `"ff"`), a classed vector through its `as.character()` method (factor labels, formatted dates), whose warnings and messages reach the caller's handlers. NA of any type → `None`; `"NA"`, `""` and `"NaN"` stay strings. Names and `dim` dropped | Non-atomic input: `SexpError::Type`. A failing method: `InvalidValue` (`as.character() failed: ...`); a method returning non-character: `InvalidValue` |
| `AsCharacter` (`.0: Option<String>`) | Same, length 1 | Same | Same; wrong length (of the argument or of the method's result): `SexpError::Length` |
| `AsFromStrVec<T: FromStr>` | STRSXP only | `str::parse` per element | One batched `InvalidValue`, 1-based: `"n/a": <err> (element 2); NA is not allowed (element 3)` |
| `AsFromStr<T: FromStr>` | STRSXP, length 1 | `str::parse` | `"n/a": <err>`; `NA_character_` → `SexpError::Na` |

`AsNumeric` and `AsInteger` read the single element directly, so an ALTREP
that supplies elements without a data pointer works too. For a factor they
parse only the label selected by its code. The scalar and vector markers
share the same rules for coercion, missing values and refused elements.

Use `AsDenseNumericVec` for a function that needs an owned `Vec<f64>`
and refuses missing values. Spell the marker directly in the signature
so the wrapper can generate the class-aware check. Ordinary double,
integer and logical inputs are checked while writing the destination.
The numeric vector readers request bounded regions from native ALTREP
inputs, so a provider with only element access works too. A provider can
still materialize its own storage during a callback.

```rust,ignore
use miniextendr_api::{AsDenseNumericVec, miniextendr};

#[miniextendr]
pub fn total(x: AsDenseNumericVec) -> f64 {
    x.0.iter().sum()
}
```

`total(factor(c("10", "2")))` returns `12`. The wrapper keeps `anyNA` for
text and classed inputs, even with `no_preconditions`. This preserves
class methods and lets a raw `NA_character_` take precedence over bad
text. The native entry also rejects missing values, without calling R's
class methods. It reports invalid text before missingness introduced by
conversion, so `c("bad", "")` reports `"bad"` and `c("1", "")` reports the
missing value. `Option<AsDenseNumericVec>` accepts `NULL` as `None` and
`no_na(message = "...")` customizes the refusal.

The type check for `AsNumeric` / `AsNumericVec` / `AsDenseNumericVec` (and
`AsInteger` / `AsIntegerVec`, which read the same inputs) is that of
`is.numeric(x) || is.logical(x) || is.character(x) || is.factor(x)` (plus length 1 for `AsNumeric` and `AsInteger`, and
`is.null(x) ||` under `Option<…>`, which for `AsNumeric` also passes a plain
`NA`, #2305: `Option<AsNumeric>` reads it as `Some(AsNumeric(None))`, the
marker's own `NA`). For `AsCharacter` / `AsCharacterVec` it is that of
`is.atomic(x)` (plus length 1 for `AsCharacter`), which refuses lists and data
frames. `AsFromStr` / `AsFromStrVec` have no type check; their errors come from
the conversion. Either way the argument error is the same condition (#1591); a
conversion failure reads `'dv' must be numeric: non-numeric value(s): "BLQ" (element 2)`
(`a single number` for `AsNumeric`; `integer` / `a single whole number` for
`AsIntegerVec` / `AsInteger`), with the Rust type in `e$rust_type`
([ERROR_HANDLING.md](ERROR_HANDLING.md#type-conversion-errors)).

For the markers that retain missing values, `#[miniextendr(no_na)]` adds a post-conversion check.
The R guard `!anyNA(x)` runs first, then the C wrapper asks the converted value
and refuses what the marker read as `None` (`"NA"`, blank strings, a factor
`NA` level, an `NA` from a class's `as.character()`), plus `NaN` for
`AsNumeric*`. The refusal is the R guard's condition: same classes, `kind`,
`e$param` and message, no `e$rust_type`, reported with the matched call.

### String-Parsed Types

`AsFromStr<T>` / `AsFromStrVec<T>` parse at the call site. To make a type of
your own convert directly, give it `try_from_sexp_via_str_parse!(T, "label",
|s| ...)` ([EXTENDING_MINIEXTENDR.md](EXTENDING_MINIEXTENDR.md#example-type-parsed-from-a-string)).
The built-in `Uuid`, `Url`, `Regex`, `BigInt` and `BigUint` conversions
(feature-gated) use it, so they read R input the same way:

| Rust Type | Accepted R Type | On `NA` / `NULL` | On parse failure |
|-----------|-----------------|------------------|------------------|
| `T` | STRSXP, length 1 | `SexpError::Na` | `invalid <label>: <err>` |
| `Option<T>` | STRSXP, length 1, or `NULL` | `None` | `invalid <label>: <err>` |
| `Vec<T>` | STRSXP | One batched `InvalidValue`: `NA is not allowed (element 2)` | Batched with the `NA`s, 1-based: `invalid <label>: <err> (elements 3, 5)`, at most 10 listed then `and N more` |
| `Vec<Option<T>>` | STRSXP | `None` | Batched as for `Vec<T>` |

### Newtypes (`#[derive(TryFromSexp)]`)

A newtype over a type that converts reads as its inner type in each shape
whose inner container converts: `Option<T>` as `Option<Inner>`, `Vec<T>` as
`Vec<Inner>`, `Vec<Option<T>>` as `Vec<Option<Inner>>`, with the inner type's
accepted R types, `NA` policy and errors. The containers never call the
newtype's own `try_from_sexp`; `#[try_from_sexp(validate = path)]` adds a check
on the R value that every shape runs, to refuse what the inner type accepts:

| Rust Type | The check runs on | Error type |
|-----------|-------------------|------------|
| `T` | the argument, before the inner conversion | the inner type's; `SexpError` with `validate` |
| `Option<T>` | any argument but `NULL` (`None`) | `SexpError` |
| `Vec<T>`, `Vec<Option<T>>` over an atomic inner type (`f64`, `String`, ...) | the whole vector, once (R keeps the class on the vector) | `SexpError` |
| `Vec<T>` over `List` (a list of R objects) | each element, before it is read | `SexpError` |
| `Vec<Option<T>>` over `List` | each element but `NULL` (`None`) | `SexpError` |

The inner container decides where the check runs, so a newtype of a newtype
over `List` checks each element too, outer check first. A list of objects
reports every failing element in one error, its position as R counts it:
`invalid 'fits' argument: got a data frame (element 2); got no model object
(elements 3, 5)`. A refusal with an argument message gives that message as
its element's reason.

A check's `RError` refusal keeps its classes and fields on the argument error
([EXTENDING_MINIEXTENDR.md](EXTENDING_MINIEXTENDR.md#example-newtype-that-refuses-some-values)).
In a list of objects, the error carries the classes of every refusal, and
each field name once, from the first refusal that has it.

---

## Rust-to-R Conversions (Output: IntoR)

### Scalar Types

| Rust Type | R Output Type | Notes |
|-----------|--------------|-------|
| `i32` | INTSXP | Native integer storage, including `i32::MIN` as `NA_integer_` |
| `Option<i32>` | INTSXP or REALSXP | `None` gives `NA_integer_`. `Some(i32::MIN)` gives the exact double `-2147483648` |
| `f64` | REALSXP | Direct via `Rf_ScalarReal` |
| `u8` | RAWSXP | Direct via `Rf_ScalarRaw` |
| `bool` | LGLSXP | `true`->1, `false`->0 |
| `Rboolean` | LGLSXP | Direct |
| `RLogical` | LGLSXP | Includes NA support |
| `String` / `&str` | STRSXP | UTF-8 encoding via `Rf_mkCharLenCE` |
| `char` | STRSXP | Single UTF-8 character as string |
| `()` | NILSXP | Returns R NULL |
| `PathBuf` / `OsString` / `&Path` / `&OsStr` | STRSXP | Lossy UTF-8 conversion (`to_string_lossy`). The two references are return-only |
| `Box<str>` / `Rc<str>` / `Arc<str>` | STRSXP | As `String` |

### Widening Scalar Types

| Rust Type | R Output Type | Notes |
|-----------|--------------|-------|
| `i8`, `i16`, `u16` | INTSXP | Infallible widening to i32 |
| `f32`, `u32` | REALSXP | Infallible widening to f64 |

### Smart Scalar Conversion (i64, u64, isize, usize)

These types use a **smart** conversion strategy: fit in i32 -> INTSXP, otherwise -> REALSXP.

| Rust Type | Condition | R Output Type | Notes |
|-----------|-----------|--------------|-------|
| `i64` | `i32::MIN < val <= i32::MAX` | INTSXP | Exact representation |
| `i64` | Otherwise (incl. `i32::MIN`) | REALSXP | May lose precision >2^53 |
| `u64` | `val <= i32::MAX` | INTSXP | Exact representation |
| `u64` | `val > i32::MAX` | REALSXP | May lose precision >2^53 |
| `isize` | Delegates to i64 | INTSXP or REALSXP | Same rules as i64 |
| `usize` | Delegates to u64 | INTSXP or REALSXP | Same rules as u64 |

**Why `i32::MIN` is excluded from INTSXP**: In R, `i32::MIN` (`-2147483648`) is `NA_integer_`. Returning it as INTSXP would create an unintended NA value.

### 128-Bit Integers (Text)

`i128` and `u128` are always STRSXP: decimal digits, whatever the value, so the R type doesn't depend on the data. `Option<T>` gives `NA_character_` for `None`, and `Vec<T>`, `Vec<Option<T>>`, `Box<[T]>`, `[T; N]` and `&[T]` give a character vector.

```rust
#[miniextendr]
fn factorial(n: u32) -> Option<u128> {
    (1..=u128::from(n)).try_fold(1u128, u128::checked_mul)
}
```

```r
factorial(20)
#> [1] "2432902008176640000"
factorial(35)
#> [1] NA
```

`Ratio<i32>`, `Ratio<i64>` and `BigRational` (`num-rational`) return the same way, as `"p/q"`, or `"p"` when the denominator is one.

### Strict Output Conversion

With `#[miniextendr(strict)]`, large integer types **panic** instead of falling back to REALSXP:

| Rust Type | Condition | Strict Behavior |
|-----------|-----------|-----------------|
| `i64` | Fits in `(i32::MIN, i32::MAX]` | INTSXP (same as normal) |
| `i64` | Outside range | **Panic** (R error) |
| `u64` | `val <= i32::MAX` | INTSXP (same as normal) |
| `u64` | `val > i32::MAX` | **Panic** (R error) |
| `Vec<i64>` | All elements fit | INTSXP vector |
| `Vec<i64>` | Any element outside range | **Panic** (R error) |
| `Vec<Vec<i64>>` / `Vec<Option<Vec<i64>>>` | Every element of every row fits | List of INTSXP vectors (`None` rows → NULL) |
| `Vec<Vec<i64>>` / `Vec<Option<Vec<i64>>>` | Any element outside range | **Panic** (R error) naming each failing row (`element N`) and its `inner position` |
| `Option<Vec<i64>>` | `Some`: every element fits / `None` | INTSXP vector / NULL; an out-of-range element panics like `Vec<i64>` |

The same rules apply to `u64`, `isize` and `usize`. The other list-of-vectors
shapes (`Vec<&[i64]>`, `Vec<Box<[i64]>>`, `Vec<[i64; N]>`,
`Vec<Option<&[i64]>>`) and `Box<[i64]>` have no strict path yet and widen as
in normal mode (#1684).

### The Absence Contract: What `None` Becomes in R

`None` does not map to one universal R value — it depends on the *shape* of
the return type, and the divergence is easy to trip over: changing a Rust
return type from `Option<i32>` to `Option<&i32>`, or from `Option<i32>` to
`Option<Vec<i32>>`, silently flips the R-visible absence value from
`NA_integer_` to `NULL`; changing `Option<f64>` to `Option<AsNumeric>` (or
`Option<String>` to `Option<AsCharacter>`) flips `NA` to `NULL` the same way.
There is no compiler warning and no macro diagnostic. R code written as
`is.na(x)` against the old contract will error ("argument is of length zero")
the moment it sees `NULL` instead.

| Rust Return Type | `None` becomes | Test with | Why |
|-------------------|-----------------|-----------|-----|
| `Option<i32>` / `Option<f64>` / `Option<bool>` / `Option<Rboolean>` / `Option<RLogical>` / `Option<Rcomplex>` / `Option<String>` / coerced scalars (`i8`, `i16`, `u16`, `u32`, `f32`, `i64`, `u64`, `isize`, `usize`) | `NA_<type>_` | `is.na(x)` | Owned scalar — R has a native NA sentinel for each of these types |
| `Option<T>` with `#[derive(RFactor)]` or `#[as_factor]` | Length-one factor with an NA code | `is.na(x)` | Retains all levels |
| `Option<T>` with `#[derive(MatchArg)]` | `NA_character_` | `is.na(x)` | Each choice is a string |
| `Option<Box<str>>` / `Option<Rc<str>>` / `Option<Arc<str>>` | `NA_character_` | `is.na(x)` | As `Option<String>` |
| `Option<T>` with `#[derive(IntoR)]` on a newtype | As `Option<Inner>` | As for the inner type | Forwards the whole optional conversion |
| `Option<PathBuf>` / `Option<OsString>` | `NA_character_` | `is.na(x)` | Lossy-string family; follows the same convention as owned scalars |
| `Option<i128>` / `Option<u128>` / `Option<Ratio<T>>` | `NA_character_` | `is.na(x)` | The value is text |
| `Option<Cow<str>>` | `NA_character_` | `is.na(x)` | Borrowed or owned, it follows `Option<String>` |
| `Option<&str>` | `NA_character_` | `is.na(x)` | **Exception** to the `Option<&T>` row below: `str` is unsized, so it cannot use the generic `Copy`-bounded blanket impl. It has a hand-written impl instead that deliberately mirrors `Option<String>`. |
| `Option<&T>` where `T: Copy` (e.g. `Option<&i32>`, `Option<&f64>`, `Option<&bool>`) | `NULL` | `is.null(x)` | A borrowed reference has nothing to copy on `None` — there is no NA representation for "no reference" |
| `Option<Vec<T>>` / `Option<Box<[T]>>` (any `T` with `Vec<T>: IntoR`) / `Option<[T; N]>` (any `T` with `&[T]: IntoR`) / `Option<HashMap<String, V>>` / `Option<BTreeMap<String, V>>` / `Option<HashSet<T>>` / `Option<BTreeSet<T>>` | `NULL` | `is.null(x)` | No container type has a native R NA sentinel |
| `Option<AsNumeric>` / `Option<AsNumericVec>` / `Option<AsInteger>` / `Option<AsIntegerVec>` / `Option<AsCharacter>` / `Option<AsCharacterVec>` | `NULL` | `is.null(x)` | `NA` is already `Some(marker(None))`; `NULL` is what the marker's `Option` reads as `None`. So switching a return from `Option<f64>` to `Option<AsNumeric>` changes `NA` to `NULL` |
| `Option<&[T]>` | `NULL` | `is.null(x)` | `Some` converts as the slice does |
| `Option<ExternalPtr<T>>` / a method's `Option<Self>` | `NULL` | `is.null(x)` | `Some` is the external pointer, which a method's R wrapper wraps in its class. This is how a class is returned optionally: no `IntoR for Option<Class>` can exist (the orphan rule), so `Option<Class>` doesn't compile, and an explicit class wrap (`Option<WrapAsR6<Class>>`, `wrap = "r6"`) is the other spelling |
| `Nullable<T>` (any `T: IntoR`) | `NULL` | `is.null(x)` | Not an `Option`: a return type for "no value at all" whatever `T` is. `Some(v)` converts as `v`, so `Nullable<i32>` gives an integer or `NULL` where `Option<i32>` gives `NA_integer_`. `RIterator::next` / `nth` return it, so the end of iteration can't be mistaken for an `NA` item. It reads from R as `Option<T>` does (`NULL` and `NA` are `None`) and serializes as `Option<T>` under `serde`, so it is an `#[r_data]` field type too, as is an `Option<T>` field marked `#[r_data(null_if_none)]` (#2270). A `Nullable<T>` argument behaves exactly as `Option<T>`: the same R-side check and message, and `coerce`, `no_na` and `match_arg` look through it (#2294) |
| `Option<()>` / `Option<SEXP>` | **Not a value at all** — `None` raises a tagged `rust_*` R condition | `tryCatch(f(), error = \(e) ...)` | The macro special-cases these shapes as an error boundary rather than an absence value — see [Result and Error Types](#result-and-error-types) below for the analogous `Result` behavior |

One rule covers every `#[miniextendr]` return: a standalone function, an
inherent method in any class system and a trait method convert an `Option<T>`
the same way, through `IntoR for Option<T>` (#1415, #2088). `Some` of an empty
container stays an empty vector/list. A method's own `Option<Self>` (a lookup
constructor, or a fallible step such as `self -> Option<Self>` /
`&mut self -> Option<&mut Self>`) follows the same rule: `None` is `NULL`.

A method whose value the R wrapper wraps in a class (`Option<Vec<Class>>`,
`Option<Vec<ExternalPtr<Class>>>`, `Option<Vec<Self>>`, an explicit
`WrapAs*` / `wrap` return) gives `NULL` for `None`: the class wrap lets `NULL`
through rather than constructing from it (or turning it into `list()`).
`Option<Class>` with no explicit wrap has no conversion: a class can't have
`IntoR for Option<Class>` (the orphan rule refuses it in the class's crate).
Under an explicit wrap (`Option<WrapAsR6<Class>>`, `wrap = "r6"`) the macro
converts the payload itself, and `None` is `NULL`.

For an inherent method returning `Vec<Option<Class>>`, each `Some` becomes
an object of the registered class and each `None` keeps its position as
`NULL`. This also works for `Vec<Option<ExternalPtr<Class>>>` and for
`Self` in place of the class name. With `Option<Vec<Option<Class>>>`,
outer `None` gives `NULL`, `Some(vec![])` gives `list()` and
`Some(vec![None])` gives `list(NULL)`. A standalone function returns the
same list with bare external pointers for present elements.

See also [COLUMNAR_OPTION_NONE.md](COLUMNAR_OPTION_NONE.md) for how an
all-`None` `Option<T>` **column** in a `DataFrameRow`/columnar context (as
opposed to a bare scalar return covered above) is downgraded to a typed NA
vector rather than a `list(NULL, NULL, ...)`.

### Vector Types

| Rust Type | R Output Type | Notes |
|-----------|--------------|-------|
| `Vec<i32>` / `&[i32]` | INTSXP, not a factor | Bulk memcpy |
| `Vec<f64>` / `&[f64]` | REALSXP | Bulk memcpy |
| `Vec<u8>` / `&[u8]` | RAWSXP | Bulk memcpy |
| `Vec<bool>` / `&[bool]` | LGLSXP | Element-wise `bool as i32` |
| `Vec<String>` | STRSXP | Element-wise CHARSXP creation |
| `&[String]` / `[String; N]` | STRSXP | As `Vec<String>`; return-only |
| `Vec<Box<str>>` / `Vec<Rc<str>>` / `Vec<Arc<str>>` / `Vec<PathBuf>` / `Vec<OsString>` | STRSXP | As `Vec<String>`; with `Option` elements, None -> NA_character_ |
| `Vec<Option<i32>>` | INTSXP or REALSXP | Any `Some(i32::MIN)` widens the whole vector. `None` gives the NA of the resulting type |
| `Vec<Option<f64>>` | REALSXP | None -> NA_real_ |
| `Vec<Option<bool>>` | LGLSXP | None -> NA_logical |
| `Vec<Option<String>>` | STRSXP | None -> NA_character_ |
| `Vec<Option<&str>>` | STRSXP | None -> NA_character_ (borrowed strings, mirrors `Vec<Option<String>>`) |

`Vec<Option<scalar>>` lands as a typed R vector with NA sentinels. `Vec<Option<C>>` for collection element types lands as a list-column with `NULL` for `None` (see [Collection Types](#collection-types) below).

Fixed-size array returns `[T; N]` delegate to `&[T]`: native, smart-integer,
128-bit integer, coerced numeric, `String`, `&str`, `bool` and `Rboolean`
elements keep their slice representation and error type. Arrays with `#[derive(RFactor)]` or
`#[as_factor]` return factors. Arrays with `#[derive(MatchArg)]`
return character vectors. Both conversions also accept input
of exactly `N` elements (see [enum conversions](ENUMS_AND_FACTORS.md)).
`N = 0` produces a typed empty vector. `Option<[T; N]>` maps `None` to `NULL`.

### Smart Vector Conversion (Vec of large integers)

`Vec<i64>`, `Vec<u64>`, `Vec<u32>`, `Vec<isize>`, `Vec<usize>` (and the matching
slices `&[i64]` … `&[usize]`) check whether **all** elements fit in i32. If yes, the
entire vector is INTSXP; otherwise, the entire vector is REALSXP. A list of such
vectors (`Vec<Vec<usize>>`, a `DataFrameRow` list column) makes the choice **per
row**: one row with a value past `i32::MAX` is a double vector while the other rows
stay integer, and an empty row is `integer(0)`.

| Rust Type | All Fit in i32? | R Output Type |
|-----------|-----------------|--------------|
| `Vec<i64>` | Yes (all in `(i32::MIN, i32::MAX]`) | INTSXP |
| `Vec<i64>` | No (any element outside) | REALSXP |
| `Vec<u64>` | Yes (all `<= i32::MAX`) | INTSXP |
| `Vec<u64>` | No | REALSXP |
| `Vec<u32>` | Yes (all `<= i32::MAX`) | INTSXP |
| `Vec<u32>` | No | REALSXP |

### Collection Types

| Rust Type | R Output Type |
|-----------|--------------|
| `HashMap<String, V>` / `BTreeMap<String, V>` / `IndexMap<String, V>` | Named list (VECSXP), in the map's iteration order |
| `NamedVector<map>` | Named atomic vector, in the map's iteration order |
| `VecDeque<T>` / `LinkedList<T>` / `HashSet<T>` / `BTreeSet<T>` (any `T` with `Vec<T>: IntoR`) | The vector `Vec<T>` produces, in iteration order (it varies between runs for `HashSet`) |
| `BinaryHeap<T>` (any `T` with `Vec<T>: IntoR`) | The vector `Vec<T>` produces, in the heap's backing order (not sorted) |
| `Altrep<C>` or `prefer = "lazy"` on any of these | The same R value, read on demand: see [Standard collections](ALTREP.md#standard-collections) |
| `Vec<Vec<T>>` (any `T` with `Vec<T>: IntoR`) | List of vectors (VECSXP); each row is exactly what `Vec<T>` produces |
| `Vec<Box<[T]>>` / `Vec<[T; N]>` (any `T` with `Vec<T>: IntoR`) | List of vectors (VECSXP), as `Vec<Vec<T>>` |
| `Vec<&[T]>` (any `T` with `&[T]: IntoR`) | List of vectors (VECSXP), borrowed slices copied into fresh vectors |
| `(A, B, ...)` | Unnamed list (VECSXP), arity 1–12; round-trips via `TryFromSexp` (positional, names ignored) |
| `Option<(A, B, ...)>` | The positional list for `Some`, NULL for `None` |
| `Vec<(A, B, ...)>` / `Vec<Option<(A, B, ...)>>` | List of positional lists; missing optional rows are NULL |
| `Option<List>` / `Option<ListMut>` | `Some(list)` → the list (VECSXP), `None` → NULL; the inverse of their `TryFromSexp` impls |
| `Vec<List>` / `Vec<Option<List>>` | List of the lists (VECSXP), `None` → NULL; the lists must be rooted by the caller (arguments are), since the result is allocated first. A `#[derive(IntoR)]` newtype over `List` returns its `Vec` / `Vec<Option>` the same way |
| `Vec<HashMap<String, V>>` / `Vec<BTreeMap<String, V>>` | List of named lists; round-trips via `TryFromSexp` |
| `Vec<HashSet<T>>` / `Vec<BTreeSet<T>>` | List of vectors (return-only) |

Tuple `try_into_sexp` conversions return `IntoRError::Elements` when fields
fail, with all failing field positions collected in one diagnostic and each
field's own condition kept with its position (`FailedElements`).
`Option<Tuple>`, `Vec<Tuple>`, `Vec<Option<Tuple>>` and boxed tuple rows
preserve these errors; row containers also collect failures across rows,
listing each failed field by its row and its field. Successful fields and rows
enter the protected list before the next conversion runs.

A returned value converts with `try_into_sexp`, so such an error reaches R as
an R error (`kind = "result_err"`) with the error's message, classes and
fields (`IntoR::Error` implements `RConditionData`, #2272). For failed tuple
fields that is the batched message, the class they all share (else only
`rust_error`) and `e$errors`, one `list(index, condition)` per failed field
(#2282; see
[ERROR_HANDLING.md](ERROR_HANDLING.md#failed-elements-of-a-tuple)).

Tuples with 1–12 fields also implement `IntoList` and `TryFrom<List>`, using
these same positional conversions and batched field errors. Element-wise
`Coerce` covers all twelve arities, including the singleton; the existing
blanket supplies its infallible `TryCoerce`. `()` remains R NULL. Fields that
implement `Into<RValue>` also give the tuple an owned unnamed-list conversion
for condition data. In reverse, `TryFrom<RValue>` reads a list of the same
length by position when every field has `TryFrom<RValue, Error = SexpError>`.
It reports field errors together, including classed refusals.
Heterogeneous tuples have no single native atomic layout
or missing-value sentinel, so they do not implement `RNativeType` or `IsNA`.

#### Optional collections as vector elements

`Vec<Option<C>>` where `C` is a collection lands as a VECSXP list-column. `Some(c)` becomes the element's normal `IntoR` output; `None` becomes `R_NilValue` (NULL). The wrap is required by enum `DataFrameRow` align codegen, which represents every column as `Vec<Option<T>>` so non-payload variants can NA-fill.

| Rust Type | R Output Type | None Behavior |
|-----------|--------------|----------------|
| `Vec<Option<Vec<T>>>` / `Vec<Option<Box<[T]>>>` (any `T` with `Vec<T>: IntoR`) | VECSXP of the vectors `Vec<T>` produces | NULL |
| `Vec<Option<HashSet<T>>>` (T: RNativeType + Eq + Hash) | VECSXP of typed vectors | NULL |
| `Vec<Option<HashSet<String>>>` | VECSXP of character vectors | NULL |
| `Vec<Option<BTreeSet<T>>>` (T: RNativeType + Ord) | VECSXP of sorted typed vectors | NULL |
| `Vec<Option<BTreeSet<String>>>` | VECSXP of sorted character vectors | NULL |
| `Vec<Option<HashMap<String, V>>>` (V: IntoR) | VECSXP of named lists | NULL |
| `Vec<Option<BTreeMap<String, V>>>` (V: IntoR) | VECSXP of named lists | NULL |
| `Vec<Option<&[T]>>` (any `T` with `&[T]: IntoR`) | VECSXP of the vectors `&[T]` produces | NULL |
| `Vec<Option<Vec<K>>>` (keys column) | VECSXP of typed vectors | NULL |
| `Vec<Option<Vec<V>>>` (V: IntoR, values column) | VECSXP | NULL |

> The `Vec<Option<Vec<K>>>` and `Vec<Option<Vec<V>>>` types appear as the companion-struct
> column types for `HashMap<K,V>` / `BTreeMap<K,V>` enum variant fields, expanded to
> `<field>_keys` / `<field>_values` columns by `DataFrameRow` derive. No new `IntoR` impls
> are required beyond those already present.

For the [datetime column types](DATAFRAME.md#datetime-columns),
`Vec<Option<Vec<T>>>` also reads the list back. A `NULL` cell means
`None` and a typed empty cell means `Some(Vec::new())`. Conversion failures
identify all invalid rows.

#### Nested `DataFrameRow` enum fields

When an enum variant field is itself a `DataFrameRow` enum, it flattens into prefixed columns at `into_dataframe()` time. The companion struct holds `Vec<Option<Inner>>` and builds the inner companion from the present rows with `From<Vec<Inner>>` → `into_named_columns()` → scatter to full-length column via `scatter_column`, which keeps each column's attributes (a factor column of the inner type stays a factor, `NA` in absent-variant rows).

| Mode | Rust field annotation | Companion struct type | R column(s) | NA behavior |
|------|-----------------------|-----------------------|-------------|-------------|
| **Flatten** (default) | _(none)_ — inner must `impl DataFrameRow` | `Vec<Option<Inner>>` | `<field>_variant` (STRSXP) + all of Inner's other columns, each prefixed with `<field>_` | `NA` in all prefixed columns for absent-variant rows |
| **`as_factor`** | `#[dataframe(as_factor)]` — inner must be unit-only (`impl UnitEnumFactor`) | `Vec<Option<Inner>>` | `<field>` (INTSXP factor) | `NA_integer_` for absent-variant rows |
| **`as_list`** | `#[dataframe(as_list)]` | `Vec<Option<Inner>>` | `<field>` (VECSXP list-column) | `NULL` for absent-variant rows |

Notes:
- **Factor levels**: emitted in enum variant declaration order; `levels(df$field)` returns all variants regardless of which appear in the data.
- **Inner tag**: use `#[dataframe(tag = "variant")]` on the inner enum so the discriminant column is `<outer_field>_variant` (single underscore). A leading underscore on the inner tag (e.g. `tag = "_variant"`) produces a double underscore in the outer column name.
- **Auto-emit `UnitEnumFactor`**: `#[derive(DataFrameRow)]` on a unit-only enum also emits `UnitEnumFactor` + `IntoR` (factor SEXP) automatically. The derive rejects enums with type or const parameters, so a generic unit enum must implement `UnitEnumFactor` by hand if needed.
- **Struct fields**: struct-typed variant fields that implement `DataFrameRow` flatten the same way. `as_list` keeps one as a list-column, which needs the struct to derive `IntoList` too; `as_factor` applies only to unit-only enums.

### Result and Error Types

This is the `Result` half of the absence contract — `Err` follows a
completely different rule depending on the error type and the
`unwrap_in_r` attribute:

| Rust Type | `Ok(val)` | `Err(e)` |
|-----------|-----------|----------|
| `Result<T, E>` (default, `E != ()`) | `T::into_sexp()` | Raises [an R condition](ERROR_HANDLING.md#classed-errors-for-r-handlers) using `RConditionData`, the serde representation when available, or `Debug`. Catch it with `tryCatch` |
| `Result<(), E>` (default, `E != ()`) | `NULL`, invisibly | Same as above — raises |
| `Result<SEXP, E>` (default, `E != ()`) | The `SEXP` directly | Same as above — raises |
| `AsResult<T, E: Display>`, or `Result<T, E: Display>` with `#[miniextendr(unwrap_in_r)]` (`E != ()`) | `T::into_sexp()` | `list(error = e.to_string())` — **not** `NULL`, **not** `NA`; test with `is.list(x) && !is.null(x$error)`, since `$` on an atomic `Ok` value is an R error |
| `Result<T, ()>` (any `T`, with or without `unwrap_in_r`) | `T::into_sexp()` | `NULL` (`R_NilValue`); test with `is.null(x)` |
| `Result<(), ()>` | `NULL`, invisibly | `NULL`, invisibly (indistinguishable from `Ok`) |

`Result<T, ()>` is the *only* `Result` shape whose `Err` reaches R as a
plain value — the macro rewrites `Err(())` to `Err(NullOnErr)`
(`miniextendr_api::into_r::NullOnErr`) specifically because a unit error
carries no message worth reporting. Every other `E` follows the default
error-boundary path (tagged-condition transport is the framework's only
error path, see `miniextendr-api/CLAUDE.md`) *unless* `unwrap_in_r` is set,
in which case `Err` becomes data (`list(error = ...)`) instead of a raised
condition.

Audit note: `rpkg/tests/testthat/test-conversions.R:290`
(`expect_true(is.null(conv_result_i32_err()))`) exercises the
`Result<i32, ()>` shape specifically. It is easy to over-generalize this
into "`Result::Err` becomes `NULL`" — that only holds for the `()` error
type. Any other error type raises instead of returning a value.

### Intentional Asymmetries (argument-only / return-only)

Some types deliberately support only one direction. These are design decisions,
not gaps:

| Rust Type | Direction | Why |
|-----------|-----------|-----|
| `Option<u8>` / `Vec<Option<u8>>` | `TryFromSexp` only (no `IntoR`) | RAWSXP has no NA sentinel; `None` has no faithful R representation. Inbound, R raw vectors never contain NA so `Option<u8>` is always `Some`. Return `Vec<u8>` instead. |
| `Regex` (regex feature) | `TryFromSexp` only | Accept a pattern string from R as a compiled regex argument. A compiled regex has no useful R value; return the pattern `String` if needed. |
| `AhoCorasick` (aho-corasick feature) | `TryFromSexp` only | Same shape: built from an R character vector of patterns; no meaningful outbound form. |

By contrast, `Url` and `Uuid` round-trip: both directions are implemented
because the R representation (a string) is faithful in both directions. The
reading markers round-trip too. `AsDenseNumericVec` / `AsNumeric*` / `AsInteger*` / `AsCharacter*` convert to R as
their inner value (`NA` for `None`, `NULL` for an `Option<marker>` that is
`None`), and `AsFromStr<T>` / `AsFromStrVec<T>` as their `Display` text, which
reads back unchanged when `T::from_str(&t.to_string()) == t`.

---

## Date / Time Conversions

### Durations (`difftime`)

`std::time::Duration` converts without a feature, `time::Duration` with the
`time` feature and `jiff::SignedDuration` with the `jiff` feature. All three
read the same input and return the same object:

| Rust Type | R Input | On NA or NaN | R Output |
|-----------|---------|--------------|----------|
| `T`, `[T; N]`, `Vec<T>`, `Box<[T]>` | `difftime` or an unclassed number, integer or double | Error, with every position for a vector | double `difftime` in seconds |
| `Option<T>` | The same, or `NULL` or a plain `NA` | `None` | The same; `None` is `NA` |
| `Vec<Option<T>>` | As `Vec<T>` | `None` element | The same; `None` is `NA` |

A `difftime` is read in the unit its `units` attribute names: `"secs"`,
`"mins"`, `"hours"`, `"days"` or `"weeks"`, so `as.difftime(5, units = "mins")`
is 300 seconds. Any other `units` is an error. A number without a class counts
seconds. An object of another class (`Date`, `POSIXct`, `factor`, ...) is an
error, because its number counts something else. The value is rounded to the
nearest nanosecond. Infinite values and values outside the type's range are
errors.

`std::time::Duration` has no sign, so a negative value is an error (`difftime
must not be negative, got -300 seconds`). The other two are signed.

A duration always returns in seconds. Change the unit in R with
`units(x) <- "mins"`.

### `time` feature

Enabled with `features = ["time"]`.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `OffsetDateTime` | `POSIXct` | UTC only; tzone attr set to `"UTC"` |
| `Date` | `Date` | Days since 1970-01-01 |
| `Duration` | `difftime` | Signed, nanosecond precision (see [Durations](#durations-difftime)) |

The `RDuration` adapter trait exposes the methods of a `Duration` kept in an
`ExternalPtr`.

### `jiff` feature

Enabled with `features = ["jiff"]`. Bundles IANA timezone database (`tzdb-bundle-always`).

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Timestamp` | `POSIXct` (UTC) | Nanosecond precision; floor-based fractional-second split for correctness on negative timestamps |
| `Zoned` | `POSIXct` + `tzone` attr | IANA timezone name preserved; unknown tz on input → error (no UTC fallback) |
| `civil::Date` | `Date` | Days since 1970-01-01 via `Span::try_days` |
| `SignedDuration` | `difftime` | Signed, nanosecond precision (see [Durations](#durations-difftime)) |
| `Vec<Timestamp>` (ALTREP) | `POSIXct` | `JiffTimestampVec`; elements materialized on access from its `Vec<Timestamp>` |
| `Vec<Zoned>` (ALTREP, single-tz strict) | `POSIXct` + `tzone` attr | `JiffZonedVec`; construction-time check rejects heterogeneous timezones |

**Adapter traits** (wrapping via `ExternalPtr`):
`RTimestamp`, `RDate`, `RZoned`, `RSignedDuration`, `RSpan`, `RDateTime`, `RTime`

**vctrs rcrd constructors** (requires `vctrs` feature):
`span_vec_to_rcrd`, `zoned_vec_to_rcrd`, `datetime_vec_to_rcrd`, `time_vec_to_rcrd`

---

## Raw/Bytemuck Conversions (Feature-Gated)

Enabled with `features = ["raw_conversions"]`. Uses R's `RAWSXP` for binary POD data.

| Wrapper | Direction | Format | Type Tag |
|---------|-----------|--------|----------|
| `Raw<T>` | Both | Headerless bytes | No |
| `RawSlice<T>` | Both | Headerless byte sequence | No |
| `RawTagged<T>` | Both | 16-byte header + bytes | Yes (`mx_raw_type` attr) |
| `RawSliceTagged<T>` | Both | 16-byte header + byte sequence | Yes (`mx_raw_type` attr) |

**Safety checks**: length validation, alignment (copy if misaligned), magic/version validation (tagged only), type name matching (tagged only).

---

## ndarray Conversions (Feature-Gated)

Enabled with `features = ["ndarray"]`. Shape maps to R's `dim` attribute with
column-major (Fortran) element order in both directions, independent of the
array's memory layout. `Array1` converts to/from a plain vector (no `dim`);
`Array2` additionally accepts a plain vector as an n x 1 column.

| Rust Element Type | R Type | NA Handling | Notes |
|-------------------|--------|-------------|-------|
| `i32`, `f64`, `u8`, `RLogical`, `Rcomplex` | Typed array/matrix | Passes through as the sentinel value | Contiguous copy via `RNativeType` blanket impls |
| `i8`, `i16`, `i64`, `u16`, `u32`, `u64`, `isize`, `usize`, `f32`, `bool` | Typed array/matrix (input only) | Error on unrepresentable values | Element-wise `TryCoerce` from the R native type |
| `String` | Character array/matrix (STRSXP) | Inbound NA becomes `""` (lossy, mirrors `Vec<String>`); never produces NA outbound | Explicit element-wise impls (STRSXP is not contiguous) |
| `Option<String>` | Character array/matrix (STRSXP) | `None` <-> `NA_character_` | Explicit element-wise impls; preferred for NA-carrying data |

Owned arrays (`Array0`..`Array6`, `ArrayD`) of native and string elements
convert in both directions. Read-only views (`ArrayView1`, `ArrayView2`,
`ArrayView3`, `ArrayViewD`) and shared arrays (`ArcArray1`, `ArcArray2`)
convert Rust-to-R only. String conversions read each element directly from
the source, including strided views. No owned copy of the Rust strings is needed.

| Shape | R to Rust | Rust to R |
|-------|-----------|-----------|
| `Array0<T>` | A vector of length 1, otherwise a length error | A length-one vector without `dim` |
| `Array1<T>` | A vector | A vector without `dim` |
| `Array2<T>` | A matrix, or a plain vector as one column | A matrix |
| `Array3<T>`, `Array4<T>`, `Array5<T>`, `Array6<T>` | An array with exactly that many dimensions, otherwise a length error (`expected 3, got 2`) | An array with that many dimensions |
| `ArrayD<T>` | An array of any number of dimensions | An array with the same dimensions |
| `ArrayView1<T>`, `ArrayView2<T>`, `ArrayView3<T>`, `ArrayViewD<T>` | None (return-only) | As the owned array of the same shape, whatever the view's strides |
| `ArcArray1<T>`, `ArcArray2<T>` | None (return-only) | As `Array1<T>` and `Array2<T>` |

Every shape takes the native element types, `String` and `Option<String>`, for
example `Array4<Option<String>>`. An axis of length 0 is kept in both
directions.

---

## JSON Values and Objects (Feature-Gated)

With the `serde_json` feature, `serde_json::Value` (re-exported as `JsonValue`)
and `serde_json::Map<String, Value>` are argument and return types.

| Rust Type | Accepted R Type(s) | Notes |
|-----------|--------------------|-------|
| `JsonValue` | NULL, logical, integer, double, character, factor, list | A vector of length one is a scalar, any other vector an array; a list with names is an object, one without an array. An `NA` name becomes `V` plus its position, `""` stays a key |
| `Map<String, JsonValue>` | A list whose elements all have a name; any empty list | Refuses `NULL`, atomic vectors, a list without names, and an `NA` or `""` name, listing their positions. A data frame is an object of its columns |
| `Option<..>` of either | The same, or NULL | NULL -> `None` |
| `Vec<..>` of either | VECSXP only | Each element converts by itself; all failing elements are in one error |
| `Vec<Option<..>>` of either | VECSXP only | NULL element -> `None` |

Both refuse a repeated name (`duplicate name 'a'`), since the object could keep
only one of the elements.

An object returns as a named list, an empty one as `structure(list(), names =
character())`. Its elements convert as those of `JsonValue` do: `null` is
`NULL`, an array of numbers, strings or booleans is a vector, any other array a
list. A number is an R integer when it is written as one and fits, else a
double. `None` is `NULL`.

serde_json sorts an object's keys (by UTF-8 bytes, so `"B"` comes before
`"a"`). A named list that goes through `JsonValue` or `Map` therefore comes back
with its elements sorted by name. To keep the order of the list, enable
serde_json's `preserve_order` feature in the package's own `Cargo.toml`. Cargo
builds one serde_json for all crates, so another dependency can enable it too:
don't rely on the sorted order either.

An R double becomes a JSON float, also when it is whole: `5` is `5.0` and `5L`
is `5`. A vector of length one is a single value, unless `I()` marks it, and a
data frame is an object with an array per column.
[`JsonOptions`](FEATURES.md#json-options) has other choices for
`json_from_sexp_with()` and `json_object_from_sexp_with()`, data frames by rows
among them.

---

## Arrow Conversions (Feature-Gated)

Enabled with `features = ["arrow"]`. [Arrow](ARROW.md#which-array-each-r-type-gives)
has the full tables.

| Rust Type | From R | To R |
|-----------|--------|------|
| `Float64Array`, `Int32Array`, `UInt8Array` | double, integer, raw, without a copy | The same vector when the buffer is still R's, otherwise a copy |
| `BooleanArray`, `StringArray` | logical, character | logical, character |
| `StringDictionaryArray` | factor | factor; an error when the dictionary's values are not strings |
| `Date32Array` | `Date`, double or integer: the floor of a fractional day; an infinite or out-of-range date is an error | `Date` |
| `TimestampSecondArray`, `TimestampMillisecondArray`, `TimestampMicrosecondArray`, `TimestampNanosecondArray` | None; `posixct_to_timestamp()` reads a `POSIXct` into a `TimestampMicrosecondArray` | `POSIXct`, the time zone as `tzone` |
| `ArrayRef` | double, integer, logical, character or raw; a factor, `Date`, `POSIXct`, `difftime` or bit64 `integer64` by its class, as a dictionary, `Date32`, `Timestamp(Microsecond)`, `Duration(Microsecond)` or `Int64` array | By its Arrow type; an error for a type without an R equivalent |
| `RecordBatch` | data frame or named list, each column as an `ArrayRef` | data frame; one error names every column whose Arrow type has no R equivalent |
| `RecordBatches` | None | One data frame of all batches, zero rows with typed columns when there is none. `RecordBatches::try_from_reader()` reads any `RecordBatchReader` (Parquet, Arrow IPC, CSV), and `RecordBatches` converts to and from the C stream `FFI_ArrowArrayStream`. `Vec<RecordBatch>` has no conversion, since an empty one has no schema |

---

## Special Values Quick Reference

Bare `i32` scalars, slices and vectors preserve R's native integer storage.
For example, returning a `Vec<i32>` read from `c(1L, NA_integer_)` preserves
the missing entry. With `Option<i32>`, only `None` is missing. Returning
`vec![Some(1), None, Some(i32::MIN)]` gives `c(1, NA_real_, -2147483648)`
in both default and strict mode. Native `i32` inputs still expect integer
storage. To read the full range back from either storage type, use
`Option<i64>` or `Vec<Option<i64>>`.

An `f64` carries R's NA bit pattern directly, even inside `Some`.
`Some(f64::from_bits(0x7ff0_0000_0000_07a2))` therefore reads back as
`None`. An ordinary `Some(f64::NAN)` reads back as `Some(NaN)` (#1419).

| R Value | Rust Representation | Notes |
|---------|-------------------|-------|
| `NA_integer_` | `i32::MIN` (-2147483648) | Excluded from valid i32 range; inbound NA produces `SexpError::Na` on `i32` (use `Option<i32>` to receive NA) |
| `NA_real_` | `0x7FF00000000007A2` (a NaN whose low word is 1954) | Every NA check (inbound conversions, serde, `RValue`, `SexpExt::as_real`, Arrow nulls, complex NA, ALTREP `sum`/`min`/`max`) follows R's `R_IsNA` (low word 1954), so computed NAs such as `NA_real_ * 1` (bits `0x7FF80000000007A2`) read as NA too. ALTREP `no_na` is R's `ISNAN` hint: a NaN counts as missing there, because `anyNA()` trusts it |
| `NA_logical_` | `i32::MIN` | Same sentinel as NA_integer_ |
| `NA_character_` | R_NaString CHARSXP | Mapped to `None` in `Option<String>` |
| `NaN` | `f64::NAN` | **Not** the same as NA_real_; passes through as valid f64 |
| `Inf` / `-Inf` | `f64::INFINITY` / `f64::NEG_INFINITY` | Valid f64 values; rejected when coercing to integers |
| `NULL` | `R_NilValue` | Mapped to `None` in `Option<T>`; `()` produces NULL |

---

## Cookbook: Common Conversion Recipes

### `Vec<Option<i64>>`: how it converts to R

Each element uses the smart i64 conversion. If all `Some` values fit in i32, the whole vector is INTSXP; otherwise REALSXP. `None` values become `NA_integer_` or `NA_real_` accordingly.

```rust
#[miniextendr]
fn make_nullable_ids() -> Vec<Option<i64>> {
    vec![Some(1), None, Some(42), Some(i64::MAX)]
    // -> REALSXP because i64::MAX doesn't fit in i32
}
```

### "I want to accept either integer or numeric from R"

Use a coerced type (`i64`, `u64`, `f32`), which accepts INTSXP, REALSXP, RAWSXP, and LGLSXP automatically:

```rust
#[miniextendr]
fn flexible_input(x: i64) -> i64 {
    x * 2  // works with integer(1) or numeric(1) from R
}
```

For integers past 2^53, take `i128` or `u128`, which also read decimal text such as `"18446744073709551616"`.

Or use `#[miniextendr(strict)]` to only accept INTSXP and REALSXP (no raw/logical):

```rust
#[miniextendr(strict)]
fn strict_input(x: i64) -> i64 { x * 2 }
```

### "I want a named list from R as a HashMap"

```rust
use std::collections::HashMap;

#[miniextendr]
fn process_config(config: HashMap<String, f64>) -> f64 {
    config.get("threshold").copied().unwrap_or(0.5)
}
```

In R: `process_config(list(threshold = 0.9, alpha = 0.05))`

### "I want to return NA for missing values"

Wrap in `Option`. `None` becomes the appropriate NA:

```rust
#[miniextendr]
fn safe_divide(a: f64, b: f64) -> Option<f64> {
    if b == 0.0 { None } else { Some(a / b) }
}
```

### "I want to return NULL on failure, not an error"

Use `Result<T, ()>`:

```rust
#[miniextendr]
fn try_parse(s: String) -> Result<i32, ()> {
    s.parse::<i32>().map_err(|_| ())
    // Ok(42) -> 42L in R; Err(()) -> NULL in R
}
```

### "I have a struct and want to pass it to R and back"

Derive `ExternalPtr` on the struct and put `#[miniextendr]` on its impl block.
The struct is wrapped in an ExternalPtr:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{ExternalPtr, miniextendr};

#[derive(ExternalPtr)]
struct Counter { n: i32 }

#[miniextendr]
impl Counter {
    fn new() -> Self { Counter { n: 0 } }
    fn increment(&mut self) { self.n += 1; }
    fn get(&self) -> i32 { self.n }
}
```

### "I want to accept R's `...` (dots)"

Take one `&Dots` parameter, at any position (one per function). A formal after it is matched by name only in R:

```rust
#[miniextendr]
fn count_all(x: f64, rest: &Dots, #[miniextendr(default = "FALSE")] verbose: bool) -> isize {
    // R: count_all(x, ..., verbose = FALSE); `rest` holds the extras as a list
    rest.len()
}
```

For typed dots validation, see [DOTS_TYPED_LIST.md](DOTS_TYPED_LIST.md).
