---
name: miniextendr-conversions
description: Use when passing values between R and Rust in a miniextendr package — choosing argument/return types for `#[miniextendr]` functions, NA handling, `Option<T>`, logical three-state values, integer widening, strict mode, or errors like "expected INTSXP" / unexpected NA / doubles coming back where integers went in.
---

# R ↔ Rust type conversions

The wrapper normally calls `TryFromSexp` for arguments and `IntoR` for
returns. Start with the types below. A custom adapter can call those traits
directly when it needs to validate an R object or preserve its metadata.

## The basic mapping

| R type | Rust argument | Notes |
|---|---|---|
| `integer()` | `i32`, `Vec<i32>`, `&[i32]` | Scalars reject NA. Plain integer vectors retain the sentinel. |
| `double()` | `f64`, `Vec<f64>`, `&[f64]` | `NA_real_` passes through as an NA NaN |
| `logical()` | `bool` (errors on NA) or `RLogical` (three-state) | |
| `character()` | `&str`, `String`, `Vec<String>` | `NA_character_` arrives as `""` unless `Option` |
| `raw()` | `u8`, `Vec<u8>` | |
| `difftime` | `std::time::Duration`, `Vec<Duration>` | Read in its `units`, returned in seconds. Errors on NA and negative values |
| optional scalar | `Option<T>` | `NULL` and plain `NA` become `None` for primitive scalars |
| `list()` | `Dots`, typed structs via derives, `SEXP` | see the dataframe/classes skills |

Return types mirror the same table. `&[T]` / `&str` arguments borrow the R
data with no copy — prefer them for read-only inputs. No lifetime annotations
needed; explicit `<'a>` lifetimes are also fine (type/const generics are not).

Take `RVector<T>` when the function reads part of a vector, stops early, or
returns or stores the vector. `get(i)`, `iter()`, `try_copy(range)` and
`try_for_each_region(|block| ...)` read on demand, so `1:n` and other lazy
(ALTREP) vectors stay lazy, where `&[T]` makes R build the whole buffer.
`RVector<RObject>` reads a list. Refused beside a `&mut [T]` of the same vector.

## Three conversion modes

- **Normal** — exact types. `i32` accepts only `integer()`, `f64` only
  `double()`. Mismatch → clear R error.
- **Coerce** (automatic for non-native widths) — `i8`, `i16`, `u16`, `u32`,
  `f32`, `i64`, `u64`, `isize`, `usize` accept integer, double, raw, or
  logical input and convert with range checking. Out-of-range → error, not
  truncation. For native types, opt into `#[miniextendr(coerce)]` to accept
  additional inputs. For example, `f64` then accepts integers, logicals and
  raw values too. Borrowed slices still require matching storage.
- **Strict** — opt in with `#[miniextendr(strict)]`. Large integer types then
  accept only integer/double input, and a returned `i64` that doesn't fit in
  R's integer range raises an error instead of silently widening to double.

Large-integer output without strict mode uses smart widening: fits in i32 →
`integer()`, otherwise → `double()` (precision loss possible above 2^53).

`i128` and `u128` are exact: they return as decimal text (`character()`,
always) and read that text or whole numbers, never logicals or raws. Use them
for IDs and counts past 2^53, and compare them in R as strings. With the
`num-rational` feature, `Ratio<i64>` does the same for exact fractions as
`"p/q"`; a fractional double such as `0.5` is refused, so pass `"1/2"`.

## NA handling — the part everyone trips on

R's NAs are type-specific sentinels, and Rust types must opt in to them:

- `NA_integer_` **is** `i32::MIN`. A plain `i32` argument rejects it with an
  NA error; `Option<i32>` receives `None`. Never return `i32::MIN` as a
  "real" value — R prints it as `NA`.
- `NA_real_` is one specific NaN bit pattern. A plain `f64` receives it (it
  *is* a valid f64); use `Option<f64>` to make NA explicit as `None`.
  `f64::is_nan()` cannot distinguish NA from an ordinary NaN.
- Logical NA is a **third state** — R logicals are ints underneath. `bool`
  errors on NA; use `RLogical` (`True` / `False` / `Na`) or `Option<bool>`.
- `NA_character_` arrives as `""` in `String`/`&str` (lossy); use
  `Option<String>` to receive it as `None`.

Vectors with NAs: `Vec<Option<T>>` preserves element-wise NA. `Vec<String>`
turns each `NA` of a character vector into `""` — use
`Vec<Option<String>>` to keep them.

Output direction: scalar `Option<T>` → `None` becomes the matching NA;
`Option<Vec<T>>` → `None` becomes `NULL` (not NA). Downstream R code checking
`is.null()` vs `is.na()` cares about this difference.

## Durations

`std::time::Duration` converts to and from a `difftime` without a Cargo
feature, so `as.difftime(5, units = "mins")` arrives as 300 seconds. Don't take
an `f64` and guess the unit.

- `Option<Duration>` and `Vec<Option<Duration>>` read `NA` as `None` and return
  `None` as `NA`. A plain `Duration` or `Vec<Duration>` refuses `NA`.
- A number without a class counts seconds. A `Date` or another classed object
  is an error.
- It has no sign, so a negative `difftime` is an error. For signed durations
  use `time::Duration` (feature `time`) or `jiff::SignedDuration` (feature
  `jiff`), which convert the same way.
- The result is always in seconds. Set another unit in R:
  `units(x) <- "mins"`.

## Choosing a signature (decision tree)

```
Need to accept NA?                 → wrap in Option<T> (or Vec<Option<T>>)
Read-only vector input?            → &[f64] / &[i32] / &str   (zero-copy)
Mutating or keeping the data?      → Vec<T> / String          (owned copy)
Logical that can be NA?            → RLogical
Caller may pass integer OR double? → f64 with #[miniextendr(coerce)]
A length of time?                  → std::time::Duration (a difftime in R)
Exact-type contract?               → i32/f64 + optionally #[miniextendr(strict)]
Heterogeneous / structured data?   → see miniextendr-dataframe (rows) or
                                     miniextendr-classes (stateful objects)
```

## Choosing an adapter

- Accept a callback as `RFunction` or `Option<RFunction>` for a nullable
  callback. Keep R calls and R-backed values on R's main thread.
- Use `NamedVec<T>` to retain optional names, duplicates and input order.
  The element type determines the accepted storage. A `NamedVec<f64>`
  expects doubles. Use a map only when names are unique keys.
- For owned records, enable `serde` and use
  `miniextendr_api::serde::{from_r, to_r}` to work with native R values.
  An integer field of any width takes a whole double (`5`, not only `5L`), and
  so do the elements of a `Vec<u64>`. Inside a `#[serde(flatten)]` struct or a
  tagged enum it needs `5L`.
  A list with repeated names is refused for a map, and for a struct when the
  name is one of its fields.
- For a JSON object, enable `serde_json` and take or return
  `serde_json::Map<String, serde_json::Value>`: a named list in R, with the
  keys sorted on the way back. `serde_json::Value` takes any R value. An R
  double becomes a JSON float (`5` is `5.0`). To get integers, take a `SEXP` and
  read it with `json_object_from_sexp_with` or `json_from_sexp_with` and
  `JsonOptions::new().whole_number(WholeNumberHandling::Integer)`, all in
  `miniextendr_api::serde_impl`. A nested list whose shape only the Rust side
  knows reads the same way: `data_frame(DataFrameHandling::Rows)` gives one
  object per row, `I(5)` stays an array, and an error names the place of the
  value (`entry 'visits[[2]]$dose': NA is not allowed`).
- For a value R only stores and passes back, return and accept
  `miniextendr_api::serde::Exact<T>`. It keeps any serde value, including
  128-bit integers inside a struct and maps with keys that are not strings. R code must keep the `serde` attributes on it,
  and a 128-bit integer inside an untagged or internally tagged enum or a
  flattened struct does not read back.
- `Strict<T>` checks ordinary R numbers (returning 3000000000 as `Strict<i64>` is an error); `Exact<T>` hands any serde value to R in its own encoding (`"3000000000"` with `serde = "int"`) and reads it back.
- With the `arrow` feature, `arrow_impl::RecordBatch` is a data frame in both
  directions, and `arrow_impl::RecordBatches` returns many batches as one data
  frame (see the `miniextendr-dataframe` skill).
- For a checked newtype, derive `TryFromSexp`. The derive supplies the
  element conversion used by `Option<T>`. A validator sees the original R
  value before conversion and skips an absent optional argument.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{SEXP, SexpExt, TryFromSexp, miniextendr};

fn plain_value(x: SEXP) -> Result<(), &'static str> {
    if x.inherits_class(c"Date") { Err("supply a number of days") } else { Ok(()) }
}

#[derive(TryFromSexp)]
#[try_from_sexp(validate = plain_value)]
pub struct Days(f64);

#[miniextendr]
pub fn days_or_zero(x: Option<Days>) -> f64 {
    x.map_or(0.0, |days| days.0)
}
```

For a fixed choice set, derive `MatchArg` and inspect the generated R
formal. The first variant supplies the default. R accepts unique prefixes.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{MatchArg, miniextendr};

#[derive(Clone, Copy, MatchArg)]
#[match_arg(rename_all = "lower")]
pub enum Order { Input, Sorted }

#[miniextendr]
pub fn should_sort(#[miniextendr(match_arg)] order: Order) -> bool {
    matches!(order, Order::Sorted)
}
```

## Errors and panics

Conversion failures and `panic!()` in your Rust code both surface as ordinary
R errors (classed conditions carrying the message). Idiomatic error handling:

```rust
#[miniextendr]
pub fn checked_sqrt(x: f64) -> f64 {
    if x < 0.0 {
        panic!("x must be non-negative, got {x}");
    }
    x.sqrt()
}
```

```r
tryCatch(checked_sqrt(-1), error = conditionMessage)
#> "x must be non-negative, got -1"
```

Returning `Result<T, E>` also works: `Err` becomes an R error. Without the
`serde` feature its message is `E`'s `Debug` text, so a `String` error
arrives in quotes; `Err(RError::new("..."))` (`miniextendr_api::condition`)
gives a plain message and lets you add classes. The runtime keeps R's raw
error binding private because a direct jump skips Rust destructors.

## Return types that shape the R function

| Return type | Same as the attribute | In R |
|---|---|---|
| `Invisible<T>` / `Visible<T>` | `invisible` / `visible` | returns without / with printing |
| `AsResult<T, E>` | `unwrap_in_r` | an `Err` is `list(error = ...)` |
| `Experimental<T>`, `Superseded<T>`, `SoftDeprecated<T>`, `Defunct<T>` | `lifecycle = "experimental"`, ... | lifecycle badge and signal; needs `Imports: lifecycle` |

`#[deprecated]` is the form of `lifecycle = "deprecated"`. Give the version and the
replacement in `#[miniextendr(lifecycle(when = "0.4.0", with = "new_fn()"))]`. All
but `AsResult` also go inside a `Result`, so `?` works: `Result<Experimental<f64>, E>`.

## Pitfalls

- **`1` in R is a double.** `f(1)` fails an `i32` argument; `f(1L)`
  passes. Coerce-mode types (`i64` etc.) accept both.
- **`i32::MIN` is NA** — see above; it is excluded from valid `i32` range.
- **`bool` in generic code**: R logicals are i32-based three-state, so `bool`
  is deliberately not part of the native-type blanket impls. Generic code
  over native numeric types won't cover it; handle logicals explicitly.
- **Coerce mode accepts logicals**: `i64` happily receives `TRUE` as `1`.
  If that's too loose for your API, add `#[miniextendr(strict)]`.
- **Empty vectors are fine** as `&[T]` / `Vec<T>` (you get an empty
  slice/vec). If you write `unsafe` code against raw R data pointers
  yourself, beware: R returns a non-null sentinel pointer for length-0
  vectors — always go through the framework's slice helpers instead.
- **Factors** store one-based integer codes and a levels attribute. Plain
  integer conversions refuse factors. In R, use `as.character()` for labels
  or `as.integer()` for codes. For fixed levels, derive `RFactor` on an
  enum. Then `E`, `Option<E>`, `Vec<E>`,
  `Box<[E]>` and `Vec<Option<E>>` read a factor with exactly `E`'s levels,
  and `E`, `Vec<E>`, `Box<[E]>` and `Vec<Option<E>>` return one (`NA` for
  `None`).

## Where to look things up

- Full conversion matrix (every R type × Rust type × mode):
  https://a2-ai.github.io/miniextendr — "Conversion matrix" manual page.
- Structured data (data.frames of rows): `miniextendr-dataframe` skill.
- Stateful Rust objects held by R: `miniextendr-classes` skill.
