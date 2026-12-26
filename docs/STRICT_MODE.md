# Strict Mode

Strict mode rejects lossy type conversions that would silently widen or truncate
values. When enabled, out-of-range values panic instead of being coerced.

## What It Affects

Strict mode applies to **lossy integer types** only: types where R's native
integer range (`i32`, excluding `NA_integer_`) cannot represent all values:

| Type | Scalar | Vec | Option | Vec\<Option\> | Option\<Vec\> | Vec\<Vec\> | Vec\<Option\<Vec\>\> |
|------|--------|-----|--------|---------------|----------------|------------|----------------------|
| `i64` | Yes | Yes | Yes | Yes | Yes | Yes | Yes |
| `u64` | Yes | Yes | Yes | Yes | Yes | Yes | Yes |
| `isize` | Yes | Yes | Yes | Yes | Yes | Yes | Yes |
| `usize` | Yes | Yes | Yes | Yes | Yes | Yes | Yes |

The last three columns are return types only. Strict returns also support
`Box<[T]>`, `&[T]`, `[T; N]`, their optional forms, and list rows held in
slices, boxes or arrays (`Vec<&[T]>`, `Vec<Option<&[T]>>`, `Vec<Box<[T]>>`,
`Vec<[T; N]>`, including optional boxed/array rows). They use the same integer
range checks and batch every failing element across all rows. A missing
container or row is `NULL`; an empty container or row is an empty integer vector.

Types like `i32`, `f64`, `String`, `bool` are **not affected**. They have
lossless R representations.

## Behavior Comparison

### Output (Rust → R)

**Normal mode:** Values outside `i32` range silently widen to `f64` (REALSXP).

```rust
// Normal: 2^40 silently becomes double
let big: i64 = 1_099_511_627_776;
big.into_sexp()  // → REALSXP (double)
```

**Strict mode:** Values outside `i32` range panic.

```rust
#[miniextendr(strict)]
pub fn strict_big() -> i64 {
    1_099_511_627_776  // PANIC: i64 value outside R integer range
}
```

Valid range: `(i32::MIN, i32::MAX]` (note `i32::MIN` (-2147483648) is excluded
because it represents `NA_integer_` in R).

### Input (R → Rust)

**Normal mode:** Accepts INTSXP, REALSXP, RAWSXP, and LGLSXP with coercion.

```r
# Normal: logical TRUE coerced to i64
my_func(TRUE)   # OK → 1i64
my_func(1L)     # OK → 1i64
my_func(1.0)    # OK → 1i64
my_func(as.raw(1))  # OK → 1i64
```

**Strict mode:** Only accepts INTSXP and REALSXP. Rejects RAWSXP and LGLSXP.
REALSXP values must be whole numbers in range. A double that is an R object
is read only when R's own `is.numeric()` returns `TRUE`, so a `Date`,
`POSIXct` or `difftime` is refused; the reader asks R only for an object.
Logical and raw input, and such an object, are refused before the next
argument is evaluated; a fractional, `NA` or out-of-range value after every
argument is evaluated. For the element marker `Vec<Strict<T>>` only the
storage, integer or double, is checked before the next argument. The element
values and the class rule are checked by the reader, after every argument is
evaluated. A wrapper that keeps its type checks as R guards words the first
kind of refusal by the guard (`'x' must be numeric`); see
[ARGUMENT_CHECKS.md](ARGUMENT_CHECKS.md#guards-that-stay-in-r).

```r
# Strict: only numeric types accepted
strict_func(1L)     # OK
strict_func(1.0)    # OK (whole number)
strict_func(1.5)    # Error: 'x' must be a single whole number: precision loss
strict_func(TRUE)   # Error: 'x' must be a single whole number: got logical
strict_func(as.raw(1))  # Error: 'x' must be a single whole number: got raw
strict_func(Sys.Date())  # Error: 'x' must be a single whole number: got an object of class "Date"
```

## How to Enable

### Per-Function

```rust
#[miniextendr(strict)]
pub fn exact_value(x: i64) -> i64 { x }
```

### Per-Impl Block

```rust
#[miniextendr(s3, strict)]
impl Calculator {
    pub fn compute(&self, n: u64) -> u64 { n * 2 }
}
```

### Per-Function Override

On a function, `no_strict` overrides the project-wide default (below). A method
follows its impl block unless it has its own `strict` / `no_strict`:

```rust
#[miniextendr(s3, strict)]
impl Calculator {
    pub fn normal_method(&self, x: i64) -> i64 { x }     // strict

    #[miniextendr(no_strict)]
    pub fn relaxed_method(&self, x: i64) -> i64 { x }    // not strict
}
```

### Project-Wide Default

In `Cargo.toml`:

```toml
[dependencies]
miniextendr-api = { version = "0.1", features = ["strict-default"] }
```

When `strict-default` is enabled, all `#[miniextendr]` functions default to strict.
Use `#[miniextendr(no_strict)]` to opt out.

## Error Messages

A rejected **input** (a logical, raw, fractional, out-of-range or `NA` value,
or a double object R does not call numeric, for a lossy integer parameter) is an argument error, the same condition as
any other failed conversion (`kind = "conversion"`, `e$param`; see
[ERROR_HANDLING.md](ERROR_HANDLING.md#type-conversion-errors)), with the Rust
type in `e$rust_type` (an R guard, in the wrappers that keep them, sets none).
A vector reports every failing element at once, with R's 1-based positions:

```text
'count' must be a single whole number: got logical
'count' must be a single whole number: precision loss
'ids' must be integer or whole-number numeric: precision loss (elements 2, 4); NA is not allowed (element 3)
'ids' must be integer or whole-number numeric: got an object of class "Date"
```

A **return value** that does not fit an R integer is a panic (`kind =
"panic"`), caught and converted to an R error; a vector names its Rust type
and the positions in the returned vector:

```text
strict conversion failed: i64 value 1099511627776 is outside R integer range
(-2147483647..=2147483647); use a non-strict function to allow lossy f64 widening
```

```text
strict conversion failed for Vec<i64>: i64 value 1099511627776 is outside R integer
range (-2147483647..=2147483647) (element 2); use a non-strict function to allow lossy
f64 widening
```

A list of vectors (`Vec<Vec<usize>>`) checks every row before it fails, and
names each failing value's row (`element`) and its place in the row:

```text
strict conversion failed for Vec<Vec<usize>>: usize value 3000000000 exceeds R
integer max (2147483647) at inner position 1 (element 2); use a non-strict function
to allow lossy f64 widening
```

## When to Use Strict Mode

**Use strict when:**
- Building numeric-critical APIs where silent precision loss is a bug
- Working with database IDs, timestamps, or bit flags that must be exact
- You want to catch accidental type coercions during development

**Skip strict when:**
- Values are known to be small (fit in i32)
- Approximate f64 representation is acceptable
- You want maximum R interoperability (accept any numeric-like input)

## See Also

- [MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md): `strict` attribute reference
- [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md): normal conversion behavior
- [FEATURE_DEFAULTS.md](FEATURE_DEFAULTS.md): project-wide feature flags
