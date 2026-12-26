# Type Coercion in miniextendr

This document describes the `Coerce<R>` trait system for converting Rust types to R's native scalar types.

## R's Native Scalar Types

R has a fixed set of native scalar types that can appear in vectors:

| R Type | Rust Type | SEXPTYPE |
|--------|-----------|----------|
| integer | `i32` | `INTSXP` |
| numeric/double | `f64` | `REALSXP` |
| logical | `RLogical` | `LGLSXP` |
| raw | `u8` | `RAWSXP` |
| complex | `Rcomplex` | `CPLXSXP` |

Note: `RLogical` is a newtype over `i32` that safely represents R's logical values (TRUE/FALSE/NA). The coercion traits also work with `Rboolean` (an enum for the TRUE/FALSE case without NA).

`RNativeType::SEXP_TYPE` identifies the R vector type. For a transparent
newtype, `#[derive(RNativeType)]` forwards the field's physical `Storage`.
`from_storage` and `into_storage` wrap and unwrap copied slots, including
missing sentinels. They do not coerce between R types.

## Core Traits

### `Coerce<R>` - Infallible Coercion

For conversions that always succeed (identity, widening):

```rust
pub trait Coerce<R> {
    fn coerce(self) -> R;
}
```

**Scalar implementations:**

| From | To | Notes |
|------|----|-------|
| `i32` | `i32` | Identity |
| `f64` | `f64` | Identity |
| `Rboolean` | `Rboolean` | Identity |
| `u8` | `u8` | Identity |
| `Rcomplex` | `Rcomplex` | Identity |
| `i8`, `i16`, `u8`, `u16` | `i32` | Widening to R integer |
| `f32`, `i8`..`u32` | `f64` | Widening to R real |
| `u8` | `u16`, `i16`, `u32` | Widening |
| `i8` | `i16` | Widening |
| `u16` | `u32` | Widening |
| `i32` | `i64`, `i128`, `isize` | Widening |
| `u8` | `i64`, `isize`, `u64`, `usize`, `f32` | Widening |
| `i32` | `f32` | Lossy (f32 has 24-bit mantissa) |
| `f64` | `f32` | Lossy narrowing |
| `bool` | `Rboolean` | `true` → `TRUE`, `false` → `FALSE` |
| `bool` | `i32` | `true` → `1`, `false` → `0` |
| `bool` | `f64` | `true` → `1.0`, `false` → `0.0` |
| `Rboolean` | `i32` | Direct cast |
| `Option<f64>` | `f64` | `None` → `NA_real_` |
| `Option<i32>` | `i32` | `None` → `NA_integer_` |
| `Option<bool>` | `i32` | `None` → `NA_LOGICAL` |
| `Option<Rboolean>` | `i32` | `None` → `NA_LOGICAL` |

**Slice/Vec implementations (element-wise):**

| From | To | Notes |
|------|----|-------|
| `&[T]` | `Vec<R>` | Where `T: Copy + Coerce<R>` |
| `Vec<T>` | `Vec<R>` | Where `T: Coerce<R>` |
| `(A, B, ...)` | `(RA, RB, ...)` | Field by field, 1–12 fields, where each `A: Coerce<RA>` |

```rust
let slice: &[i8] = &[1, 2, 3];
let vec: Vec<i32> = slice.coerce();  // [1, 2, 3]

let v: Vec<i16> = vec![10, 20, 30];
let result: Vec<f64> = v.coerce();   // [10.0, 20.0, 30.0]
```

### `TryCoerce<R>` - Fallible Coercion

For conversions that may fail (narrowing, overflow, precision loss):

```rust
pub trait TryCoerce<R> {
    type Error;
    fn try_coerce(self) -> Result<R, Self::Error>;
}

pub enum CoerceError {
    Overflow,       // Value out of range
    PrecisionLoss,  // Would lose significant digits
    NaN,            // NaN cannot be converted to integer
    Zero,           // Zero is not allowed (for NonZero* types)
}
```

**Built-in implementations:**

| From | To | Failure Condition |
|------|----|-------------------|
| `u32`, `u64`, `i64`, `usize`, `isize` | `i32` | Value outside R's integer range `(i32::MIN, i32::MAX]`: `i32::MIN` is `NA_integer_` |
| `f64`, `f32` | `i32` | NaN, out of R's integer range (as above), or has fractional part |
| `i64`, `u64`, `isize`, `usize` | `f64` | Value outside ±2^53 (precision loss) |
| All integers except `u8` | `u8` | Value outside 0..255 |
| `i8`, `i16`, `i32`, `i64`, `u32`, `u64`, `usize`, `isize` | `u16` | Value outside 0..65535 |
| `i32`, `i64`, `u16`, `u32`, `u64`, `usize`, `isize` | `i16` | Value outside `i16` range |
| `i16`, `i32`, `i64`, `u8`, `u16`, `u32`, `u64`, `usize`, `isize` | `i8` | Value outside `i8` range |
| `f64` | `u16`, `i16`, `i8` | NaN, out of range, or has fractional part |
| `f64` | `u32`, `i64`, `u64`, `i128`, `u128`, `isize`, `usize` | NaN, out of range, or has fractional part |
| `i32` | `u32`, `u64`, `u128`, `usize` | Negative value |
| `i32`, `Rboolean`, `RLogical` | `bool` | NA or invalid value (`LogicalCoerceError`) |

**NonZero conversions** (error: `CoerceError::Zero` or `CoerceError::Overflow`):

| From | To | Failure Condition |
|------|----|-------------------|
| Same base type | `NonZero{I8,I16,...,Usize}` | Value is zero |
| `i32` | `NonZeroI64`, `NonZeroIsize` | Value is zero |
| `i32` | `NonZeroU32`, `NonZeroU64`, `NonZeroUsize` | Negative or zero |
| `i32` | `NonZeroI8`, `NonZeroI16` | Out of range or zero |
| `i32` | `NonZeroU8`, `NonZeroU16` | Out of range or zero |

**Blanket impl:** `Coerce<R>` automatically implements `TryCoerce<R>` with `Error = Infallible`.

**Slice coercion:** Slices/Vecs get `TryCoerce` automatically via the blanket impl when elements have `Coerce`. For fallible element-wise coercion, use manual iteration:

```rust
// R integer slice → Rust u16 vec (common use case)
let r_ints: &[i32] = &[1, 100, 1000];
let result: Result<Vec<u16>, _> = r_ints
    .iter()
    .copied()
    .map(TryCoerce::try_coerce)
    .collect();
assert_eq!(result, Ok(vec![1u16, 100, 1000]));

// Failure case - negative values can't become u16
let bad: &[i32] = &[1, -5, 1000];
let result: Result<Vec<u16>, _> = bad
    .iter()
    .copied()
    .map(TryCoerce::try_coerce)
    .collect();
// Err(CoerceError::Overflow) - fails on -5
```

## Trait Bounds

Use `Coerce<R>` directly in `where` clauses:

```rust
fn process_as_integer<T: Coerce<i32>>(value: T) -> i32 {
    value.coerce()
}

// Works with any type that can infallibly coerce to i32
process_as_integer(42i8);   // i8 → i32
process_as_integer(true);   // bool → i32
process_as_integer(100u16); // u16 → i32
```

## Usage with `#[miniextendr]`

### The `coerce` Attribute (Recommended)

Use `#[miniextendr(coerce)]` to accept additional R storage types for `i32`,
`f64` and `bool`. Other numeric widths already use checked conversions:

```rust
// Scalar coercion: R integer (i32) → u16
#[miniextendr(coerce)]
fn process_u16(x: u16) -> i32 {
    x as i32
}

// Vec coercion: R integer vector (&[i32]) → Vec<u16>
#[miniextendr(coerce)]
fn sum_u16_vec(x: Vec<u16>) -> i32 {
    x.iter().map(|&v| v as i32).sum()
}

// Float narrowing: R double (f64) → f32
#[miniextendr(coerce)]
fn process_f32(x: f32) -> f64 {
    x as f64
}
```

**Supported coercions:**

| Parameter Type | R Type | Coercion |
|----------------|--------|----------|
| `u16`, `i16`, `i8` | integer | `TryCoerce` (overflow → panic) |
| `u32`, `u64`, `i64` | integer | `TryCoerce` (overflow → panic) |
| `f32` | numeric | `Coerce` (may lose precision) |
| `Vec<u16>`, `Vec<i16>`, etc. | integer vector | element-wise `TryCoerce` |
| `Vec<f32>` | numeric vector | element-wise `Coerce` |
| `i32` / `Vec<i32>` | integer, whole-number double, logical, raw | `3` reads as `3L`; `3.5` is an error |
| `f64` / `Vec<f64>` | double, integer, logical, raw | lossless widening |
| `bool` / `Vec<bool>` | logical, integer `0` / `1` | other integers are errors |
| `Option<T>` (or `Nullable<T>`) of the scalars above | `NULL` or `T`'s inputs | `NULL` and `NA` read `None` |
| `Vec<Option<T>>` of the above | `Vec<T>`'s inputs | each `NA` element reads `None` |
| `RVector<T>` for `i32`, `f64`, `bool` | `Vec<T>`'s inputs | convert only the requested elements |
| `RVector<Option<T>>` for those three types | `Vec<T>`'s inputs | each `NA` reads `None` on access |
| `Missing<T>` of any form above | nothing, or the inner form's inputs | an absent argument reads `Missing::Absent` |

Use [coercion on access](TYPE_CONVERSIONS.md#coercion-on-access) when you need
only part of the input. `Vec<T>` checks every element before the function runs;
`RVector<T>` can report a bad element later, including after returning it to R.
`no_na` still checks the entire input for missing values up front.

The non-native numeric types (`u16`, `i64`, `f32`, ...) already read every
numeric source without the attribute, so `coerce` keeps their conversion, in
their `Option<T>` and `Vec<Option<T>>` forms too. `i128` and `u128` read
integers, whole doubles and decimal text, and no logical or raw input;
`coerce` on the function doesn't widen them.
[`CONVERSION_MATRIX.md`](CONVERSION_MATRIX.md) ("Coerce Mode") has the NA rules.

`no_na` on a coerced parameter refuses an `NA` before the coerced conversion
runs, in the C wrapper as well as in the R guard, so a `.Call()` that skips the
R wrapper cannot pass an `NA` that an `Option<T>` form would read as `None`.

**Example in R:**

```r
# Works - value fits in u16
process_u16(100L)  # Returns 100

# Errors - value doesn't fit in u16
process_u16(-1L)   # Error: coercion to u16 failed: Overflow
process_u16(70000L)  # Error: coercion to u16 failed: Overflow

# Vec coercion
sum_u16_vec(c(1L, 2L, 3L))  # Returns 6
sum_u16_vec(c(1L, -1L, 3L)) # Error: coercion to Vec<u16> failed: Overflow
```

**Combining with other attributes:**

```rust
#[miniextendr(coerce, invisible)]
fn process_silently(x: u16) -> i32 {
    x as i32  // Returns invisibly
}
```

### Marker or explicit source type?

Use `Lax<i32>` on a `#[miniextendr]` parameter to accept a whole-valued
double such as `2` alongside an R integer such as `2L`. It selects the same
reader as `#[miniextendr(coerce)] x: i32`, even when the function uses
`no_coerce`. The reader still checks that the value fits. Some types,
including `u16`, already read numeric inputs by default.

Use `Strict<i64>` to limit an input to integers and whole-valued doubles,
or to check that a returned value fits an R integer. The
[parameter and return rules](MINIEXTENDR_ATTRIBUTE.md#choosing-one-input-or-return)
also cover optional and omitted values and method syntax.

For manual conversion or an explicit source type, `Coerced<T, R>` reads
the R-native type `R` and converts it to `T`. For instance,
`Coerced<i32, bool>` reads one R logical value. `Coerce<R>` and
`TryCoerce<R>` remain the traits for converting Rust values. Neither
signature marker supplies a runtime conversion for use inside a vector.

### Per-Parameter Coercion with `#[miniextendr(coerce)]`

For selective coercion, add `#[miniextendr(coerce)]` to individual parameters:

```rust
// Only coerce the first parameter
#[miniextendr]
fn process_mixed(#[miniextendr(coerce)] x: u16, y: i32) -> i32 {
    x as i32 + y  // x is coerced from R integer, y is used directly
}

// Coerce multiple specific parameters
#[miniextendr]
fn process_both(#[miniextendr(coerce)] x: u16, #[miniextendr(coerce)] y: i16, z: i32) -> i32 {
    x as i32 + y as i32 + z  // x and y coerced, z is direct R integer
}

// Coerce Vec parameter
#[miniextendr]
fn sum_u16(#[miniextendr(coerce)] values: Vec<u16>, offset: i32) -> i32 {
    values.iter().map(|&v| v as i32).sum::<i32>() + offset
}

// Coerce an optional parameter: NULL and NA read None, 1L reads Some(1.0)
#[miniextendr]
fn scaled(#[miniextendr(coerce)] factor: Option<f64>, x: f64) -> f64 {
    x * factor.unwrap_or(1.0)
}
```

A per-parameter `coerce` on a type it cannot widen (`String`,
`Option<Vec<i32>>`, `Missing<String>`, a borrowed slice such as `&[i32]`) is a
compile error:
the option names the parameter, so doing nothing would hide a mistake. A
function-wide `#[miniextendr(coerce)]` or the `coerce-default` feature leaves
such parameters with their ordinary conversion.

On a custom reference (`&T` / `&mut T`, or an `Option` or `Nullable` of
either) the parameter's `coerce` reads the argument through the reference's own
`TryFromSexp` instead of borrowing an external value. That converter may still
require exact storage. A function-wide `coerce` never does this. See
[EXTERNALPTR.md](EXTERNALPTR.md#arguments).

**Example in R:**

```r
# x is coerced to u16, y is used as-is
process_mixed(100L, 5L)  # Returns 105

# Overflow only affects coerced parameter
process_mixed(-1L, 5L)   # Error: coercion to u16 failed
```

This is useful when you have a mix of R-native types and types that need coercion.

### Manual Coercion (Alternative)

For more control, accept R native types and coerce manually:

```rust
#[miniextendr]
fn widen_to_real(x: i32) -> f64 {
    x.coerce()  // i32 → f64, always succeeds
}

#[miniextendr]
fn try_narrow(x: f64) -> i32 {
    match TryCoerce::<i32>::try_coerce(x) {
        Ok(v) => v,
        Err(_) => i32::MIN,  // Return NA on failure
    }
}
```

**Helper functions with generic bounds:**

```rust
fn internal_helper<T: Coerce<i32>>(x: T) -> i32 {
    x.coerce()
}

#[miniextendr]
fn from_i8(x: i8) -> i32 {
    internal_helper(x)  // Concrete type at call site
}
```

### What Doesn't Work

**Generic `#[miniextendr]` functions:**

```rust
// THIS DOES NOT COMPILE
#[miniextendr]
fn generic_coerce<T: Coerce<i32>>(x: T) -> i32 {
    x.coerce()
}
```

**Why:** The macro generates `TryFromSexp::try_from_sexp(arg)` which requires knowing the concrete type `T` at compile time. A trait bound alone doesn't tell the macro what R type to expect.

## No Automatic R-Side Coercion

miniextendr does **NOT** automatically insert `as.integer()`, `as.numeric()`, etc. in generated R wrappers.

### Why Not?

**R has no scalars - everything is a vector (length-1 slice).**

Consider a function that modifies data in place:

```rust
#[miniextendr]
fn double_first(x: &mut [i32]) {
    x[0] *= 2;
}
```

```r
# Without coercion - works correctly
x <- c(1L, 2L, 3L)
double_first(x)
x[1]  # 2L - modified in place ✓

# With automatic coercion - BROKEN
x <- c(1.0, 2.0, 3.0)  # numeric, not integer
double_first(x)  # If wrapper did as.integer(x), it would create a COPY
x[1]  # Still 1.0 - user's data unchanged! ✗
```

Automatic coercion creates copies, silently breaking "modify in place" semantics.

### The Correct Approach

1. **Type mismatch = error** - Let users see the error and decide how to handle it
2. **Explicit coercion in R** - Users call `as.integer(x)` when they understand the copy implications
3. **Rust-side Coerce** - Use the trait for internal conversions and return values

```r
# User handles coercion explicitly
x <- c(1.0, 2.0, 3.0)
x_int <- as.integer(x)  # User knows this is a copy
double_first(x_int)
x_int[1]  # 2L - the copy was modified
```

## Newtype Wrappers with `#[derive(RNativeType)]`

For newtype wrappers around R native types, use the `RNativeType` derive macro.

### Supported Struct Forms

Both tuple structs and single-field named structs are supported:

```rust
use miniextendr_api::RNativeType;

// Tuple struct (most common)
#[repr(transparent)]
#[derive(Clone, Copy, RNativeType)]
struct UserId(i32);

#[repr(transparent)]
#[derive(Clone, Copy, RNativeType)]
struct Score(f64);

// Named single-field struct
#[repr(transparent)]
#[derive(Clone, Copy, RNativeType)]
struct Temperature { celsius: f64 }
```

### Returning owned containers

`RNativeType` describes native storage and enables borrowed slices. Derive
`IntoR` as well to return owned values and containers:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{IntoR, RNativeType, miniextendr};

#[repr(transparent)]
#[derive(Clone, Copy, RNativeType, IntoR)]
pub struct UserId(i32);

#[miniextendr]
pub fn ids() -> Vec<UserId> {
    vec![UserId(1), UserId(2)]
}
// R: c(1L, 2L)
```

This composition enables `UserId`, `Vec<UserId>`, `Box<[UserId]>`,
`Option<Vec<UserId>>`, `Vec<Vec<UserId>>`, `Vec<Box<[UserId]>>`, and
`Vec<[UserId; N]>`. The inner type determines the R vector type. Deriving only
`RNativeType` still supports `&[UserId]`, `[UserId; N]`, and borrowed slice rows.

`IntoR` owns the scalar and vector conversion implementations. Do not combine
it with a derive that already selects another output representation, such as
`ExternalPtr` or `MatchArg`. `RNativeType` deliberately does not emit a competing
`IntoRVecElement` implementation.

### Using with Coerce

The derive forwards the inner type's `SEXP_TYPE` and `dataptr_mut`. The newtype can then participate in coercion as a target type:

```rust
impl Coerce<UserId> for i32 {
    fn coerce(self) -> UserId {
        UserId(self)
    }
}

let id: UserId = 42.coerce();
```

### Requirements

- Must be a newtype struct (exactly one field, tuple or named)
- The inner type must implement `RNativeType` (`i32`, `f64`, `RLogical`, `u8`, `Rcomplex`, or another derived type)
- Should also derive `Copy` (required by `RNativeType: Copy`)

## Implementing Coerce for Custom Types

```rust
use miniextendr_api::{Coerce, TryCoerce, CoerceError, RNativeType};

// Infallible coercion
impl Coerce<i32> for MyType {
    fn coerce(self) -> i32 {
        self.value as i32
    }
}

// Fallible coercion
impl TryCoerce<i32> for MyOtherType {
    type Error = CoerceError;

    fn try_coerce(self) -> Result<i32, CoerceError> {
        if self.value > i32::MAX as i64 {
            Err(CoerceError::Overflow)
        } else {
            Ok(self.value as i32)
        }
    }
}
```

## Comparison with R's Coercion

miniextendr's `TryCoerce` is **stricter** than R's `coerceVector()`. This is intentional - Rust-idiomatic explicit failure over silent data loss.

| Conversion | R Behavior | miniextendr Behavior |
|------------|------------|----------------------|
| `42.7` → integer | Truncates to `42` | `Err(PrecisionLoss)` |
| `1e20` → integer | `NA` with warning | `Err(Overflow)` |
| `NaN` → integer | `NA` | `Err(NaN)` |
| `300` → raw | `0` with warning | `Err(Overflow)` |
| `-5` → raw | `0` with warning | `Err(Overflow)` |
| `NA` → raw | `0` with warning | `Err(Overflow)` |

**R source reference** (`src/main/coerce.c`):

```c
// IntegerFromReal - just truncates, no fractional check
int IntegerFromReal(double x, int *warn) {
    if (ISNAN(x)) return NA_INTEGER;
    if (x >= INT_MAX+1. || x <= INT_MIN) {
        *warn |= WARN_INT_NA;
        return NA_INTEGER;
    }
    return (int) x;  // Truncates!
}

// coerceToRaw - out of range becomes 0
if (tmp == NA_INTEGER || tmp < 0 || tmp > 255) {
    tmp = 0;
    warn |= WARN_RAW;
}
```

**To match R's truncation behavior**, use `as` cast after bounds check:

```rust
fn r_style_to_int(x: f64) -> i32 {
    if x.is_nan() { return i32::MIN; }  // NA
    if x >= (i32::MAX as f64 + 1.0) || x <= i32::MIN as f64 {
        return i32::MIN;  // NA
    }
    x as i32  // Truncates like R
}
```

## Summary

| Use Case | Solution |
|----------|----------|
| Convert Rust types internally | `Coerce<R>` / `TryCoerce<R>` |
| Generic helper functions | Trait bounds (`Coerce<i32>`, `Coerce<f64>`, etc.) |
| R → Rust at boundary | Explicit types, no auto-coercion |
| Rust → R return values | `Coerce<R>` works fine |
| R `i32` slice → Rust `u16` vec | `slice.iter().copied().map(TryCoerce::try_coerce).collect()` |
| Mutable slice parameters | **Never auto-coerce** - breaks semantics |
| Match R's truncation | Use `as` cast after bounds check |

The `Coerce<R>` trait system provides type-safe conversions within Rust while respecting R's copy-on-coerce semantics at the language boundary.

## Feature Module Coercion Policies

Each optional feature module has its own coercion behavior. This section documents how R values are converted to feature-specific types.

### Float-Centric Types

#### `ordered-float` Feature

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `OrderedFloat<f64>` | R numeric (`REALSXP`) | Direct conversion via `TryFromSexp` for `f64` |
| `OrderedFloat<f32>` | R numeric (`REALSXP`) | Converts f64 → f32 (may lose precision) |
| `Vec<OrderedFloat<T>>` | R numeric vector | Element-wise conversion |

**Integer input behavior:** R integers are coerced by R's standard rules when passed to a function expecting numeric. The `Coerce` trait provides `i32 → OrderedFloat<f64>` (infallible widening) and `i32 → OrderedFloat<f32>` as `TryCoerce` (may fail for large values due to f32 precision limits).

**Precision loss:** f64 → f32 narrowing uses `TryCoerce` with `PrecisionLoss` error when round-trip fails.

#### `rust-decimal` Feature

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `Decimal` | R numeric (`REALSXP`) or character (`STRSXP`) | Numeric: fast but may lose precision. String: exact parsing. |
| `Option<Decimal>` | Same + NA | `NA` → `None` |
| `Vec<Decimal>` | Numeric/character vector | Element-wise, NA values error |

**Integer input behavior:** R integers are coerced to numeric by R before reaching Rust. The `Decimal::from_f64_retain()` is used, which may not exactly represent all float values.

**Recommended for precision:** Use character input for exact decimal values:
```r
# Exact decimal from string
precise <- rust_decimal_from_str("123.456789012345")

# May have floating-point artifacts
approx <- rust_decimal_from_numeric(123.456789012345)
```

### String-Based Types

#### `i128` and `u128` (no feature)

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `i128` | R character (`STRSXP`), integer or double | Text: decimal digits with an optional sign. Numbers: whole and in range |
| `u128` | Same | Same, but rejects negative values |
| `Option<i128>` | Same + NA | `NA` → `None` |
| `Vec<i128>` | Same, as a vector | Element-wise, NA values error |

They return to R as decimal text. A double above 2^53 is read as the integer
it holds, which may already be rounded, so use text for such values.

#### `num-bigint` Feature

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `BigInt` | R character (`STRSXP`) | Decimal digits with an optional sign |
| `BigUint` | R character (`STRSXP`) | Same, but rejects negative values |
| `Vec<BigInt>` | Character vector | Element-wise, NA values error |

**Why string-only:** R's numeric types cannot represent arbitrary-precision integers without loss. Even `i32` input would lose information for values outside `[-2^31, 2^31)`.

**Usage:**
```r
# Correct - string input preserves full precision
big <- bigint_from_str("123456789012345678901234567890")
```

#### `num-rational` Feature

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `Ratio<i32>`, `Ratio<i64>` | R character (`STRSXP`), integer or double | Text: `"p/q"` or `"p"`, reduced. Numbers: whole ones, as `p/1` |
| `BigRational` | Same | Same, without a range; needs `num-bigint` too |
| `Option<Ratio<T>>` | Same + NA | `NA` → `None` |
| `Vec<Ratio<T>>` | Same, as a vector | Element-wise, NA values error |

A fractional double is an error that names the text form, not a guess at the
nearest fraction.

#### `uuid` Feature

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `Uuid` | R character (`STRSXP`) | Parses standard UUID formats |
| `Option<Uuid>` | Same + NA | `NA` → `None` |

**Accepted formats:**
- Hyphenated: `550e8400-e29b-41d4-a716-446655440000`
- Simple: `550e8400e29b41d4a716446655440000`
- URN: `urn:uuid:550e8400-e29b-41d4-a716-446655440000`
- Braced: `{550e8400-e29b-41d4-a716-446655440000}`

### Container Types with `Coerced<T, R>`

The prelude exports `Coerced<T, R>`. The second parameter selects the
source reader. Its value is then converted to `T` with `TryCoerce`.

| Parameter | R input | Rust value |
|---|---|---|
| `Coerced<i32, bool>` | `TRUE` | `1_i32` |
| `Coerced<i32, f64>` | `1.0` | `1_i32` |
| `Vec<Coerced<i64, i32>>` | `1:3` | Three widened integers |

There is no default for `R`. The first two inputs produce the same target,
but each reader refuses the other's R input. A package author who wants
one parameter to accept several numeric sources can use
`#[miniextendr(coerce)]`, or select the same policy through the parameter
type with [`Lax<T>`](MINIEXTENDR_ATTRIBUTE.md#choosing-one-input-or-return).

```rust
use miniextendr_api::prelude::*;

#[miniextendr]
pub fn from_logical(x: Coerced<i32, bool>) -> i32 {
    x.into_inner()
}
```

For `Vec<Coerced<T, R>>`, use `i32` for integer, `f64` for double, `u8`
for raw, or `bool`, `Rboolean` or `RLogical` for logical. Integers exclude
factor codes. As for scalars, `i32`, `bool` and `Rboolean` reject `NA`,
while `f64` and `RLogical` pass their missing values to the coercion.
These readers report failures together with R's one-based positions.

#### `tinyvec` Feature

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `TinyVec<[T; N]>` where `T: TryFromSexp` | Matching R vector | Direct element conversion |
| `TinyVec<[Coerced<T, R>; N]>` | R vector of type `R` | Element-wise coercion via `TryCoerce` |
| `ArrayVec<T, N>` | Same patterns | Fixed-capacity variant |

**`Coerced<T, R>` pattern:** Wraps each element to apply `TryCoerce` during conversion:
```rust
use miniextendr_api::prelude::*;

// Reads an R integer vector, converting each element to u16.
fn process(values: TinyVec<[Coerced<u16, i32>; 8]>) -> i32 {
    values.iter().map(|c| i32::from(*c.as_inner())).sum()
}
```

#### `nalgebra` Feature

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `DVector<T>` | R vector | Element-wise conversion |
| `DVector<Coerced<T, R>>` | R vector of type `R` | Element-wise coercion |
| `DMatrix<T>` | R matrix | By-column conversion |
| `DMatrix<Coerced<T, R>>` | R matrix of type `R` | Element-wise coercion |

**Matrix coercion example:**
```rust
use miniextendr_api::prelude::*;

// Reads an R double matrix, converting each element to f32.
fn process_matrix(m: DMatrix<Coerced<f32, f64>>) -> f64 {
    m.iter().map(|c| f64::from(*c.as_inner())).sum()
}
```

### Time Types

#### `time` Feature

| Target Type | Accepts | Behavior |
|-------------|---------|----------|
| `Date` | R Date (numeric with class) | Days since 1970-01-01 |
| `OffsetDateTime` | R POSIXct (numeric with class) | Seconds since epoch, in UTC |
| `Duration` | R difftime, or a number of seconds | Read in its `units` |

**Note:** R Date/POSIXct are stored as numeric internally. The conversion uses R's epoch (1970-01-01) and does not look at `tzone`.

### Summary Table: Input Type by Feature

| Feature | Primary R Input | Alternative | Notes |
|---------|-----------------|-------------|-------|
| `ordered-float` | numeric | - | Wraps f64/f32 |
| `rust-decimal` | numeric | character | String for exact values |
| none (`i128`, `u128`) | character | integer, numeric | Text for values above 2^53 |
| `num-bigint` | character | - | String only (precision) |
| `num-rational` | character | integer, whole numeric | Fractions as `"p/q"` |
| `uuid` | character | - | UUID string formats |
| `time` | Date/POSIXct/difftime/numeric | - | Depends on target type |
| `tinyvec` | Any via `Coerced` | Direct | Flexible with wrapper |
| `nalgebra` | Any via `Coerced` | Direct | Flexible with wrapper |

### Error Handling Patterns

**Strict (default):** Most features reject invalid input with errors:
```rust
// Fails for negative values
fn positive_only(x: BigUint) -> String { ... }
```

**Lossy (explicit):** Some features provide both strict and lossy paths:
```rust
// rust_decimal: exact vs approximate
let exact = Decimal::from_str("1.1")?;           // Exact
let approx = Decimal::from_f64_retain(1.1)?;    // May have artifacts
```

**With `Coerced<T, R>`**, conversion failures are argument errors. In this
example any missing, negative or oversized integer prevents the body from
running.
```rust
use miniextendr_api::prelude::*;

#[miniextendr]
pub fn coerced_sum(values: Vec<Coerced<u16, i32>>) -> f64 {
    values.into_iter().map(|value| f64::from(*value)).sum()
}
```
