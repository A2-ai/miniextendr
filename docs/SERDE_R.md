# Native Rust-R serialization with serde

The `serde` feature provides direct serialization between Rust types and native
R objects without an intermediate format such as JSON. The API lives in
`miniextendr_api::serde` and preserves R's native data types.

## Overview

| Feature | `serde_json` (JSON) | `serde` (native R) |
|---------|----------------|-------------------|
| Intermediate format | JSON string | None |
| Type preservation | No (all numbers → f64) | Yes, within R’s integer range |
| NA handling | Limited | Full support via `Option<T>` |
| Performance | Extra parse/stringify | Direct conversion |
| Smart Vec dispatch | No | Yes, homogeneous scalars become an atomic vector |

For sequences, tuples, maps and structs, a declared length above R's vector
limit returns `RSerdeError::Overflow` in the native, `RValue` and snapshot
serializers. The limit is 2^52 elements on 64-bit R and 2^31 − 1 on 32-bit R.
Each buffer initially reserves at most 1 MiB from the declared length and
grows as values arrive.

## Enabling the Feature

```toml
# Cargo.toml
[dependencies]
miniextendr-api = { version = "0.1", features = ["serde"] }

# Or for both JSON and native R serialization:
miniextendr-api = { version = "0.1", features = ["serde_json"] }
```

## Reading a typed argument

Use `AsDeserialize<T>` for an owned value. The generated wrapper calls the
native reader before entering the function and reports decoding failures
against the argument that failed.

```rust
use miniextendr_api::{miniextendr, serde::AsDeserialize};
use serde::Deserialize;

#[derive(Deserialize)]
pub struct Config { label: String, limit: Option<i32> }

#[miniextendr]
pub fn describe(config: AsDeserialize<Config>) -> String {
    let Config { label, limit } = config.0;
    format!("{label} ({})", limit.unwrap_or(10))
}
```

In R, `describe(list(label = "items", limit = NA_integer_))` returns
`"items (10)"`. A missing field, `NULL` or a scalar `NA` gives `None` for
`limit`. The required `label` rejects missing values. Use
`AsDeserialize<Option<Config>>` to accept a missing value for the whole record.

Use `from_r::<T>(sexp)` when the function needs to handle an `RSerdeError`
itself, or `T::from_r(sexp)` from `RDeserializeNative` for a string error.
All three paths decode values. An argument that must come back exactly as
Rust returned it takes [`Exact<T>`](#exact-round-trips) instead. For a live resource, pass a typed
`ExternalPtr<T>` or borrow `&T` instead. Keep its R owner rooted across
allocations, including when exposing handles through a lazy ALTREP list.
Deserializing a value cannot recover the original handle's identity.

### Whole numbers

A number typed in R without `L` is a double. Where the Rust type asks for an
integer, the reader takes a whole double as well as an R integer: `c(1, 2)` fills
a `Vec<u64>`, and `list(seed = 42, tries = 3)` fills
`struct { seed: u64, tries: u8 }`. This holds for every integer type up to 64
bits, as a scalar, in an `Option`, and as an element of a vector or tuple.

A number the type can't hold is an error that names it, with its position in a
vector:

```r
# sizes: Vec<u8>
list(sizes = c(1, 300))   # 300 is out of range for u8 (element 2)
list(sizes = c(1, 2.5))   # 2.5 is not a whole number (element 2)
```

Sometimes serde doesn't say which type it wants: for a `serde_json::Value`, and
inside a `#[serde(flatten)]` struct or an internally tagged or untagged enum,
whose values serde stores before it knows the fields. A double is a float
there, and an integer field refuses it. There are two ways out:

- Pass an integer from R: `5L`.
- With the `serde_json` feature, read the argument with
  `json_from_sexp_with()` and the
  [`whole_number` option](FEATURES.md#json-options) set to `WholeNumberHandling::Integer`,
  then fill the type with `serde_json::from_value()`.

The [data-frame readers](#columnar-data-frame-assembly) take a whole double for
`i32`, `i64`, `u32` and `u64` columns, not for narrower ones.

### Repeated names

A map holds one value per key, so reading a list with repeated names as a
`HashMap`, a `BTreeMap` or a `serde_json::Value` is an error that lists each of
them once: `duplicate names 'b', 'a'`. An empty name is the key `""`, and an
`NA` name the key `V` plus its position (`V2`), as for the
`serde_json` feature's `JsonValue`.

A struct refuses a repeated field (``duplicate field `x` ``) and ignores other
names, repeated or not. With `#[serde(flatten)]` it reads the list as a map, so
no name may repeat.

The data-frame readers and `Exact<T>` don't check. Of two columns with the same
name, a data-frame reader uses the first.

## Returning serde values

`#[miniextendr(serialize)]` converts a function or method return through the same
`AsSerialize<T>` implementation as the type spelling. Enable the API crate's
`serde` feature; the returned type needs `serde::Serialize`, not its own `IntoR`.

```rust
use miniextendr_api::{miniextendr, serde::AsSerialize};
use serde::Serialize;

#[derive(Serialize)]
pub struct Point { x: f64, y: f64 }

#[miniextendr(serialize)]
pub fn point(x: f64, y: f64) -> Point { Point { x, y } }

// Equivalent R representation: list(x = ..., y = ...).
#[miniextendr]
pub fn point_typed(x: f64, y: f64) -> AsSerialize<Point> {
    AsSerialize(Point { x, y })
}
```

The conversion happens after the Rust call returns, including early `return`s.
It also works on inherent and trait-impl methods. A serialized class or `Self`
return produces serde data instead of a class-constructor wrapper.

The attribute wraps the **complete return value**, just like `AsSerialize<T>`:

| Return type with `serialize` | Equivalent type spelling | R result |
|---|---|---|
| `Point` | `AsSerialize<Point>` | Named list of fields |
| `Option<Point>` | `AsSerialize<Option<Point>>` | List for `Some`, `NULL` for `None` |
| `Result<Point, String>` | `AsSerialize<Result<Point, String>>` | `list(Ok = ...)` or `list(Err = ...)` |
| `Invisible<Point>` | `Invisible<AsSerialize<Point>>` | The same list, returned invisibly |

To keep `Err` as an R error, wrap only the successful payload in the type spelling:
`Result<AsSerialize<Point>, E>`. `serialize` cannot be combined with `unwrap_in_r`
or `serde_error(...)`, which select different Result handling.

A value serde refuses (a map whose keys are not strings, a `Serialize` impl's
own `Error::custom`) is an R error of class `miniextendr_serde_error`
(`miniextendr_api::serde::SERDE_ERROR_CLASS`) with serde's message and
`e$kind == "result_err"`: `AsSerialize`'s `IntoR::Error` is `RSerdeError`, which
implements `RConditionData`, and the generated code raises a failed return
conversion as it raises an `Err` (#2272). A panic inside a `Serialize` impl
stays an ordinary `rust_error`. `AsJson` / `AsJsonPretty` raise `serde_json`'s
refusal with the same class, and `AsJsonVec` names every refused element.

Inside a tuple (`(i32, AsSerialize<T>)`) or a `Vec` of tuples, the refusal keeps
its class: the error is a `miniextendr_serde_error` when every failing field is
one, its message names each failing position, and `e$errors` holds each
field's own condition with its position (#2282, see
[ERROR_HANDLING.md](ERROR_HANDLING.md#failed-elements-of-a-tuple)).

Trait implementations apply serde transport to their concrete vtable shims too.
Rust View consumers retain their declared return type's `TryFromSexp` contract;
it must accept the serialized representation. The attribute only selects outbound
conversion. User-written extern functions have no generated conversion and cannot
use `serialize`.

## Type Mappings

### Serialization (Rust → R)

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `bool` | `logical(1)` | Scalar |
| `i8/i16/i32`, `u8/u16` | `integer(1)` or `numeric(1)` | `i32::MIN` becomes the exact double `-2147483648` |
| `u32/i64/u64` | `integer(1)` or `numeric(1)` | `integer(1)` when an R integer holds the value, otherwise an exact double or an overflow error |
| `f32/f64` | `numeric(1)` | `f32` converted to f64 |
| `i128/u128` | none | An error naming the type, on reading too. [`Exact<T>`](#exact-round-trips) keeps them |
| `String/&str` | `character(1)` | UTF-8 preserved |
| `Option<T>::Some(v)` | T | Transparent |
| `Option<T>::None` | `NULL` | The type's `NA` in a [typed field](#typed-fields-as-character-co) |
| `Nullable<T>` | as `Option<T>` | Serializes as `Option<T>` does (#2270) |
| `Vec<i32>` | `integer` vector in R’s integer range | A mix of R integers and doubles gives a list |
| `Vec<f64>` | `numeric` vector | Smart dispatch |
| `Vec<bool>` | `logical` vector | Smart dispatch |
| empty `Vec<T>` | `list()` | No element type to dispatch on; see [typed fields](#typed-fields-as-character-co) |
| `Vec<String>` | `character` vector | Smart dispatch |
| `Vec<struct>` | `list` of lists | Heterogeneous |
| `HashMap<String, T>` | named `list` | Keys become names |
| `BTreeMap<String, T>` | named `list` | Sorted keys |
| `struct { fields }` | named `list` | Field names preserved |
| `()` / unit struct | `NULL` | |
| unit enum variant | `character(1)` | Variant name |
| newtype variant | `list(Variant = value)` | Tagged |
| tuple variant | `list(Variant = list(...))` | Tagged list |
| struct variant | `list(Variant = list(a=..., b=...))` | Tagged named list |

### Deserialization (R → Rust)

| R Type | Rust Type | Notes |
|--------|-----------|-------|
| `logical(1)` | `bool` | Bare (non-`Option`) target: NA is an error |
| `integer(1)` or an integral double | `i8` to `i64`, `u8` to `u64` | The type must hold the value ([whole numbers](#whole-numbers)). `i32` takes its full Rust range. NA requires `Option` |
| `numeric(1)` | `f64` | Bare (non-`Option`) target: NA is an error |
| `character(1)` | `String` | Bare (non-`Option`) target: NA is an error |
| `integer` or integral `numeric` vector | `Vec` of any of these | Each value must be in range |
| `numeric` vector | `Vec<f64>` | |
| `logical` vector | `Vec<bool>` | |
| `character` vector | `Vec<String>` | |
| `raw` vector | `Vec<u8>` / `&[u8]` | |
| named `list` | struct / `HashMap` | Field matching; a map refuses [repeated names](#repeated-names) |
| unnamed `list` | `Vec<T>` / tuple | Positional |
| `NULL` | `()` / `Option::None` | |
| `NA` (any of the four above) or `NULL` | `Option<T>::None` | See [NA and NULL handling](#na-and-null-handling) below |
| as for `Option<T>` | `Nullable<T>` | Deserializes as `Option<T>` does (#2270) |

**Input-side contract (audit A5):** a typed scalar `NA` reaching a *bare*
(non-`Option`) field is a genuine missingness error and is rejected — it is
never silently coerced. An `Option<T>` field accepts *either* `NA` or `NULL`
as `None`. This matches the macro `TryFromSexp` convention documented in
[`CONVERSION_MATRIX.md`](CONVERSION_MATRIX.md) (see its `Option<T>` table),
so the two conversion layers now agree on what counts as "missing" on input.
Output-side conventions remain per-layer and unchanged: native serde's `to_r()`
always serializes `None` to `NULL` (see the Serialization table above), while
the macro's scalar `IntoR` serializes `None` to `NA`.

## Basic Usage

### Defining Serializable Types

```rust
use serde::{Serialize, Deserialize};
use miniextendr_api::{miniextendr, ExternalPtr};
use miniextendr_api::serde::{RDeserializeNative, RSerializeNative};

#[derive(Serialize, Deserialize, Clone, ExternalPtr)]
pub struct Point {
    pub x: f64,
    pub y: f64,
}

#[miniextendr]
impl Point {
    pub fn new(x: f64, y: f64) -> Self {
        Point { x, y }
    }
}

// Register the adapter traits
#[miniextendr]
impl RSerializeNative for Point {}

#[miniextendr]
impl RDeserializeNative for Point {}

// Registration is automatic via #[miniextendr].
```

### Using from R

```r
# Create a Point
p <- Point$new(1.0, 2.0)

# Serialize to R list
data <- p$to_r()
# list(x = 1.0, y = 2.0)

# Access fields
data$x  # 1.0
data$y  # 2.0

# Deserialize from R list
p2 <- Point$from_r(list(x = 3.0, y = 4.0))
p2$x  # 3.0
p2$y  # 4.0

# Round-trip
original <- Point$new(5.0, 6.0)
restored <- Point$from_r(original$to_r())
identical(original$x, restored$x)  # TRUE
```

## Smart Vec Dispatch

Both `to_r` and `RValue::from_serde` combine a sequence of same-kind scalars
into one atomic vector. A sequence of vectors stays a list even when each
inner vector has just one element.

```rust
// Vec<i32> -> integer vector (atomic)
let ints = vec![1, 2, 3, 4, 5];
// Serializes to: c(1L, 2L, 3L, 4L, 5L)

// Vec<f64> -> numeric vector (atomic)
let floats = vec![1.1, 2.2, 3.3];
// Serializes to: c(1.1, 2.2, 3.3)

// Vec<String> -> character vector (atomic)
let strings = vec!["a".to_string(), "b".to_string()];
// Serializes to: c("a", "b")

// Vec<Vec<i32>> -> list of integer vectors
let groups = vec![vec![1], vec![2]];
// Serializes to: list(1L, 2L)

// Vec<Point> -> list of lists (heterogeneous)
let points = vec![Point { x: 1.0, y: 2.0 }];
// Serializes to: list(list(x = 1.0, y = 2.0))
```

## NA and NULL handling

### Option<T> for NA Support

Use `Option<T>` to represent potentially missing values:

```rust
#[derive(Serialize, Deserialize, ExternalPtr)]
pub struct Record {
    pub id: i32,                    // Required
    pub name: Option<String>,       // Optional (can be NULL or NA_character_)
    pub value: Option<f64>,         // Optional (can be NULL or NA_real_)
}
```

From R:
```r
# Create with all values
r1 <- Record$from_r(list(id = 1L, name = "test", value = 3.14))

# Create with missing values -- NULL and the type-appropriate NA sentinel
# are equivalent inputs for an Option<T> field (audit A5).
r2 <- Record$from_r(list(id = 2L, name = NULL, value = NULL))
r3 <- Record$from_r(list(id = 3L, name = NA_character_, value = NA_real_))

# Serialize back -- native serde's output convention is always NULL for None,
# regardless of whether NA or NULL was the input.
r2$to_r()
# list(id = 2L, name = NULL, value = NULL)
r3$to_r()
# list(id = 3L, name = NULL, value = NULL)

# `id` is a bare (non-Option) i32: a typed NA there is a genuine
# missingness error, not an absence signal, so this still fails.
Record$from_r(list(id = NA_integer_, name = "test", value = 3.14))
# Error: unexpected NA value
```

## Nested Structures

The native serde bridge handles arbitrarily nested structures:

```rust
#[derive(Serialize, Deserialize)]
pub struct Level3 {
    pub data: Vec<f64>,
    pub flag: bool,
}

#[derive(Serialize, Deserialize)]
pub struct Level2 {
    pub level3: Level3,
    pub values: Vec<i32>,
}

#[derive(Serialize, Deserialize)]
pub struct Level1 {
    pub level2: Level2,
    pub name: String,
}

#[derive(Serialize, Deserialize, ExternalPtr)]
pub struct DeepNest {
    pub level1: Level1,
}
```

From R:
```r
# Create from deeply nested R list
deep <- list(
  level1 = list(
    level2 = list(
      level3 = list(
        data = c(1.0, 2.0, 3.0),
        flag = TRUE
      ),
      values = c(10L, 20L, 30L)
    ),
    name = "nested"
  )
)

dn <- DeepNest$from_r(deep)
```

## Enum Serialization

### Unit Variants

Unit enum variants serialize to character strings:

```rust
#[derive(Serialize, Deserialize)]
pub enum Status {
    Active,
    Inactive,
    Pending,
}
```

From R:
```r
# Unit variant -> character
status <- "Active"  # Deserializes to Status::Active
```

### Data Variants

Data-carrying variants serialize to tagged lists:

```rust
#[derive(Serialize, Deserialize)]
pub enum Shape {
    Circle { radius: f64 },
    Rectangle { width: f64, height: f64 },
}
```

From R:
```r
# Circle { radius: 5.0 } serializes to:
list(Circle = list(radius = 5.0))

# Rectangle { width: 10.0, height: 20.0 } serializes to:
list(Rectangle = list(width = 10.0, height = 20.0))
```

## HashMap/BTreeMap

Maps with string keys become named R lists:

```rust
use std::collections::HashMap;

#[derive(Serialize, Deserialize, ExternalPtr)]
pub struct Config {
    pub settings: HashMap<String, i32>,
    pub metadata: HashMap<String, String>,
}
```

From R:
```r
cfg <- Config$from_r(list(
  settings = list(timeout = 30L, retries = 3L),
  metadata = list(author = "test", version = "1.0")
))

data <- cfg$to_r()
data$settings$timeout  # 30L
data$metadata$author   # "test"
```

## Standalone Functions

For one-off conversions without registering types:

```rust
use miniextendr_api::serde::{from_r, to_r};

#[miniextendr]
pub fn convert_to_r() -> SEXP {
    let data = vec![1, 2, 3, 4, 5];
    to_r(&data).expect("serialize")
}

#[miniextendr]
pub fn convert_from_r(sexp: SEXP) -> Vec<i32> {
    from_r(sexp).expect("deserialize")
}
```

Behind them are three serde implementations, which code generic over
`Serializer` or `Deserializer` meets as `S` and `D`: `RSerializer` writes an R
object, `RDeserializer` reads one, and `RValueSerializer` writes the owned tree
of the next section, through one accumulator per compound shape (`RValueSeq`,
`RValueMap`, `RValueStruct`, `RValueTupleVariant` and `RValueStructVariant`).

### Owned serde values

`to_r` allocates a `SEXP`, so it needs the R main thread. When a value has to
be built somewhere else first (a Rayon thread, a panic payload, a condition's
`data =`), serialize into the owned, `Send` `RValue` tree instead and
materialise it later:

```rust
use miniextendr_api::RValue;

let v: RValue = RValue::from_serde(&point)?;
// equivalently: miniextendr_api::serde::to_rvalue(&point)?
```

The mapping is the table above: homogeneous `Vec<scalar>` coalesces to an
atomic vector, structs and string-keyed maps become named lists, unit variants
become strings, data variants become `list(Variant = ...)`. `None` becomes
`NULL`, not a typed `NA`, because the serializer never sees the absent inner
type. For the same reason an empty sequence becomes `list()`, not
`character(0)` or `numeric(0)`: serde hands the serializer no element type
when there are no elements. Where a field must keep its R type when empty, use
a [typed field](#typed-fields-as-character-co), the `IntoR` conversion (no
`serialize`) or, for condition data, `#[derive(RCondition)]`; each gives
`Vec<String>` → `character(0)`. The `Err` arm of a `Result<T, E>` uses this to
turn a serde-tagged error enum into a classed R condition; see
[CONDITIONS.md](CONDITIONS.md#deriving-the-classes-from-a-serde-error-type).

### Typed fields: `as_character` & co.

`#[serde(serialize_with = "miniextendr_api::serde::as_character")]` on a
field makes it a character vector under both miniextendr serializers
(`RSerializer::to_sexp` and `RValue::from_serde`), whatever it holds (#2164):

| Field | Without | With `as_character` |
|---|---|---|
| `vec![]` | `list()` | `character(0)` |
| `vec!["a", "b"]` | `c("a", "b")` | `c("a", "b")` |
| `vec![Some("a"), None]` | `list("a", NULL)` | `c("a", NA)` |
| `None` (an `Option` field) | `NULL` | `NA_character_` |

`as_integer`, `as_double` and `as_logical` do the same for integers (an
`i64` outside R's integer range is an error, not a double), numbers
(integers widen) and `bool`s. An element of another type, or a nested
sequence, fails serialization with an error naming it. The helpers serialize
through a newtype that only miniextendr's serializers act on: `serde_json`
and others see the field as it is.

```rust
#[derive(serde::Serialize)]
struct NotFound {
    #[serde(serialize_with = "miniextendr_api::serde::as_character")]
    nearest: Vec<String>,   // character(0) when empty
}
```

The attribute needs the error type's own crate to depend on miniextendr. When
it can't, or its `Serialize` is hand-written for other consumers, and the type
is an error returned through `Result`, pick the same types at the condition
boundary instead: a `SerdeErrorShape` declared once for the error type with
`serde_error_shape!(Error = SHAPE)` gives the field exactly what the helper
would in every function returning the type, and
`#[miniextendr(serde_error(as_character("nearest")))]` does it for one
function. See [CONDITIONS.md](CONDITIONS.md#field-types-and-shared-shapes).

### Round trips with the general mapping

The mapping above is made for reading in R, and `from_r` does not always
give back what `to_r` wrote. A one-element `Vec<String>` is `character(1)`,
the same R value as a `String`, so inside an untagged or internally tagged
enum (which serde decodes through `deserialize_any`) it reads back as a
string. A wide integer whose conversion to double would lose precision
returns an error (#1417). An `NA` reads as `None` and map keys must be strings.

Serde treats `i32::MIN` as a present value (#1419). It writes the exact
double `-2147483648` because R reserves that integer bit pattern for NA.
For example, `vec![1, i32::MIN]` gives `list(1L, -2147483648)` under the
usual mixed-type sequence rule. A data-frame column widens as a whole,
so `Some(i32::MIN)` and `None` become `-2147483648` and `NA_real_`.
The `as_integer` helper refuses the out-of-range value. The separate
exact encoding below preserves the raw integer bits.

An [`ExternalPtr`](EXTERNALPTR.md) to a serde type is saved by `saveRDS()`
with an exact mode of this path instead, which reads every value back
unchanged (#2256). It marks the ambiguous cases with an attribute, so it is
not what `to_r` returns; the encoding and its rules are in
[EXTERNALPTR.md](EXTERNALPTR.md#the-snapshot-encoding).

### Exact round trips

`Exact<T>` uses that encoding for an ordinary argument or return value
(#2848). It keeps what the general mapping refuses, such as 128-bit integers
and maps whose keys are not strings, and gives back every value it reads as
it was written. The same marker converts both ways: a return needs
`T: Serialize`, an argument `T: DeserializeOwned`.

```rust
use std::collections::BTreeMap;
use miniextendr_api::{miniextendr, serde::Exact};

type Counts = BTreeMap<(u8, u8), u128>;

fn sample() -> Counts {
    BTreeMap::from([((3, 5), u128::MAX)])
}

#[miniextendr]
pub fn counts() -> Exact<Counts> { Exact(sample()) }

#[miniextendr]
pub fn check_counts(x: Exact<Counts>) -> bool { x.0 == sample() }
```

```r
x <- counts()
check_counts(x)
#> [1] TRUE
str(x)
#> List of 2
#>  $ keys  :List of 1
#>   ..$ :List of 2
#>   .. ..$ : int 3
#>   .. ..$ : int 5
#>  $ values: chr "340282366920938463463374607431768211455"
#>   ..- attr(*, "serde")= chr "ints"
#>  - attr(*, "serde")= chr "map"
```

`Exact<T>` is not [`Strict<T>`](STRICT_MODE.md). `Strict<T>` keeps ordinary R
numbers and checks them: an argument must be a whole number that fits `T`, and
a returned value must fit an R integer. `Exact<T>` carries any serde value in
its own encoding, for a value R only stores and hands back. Returning
3000000000 as a `Strict<i64>` is an error. As an `Exact<i64>` it is the string
`"3000000000"` with `serde = "int"`, which reads back as the same number.

- **R code must keep the `serde` attributes.** They tell the reader what each
  value is. Assignment, `saveRDS()` and storing the value in a list keep them.
  `[`, `c()` and `as.vector()` drop them, and the value then no longer reads
  back as it was.
- **An argument takes only this encoding.** A plain `c(1, 2)` is refused for a
  `Vec<f64>`, because the encoding writes `structure(c(1, 2), serde = "seq")`.
  Take values that R code writes by hand as `AsDeserialize<T>`.
- **A value that is not the encoding of a `T` is refused** with the class
  `miniextendr_serde_error`: a string with `serde = "int"` that is not an
  integer, a map whose `keys` and `values` differ in length, an integer out of
  the target type's range.
- **128-bit integers don't read back from a buffered value.** serde buffers
  the content of an untagged or internally tagged enum and of a
  `#[serde(flatten)]` struct, and its buffer reads no `i128` or `u128`. Writing
  one there works; reading it back is an error (#2257, serde-rs/serde#1682).
- `AsSerialize<T>`, `AsDeserialize<T>`, `to_r` and `from_r` keep the general
  mapping and its refusals.

### R objects inside a serde value

`miniextendr_api::serde::RObject` holds an R object inside a serde type: a
data frame a model was fitted on, a formula, another package's object. It
roots the object for as long as the value holds it (a
[`Preserved`](GC_PROTECT.md)), and serializes as the object itself:

```rust
use miniextendr_api::serde::RObject;

#[derive(Serialize, Deserialize, ExternalPtr)]
struct Fit {
    coefficients: Vec<f64>,
    data: RObject,
}

#[miniextendr]
impl Fit {
    pub fn new(coefficients: Vec<f64>, data: SEXP) -> Self {
        Fit { coefficients, data: RObject::new(data) }
    }
}
```

- **`to_r`** writes the object where the value holds it, not a copy:
  `list(coefficients = c(...), data = <the data frame>)`. A sequence holding
  `RObject`s stays a list, even of length-1 vectors.
- **`from_r`** gives back the object it finds there, rooted. Around it the
  general mapping applies, so an `Option<RObject>` reads `NULL` or a
  length-1 `NA` as `None`. Inside an untagged or internally tagged enum, or
  a `#[serde(flatten)]` struct, serde buffers the value before it knows the
  target type, and the buffer can't hold an R object: `from_r` refuses
  with ``no R object for `serde::RObject` here`` (an untagged enum reports
  only that no variant matched).
- **A snapshot** (`saveRDS()` of an `ExternalPtr` to a serde type) writes
  the object into the save, and `readRDS()` gives it back, also inside
  untagged and internally tagged enums and flattened structs: the decoder
  lends serde's buffer a token for the object
  ([EXTERNALPTR.md](EXTERNALPTR.md#the-snapshot-encoding)). R's own sharing
  rules apply: an environment or external pointer held in two places comes
  back as one object, anything else as a copy per place.
- **`Exact<T>`** carries the object in the same contexts as a snapshot, and
  gives back the same object, as `from_r` does.
- **The columnar `data.frame` builders** (`vec_to_dataframe` & co.) put it
  in a list column, the object itself in each cell. The parallel builders
  refuse list columns, this one too.
- **Other serializers refuse it.** `serde_json`, `RValue::from_serde` and any
  other format fail with ``serde::RObject` holds an R object, which only
  `serde::to_r`, `serde::Exact` and an `ExternalPtr` snapshot can write``. No pointer or
  address is ever written as a number.
- **Not as an internally tagged newtype variant's payload**
  (`#[serde(tag = "kind")] enum E { Data(RObject) }`): serde allows only a
  struct or map there, and its tagged serializer reaches the refusal above.
  Put the object in a struct variant's field (`Data { object: RObject }`).
- **R's main thread.** Make, clone and drop it there, as a `Preserved`. A
  type holding one is `!Send`, so a `#[miniextendr]` function takes it as
  `&T` or `&mut T`, not as an `ExternalPtr<T>`.

## Columnar `data.frame` Assembly

For `&[T: Serialize]`, `vec_to_dataframe` produces a column-oriented R
`data.frame` where each field of `T` becomes one atomic column. Nested structs
are recursively flattened into prefixed columns (`point_x`, `point_y`);
`#[serde(flatten)]` fields appear without a prefix; `#[serde(skip_serializing_if)]`
fills NA. `Option<Struct>` fills NA across all sub-columns when `None`.

Compact R row names allow at most `i32::MAX` rows per frame. An oversized
frame returns `RSerdeError::Overflow`. A streaming builder checks the limit
in `push`, so a rejected row leaves the previously accepted rows intact.
For per-variant output the limit applies to each partition separately.

The columns are the union of every row's fields, at every depth. A field that
only some rows carry gets a column that is NA on the other rows, whether the
first row omits it or a nested struct's field is missing from the first row
(`metadata_message` when only a later row's `metadata` has a `message`). A
nested field typed only by a later row (`None` first) gets that row's type.
Columns appear in first-appearance order, and a nested struct's columns stay
together. If every row serializes `None` for an `Option<String>` field, the
column contains logical `NA` values. If one row serializes `Some("ok")`, the
column is character and the missing entries are `NA_character_`. An empty
slice gives a data frame with zero rows and zero columns. To retain declared
column types in both cases, use the [`DataFrameRow` derive](DATAFRAME.md#serde-rows),
which also accepts borrowed rows.

```rust
use miniextendr_api::dataframe::DataFrame;
use miniextendr_api::serde::vec_to_dataframe;

#[derive(Serialize)]
struct Row {
    id: i32,
    point: Point,           // flattened to point_x, point_y
    #[serde(skip_serializing_if = "Option::is_none")]
    note: Option<String>,   // NA when None
}

#[miniextendr]
pub fn rows_as_df(rows: Vec<Row>) -> DataFrame {
    vec_to_dataframe(&rows).unwrap()
        .rename("point_x", "x")
        .rename("point_y", "y")
        .drop("note")
}
```

`DataFrame` implements `IntoR`, so return it directly from a
`#[miniextendr]` function. No explicit `.build()` or `into_sexp()` call is
needed. The handle keeps every constructor/editing chain GC-rooted until the
SEXP is handed to R.

### Streaming rows

Use `iter_to_dataframe` for a one-pass iterator. Use `SerdeRowBuilder<T>` when
rows arrive incrementally or the schema needs to be declared or allowed to
grow:

```rust
use miniextendr_api::serde::{SerdeRowBuilder, TypeSpec};

let mut builder = SerdeRowBuilder::<Row>::with_schema(
    [
        ("id", TypeSpec::Integer),
        ("note", TypeSpec::Optional(Box::new(TypeSpec::Character))),
    ],
    None,
).grow_schema();

builder.push(row)?;
let df: DataFrame = builder.finish();
```

`finish()` returns a rooted `DataFrame`, including for the empty
0-row/0-column case.

Without `grow_schema()`, the first row fixes the schema and a later row with a
field it lacks, nested or not, is an error. With it, a new top-level field is
appended as the last column and a new nested field joins its parent's columns.

### Rows and the frame they come from

An integer field accepts an R integer or a whole double in range, including
for `i8`, `i16`, `u8` and `u16`. For example, `data.frame(n = c(1, 2))`
can fill a `u8` field. A fraction or out-of-range value is an error, not a
truncation. In a multi-row frame the error names the row and column.

A field or enum tag must identify a unique column. Repeated names among
ignored columns are harmless. Nested names such as `address_city` and
`address_zip` share a prefix but identify distinct columns.

Rows own their data: a `String` field copies its cell. `dataframe_to_vec(df)`
returns the rows, `with_dataframe_rows(df, |rows| ...)` lends them to a closure,
and `dataframe_to_vec_borrowed(df)` returns them as `BorrowedRows<'_, Row>`, a
`Vec<Row>` that also keeps the frame rooted.

A `Deserialize` impl that needs a string only while it reads the row can take a
character cell or a factor label as `&str`, without a copy:

```rust
use serde::de::Error;
use serde::{Deserialize, Deserializer};

/// The dose of a code such as "A-10".
struct Dose(f64);

impl<'de> Deserialize<'de> for Dose {
    fn deserialize<D: Deserializer<'de>>(row: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        struct Cells<'a> {
            code: &'a str,
            scale: f64,
        }
        let Cells { code, scale } = Cells::deserialize(row)?;
        let (_, dose) = code
            .split_once('-')
            .ok_or_else(|| D::Error::custom("no dose"))?;
        let dose: f64 = dose.parse().map_err(D::Error::custom)?;
        Ok(Dose(dose * scale))
    }
}
```

The string is valid until the row has been read, also when a later cell of the
row runs an ALTREP callback that changes the frame. All rows are read from the
columns and factor levels the frame had when the conversion began.

### Results and enum output shapes

`result_to_dataframe` turns `&[Result<T, E>]` into a typed `DataFrameShape`:

- `ResultShape::Auto` returns a bare data frame when every row is `Ok`, and a
  `list(results = ..., error = ...)` when any row is `Err`.
- `ResultShape::Split` always returns that two-slot list.
- `ResultShape::Collated` returns one data frame with an `is_error` column and
  the union of the `T` and `E` fields.

```rust
use miniextendr_api::DataFrameShape;
use miniextendr_api::serde::{ResultShape, result_to_dataframe};

#[derive(serde::Serialize)]
struct ErrorRow {
    id: i32,
    reason: String,
}

#[miniextendr]
fn results_df(rows: Vec<Result<Row, ErrorRow>>) -> Result<DataFrameShape, String> {
    result_to_dataframe(
        &rows,
        ResultShape::Auto { empty_ok_sentinel: () }, // NULL if every row is Err
    )
    .map_err(|error| error.to_string())
}
```

Every frame inside `DataFrameShape` is a rooted `DataFrame`. The `results`
slot of a split is a `SplitResults`: `Some(frame)`, or `None(sentinel)` when
every row is an error and the caller supplied a value for that case. The shape
keeps the sentinel alive in a `Preserved` handle until `IntoR` consumes the
result. The shape is therefore safe
to hold across intervening R allocations; it is not a convert-immediately view.
`DataFrameShape` is shared with the `#[derive(DataFrameRow)]` enum split
(`rows.into_dataframe_split()`), so it lives in `miniextendr_api::dataframe`
(re-exported at the crate root and in the prelude), not in `serde`.

For streaming `Result<T, E>` rows, `dispatch_to_dataframes` incrementally fills
two serde builders and returns an owned, rooted `NamedListBuilder`. Its
`IntoR` conversion always gives `list(ok = <df>, err = <df>)`; customize
the names with `DispatchNames`. Keep the returned builder across further R
allocations and return it directly from a `#[miniextendr]` function. For enums,
`vec_to_dataframe_split` selects a per-variant list or collated frame via `SplitShape`.

## Error Handling

Deserialization can fail for various reasons:

```rust
use miniextendr_api::serde::from_r;

#[miniextendr]
pub fn safe_deserialize(sexp: SEXP) -> Result<Point, String> {
    from_r::<Point>(sexp).map_err(|e| e.to_string())
}
```

Error types include:
- `TypeMismatch` - Wrong R type for target Rust type
- `MissingField` - Required struct field not in list
- `InvalidVariant` - Unknown enum variant name
- `DuplicateNames` - A list read as a map repeats these names
- `LengthMismatch` - Wrong length for tuple/array
- `UnexpectedNa` - NA where not allowed
- `NotInteger` - A number with a fraction, or outside the range of the integer type
- `Overflow` - Numeric overflow in conversion

## Integration with R Object Systems

### With R6

```r
library(R6)

MyClass <- R6Class("MyClass",
  public = list(
    x = NULL,
    y = NULL,
    initialize = function(x, y) {
      self$x <- x
      self$y <- y
    },
    to_list = function() list(x = self$x, y = self$y)
  )
)

obj <- MyClass$new(1.0, 2.0)
point <- Point$from_r(obj$to_list())
```

### With S4

```r
setClass("S4Point", slots = c(x = "numeric", y = "numeric"))
s4obj <- new("S4Point", x = 3.0, y = 4.0)

# Extract slots as list
point <- Point$from_r(list(x = s4obj@x, y = s4obj@y))
```

### With S7

```r
library(S7)

S7Point <- new_class("S7Point",
  properties = list(x = class_double, y = class_double)
)

s7obj <- S7Point(x = 5.0, y = 6.0)
point <- Point$from_r(list(x = prop(s7obj, "x"), y = prop(s7obj, "y")))
```

### With Environments

```r
e <- new.env()
e$x <- 7.0
e$y <- 8.0

point <- Point$from_r(as.list(e))
```

## Comparison with IntoList Derive

miniextendr also provides `#[derive(IntoList)]` for simpler struct-to-list conversion. Here's how they compare:

| Feature | `IntoList` | native serde |
|---------|-----------|-----------|
| Derive macro | Yes | Needs serde derives |
| Deserialization | No (one-way) | Yes (bidirectional) |
| Enum support | No | Yes |
| Smart Vec dispatch | No | Yes |
| HashMap/BTreeMap | No | Yes |
| Option/NA | No | Yes |
| Nested structs | Yes | Yes |

Use `IntoList` for simple one-way struct-to-list conversion. Use native serde
when you need full bidirectional serialization, enum support, or smart vector
handling.

## Satellite crates: R interop for a serde-only crate

A crate that already derives `serde::{Serialize, Deserialize}` gets R interop
**without ever depending on miniextendr**. Keep your data crate (the
"satellite") miniextendr-free and do all the bridging in the R-package crate
that already links miniextendr.

```
  satellite/                    rpkg/src/rust/  (the R package crate)
  ┌────────────────────┐        ┌──────────────────────────────────┐
  │ serde only          │        │ depends on miniextendr-api        │
  │ #[derive(Serialize, │  path  │ + satellite (path dep)            │
  │   Deserialize)]     │◄───────│                                   │
  │ struct Reading {…}  │  dep   │ #[miniextendr]                    │
  │                     │        │ fn readings_df() -> DataFrame {
  │ NO miniextendr,     │        │   vec_to_dataframe(&readings())   │
  │ NO FFI, NO R        │        │ }   // the ONLY bridge code        │
  └────────────────────┘        └──────────────────────────────────┘
```

### Why split it this way

- The satellite crate stays portable: no FFI, no R, nothing from miniextendr in
  its dependency tree. It compiles and tests on its own and is reusable outside
  R entirely.
- All R-specific glue lives in one place — the package crate — and every helper
  is generic over `T: Serialize` / `T: Deserialize`, so a new type costs a few
  lines, not a conversion impl.

### Layout

The satellite is a normal path dependency, sealed as its own workspace so it
is excluded from the package's workspace:

```toml
# satellite/Cargo.toml — serde and nothing else
[package]
name = "satellite"
edition = "2024"
[workspace]                      # sealed: not a member of any outer workspace
[dependencies]
serde = { version = "1", features = ["derive"] }
```

```toml
# package crate Cargo.toml
[workspace]
exclude = ["satellite"]          # don't treat the path dep as a nested member
[dependencies]
satellite = { path = "satellite" }
```

`serde` unifies across the two crates (one `^1` resolution), so
`satellite::Reading` implements the *same* `serde::Serialize` that
miniextendr's bridge functions require — no shared-trait wiring needed.

### Troubleshooting duplicate serde versions

The bridge requires more than two traits with the same spelling: the
satellite derive and `miniextendr-api` must use the **same resolved serde crate
instance**. Cargo normally gives them one instance when both dependency
requirements are compatible with `serde = "1"`. An incompatible major, or
non-overlapping exact pins within the same major, can instead put two serde
versions in the package graph. Traits from those versions have different crate
identities and are not interchangeable.

The resulting compiler error is usually an E0277 at a bridge call, for example
that `satellite::Reading: serde::Serialize` is not satisfied even though
`Reading` visibly derives `Serialize`. Inspect duplicate versions and their
reverse dependency paths from the R-package crate:

```bash
cargo tree -d
cargo tree -i serde@<version-reported-by-cargo-tree>
```

Fix the dependency graph rather than adding another derive or a conversion
shim:

- Prefer compatible requirements such as `serde = { version = "1", features =
  ["derive"] }` in the satellite.
- Remove unnecessary exact pins and update the lockfile so Cargo can select one
  version satisfying both crates.
- If the satellite must use an incompatible serde major, expose a feature that
  selects serde 1 for this integration or define a package-owned data adapter
  whose fields use serde-1-compatible types, then convert explicitly between
  the adapter and the satellite value. A derive against one serde dependency
  does not satisfy the trait from a different serde crate.

### The bridge (the only miniextendr-aware code)

```rust
use miniextendr_api::{miniextendr, SEXP};
use miniextendr_api::dataframe::DataFrame;
use miniextendr_api::serde::{AsSerialize, from_r, vec_to_dataframe};

// Vec<struct> → columnar data.frame (nested structs flatten, Option → NA).
#[miniextendr]
fn readings_df() -> Result<DataFrame, String> {
    vec_to_dataframe(&satellite::sample_readings()).map_err(|e| e.to_string())
}

// struct → R list (row-oriented).
#[miniextendr]
fn readings_list() -> AsSerialize<Vec<satellite::Reading>> {
    AsSerialize(satellite::sample_readings())
}

// R → Rust → R: deserialize an R list into the satellite type, round-trip back.
#[miniextendr]
fn echo_reading(x: SEXP) -> Result<AsSerialize<satellite::Reading>, String> {
    Ok(AsSerialize(from_r::<satellite::Reading>(x).map_err(|e| e.to_string())?))
}
```

### What you get for free (data interchange)

| Capability | Bridge entry point |
|---|---|
| `struct` ↔ named R `list` | `AsSerialize` / `AsDeserialize` or `from_r` |
| `Vec<struct>` → columnar `data.frame` | `vec_to_dataframe` |
| nested struct → flattened columns | `vec_to_dataframe` (`site_lat`, `site_lon`) |
| Missing `note: Option<String>` in a reading | `NA_character_` in a character column, `NULL` in a row list, `null` in JSON |
| `Vec<struct>` → one JSON string and back | `AsJson` / `FromJson` (feature `serde_json`) |
| rows with a fixed schema of atomic columns → `data.frame` in parallel | `par_iter_to_dataframe` (feature `rayon`) |
| `enum` → per-variant frames or one tagged frame | `vec_to_dataframe_split` with `SplitShape` |
| externally tagged per-variant frames → `Vec<enum>` | `dataframe_to_vec_split` (grouped order) |
| `Result<T, E>` → success and error frames or one frame with `is_error` | `result_to_dataframe` with `ResultShape` |
| `list(results = ..., error = ...)` → `Vec<Result<T, E>>` | `dataframe_to_results_split` (successes first) |
| nested `enum` field → `<field>_variant` tag + `<field>_<sub>` columns | `vec_to_dataframe_flatten_enums`, `…_with_tags` (custom tag name) |
| `BTreeMap` / `HashMap` → `data.frame` with a leading key column | `map_to_dataframe`, `hashmap_to_dataframe` |
| `data.frame` → `Vec<struct>` | `dataframe_to_vec` / `SerdeRows` (`dataframe_to_vec_with_struct_fields` for the #1320 tag-collision opt-out) |
| collated / flattened enum `data.frame` → `Vec<enum>` (collated and flattened shapes) | `dataframe_to_vec_collated` (top-level), `dataframe_to_vec` / `dataframe_to_vec_with_enum_tags` (nested fields) |

The [package bridge](../rpkg/src/rust/satellite_bridge.rs) and its
[R tests](../rpkg/tests/testthat/test-satellite-bridge.R) show how these
conversions compose. For example, `satellite_reading_results` takes an R
data frame, calls `SerdeRows::<satellite::Reading>::from_dataframe` and
keeps the original reading in either `Ok` or `Err` according to its `ok`
field. `Auto` returns a bare frame when all readings succeed. `Split`
always gives a list with `results` and `error`, using `()` (R `NULL`) as
this example's sentinel when all readings fail. `Collated` preserves the
input order and marks failed readings in `is_error`.

The package's `satellite` feature enables native Serde. Enable `serde_json`
to send a batch of readings as `AsJson<Vec<satellite::Reading>>` and read
the same string with `FromJson<Vec<satellite::Reading>>`. Enable `rayon`
for `par_iter_to_dataframe`. Its workers fill Rust buffers and the R
thread assembles the data frame.

The **collated and flattened** enum shapes are bidirectional: nested enum
fields written by `vec_to_dataframe_flatten_enums` read back via plain
`dataframe_to_vec` (default `<field>_variant` tag), and a top-level
`SplitShape::Collated { column }` frame reads back via
`dataframe_to_vec_collated(sexp, column)`. When the writer used custom
tag-column names (`vec_to_dataframe_flatten_enums_with_tags(rows, fields,
&[(field, tag)])`), pass the **same** mapping to
`dataframe_to_vec_with_enum_tags(sexp, &[(field, tag)])` so the reader finds
each field's tag column. Unknown variant strings and missing tag columns
surface a clear `RSerdeError`.

`dataframe_to_vec` also reads a flattened, internally tagged enum field.
For example, a required `action` field whose enum uses `#[serde(tag = "kind")]` has
`action_kind` for the variant and `action_file` for its `file` payload.
For `Option<Action>`, pass `&[("action", "action_kind")]` to
`dataframe_to_vec_with_enum_tags` so an NA tag reads as `None`.

### Reading grouped frames

Use `dataframe_to_vec_split` with the same `SplitShape` as the writer.
For a named list, the reader takes each variant name from the list and reads
the frames in list order. It preserves row order within each frame, including
the row count of zero-column unit variants. With `PerVariantListWithTag`,
each row's tag must agree with the partition name.

When every row has the same variant, the writer returns a bare frame.
A tagged frame carries its own name. For an untagged frame, pass the
variant's Serde spelling, including any rename, as the third argument.

```rust
// A list of frames, or a single frame with a "kind" column.
let shape = SplitShape::PerVariantListWithTag { column: "kind".into() };
let events: Vec<Event> = dataframe_to_vec_split(input, shape, None)?;

// A single untagged frame containing only the variant renamed "click".
let clicks: Vec<Event> =
    dataframe_to_vec_split(input, SplitShape::PerVariantList, Some("click"))?;
```

For `list(results = ..., error = ...)`, use the writer's empty-success
sentinel, for example `()` for R's `NULL`. Choose a sentinel distinguishable
from a populated success frame. The reader returns all successes followed
by all errors, even if the R list has been reordered. For a bare all-success
frame from `ResultShape::Auto`, use `dataframe_to_vec` directly.

```rust
let rows: Vec<Result<Reading, Problem>> = dataframe_to_results_split(input, ())?;
```

The grouped writers discard the original interleaving. For example,
`Click, Reset, Click` and `Click, Click, Reset` can produce identical
frames with identical tags. Use `SplitShape::Collated` to preserve input
order. When several rows fail to deserialize, the grouped readers report
their partitions and one-based row numbers together.

### Reader caveat: the `_variant` tag-column collision (#1320)

The reader has no type information when it meets an `Option<T>` field with no
bare column — it cannot tell `Option<NestedStruct>` from `Option<Enum>`. To
read `Option<Enum>` `None` rows back, it probes the would-be variant-tag
column — `<field>_variant` by default, or the configured
`dataframe_to_vec_with_enum_tags` override — and an NA character/factor cell
there means `None`. The `_variant` suffix (or whatever tag name the reader is
configured with) is therefore effectively **reserved** under
`Option<nested struct>` fields.

**Silent loss** occurs when all of these hold:

1. the field is `Option<NestedStruct>` (flattened columns, no bare column);
2. the nested struct has a sub-field whose flattened column name equals the
   would-be tag column (a sub-field literally named `variant` under the
   default, e.g. `meta.variant` → `meta_variant`);
3. that column is character or factor, and NA at the row.

The whole struct then reads back as `None` — the other sub-fields'
values on that row are dropped without an error. Fixes:

| Approach | How | Trade-off |
|---|---|---|
| Struct opt-out (**preferred**) | `dataframe_to_vec_with_struct_fields(sexp, &["meta"])` | The heuristic never fires for `meta`; it is always read as a struct. An actual `None` struct row errors (non-`Option` sub-field) or reads as all-`None` `Some` — the writer emits no presence signal to recover it. |
| Rename the colliding sub-field | `#[serde(rename = "kind")] variant: Option<String>` on the inner struct field | Changes the emitted column name (`meta_kind`) on both write and read. |
| Per-field tag override | `dataframe_to_vec_with_enum_tags(sexp, &[("meta", "<unused column>")])` | Points the tag probe at a non-existent column so it never fires — works today, but expresses the intent poorly; prefer the opt-out. |

`Option<Enum>` fields are unaffected by the opt-out unless listed: fields not
named in `dataframe_to_vec_with_struct_fields` keep the tag heuristic, so
`None` enum rows still round-trip.

### What serde alone cannot give you

The serde bridge moves **values**. Anything about R-object **identity or
behaviour** needs miniextendr-native code in the package crate (a
`#[derive(...)]` or `#[miniextendr] impl` on a type the package crate owns) —
it cannot come from a serde-only satellite:

- **Live mutable handles** (`ExternalPtr`): returning a Rust object R holds and
  mutates in place, rather than a copy of its data.
- **R class systems** (R6 / S3 / S4 / S7) and **methods** callable on the type.
- **ALTREP** vectors, **custom connections**, Rust errors surfaced as **R
  conditions**, and **`...` (dots)** handling.

### A live reading with value snapshots

A package can offer both views of the same satellite type. Put a newtype
in the package crate so it can derive `ExternalPtr`. The original
`satellite::Reading` keeps its ordinary Serde derives. Here the constructor
accepts the same named R list that the snapshot returns.

```rust
use miniextendr_api::{ExternalPtr, miniextendr};
use miniextendr_api::serde::{AsDeserialize, AsSerialize};

#[derive(ExternalPtr)]
pub struct LiveReading(satellite::Reading);

#[miniextendr]
pub fn reading_new(row: AsDeserialize<satellite::Reading>) -> ExternalPtr<LiveReading> {
    ExternalPtr::new(LiveReading(row.0))
}

#[miniextendr]
pub fn reading_set_value(handle: &mut LiveReading, value: f64) {
    handle.0.value = value;
}

#[miniextendr]
pub fn reading_snapshot(handle: &LiveReading) -> AsSerialize<satellite::Reading> {
    AsSerialize(handle.0.clone())
}
```

The wrapper checks each borrow for the duration of the call. Assigning
the handle to a second R name shares the live object. The snapshot owns
a copy of the reading, so you can save the list and later pass it to
`reading_new` to start an independent object.

```r
handle <- reading_new(list(sensor = "temp", value = 21.5, ok = TRUE, note = NULL))
alias <- handle
before <- reading_snapshot(handle)
reading_set_value(alias, 22)
restored <- reading_new(before)
stopifnot(reading_snapshot(handle)$value == 22,
          reading_snapshot(restored)$value == 21.5)
```

### Generating the same conversions for several types

Each R entry point needs a concrete signature and a name. The package-local
`miniextendr_serde_bridge!` in [satellite_bridge.rs](../rpkg/src/rust/satellite_bridge.rs)
generates three `#[miniextendr]` functions per invocation. Use it as a
template in your package when several types share this pattern.

```rust
miniextendr_serde_bridge! {
    satellite::Reading => {
        rows: satellite::sample_readings,
        df: satellite_readings_df,
        list: satellite_readings_list,
        from_r: satellite_echo_reading,
    }
}
```

`rows` names a function returning `Vec<satellite::Reading>`. The `df`
and `list` functions each call it once to produce a data frame or a list
of rows. `from_r` takes one R list, deserializes it with `from_r` and
returns the row through `AsSerialize`. A decoding error is returned as
`Err(String)`, just as in the hand-written example above. Add a `///`
comment before each conversion for its R help page. The second invocation
uses `satellite::Station` with `list(noexport)` and `from_r(noexport)` to
keep those two functions internal.

The frame conversion returns a rooted `DataFrame`. For [#1067](https://github.com/A2-ai/miniextendr/issues/1067)
we tested `rows.try_into()` with the satellite readings. A pair of
`TryFrom<&[T]>` and `TryFrom<Vec<T>>` implementations for `DataFrame`
compiled in the API crate with `T: Serialize`. In the package crate both
hit Rust’s orphan rule (E0117). A blanket `TryFrom<T>` in the API crate
conflicted with the standard library’s conversion from `Into` (E0119).

The helper uses `vec_to_dataframe(&rows)` directly. This accepts a slice,
and `SerdeRows(rows).into_dataframe()` already accepts an owned vector
with `IntoDataFrame` in scope. Adding `TryFrom` would leave the same
three named functions to generate.
