# Extending miniextendr

This guide explains how to extend miniextendr with custom types, enabling them to be passed between Rust and R.

## Quick Start

To make your type work with miniextendr, you have two main options:

1. **Implement `RNativeType`** - For types with the same memory layout as R's native types
2. **Implement `TryFromSexp`/`IntoR` directly** - For types requiring custom conversion logic

## Option 1: RNativeType (Recommended)

If your type has the same memory layout as `i32`, `f64`, `u8`, `RLogical`, or
`Rcomplex`, implement `RNativeType` to participate in the blanket scalar,
slice, vector, and collection conversions. For a one-field
`#[repr(transparent)]` newtype, derive it: the derive forwards every item to
the field's type.

### Example: Newtype Wrapper

```rust
use miniextendr_api::RNativeType;

/// A temperature in Celsius, stored as f64
#[repr(transparent)]
#[derive(Clone, Copy, RNativeType)]
pub struct Celsius(pub f64);
```

### What You Get Automatically

With just that derive, these all work:

```rust
// Scalar
fn get_temp() -> Celsius { ... }
fn set_temp(t: Celsius) { ... }

// Vectors
fn get_temps() -> Vec<Celsius> { ... }
fn process_temps(temps: &[Celsius]) { ... }

// Collections
fn temp_map() -> HashMap<String, Celsius> { ... }
fn temp_deque() -> VecDeque<Celsius> { ... }

// Optional integrations (with features enabled)
fn temp_tinyvec() -> TinyVec<[Celsius; 8]> { ... }
fn temp_nalgebra() -> DVector<Celsius> { ... }
fn temp_ndarray() -> Array1<Celsius> { ... }

// All Option<> variants
fn maybe_temp() -> Option<Celsius> { ... }
fn maybe_temps() -> Option<Vec<Celsius>> { ... }
```

### Requirements for RNativeType

Your type must:

1. **Be `#[repr(transparent)]`** over an R-native element representation
2. **Implement `Copy`** (required by the trait bound)
3. **Be `'static`** (no borrowed data)
4. **Define `SEXP_TYPE` and `R_NA`** (the fill for missing sparse or padded
   slots) and the four accessors: `dataptr_mut` (the writable buffer),
   `elt` (one element, through ALTREP dispatch), `dataptr_or_null` (the
   buffer only when it exists without materializing) and `get_region` (a
   bounded copy through `*_GET_REGION`). The derive forwards all of them;
   a hand-written impl casts the inner type's pointers, as the derive does.

### Memory Layout Correspondence

| Rust Type | R Type | SEXPTYPE |
|-----------|--------|----------|
| `i32` | integer | `INTSXP` |
| `f64` | numeric | `REALSXP` |
| `u8` | raw | `RAWSXP` |
| `RLogical` | logical | `LGLSXP` |
| `Rcomplex` | complex | `CPLXSXP` |

**Cannot be RNativeType**: `i8`, `i16`, `f32`, `i64`, `String` - no matching R storage type.

---

## Option 2: Direct TryFromSexp/IntoR Implementation

For types that don't match R's memory layout, implement the conversion traits directly.

### Example: Custom String Type

```rust
use miniextendr_api::sys::SEXP;
use miniextendr_api::from_r::{SexpError, TryFromSexp};
use miniextendr_api::into_r::IntoR;

pub struct Username(String);

impl TryFromSexp for Username {
    miniextendr_api::owned_sexp!();
    type Error = SexpError;
    // Reads what `String` reads: only character input.
    const CHARACTER_ONLY: bool = <String as TryFromSexp>::CHARACTER_ONLY;

    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let s: String = TryFromSexp::try_from_sexp(sexp)?;
        if s.is_empty() {
            return Err(SexpError::InvalidValue("username cannot be empty".into()));
        }
        Ok(Username(s))
    }
}

impl IntoR for Username {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.0.into_sexp())
    }
}
```

`try_into_sexp` and the associated `Error` are the required `IntoR` surface;
the panicking and unchecked convenience methods have defaults. Generated
wrappers call `try_into_sexp` on a return value: an `Err` reaches R as the
error a `Result` return raises (`kind = "result_err"`), with the error's
message, classes and fields (#2272). `Error` must implement `RConditionData`:
an error with only a message implements `message()` alone, a foreign error
converts into `RError`, and `Infallible` already does. A tuple holding your
type reads the same parts for its `e$errors` (#2282). Return `Err` rather than
panic for a value that has no R form. Likewise, omit
`try_from_sexp_unchecked` unless your type has a real checked-wrapper bypass.

`TryFromSexp::CHARACTER_ONLY` says that the conversion accepts only character
input: every value it converts, other than `NULL`, is a character vector or a
factor. `#[miniextendr]` reads it for a `match_arg` / `choices` parameter typed
`Either<T, R>`, whose choice check takes every character or factor argument, so
an `R` with `CHARACTER_ONLY = true` is a compile error there (see [Choice or
Another Value](ENUMS_AND_FACTORS.md#choice-or-another-value-either-t-r)). Set
it to `true` when your impl reads only strings or factors, forward it (as
`Username` does) when it delegates to another conversion, and leave the
default `false` otherwise. `false` is always safe: the check is skipped. Never
set `true` on a type that also converts numbers, logicals or lists; that would
reject valid parameters.

### Example: Type Parsed From a String

For a type parsed out of an R string, use `try_from_sexp_via_str_parse!`. It
gives the type all four argument shapes, `T`, `Option<T>`, `Vec<T>` and
`Vec<Option<T>>`, with the same `NA` policy and error text as the built-in
uuid, url, regex and num-bigint conversions, which use the same macro:

```rust
use std::str::FromStr;

pub struct Slug(String);

impl FromStr for Slug {
    type Err = &'static str;

    fn from_str(s: &str) -> Result<Self, Self::Err> {
        if s.is_empty() || !s.chars().all(|c| c.is_ascii_lowercase() || c == '-') {
            return Err("expected lowercase letters and '-'");
        }
        Ok(Slug(s.to_owned()))
    }
}

// The label names the value in a parse error: `invalid slug: <err>`.
miniextendr_api::try_from_sexp_via_str_parse!(Slug, "slug", |s| s.parse::<Slug>());

#[miniextendr]
pub fn count_slugs(x: Vec<Option<Slug>>) -> i32 {
    x.iter().flatten().count() as i32
}
```

The parse body is a closure-style `|s| expr` with `s: &str`, returning
`Result<T, E>` for any `E: Display`. It need not be `FromStr`. The four shapes
read R input like this:

| Rust type | `NA_character_` / `NULL` | Parse failure |
|-----------|--------------------------|---------------|
| `Slug` | `SexpError::Na` | `invalid slug: <err>` |
| `Option<Slug>` | `None` | `invalid slug: <err>` |
| `Vec<Slug>` | `NA is not allowed (element 2)` | `invalid slug: <err> (elements 3, 5)` |
| `Vec<Option<Slug>>` | `None` | `invalid slug: <err> (elements 3, 5)` |

A vector reports every failing element in one error, the elements numbered as
R counts them, with the first 10 listed and the rest summarized as `and N
more`. All four read only character input (`CHARACTER_ONLY`). `Box<[Slug]>`
converts as `Vec<Slug>` does.

The macro writes impls on your type only, which the orphan rule allows: the
parse step (`from_r::ParseRStr`), `TryFromSexp`, and `TryFromSexpElement`,
whose inner type `from_r::ParsedRStr<Slug>` reads the containers.
The three container impls can't be written in your crate (`Option` and `Vec`
are foreign to it, E0117). They are blankets in `miniextendr-api` over
`TryFromSexpElement`, the trait `#[derive(TryFromSexp)]` implements for a
newtype too. So don't use the macro on a type that also derives
`TryFromSexp`, and use it only on a non-generic type.

A newtype over a type that already converts (`struct UserId(Uuid)`) gets the
same container shapes from `#[derive(TryFromSexp)]`, each one where the inner
type's container converts.

### Example: Newtype That Refuses Some Values

The containers of an element type forward: `Option<T>` reads
`Option<T::Inner>`, `Vec<T>` reads `Vec<T::Inner>` and `Vec<Option<T>>` reads
`Vec<Option<T::Inner>>`, then each wraps what it read. None of them calls the
newtype's own `try_from_sexp`, so a check written there would hold for a
scalar argument and silently not for the containers. A value the inner type
accepts but the newtype must refuse is refused by a check on the R value,
`TryFromSexpElement::check_sexp`, which the derive takes as
`#[try_from_sexp(validate = path)]`:

```rust
use miniextendr_api::condition::RError;
use miniextendr_api::{SEXP, SexpExt, TryFromSexp, miniextendr};

/// A number with a unit class drops the unit (`difftime`) or counts from 1970
/// (`Date`, `POSIXct`).
fn plain_number(x: SEXP) -> Result<(), RError> {
    for class in [c"difftime", c"Date", c"POSIXt"] {
        if x.inherits_class(class) {
            let class = class.to_str().unwrap();
            return Err(RError::new(format!("got a {class}; give a plain number"))
                .class(["pkg_unit_error", "pkg_error"])
                .data("unit_class", class));
        }
    }
    Ok(())
}

#[derive(TryFromSexp)]
#[try_from_sexp(validate = plain_number)]
pub struct Elapsed(f64);

#[miniextendr]
pub fn total_time(x: Vec<Elapsed>) -> f64 {
    x.iter().map(|x| x.0).sum()
}
```

The check gets the argument's SEXP before the inner type reads it, attributes
and all, in every shape:

| Shape | When the check runs |
|-------|---------------------|
| `Elapsed` | before the inner conversion |
| `Option<Elapsed>` | on any input but `NULL`, which stays "not given" |
| `Vec<Elapsed>`, `Vec<Option<Elapsed>>` | once, on the whole vector, where R keeps its class |

The inner container decides where the check runs. For an atomic inner type
(`f64` here) that is the whole vector. A newtype over `List`, `Vec<T>` or
`ExternalPtr<T>` reads a list of separate R objects. Its `Vec` checks each
object before converting it. An optional handle skips `NULL` elements.
For a list of vectors, the error names the failing rows. A value within a
row keeps its element position, as in `NA is not allowed (element 2)
(rows 1, 3)`. See [A list of objects](#a-list-of-objects).

It is a `fn(SEXP) -> Result<(), E>` with `E: Into<SexpError>`. Return an
`RError`, or any `RConditionData` type such as a `#[derive(RCondition)]`
enum, for a refusal with its own classes and fields. For one without, return
the message: a `&'static str` or a `String` (#1947), or a plain `SexpError`
(`SexpError::InvalidValue(...)`):

```rust
/// A factor's codes are no labels.
fn not_a_factor(x: SEXP) -> Result<(), &'static str> {
    if x.inherits_class(c"factor") {
        return Err("got a factor; pass as.character(x)");
    }
    Ok(())
}

#[derive(TryFromSexp)]
#[try_from_sexp(validate = not_a_factor)]
pub struct Label(String);
```

A classed refusal is the argument error, with the parameter context around it:

```r
e <- tryCatch(total_time(Sys.Date()), error = identity)
conditionMessage(e)  # "invalid 'x' argument: got a Date; give a plain number"
class(e)             # "pkg_unit_error" "pkg_error" "rust_error" "simpleError" "error" "condition"
e$param              # "x"
e$unit_class         # "Date"
```

The message is `'<p>' must be <expected>: <message>` (`invalid '<p>'
argument: <message>` when the wrapper has no wording for the type): the check
sees a value, not the parameter, so the wrapper names it. The refusal's
classes come before the crate's `conversion_error_class`; `e$param` and
`e$rust_type` are added, `kind` is `"conversion"`, and the call is the
wrapper's call as written (`RError::without_call()` has no effect on an
argument error). Inside an `Either`, the refusal is reported with its classes
whenever the other arm refused the kind of value: an `Either<Option<Elapsed>,
DataFrame>` given a `difftime` raises the check's condition.

**The whole message.** A refusal can word the whole argument error instead,
with `RError::argument_message(...)` (or `RConditionData::argument_message`,
or `#[condition(argument_message = "...")]` on a derived type): its text is
the message as given, with no prefix. That is how a type declares a check
once for every parameter of that type, the way
`#[miniextendr(inherits(class = ..., message = ..., when(...)))]` does for one
parameter, and the two raise the same condition (message, classes, `kind`,
`e$param`, call; the conversion also adds `e$rust_type`):

```rust
fn model_object(x: SEXP) -> Result<(), RError> {
    if x.inherits_class(c"mx_model") {
        return Ok(());
    }
    if x.inherits_class(c"data.frame") {
        return Err(RError::new("got a data frame")
            .argument_message("use model_from_df() for a data frame"));
    }
    Err(RError::new("got no model object").argument_message("expected a model object"))
}

#[derive(TryFromSexp)]
#[try_from_sexp(validate = model_object)]
pub struct Model(List);
```

```r
conditionMessage(tryCatch(fit_summary(data.frame(a = 1)), error = identity))
# "use model_from_df() for a data frame"
```

The check holds for `Model`, `Option<Model>`, `Vec<Model>` and
`Vec<Option<Model>>` parameters alike. In a `Vec` of `Model` the argument
message words one element's failure, after its position (see below). Inside
an `Either` the message stays the `Either`'s, which names both arms.
Fixtures: `rpkg/src/rust/argument_message_tests.rs`.

#### A list of objects

`Vec<Model>` takes a list of model objects, `list(m1, m2)`, and
`Vec<Option<Model>>` a list of models and `NULL`s. Each element is checked as
a `Model`: the check runs on the element, where the object keeps its class,
never on the outer list, then the element is read as a list. A `NULL` element
of `Vec<Option<Model>>` is `None` and is not checked. Every element that fails
is reported in one argument error, with its position as R counts it:

```rust
#[miniextendr]
pub fn fit_all(fits: Vec<Model>) -> i32 {
    fits.len() as i32
}
```

```r
e <- tryCatch(fit_all(list(m1, data.frame(a = 1), 3)), error = identity)
conditionMessage(e)
# "invalid 'fits' argument: use model_from_df() for a data frame (element 2); expected a model object (element 3)"
```

- **Message.** The batched grammar of every vector conversion,
  `<reason> (element 2); <reason> (elements 3, 5)`, after `invalid '<p>'
  argument`. A refusal's reason is its argument message when it has one (the
  type's own words for a refused value), else its message. A failing element
  is not the whole argument, so no element's argument message replaces the
  prefix.
- **Classes and fields.** The error carries the classes of every refusal, so
  a handler for a check's class catches a list of the type as it catches one
  value of it, and each field name once, from the first refusal that has it.
  `e$param`, `e$rust_type` and `kind = "conversion"` are as for any argument
  error. The positions are in the message only, as in every batched
  conversion error.
- **The argument.** It must be a list (`VECSXP`), else the error is a type
  error (`expected list, got integer`) and no element is checked. Each
  element must be a list too; a pairlist is refused, as a `List` argument
  refuses one (#1866), because a coerced copy would be an object nothing roots
  while the rest of the list is read.
- **Newtypes of newtypes.** `struct Fit(Model)` checks each element as a
  `Fit`, outer check first, as its scalar does.

The same reading without a check is `Vec<List>` / `Vec<Option<List>>`. With
`#[derive(IntoR)]` too, a `Vec<Model>` returns as a list of the models.
Fixtures: `rpkg/src/rust/list_newtype_vec_tests.rs`.

With `validate`, the newtype's scalar error is `SexpError` (every container's
already is), so the inner type's error must convert into it, as every built-in
conversion's does and every `RConditionData` type's does (its classes kept).
The attribute goes on the struct, and `validate` is its only key.

A hand-written `TryFromSexpElement` gets the same hook by overriding
`check_sexp`. Its scalar `TryFromSexp` must then call `Self::check_sexp`
itself, then convert the inner type and wrap it, and do nothing more: no
container runs it.

A type that holds the R object itself, or that no built-in inner type fits,
uses `type Inner = SEXP`. This also makes `Option<T>` and `Nullable<T>`
arguments work for a type that so far had only a hand-written `TryFromSexp`:

```rust
use miniextendr_api::from_r::SexpError;
use miniextendr_api::{Nullable, SEXP, SexpExt, TryFromSexp, TryFromSexpElement, miniextendr};

pub struct Labels(SEXP);

impl TryFromSexpElement for Labels {
    type Inner = SEXP;

    fn from_inner(inner: SEXP) -> Self {
        Labels(inner)
    }

    fn check_sexp(sexp: SEXP) -> Result<(), SexpError> {
        if sexp.is_character() {
            return Ok(());
        }
        Err(SexpError::InvalidValue("expected a character vector".into()))
    }
}

impl TryFromSexp for Labels {
    type Error = SexpError;

    miniextendr_api::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, SexpError> {
        Self::check_sexp(sexp)?;
        SEXP::try_from_sexp(sexp).map(Self::from_inner)
    }
}

#[miniextendr]
pub fn has_labels(x: Nullable<Labels>) -> bool {
    x.0.is_some()
}
```

`NULL` reads as `None` without the check. Any other value is checked once. A
plain `NA` is a value here, because `Option<SEXP>` reads it as one, so
`has_labels(NA)` is refused. For a scalar inner type such as `f64`, a plain
`NA` reads as `None` and the check does not run. `Vec<Labels>` does not
convert, because there is no `Vec<SEXP>` conversion. Without the
`TryFromSexpElement` impl, `Option<Labels>` and `Nullable<Labels>` do not
compile. Fixture: `has_labels` in `rpkg/src/rust/element_trait_tests.rs`.

**Raising from a conversion.** A `TryFromSexp` impl can also raise a classed
condition with `rust_error!(class = "...", "...")`. That arrives with its
class and the wrapper's call as written, but as the function's error, not the
argument's: `kind = "error"`, no `e$param` or `e$rust_type`, no
`conversion_error_class`, and no parameter in the message. Inside an `Either`
arm it ends the conversion, so the other arm is never tried. For a refusal
that should read as an argument error, return it from a check instead.

**Returning a newtype.** `#[derive(IntoR)]` forwards the other direction. It
implements `IntoRNewtype`, which unwraps the value, so `T`, `Option<T>`,
`Vec<T>` and `Vec<Option<T>>` return what the inner type's own containers do.

### When to Use Direct Implementation

- Type requires validation and converts only as a scalar (like `Username`
  above; for a newtype that also converts in `Option` / `Vec`, use
  `#[try_from_sexp(validate = ...)]`)
- Type stores borrowed data
- Conversion involves complex transformation
- Type maps to R list or other complex structure

---

## Adding Coercion Support

If your type can be losslessly converted to/from R's numeric types, implement the marker traits:

```rust
use miniextendr_api::markers::{WidensToF64, WidensToI32};
use miniextendr_api::coerce::Coerce;

// If Celsius can be losslessly widened to f64
impl WidensToF64 for Celsius {}

// Now this works:
impl From<Celsius> for f64 {
    fn from(c: Celsius) -> f64 { c.0 }
}

// And you get automatic coercion:
// Vec<Celsius>.coerce() -> Vec<f64>
```

### Available Marker Traits

| Trait | Meaning | Use When |
|-------|---------|----------|
| `WidensToI32` | Losslessly converts to `i32` | 8/16-bit signed integers |
| `WidensToF64` | Losslessly converts to `f64` | Any numeric that fits in f64 |

---

## Working with ExternalPtr

For complex types that shouldn't be copied to R, use `ExternalPtr`:

```rust
use miniextendr_api::ExternalPtr;

#[derive(ExternalPtr)]
pub struct LargeDataset {
    data: Vec<f64>,
    metadata: HashMap<String, String>,
}

// Now you can pass it by reference:
#[miniextendr]
fn create_dataset() -> ExternalPtr<LargeDataset> {
    ExternalPtr::new(LargeDataset { ... })
}

#[miniextendr]
fn process_dataset(data: &LargeDataset) -> f64 {
    data.data.iter().sum()
}
```

### When to Use ExternalPtr

- Large data structures (avoid copying)
- Mutable state between R calls
- Types that don't have R equivalents
- Opaque handles to Rust resources

---

## Complete Example: Custom Numeric Type

```rust
use miniextendr_api::RNativeType;
use miniextendr_api::markers::WidensToF64;

/// Probability value in [0, 1]
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd, RNativeType)]
pub struct Probability(f64);

impl Probability {
    pub fn new(value: f64) -> Option<Self> {
        if (0.0..=1.0).contains(&value) {
            Some(Self(value))
        } else {
            None
        }
    }

    pub fn value(self) -> f64 {
        self.0
    }
}

// Enable coercion to f64
impl WidensToF64 for Probability {}

impl From<Probability> for f64 {
    fn from(p: Probability) -> f64 {
        p.0
    }
}

// Now all these work:
// Vec<Probability>, &[Probability], DVector<Probability>, etc.
```

---

## Checklist for New Types

1. **Choose your approach**:
   - `#[repr(transparent)]` newtype over primitive? → `RNativeType`
   - Complex type or needs validation? → Direct `TryFromSexp`/`IntoR`
   - Large/mutable? → `ExternalPtr`

2. **Implement required traits**:
   - [ ] `RNativeType` OR `TryFromSexp` + `IntoR`
   - [ ] `Copy` (if using `RNativeType`)
   - [ ] `TypedExternal` (if using `ExternalPtr`)

3. **Optional enhancements**:
   - [ ] `WidensToI32`/`WidensToF64` for coercion
   - [ ] `Ord` for `BinaryHeap` support
   - [ ] `Hash` for `HashSet`/`HashMap` key support
   - [ ] `CHARACTER_ONLY` if the conversion reads only character or factor input

4. **Test your type**:
   - [ ] Scalar round-trip: Rust → R → Rust
   - [ ] Vector round-trip: `Vec<T>` both directions
   - [ ] Option handling: `None` ↔ `NULL` or `NA`
   - [ ] Edge cases: empty vectors, single elements
