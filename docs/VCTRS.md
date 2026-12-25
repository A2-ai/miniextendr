# vctrs Integration with `#[derive(Vctrs)]`

miniextendr provides the `#[derive(Vctrs)]` macro to create vctrs-compatible S3 vector classes from Rust structs. These types integrate seamlessly with the tidyverse ecosystem.

**See also**: `rpkg/src/rust/vctrs_derive_example.rs` (derive examples), `rpkg/src/rust/vctrs_class_example.rs` (manual approach), `rpkg/tests/testthat/test-vctrs-derive.R` (tests)

---

## Quick Start

```rust
use miniextendr_api::Vctrs;

#[derive(Vctrs)]
#[vctrs(class = "percent", abbr = "%")]
pub struct Percent {
    #[vctrs(data)]
    values: Vec<f64>,
}
```

The field is a `Vec<f64>`, so `percent` is a class of doubles. This generates a vctrs vector type that:
- Prints with `%` abbreviation in tibbles
- Preserves class through subsetting, combining, and operations
- Supports coercion with `vec_ptype2`/`vec_cast`

## The Base Vector: Type or Attribute

Every vctrs class has a base: the R vector its objects are. Say it with the Rust type or with an attribute. Both generate the same R code.

| What the class holds | Rust type (derive: the field, impl block: the constructor's return) | `#[vctrs(...)]` on the derive | `#[miniextendr(vctrs(...))]` on an impl block |
|---|---|---|---|
| doubles | `Vec<f64>` | `base = "double"` | `kind = "vctr", base = "double"` |
| integers | `Vec<i32>` | `base = "integer"` | `kind = "vctr", base = "integer"` |
| logicals | `Vec<bool>` | `base = "logical"` | `kind = "vctr", base = "logical"` |
| complex numbers | `Vec<Rcomplex>` | `base = "complex"` | `kind = "vctr", base = "complex"` |
| strings | `Vec<String>` | `base = "character"` | `kind = "vctr", base = "character"` |
| bytes | `Vec<u8>` | `base = "raw"` | `kind = "vctr", base = "raw"` |
| integer vectors | `Vec<Vec<i32>>` | `base = "list", ptype = "integer()"` | `kind = "list_of", ptype = "integer()"` |
| a record | derive: several fields. Impl block: a struct of several fields with `#[derive(IntoList)]` | `base = "record"` | `kind = "rcrd"` |

The type says it:

```rust
#[derive(Vctrs)]
#[vctrs(class = "count")]
pub struct Count {
    #[vctrs(data)]
    n: Vec<i32>,
}

#[miniextendr(vctrs)]
impl Tally {
    pub fn new(n: Vec<i32>) -> Vec<i32> {
        n
    }
}
```

The attribute says it, for the same two classes:

```rust
#[derive(Vctrs)]
#[vctrs(class = "count", base = "integer")]
pub struct Count {
    #[vctrs(data)]
    n: Vec<i32>,
}

#[miniextendr(vctrs(kind = "vctr", base = "integer"))]
impl Tally {
    pub fn new(n: Vec<i32>) -> Vec<i32> {
        n
    }
}
```

The type speaks through the trait `VctrsPayload`, so aliases, a `Result` or `Option` of the vector, `Vec<Option<T>>`, slices and arrays work, and so does a newtype with `#[derive(IntoR)]`, around the vector or around its element. Implement `VctrsPayload` for a type of your own:

```rust
use miniextendr_api::{VctrsBase, VctrsPayload};

/// Seconds, written to R as doubles.
struct Seconds(Vec<u32>);

impl VctrsPayload for Seconds {
    const BASE: VctrsBase = VctrsBase::Double;
}
```

`VctrsElement` is the same for the element of a vector: with `impl VctrsElement for Metre`, a `Vec<Metre>` has a base.

**When both say it**, they have to agree. `base = "double"` on a `Vec<i32>` is a compile error at the attribute. All three kinds are lists in R when the payload is a list, so there the attribute may choose: `kind = "vctr"` on a `Vec<Vec<i32>>` makes a plain list class instead of a list_of.

**When only the attribute can say it**, leaving it out is a compile error that asks for it:

- The R type depends on the values: `Vec<i64>`, `Vec<u64>`, `Vec<usize>` and `Vec<u32>` give integers when every value fits, and doubles otherwise.
- The type can hold any R value, or has an R class of its own: `SEXP`, `List`, dates, factors, `-> impl IntoR`.
- A record of one field, and a list_of whose prototype is no empty base vector: `ptype = "vctrs::new_date()"`.
- A vctrs class without a constructor in any impl block. Several impl blocks of one type share the constructor's type: only the block with the constructor needs one.

## Vector Types

### Simple Vectors

Backed by a single atomic vector.

```rust
#[derive(Vctrs)]
#[vctrs(class = "temperature", abbr = "°C")]
pub struct Temperature {
    #[vctrs(data)]
    celsius: Vec<f64>,
}
```

**R usage:**
```r
t <- new_temperature(c(20.0, 25.0, 30.0))
t[1:2]              # Still temperature class
vctrs::vec_c(t, t)  # Combines correctly
```

### Record Types

Multiple parallel fields, like a data frame row. Each "element" of a record vector is a row across all fields. The fields must have equal length.

A struct with several fields is a record of all of them. Which one has `#[vctrs(data)]` makes no difference. A field that is not part of the vector takes `#[vctrs(skip)]`. `base = "record"` says it in the attribute, and is needed for a record of one field.

```rust
#[derive(Vctrs)]
#[vctrs(class = "rational")]
pub struct Rational {
    #[vctrs(data)]
    n: Vec<i32>,  // numerator
    d: Vec<i32>,  // denominator
}
```

**R usage:**
```r
r <- new_rational(c(1L, 2L), c(2L, 3L))  # 1/2, 2/3
vctrs::field(r, "n")  # c(1L, 2L)
format(r)             # "1/2", "2/3"
```

**Key behaviors:**
- Record vectors have `vctrs_rcrd` in their class hierarchy
- Fields are accessed with `vctrs::field(x, "name")`, not `x$name`
- Subsetting slices all fields in parallel: `x[1:2]` gives `n[1:2]` and `d[1:2]`
- The proxy is a data frame of the fields, enabling vctrs operations
- `format()` is automatically generated, joining field values with `/`

### List-of Types

Lists where each element has the same prototype. This is vctrs' way of representing typed lists. A field that is a vector of vectors makes one, and its element type gives the prototype: `integer()` here. In the attribute that is `base = "list", ptype = "integer()"`.

```rust
#[derive(Vctrs)]
#[vctrs(class = "int_lists")]
pub struct IntLists {
    #[vctrs(data)]
    lists: Vec<Vec<i32>>,
}
```

**R usage:**
```r
x <- new_int_lists(list(1:3, 4:6))
x[[1]]              # 1:3    (extract element)
x[1]                # Still int_lists class (subset)
vctrs::vec_size(x)  # 2
```

**Key behaviors:**
- List-of vectors have `vctrs_list_of` in their class hierarchy
- The object's `ptype` attribute is the element prototype (e.g., `integer()`), which vctrs casts every new element to. Elements may differ in size.
- `x[[i]]` extracts the raw element; `x[i]` preserves the list-of class
- `inherit_base` defaults to `true` for list types (required by vctrs)

---

## Worked Example: Record Type (Rational Numbers)

This section walks through creating a complete record type from scratch.

### Step 1: Define the Struct

```rust
use miniextendr_api::Vctrs;

#[derive(Vctrs)]
#[vctrs(class = "derived_rational")]
pub struct DerivedRational {
    #[vctrs(data)]
    n: Vec<i32>,   // numerator
    d: Vec<i32>,   // denominator
}

impl DerivedRational {
    pub fn new(n: Vec<i32>, d: Vec<i32>) -> Result<Self, String> {
        if n.len() != d.len() {
            return Err("n and d must have the same length".to_string());
        }
        Ok(Self { n, d })
    }
}
```

Every field that isn't marked `#[vctrs(skip)]` becomes a field of the record, `n` and `d` here, and they must have the same length. `#[vctrs(data)]` on one of them asks for the conversion to R (`IntoVctrs`); it doesn't choose the fields.

### Step 2: Write a Constructor

```rust
use miniextendr_api::{miniextendr, SEXP};
use miniextendr_api::vctrs::IntoVctrs;

#[miniextendr]
pub fn new_derived_rational(
    n: Vec<i32>,
    d: Vec<i32>,
) -> Result<SEXP, String> {
    let rational = DerivedRational::new(n, d)?;
    rational.into_vctrs().map_err(|e| e.to_string())
}
```

The `into_vctrs()` method (from the `IntoVctrs` trait generated by the derive macro) converts the struct into an R object with the correct class, attributes, and structure.

Registration is automatic via `#[miniextendr]` and `#[derive(Vctrs)]` -- the generated S3 methods (format, proxy, restore, ptype2, cast) are registered via linkme.

### Step 3: Use from R

```r
# Create
r <- new_derived_rational(c(1L, 2L, 3L), c(2L, 3L, 4L))

# Inspect
class(r)          #> "derived_rational" "vctrs_rcrd" "vctrs_vctr"
format(r)         #> "1/2" "2/3" "3/4"

# Access fields
vctrs::field(r, "n")  #> 1 2 3
vctrs::field(r, "d")  #> 2 3 4

# Subset (preserves class, slices both fields)
r[2:3]            #> derived_rational: 2/3, 3/4

# Combine
vctrs::vec_c(r, r)  #> derived_rational: 1/2, 2/3, 3/4, 1/2, 2/3, 3/4

# Prototype (zero-length)
vctrs::vec_ptype(r)   #> derived_rational[0]
```

---

## Worked Example: List-of Type (Integer Lists)

### Step 1: Define the Struct

```rust
#[derive(Vctrs)]
#[vctrs(class = "derived_int_lists")]
pub struct DerivedIntLists {
    #[vctrs(data)]
    lists: Vec<Vec<i32>>,
}
```

The elements are `Vec<i32>`, so the prototype is `integer()`: each list element must be an integer vector. A prototype the Rust type can't give goes in the attribute, `ptype = "vctrs::new_date()"`. It is an R expression, evaluated in your package's namespace the first time an object is built, and may call a function of your package.

### Step 2: Constructor (Accepts R List)

Because the input is a list of integer vectors, accept a raw `SEXP` and convert manually:

```rust
#[miniextendr]
pub fn new_derived_int_lists(
    x: SEXP,
) -> Result<SEXP, String> {
    use miniextendr_api::from_r::TryFromSexp;
    let lists: Vec<Vec<i32>> =
        TryFromSexp::try_from_sexp(x).map_err(|e| format!("{:?}", e))?;
    let int_lists = DerivedIntLists::new(lists);
    int_lists.into_vctrs().map_err(|e| e.to_string())
}
```

### Step 3: Use from R

```r
x <- new_derived_int_lists(list(1:3, 4:6, 7:10))

class(x)          #> "derived_int_lists" "vctrs_list_of" "vctrs_vctr" "list"
vctrs::vec_size(x)  #> 3
x[[1]]            #> 1 2 3
x[[2]]            #> 4 5 6

# Subsetting preserves class
x[1:2]            #> derived_int_lists with 2 elements
```

---

## Attributes Reference

### Container-Level Attributes

| Attribute | Required | Description |
|-----------|----------|-------------|
| `class = "name"` | Yes | R class name |
| `base = "type"` | No | `"double"` (also `"numeric"`), `"integer"`, `"logical"`, `"complex"`, `"character"`, `"raw"`, `"list"` or `"record"`. Without it the struct decides: see [The Base Vector](#the-base-vector-type-or-attribute). |
| `abbr = "str"` | No | Abbreviation for `vec_ptype_abbr` (shown in tibble headers) |
| `ptype = "expr"` | No | R expression for list-of prototype, e.g., `"vctrs::new_date()"`. Without it the element type gives it. |
| `coerce = "type"` | No | Generate coercion methods with this type (can repeat) |
| `inherit_base = true` / `inherit_base = false` | No | Include the base type in the class vector. Defaults to `true` for list and record, `false` otherwise. |
| `extends = "parent"` | No | Add a parent class after the child in the R class vector. Repeat for multiple parents with the same base type. For atomic vectors the generated `vec_ptype2` methods select the parent as the common type and `vec_cast` converts in either direction. |

### Field-Level Attributes

| Attribute | Description |
|-----------|-------------|
| `#[vctrs(data)]` | Mark as the underlying data field (required for `IntoVctrs`). For a record, mark any one of its fields. |
| `#[vctrs(skip)]` | The field is not part of the vector. Every other field is. |

### Advanced Feature Attributes

| Attribute | Description |
|-----------|-------------|
| `proxy_equal` | Generate `vec_proxy_equal` for equality testing |
| `proxy_compare` | Generate `vec_proxy_compare` for comparison/sorting |
| `proxy_order` | Generate `vec_proxy_order` for ordering |
| `arith` | Generate `vec_arith` methods for arithmetic operations |
| `math` | Generate `vec_math` methods for math functions |

## Proxy Methods

Control how vctrs compares, sorts, and orders your type.

```rust
#[derive(Vctrs)]
#[vctrs(class = "point", proxy_equal, proxy_compare, proxy_order)]
pub struct Point {
    #[vctrs(data)]
    x: Vec<f64>,
    y: Vec<f64>,
}
```

**Generated methods:**
- `vec_proxy_equal.point()` - Used by `vec_equal()`, `vec_unique()`
- `vec_proxy_compare.point()` - Used by `vec_compare()`, `sort()`
- `vec_proxy_order.point()` - Used by `vec_order()`, `order()`

For record types, the proxy is a data frame of the fields, enabling lexicographic comparison.

**R usage:**
```r
p <- new_derived_point(c(1.0, 2.0, 1.0), c(2.0, 3.0, 2.0))

# Equality via proxy_equal
vctrs::vec_equal(p[1], p[3])  #> TRUE   (same x and y)
vctrs::vec_equal(p[1], p[2])  #> FALSE  (different x and y)
```

## Arithmetic Operations

Enable arithmetic with the `arith` attribute.

```rust
#[derive(Vctrs)]
#[vctrs(class = "meter", abbr = "m", arith)]
pub struct Meter {
    #[vctrs(data)]
    values: Vec<f64>,
}
```

**Generated methods:**
- `vec_arith.meter()` - Base dispatcher for double dispatch
- `vec_arith.meter.meter()` - meter op meter
- `vec_arith.meter.numeric()` - meter op numeric
- `vec_arith.numeric.meter()` - numeric op meter
- `vec_arith.meter.MISSING()` - Unary operations (`-x`, `+x`)

**R usage:**
```r
m <- new_meter(c(1.0, 2.0))
m + m           # meter: 2, 4
m * 2           # meter: 2, 4
2 * m           # meter: 2, 4
-m              # meter: -1, -2
```

The result preserves the `meter` class. Operations use `vec_arith_base()` internally.

## Math Functions

Enable math functions with the `math` attribute.

```rust
#[derive(Vctrs)]
#[vctrs(class = "positive", math)]
pub struct Positive {
    #[vctrs(data)]
    values: Vec<f64>,
}
```

**Generated method:**
- `vec_math.positive()` - Handles `abs`, `sqrt`, `log`, `exp`, etc.

**R usage:**
```r
p <- new_positive(c(4.0, 9.0, 16.0))
sqrt(p)         # positive: 2, 3, 4
abs(p)          # positive: 4, 9, 16
log(p)          # positive: 1.39, 2.20, 2.77
```

## Cross-Type Coercion

Allow your type to coerce with other types using `coerce = "type"`.

```rust
#[derive(Vctrs)]
#[vctrs(class = "percent", coerce = "double")]
pub struct Percent {
    #[vctrs(data)]
    values: Vec<f64>,
}
```

**Generated methods:**
- `vec_ptype2.percent.double()` / `vec_ptype2.double.percent()` - Common type is `percent`
- `vec_cast.percent.double()` - Cast double to percent
- `vec_cast.double.percent()` - Cast percent to double (strips class)

**R usage:**
```r
p <- new_percent(c(0.25, 0.50))
vctrs::vec_c(p, 0.75)           # percent: 0.25, 0.50, 0.75
vctrs::vec_cast(0.5, new_percent(double()))  # percent: 0.5
```

### Coercion Design Decisions

When implementing coercion, you choose which type "wins" when combining. The `coerce = "double"` attribute generates "your type wins" coercion by default (percent + double = percent). This means:

- `vec_c(percent, double)` returns `percent` (double is cast to percent)
- `vec_c(double, percent)` returns `percent` (double is cast to percent)
- `vec_cast(percent, double())` strips the class (returns plain double)

If you need custom coercion logic (e.g., "double wins" where percent + double = double), use the manual approach with `#[miniextendr(s3(...))]` instead of the derive macro. See `rpkg/src/rust/vctrs_class_example.rs` for the manual approach.

### Multiple Coercion Targets

You can specify multiple `coerce` types:

```rust
#[derive(Vctrs)]
#[vctrs(class = "celsius", coerce = "double", coerce = "integer")]
pub struct Celsius {
    #[vctrs(data)]
    values: Vec<f64>,
}
```

This generates coercion methods for both `double` and `integer`.

---

## Impl Block Approach (Rust-Backed Protocol Methods)

For types that need Rust-backed vctrs protocol methods (like a custom `format`), use the impl block approach with `#[miniextendr(vctrs(...))]`.

### Constructors and static methods only

A `#[miniextendr(vctrs(...))]` impl may only contain:

- **A constructor** — `pub fn new(...) -> <vector-payload>` (no receiver). The return type must be
  the vector payload (`Vec<f64>`, `Vec<i32>`, etc.), **not** `Self` or the named type.
  `new_vctr()` / `new_rcrd()` / `new_list_of()` wrap this value into the S3 class — they
  require a plain vector, not an `ExternalPtr`. The payload type also chooses which of the
  three: see [The Base Vector](#the-base-vector-type-or-attribute).
- **Static helper methods** — `pub fn helper(args...) -> ...` (no receiver).
- **vctrs protocol overrides** — static methods annotated with `#[miniextendr(vctrs(format))]`
  (or other protocol names). These are emitted as `format.<Class>` S3 methods.

`&self`, `&mut self`, `self`, and the `ExternalPtrRef` / `ExternalPtrMut` / `ExternalPtr<Self>` receivers are **rejected at
compile time**. A vctrs object is an S3-classed base vector — there is no Rust
`Self` stored in the SEXP. The C wrapper would call `ErasedExternalPtr::from_sexp` on a
REALSXP/INTSXP and then panic when the downcast fails. Static methods with explicit
parameters are the correct pattern.

```rust
// Zero-sized marker struct (no fields needed — the data is in the R vector)
pub struct DerivedCurrency;

#[miniextendr(vctrs(abbr = "$"))]
impl DerivedCurrency {
    /// Returns the amounts payload; wrapped by the R constructor as a vctrs vector.
    pub fn new(_symbol: String, amounts: Vec<f64>) -> Vec<f64> {
        amounts
    }

    /// Rust-backed format method override — maps to format.DerivedCurrency in R.
    #[miniextendr(vctrs(format))]
    pub fn format_currency(symbol: String, amounts: Vec<f64>) -> Vec<String> {
        amounts
            .iter()
            .map(|a| format!("{}{:.2}", symbol, a))
            .collect()
    }
}
```

The `format_currency` method above is emitted as `format.DerivedCurrency <- function(symbol, amounts)`.

`new` returns a `Vec<f64>`, so the class is a `vctr` of doubles. `vctrs(kind = "vctr", base = "double", abbr = "$")` says the same.

A record's constructor returns a struct of its fields, and a list_of's a vector of vectors:

```rust
#[derive(IntoList, PreferList)]
pub struct FractionFields {
    n: Vec<i32>,
    d: Vec<i32>,
}

pub struct Fraction;

#[miniextendr(vctrs)] // kind = "rcrd"
impl Fraction {
    pub fn new(n: Vec<i32>, d: Vec<i32>) -> FractionFields {
        FractionFields { n, d }
    }
}

pub struct Rows;

#[miniextendr(vctrs)] // kind = "list_of", ptype = "integer()"
impl Rows {
    pub fn new(rows: Vec<Vec<i32>>) -> Vec<Vec<i32>> {
        rows
    }
}
```

### Non-`Self` constructors in vctrs impl blocks

For `#[miniextendr(vctrs(...))]` impl blocks, a `fn new(...)` with no receiver
is treated as the constructor even if its return type isn't `Self`. Returning
the underlying data vector (e.g. `Vec<f64>`) is the canonical vctrs pattern:
the macro wraps the return through `vctrs::new_vctr()` into the class's S3
vector. Returning `Self` here would produce an `ExternalPtr`, which
`new_vctr` rejects as `.data`. This relaxation also lets `match_arg` / enum
choices work on vctrs constructors. The generated R wrapper splices the
enum's choices into the formal default just like any other `#[miniextendr]`
function.

---

## Derive vs Manual Approach

miniextendr supports two ways to create vctrs classes:

| Feature | `#[derive(Vctrs)]` | Manual `#[miniextendr(s3(...))]` |
|---------|--------------------|---------------------------------|
| Boilerplate | Minimal | Significant |
| Control | Standard patterns | Full flexibility |
| Coercion logic | "Your type wins" | Any logic |
| Custom format | Via impl block | Direct S3 method |
| Module registration | `vctrs StructName;` | `fn method_name;` per method |

**Use derive when**: You want standard vctrs behavior with minimal code.

**Use manual when**: You need custom coercion logic, non-standard behavior, or need to work directly with R's SEXP values.

A type can also describe itself to Rust code without the derive. Implement
`VctrsClass`, whose `KIND` is a `VctrsKind`: `Vctr` for an atomic vector, `Rcrd`
for a record or `ListOf` for a list of one element type. A record adds
`VctrsRecord` for its field names. A list-of names the prototype of its elements
in `VctrsClass::PTYPE`, an R expression, and their size in `VctrsClass::SIZE` if
they all have one. `IntoVctrs` then builds the object, and `AsVctrs(value)`
returns it from a `#[miniextendr]` function. The derive writes all of these.

The manual approach is demonstrated in `rpkg/src/rust/vctrs_class_example.rs` where a `percent` class implements all vctrs methods explicitly using `#[miniextendr(s3(generic = "vec_proxy", class = "percent"))]` and similar attributes.

---

## Complete Example

A fully-featured vctrs type with all advanced features:

```rust
#[derive(Vctrs)]
#[vctrs(
    class = "measurement",
    abbr = "msr",
    coerce = "double",
    arith,
    math
)]
pub struct Measurement {
    #[vctrs(data)]
    values: Vec<f64>,
}
```

**R usage:**
```r
m <- new_measurement(c(1.0, 2.0, 3.0))

# Printing
print(m)                    # <measurement[3]> 1 2 3
tibble::tibble(x = m)       # Shows "msr" in header

# Subsetting
m[1:2]                      # measurement preserved

# Combining
vctrs::vec_c(m, m)          # measurement preserved

# Arithmetic
m + m                       # measurement: 2, 4, 6
m * 2                       # measurement: 2, 4, 6
2 * m                       # measurement: 2, 4, 6

# Math
sqrt(m)                     # measurement: 1, 1.41, 1.73
abs(-m)                     # measurement: 1, 2, 3

# Coercion with double
vctrs::vec_c(m, 4.0)        # measurement: 1, 2, 3, 4
```

## Generated R Methods

For a type with all features enabled, the macro generates:

| Method | Purpose |
|--------|---------|
| `format.<class>()` | String representation |
| `vec_ptype_abbr.<class>()` | Abbreviation (if `abbr` set) |
| `vec_ptype_full.<class>()` | Full type name |
| `vec_proxy.<class>()` | Underlying data for operations |
| `vec_restore.<class>()` | Restore class after subsetting |
| `vec_ptype2.<class>.<class>()` | Self-coercion prototype |
| `vec_cast.<class>.<class>()` | Self-cast (identity) |
| `vec_proxy_equal.<class>()` | Equality proxy (if `proxy_equal`) |
| `vec_proxy_compare.<class>()` | Comparison proxy (if `proxy_compare`) |
| `vec_proxy_order.<class>()` | Ordering proxy (if `proxy_order`) |
| `vec_arith.<class>()` | Arithmetic dispatcher (if `arith`) |
| `vec_arith.<class>.<class>()` | Class-class arithmetic |
| `vec_arith.<class>.numeric()` | Class-numeric arithmetic |
| `vec_arith.numeric.<class>()` | Numeric-class arithmetic |
| `vec_arith.<class>.MISSING()` | Unary operations |
| `vec_math.<class>()` | Math functions (if `math`) |

---

## vctrs C API Access

miniextendr also exposes the vctrs C API for lower-level operations. This is useful when you need to work with arbitrary R objects and check whether they are vctrs-compatible.

### Initialization

Call `init_vctrs()` during package initialization (`R_init_<pkg>`):

```rust
use miniextendr_api::vctrs::init_vctrs;

// In R_init_<pkg>:
if let Err(e) = init_vctrs() {
    // vctrs not available - OK if we don't need it
}
```

### Available Functions

| Function | Signature | Description |
|----------|-----------|-------------|
| `obj_is_vector(sexp)` | `SEXP -> Result<bool>` | Check if an object is a vctrs vector |
| `short_vec_size(sexp)` | `SEXP -> Result<i32>` | Get the size of a vector |
| `short_vec_recycle(sexp, size)` | `SEXP, i32 -> Result<SEXP>` | Recycle a vector to a given size |

### Construction Helpers and Class Metadata

| Function | Description |
|----------|-------------|
| `new_vctr(data, class, attrs, inherit_base)` | Create a vctrs vctr |
| `new_rcrd(fields, class, attrs)` | Create a vctrs record |
| `new_list_of(data, ptype, size, class, attrs)` | Create a vctrs list_of |

The derive macro uses these helpers. In a custom `VctrsClass::attrs`
implementation, use the supplied `ProtectScope` to root each attribute value
as you create it. The roots keep the values alive while you build the payload
and the constructor attaches them.

```rust
fn attrs<'scope>(&self, scope: &'scope ProtectScope) -> Vec<(&'static str, Root<'scope>)> {
    // SAFETY: vctrs construction runs on R's main thread.
    vec![("units", unsafe { scope.scalar_string("m") })]
}
```

`VctrsClass` also has the class's metadata as constants: `CLASS_NAME`, `KIND`, `BASE_TYPE`, `INHERIT_BASE_TYPE`, `ABBR`, and for a list_of `PTYPE` (the R expression of the prototype) and `SIZE` (the size of every element, when they all have one). The derive fills them in; a hand-written `IntoVctrs` passes `SIZE` to `new_list_of()` itself.

With a direct call, root the attribute values in a local scope in the same way.
For `new_list_of` with a prototype, root the first of the payload and prototype
before allocating the other. The constructor keeps both alive for the call.

---

## Troubleshooting

### "Object is not a vector" Error

This occurs when constructing a vctrs object from invalid data. Check that:
- The value converts to an R vector, not to an `ExternalPtr` or a function

### "list data requires inherit_base_type" Error

List-based vctrs types (`base = "list"`) must include `"list"` in their class vector. The derive macro handles this automatically, but if using `new_vctr()` directly, pass `Some(true)` for `inherit_base_type` or omit it (defaults to `true` for lists).

### Record Fields Have Different Lengths

All record fields must have equal length. If construction fails with a length mismatch error, validate field lengths before calling `into_vctrs()`:

```rust
if n.len() != d.len() {
    return Err("n and d must have the same length".to_string());
}
```

### Subsetting Loses Class

If subsetting (`x[1:3]`) returns a plain vector instead of preserving your class, ensure:
- `vec_proxy` and `vec_restore` methods are registered (the derive macro does this automatically)
- The type has `#[derive(Vctrs)]`

### Coercion Fails Between Your Type and Another

If `vec_c(your_type, double())` errors with "Can't combine", add `coerce = "double"` to your derive attributes:

```rust
#[vctrs(class = "my_type", coerce = "double")]
```

### Arithmetic Returns Wrong Type

If `x + y` returns a plain `double` instead of your type, ensure:
- `arith` is in your `#[vctrs(...)]` attributes
- Both operands are of your type, or one is `numeric`
- The type has `#[derive(Vctrs)]`

---

## Performance Notes

- **Construction**: `into_vctrs()` allocates R vectors and sets attributes. For large vectors, the main cost is copying data from Rust to R (bulk memcpy for atomic types).
- **Record types**: Each field is a separate R vector. Record operations (subset, combine) operate on all fields in parallel, so cost scales with the number of fields.
- **Proxy/restore overhead**: Every vctrs operation (subset, combine, cast) goes through proxy/restore. For simple types, the proxy is just stripping/restoring the class attribute. For records, the proxy creates a data frame.
- **Coercion**: Cross-type coercion (e.g., percent + double) involves a `vec_cast` call per operand. This is the same cost as pure R vctrs classes.
- **Arithmetic/math**: Generated arithmetic dispatches through `vec_arith_base()`, which performs element-wise operations on the underlying data. The overhead is the double-dispatch lookup, not the computation itself.

## Tips

1. **Always mark one field with `#[vctrs(data)]`** - This is required for `IntoVctrs` to work.

2. **Use `abbr` for tibble display** - Short abbreviations look better in tibble column headers.

3. **Record fields are ordered** - Field order in the struct determines format output order.

4. **Arithmetic preserves class** - The result of `meter + meter` is `meter`, not `double`.

5. **Consider what operations make sense** - Not all types should support all arithmetic. A `date` might support subtraction but not multiplication.

6. **Use `#[vctrs(skip)]` for metadata** - Fields that aren't part of the vector data (like a currency symbol) should be skipped.

7. **Error handling** - `into_vctrs()` returns `Result<SEXP, VctrsBuildError>`. Always handle the error, typically with `.map_err(|e| e.to_string())`.

## See Also

- [vctrs package documentation](https://vctrs.r-lib.org/)
- [vctrs S3 vector guide](https://vctrs.r-lib.org/articles/s3-vector.html)
- `rpkg/tests/testthat/test-vctrs-derive.R` - Derive macro test examples
- `rpkg/tests/testthat/test-vctrs-api.R` - C API test examples
- `rpkg/src/rust/vctrs_derive_example.rs` - Rust derive examples
- `rpkg/src/rust/vctrs_class_example.rs` - Manual approach examples
- `miniextendr-api/src/vctrs.rs` - C API wrappers
