# miniextendr: Known Gaps and Limitations

This document catalogs current limitations and behavioral contracts in
miniextendr. Resolved entries remain as compact implementation history; future
work is tracked in GitHub issues rather than in this document.

---

## Table of Contents

1. [Macro Limitations](#1-macro-limitations)
2. [Type Conversion Gaps](#2-type-conversion-gaps)
3. [Class System Gaps](#3-class-system-gaps)
4. [Incomplete Features](#4-incomplete-features)
5. [Behavioral Contracts](#5-behavioral-contracts)
6. [Testing Coverage](#6-testing-coverage)
7. [Documentation Status](#7-documentation-status)

---

## 1. Macro Limitations

### ~~1.1 RFactor Types Cannot Be Function Parameters~~ RESOLVED

**Status:** Works as expected
**Resolution:** RFactor types can be used directly as function parameters.

The `#[derive(RFactor)]` macro generates `TryFromSexp` and `IntoR` implementations, and the `#[miniextendr]` macro's fallback conversion path handles them correctly.

**Working examples:**
```rust
#[derive(RFactor)]
enum Color { Red, Green, Blue }

// Single enum - works directly
#[miniextendr]
pub fn describe_color(color: Color) -> &'static str {
    match color {
        Color::Red => "red",
        // ...
    }
}

// Return enum - works directly
#[miniextendr]
pub fn get_color(name: &str) -> Color {
    match name {
        "red" => Color::Red,
        // ...
    }
}

// Vector of enums - a factor both ways
#[miniextendr]
pub fn count_colors(colors: Vec<Color>) -> Vec<i32> { ... }

// Vector with NAs - a factor with NA both ways
#[miniextendr]
pub fn colors_with_na(colors: Vec<Option<Color>>) -> Vec<Option<Color>> { ... }
```

The derive makes `Vec<T>`, `Box<[T]>` and `Vec<Option<T>>` factors through the element traits of `miniextendr_api::newtype` (#2365), since the orphan rule keeps a downstream crate from writing `impl IntoR for Vec<Color>`. The wrapper types (`FactorVec<T>`, `FactorOptionVec<T>`) convert the same way and also take unit-only `DataFrameRow` enums.

---

### ~~1.2 Dots Must Be Last Parameter~~ RESOLVED

**Status:** Works as expected
**Resolution:** The parameter of type `&Dots` is R's `...` at its own position, so formals can follow it (`fn f(x: i32, rest: &Dots, overwrite: bool)` becomes `function(x, ..., overwrite)`), as in base R's `paste(..., sep = " ")`. R matches a formal after `...` by its exact name only. Rust's `...` syntax parses only in last position; a formal after the dots uses an explicit `&Dots` parameter. See [Formals after `...`](DOTS_TYPED_LIST.md#formals-after).

---

### 1.3 Feature-Gated Module Entries

**Status:** By design
**Impact:** Low

Feature-gated modules use path-based module switching with `#[cfg]` on `mod` declarations:

```rust
// In lib.rs
#[cfg(feature = "rayon")]
#[path = "rayon_tests.rs"]
mod rayon_tests;

#[cfg(not(feature = "rayon"))]
#[path = "rayon_tests_disabled.rs"]
mod rayon_tests;
```

Create a stub for the disabled case:
```rust
// rayon_tests_disabled.rs
// Empty when feature disabled
```

This pattern is used throughout the example package (`rpkg/`) (e.g., `rayon_tests.rs` / `rayon_tests_disabled.rs`) and is documented in CLAUDE.md.

See [FEATURES.md](FEATURES.md) for the full feature flags reference.

---

### ~~1.4 No Documentation Override Attributes~~ RESOLVED

**Status:** All implemented
**Resolution:** `#[miniextendr(internal)]` injects `@keywords internal` and suppresses `@export`.
`#[miniextendr(noexport)]` also adds `@noRd`, which suppresses help aliases.
See [Function exports and help](VISIBILITY.md#function-exports-and-help) for standalone functions
and [class impl blocks](CLASS_SYSTEMS.md#class-impl-blocks) for class-level options.
`#[miniextendr(doc = "...")]` provides custom roxygen override (replaces auto-generated docs).

**Working example:**
```rust
#[miniextendr(doc = "@title Custom Title\n@description Custom description.")]
pub fn my_func(x: i32) -> i32 { x }
```

See `rpkg/src/rust/doc_attr_tests.rs` for test coverage.

---

## 2. Type Conversion Gaps

### ~~2.1 Mutable Slice Parameters Rejected at Compile Time~~ RESOLVED

**Status:** Supported for R-native vector element types
**Location:** `miniextendr-api/src/from_r.rs`

`&mut [T]` parameters borrow R's vector storage directly and mutate it in place.
Because R may pass the same SEXP to more than one argument, callers must not
alias a mutable slice with another mutable or shared slice parameter. Generated
wrappers reject repeated non-empty R vector identities before conversion in
both debug and release builds, including native scalar references, scalar/slice pairs, and borrows reached
through optional, nested list, and boxed containers (#1502). Direct `TryFromSexp` callers must enforce the borrowing
contract themselves.

```rust
#[miniextendr]
pub fn modify_in_place(data: &mut [i32]) {
    data[0] = 42;
}

// For owned-copy semantics, accept and return Vec<T> instead.
#[miniextendr]
pub fn modify_copy(mut data: Vec<i32>) -> Vec<i32> {
    data[0] = 42;
    data
}
```

See [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md) for slice lifetime details and [SAFETY.md](SAFETY.md) for the full safety model.

---

### 2.2 String Matrix/Array Support

**Status:** Complete (`ndarray` feature)
**Impact:** Low
**Location:** `miniextendr-api/src/optionals/ndarray_impl.rs`
**Tracking:** [#1348](https://github.com/A2-ai/miniextendr/issues/1348) (implemented)

All owned ndarray dimensionalities (`Array0`..`Array6`, `ArrayD`) of `String`
and `Option<String>` convert directly to and from R character arrays:

- `Option<String>::None` maps to `NA_character_` in both directions; the
  `Array<String, D>` path mirrors `Vec<String>` (reading maps NA to `""`,
  lossy — prefer `Option<String>` elements for NA-carrying data).
- Shape is preserved as R's `dim` attribute with the same column-major
  contract as the numeric ndarray conversions, independent of the array's
  memory layout (standard or Fortran order).
- R's STRSXP is a vector of CHARSXP pointers, not contiguous memory, so these
  are explicit element-wise impls (each CHARSXP is created and installed on
  the R thread while the parent STRSXP stays protected), not `RNativeType`
  blanket impls. Consequently views (`ArrayView*`) of string elements are not
  convertible — convert an owned array instead.

See [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md) for supported matrix types and [FEATURES.md](FEATURES.md#ndarray) for the `ndarray` feature flag.

---

### 2.3 Nested Collection Conversions

**Status:** Complete
**Impact:** Low

All common nested collection types are supported:

| Type | Status |
|------|--------|
| `Vec<Vec<T>>` | Works (any `T` with `Vec<T>: IntoR`) |
| `Vec<Option<T>>` | Works (all scalar types) |
| `Vec<HashMap<String, V>>` | Works (converts to/from R list of named lists) |
| `Vec<BTreeMap<String, V>>` | Works (converts to/from R list of named lists) |
| `HashMap<K, Vec<V>>` | Works via nested conversion |
| `NamedVector<HashMap<String, V>>` | Works (converts to/from named atomic vector) |
| `NamedVector<BTreeMap<String, V>>` | Works (converts to/from named atomic vector) |
| `NamedVec<T>` | Works (a named vector or list, values and names in order, duplicate names kept; #1945) |

---

## 3. Class System Gaps

### ~~3.1 S7 Features~~ RESOLVED

**Status:** All features implemented
**Location:** `miniextendr-macros/src/miniextendr_impl.rs`

All S7 features are implemented:

| Feature | Status |
|---------|--------|
| Basic class definition | Implemented |
| Constructor (`new`) | Implemented |
| Instance methods | Implemented |
| Static methods | Implemented |
| External generics | Implemented |
| Computed properties (`s7(getter)`) | Implemented |
| Dynamic properties (`s7(getter)` + `s7(setter)`) | Implemented |
| Property defaults, required, deprecated | Implemented |
| Generic dispatch control (`no_dots`, `fallback`) | Implemented |
| `convert_from` / `convert_to` (type coercion) | Implemented |
| Abstract classes (`s7(abstract)`) | Implemented |
| Single inheritance (`s7(parent = "...")`) | Implemented |
| Multi-level inheritance (3+ level chains) | Implemented |
| Property validation (`s7(validate)`) | Implemented |

Method combination (before/after) is not applicable. S7 is single-dispatch by design.

**Multi-level inheritance example:** `S7Animal` (abstract) -> `S7Dog` -> `S7GoldenRetriever`
demonstrates a 3-level chain with methods and properties inherited through S7 generic dispatch.
See `rpkg/src/rust/s7_tests.rs` and `rpkg/tests/testthat/test-class-systems.R`.

---

### ~~3.2 R6 Active Bindings Not Implemented~~ RESOLVED

**Status:** Implemented
**Resolution:** The `#[miniextendr(r6(active))]` attribute now generates R6 active bindings.

Active bindings provide property-like access (`obj$area` instead of `obj$area()`).

**Working example:**
```rust
#[derive(ExternalPtr)]
pub struct Rectangle { width: f64, height: f64 }

#[miniextendr(r6)]
impl Rectangle {
    pub fn new(width: f64, height: f64) -> Self {
        Rectangle { width, height }
    }

    // Regular method - called with ()
    pub fn get_width(&self) -> f64 { self.width }

    // Active binding - accessed like property
    #[miniextendr(r6(active))]
    pub fn area(&self) -> f64 { self.width * self.height }
}
```

**In R:**
```r
r <- Rectangle$new(3, 4)
r$get_width()   # Regular method: 3
r$area          # Active binding: 12 (no parentheses!)
```

---

### ~~3.3 No Direct Field Access~~ RESOLVED

**Status:** Solved via sidecar pattern
**Resolution:** `#[r_data]` fields next to an `#[r_data] _r: RSidecar` selector
get generated accessors in every class system; `r_data_accessors` on the impl
turns them into R6 active bindings, S7 properties, or `$` / `[[` methods on S3,
S4 and env classes.

**Working example (R6):**
```rust
use miniextendr_api::externalptr::{RSidecar, Sidecar};

#[derive(ExternalPtr)]
pub struct Config {
    // Rust-only field (not exposed to R)
    internal_cache: Vec<u8>,

    #[r_data]
    _r: RSidecar,

    // Fields accessible from R as active bindings.
    #[r_data]
    pub name: String,
    #[r_data]
    pub score: f64,
    #[r_data]
    pub extra: Sidecar<SEXP>, // any R value, rooted by the pointer
}

#[miniextendr(r6(r_data_accessors))]
impl Config {
    pub fn new(name: String, score: f64) -> Self {
        Config { internal_cache: vec![], _r: RSidecar, name, score, extra: Sidecar::new(SEXP::nil()) }
    }
}
```

**In R:**
```r
cfg <- Config$new("test", 0.95)
cfg$name         # "test" (active binding, no parentheses)
cfg$name <- "x"  # Sets the field
cfg$score        # 0.95
cfg$extra <- data.frame(a = 1:3)
```

**Class system support for sidecar field access:**
- **R6**: Active bindings (`obj$field` for get, `obj$field <- value` for set) with `r6(r_data_accessors)`
- **S7**: Properties (`obj@field`) with `s7(r_data_accessors)`
- **S3, env**: `obj$field`, `obj[["field"]]` and their assignments with `s3(r_data_accessors)` / `env(r_data_accessors)`
- **S4**: `obj$field` and `obj$field <- value` with `s4(r_data_accessors)`
- **vctrs**, and any class without the option: Standalone functions (`Type_get_field()` / `Type_set_field()`)

`#[r_data(read_only)]` makes a field read-only from R in every class system,
and `r_data_accessors = "read_only"` every field of an S3, S4 or env class
(#2268).

See `EXTERNALPTR.md`, "RSidecar (R Data Fields)", for the field types and
what survives `saveRDS()`.

For non-sidecar structs, manual getters are the recommended approach and work well
across all class systems.

---

### 3.4 S4 Limitations

**Status:** Core features implemented; advanced S4 features mostly not applicable
**Impact:** Low
**Location:** `miniextendr-macros/src/miniextendr_impl.rs:1701-1826`

| Feature | Status |
|---------|--------|
| `setClass` with `.ptr` slot | Implemented |
| `setGeneric`/`setMethod` | Implemented |
| Virtual classes | N/A (use S7 abstract classes instead) |
| Multiple dispatch | N/A (miniextendr is single-dispatch; Rust types are opaque `.ptr`) |
| Method combination | N/A (not meaningful for `.Call`-based methods) |
| Slot validation | N/A (`.ptr` is always externalptr, validation happens in Rust) |
| Class inheritance | Not implemented (use S7 for inheritance chains) |

Most "missing" S4 features are not applicable because miniextendr wraps Rust types as opaque
external pointers -- S4's slot system, multiple dispatch, and validation operate on R-native
data structures that don't exist here. **S7 is the recommended class system for advanced OOP.**

**Recommended pattern:** Use `#[miniextendr(s7)]` for inheritance chains, computed properties,
and generic dispatch. Fall back to S4 only when integrating with Bioconductor or other S4-based
ecosystems.

See [CLASS_SYSTEMS.md](CLASS_SYSTEMS.md) for the full class system comparison and decision flowchart.

---

## 4. Incomplete Features

### 4.1 R Connections API (Experimental)

**Status:** Partial, unstable
**Feature flag:** `connections`
**Location:** `miniextendr-api/src/connection.rs`

The connections API wraps R's internal connection system but is marked unstable because R explicitly reserves the right to change the connection ABI without compatibility.

**What's implemented:**
- `RConnectionImpl` trait for custom connections
- `RCustomConnection` builder
- Callback trampolines for all connection operations
- `std::io` adapters (`IoRead`, `IoWrite`, `IoReadWrite`, etc.)
- `RConnectionIo` builder with capability detection

**Safety mechanism:**
```rust
// Runtime version check - will panic if R's connection ABI changed
check_connections_version();  // Expects R_CONNECTIONS_VERSION == 1
```

**Warning from R source:**
> "We do not expect future connection APIs to be backward-compatible so if you use this, you *must* check the version and proceed only if it matches what you expect."

**Recommended pattern:** Gate connection usage behind feature detection and always check the ABI version. `check_connections_version()` returns nothing: it panics on a mismatch. `RCustomConnection::build` calls it for you; call it in `R_init_<pkg>` as well to fail at load.

**R versions before 4.6:** building a custom connection needs the `nonapi` feature there, because `R_new_custom_connection` is not part of R's API before R 4.6. Without it, a call to `RCustomConnection::build` (or an `RConnectionIo` `build_*` method) does not compile; gate it with `#[cfg(r_4_6)]` (#2461). See [CONNECTIONS.md](CONNECTIONS.md), "R versions before 4.6".

See [FEATURES.md](FEATURES.md#connections) for the `connections` feature flag.

---

### ~~4.2 vctrs Integration (Partial)~~ MOSTLY RESOLVED

**Status:** Comprehensive. Derive macros, impl blocks, and coercion chains are all implemented
**Feature flag:** `vctrs`
**Location:** `miniextendr-api/src/vctrs.rs`, `miniextendr-macros/src/vctrs_derive.rs`

**What's implemented:**
- `#[derive(Vctrs)]` macro with `Vctr`, `Rcrd`, `ListOf` kinds
- `#[miniextendr(vctrs)]` impl block support for methods
- `coerce = "type"` attribute generates `vec_ptype2`/`vec_cast` methods
- `extends = "parent"` attribute for vctrs inheritance (class-vector + coercion chain)
- `vec_proxy`, `vec_restore`, `format` protocol methods
- Advanced features: `proxy_equal`, `proxy_compare`, `proxy_order`, `arith`, `math`
- C API wrappers: `init_vctrs()`, `obj_is_vector()`, `short_vec_size()`, etc.
- Construction helpers: `new_vctr()`, `new_rcrd()`, `new_list_of()`

**Cross-package vctrs type export — RESOLVED:**

A consumer package can construct and dispatch on a producer package's vctrs
type. Unlike trait-ABI ExternalPtr objects (which cross the boundary via
`R_GetCCallable` + vtable shims), vctrs types are pure-R-attribute objects whose
behaviour is implemented by S3 methods (`vec_ptype2.<class>`, `vec_cast.<class>`,
`format.<class>`, ...). Those methods are registered in R's global S3 method
table via `S3method()` NAMESPACE entries when the producer package loads, so any
package — including a consumer — dispatches on the type correctly. The contract:

- **Producer** derives the type with `#[derive(Vctrs)]` and exports a
  `#[miniextendr]` constructor; roxygen emits `S3method()` for each generated
  vctrs method (vctrs must be attached at roxygenize time so the generics are
  recognised — otherwise they land as bare `export()` and won't dispatch).
- **Consumer** imports the constructor (`importFrom(producer.pkg, new_type)` or
  `producer.pkg::new_type()`); dispatch resolves through the S3 registry once
  producer.pkg is loaded.

See `tests/cross-package/` (`producer_temp` type + `new_temperature()`
constructor, and `consumer.pkg/tests/testthat/test-vctrs-cross-package.R`).

**vctrs inheritance (`extends = "parent_type"`) — RESOLVED:**

A `#[derive(Vctrs)]` type can declare a parent vctrs type with
`#[vctrs(extends = "parent")]`. The derive:

- Prepends the parent into the class vector after the child but before
  `vctrs_vctr` (e.g. `c("fancy_percent", "percent", "vctrs_vctr", "double")`),
  on **both** the Rust construction path (`into_vctrs` →
  `VctrsClass::additional_classes()`) and every R-side method that rebuilds the
  class (`vec_restore`, `vec_ptype2`, coercion stubs) — so subset/coerce results
  keep the parent and S3 generics the child does not override fall through to the
  parent's methods via R's class-vector dispatch.
- Emits bidirectional `vec_ptype2`/`vec_cast` stubs between the child and each
  parent. Following vctrs' rule that the common type of a subtype and its
  supertype is the **supertype**, `vec_ptype2` returns the parent prototype, so
  `vec_c(child, parent)` resolves to the parent type; casts re-wrap the shared
  base data. `extends` may be repeated for multiple parents.
- Requires the parent to share the child's `base` vector type (the casts re-wrap
  the same underlying data). Cross-package: if the parent lives in another
  package, its S3 methods must be loaded (the same import contract as the
  cross-package export above).

See `tests/cross-package/` (`producer_oven_temp` extends `producer_temp`, and
`consumer.pkg/tests/testthat/test-vctrs-extends.R`).

---

### 4.3 Async/Await Support

**Status:** Not planned (by design)
**Impact:** Low

There is no async/await or Tokio integration. R's C API is single-threaded and synchronous.
async would require a runtime that conflicts with R's execution model. A `#[miniextendr]`
body runs synchronously on R's main thread, so blocking I/O blocks R for its duration:

```rust
#[miniextendr]
pub fn fetch_data(url: String) -> String {
    // Blocking HTTP client like ureq; R waits for the response
    ureq::get(&url).call()?.into_string()?
}
```

For non-blocking or concurrent I/O, use R-level parallelism (mirai, callr) with
miniextendr handling the per-request Rust work synchronously.

See [THREADS.md](THREADS.md) for the main-thread invariant and [FEATURES.md](FEATURES.md#rayon) for parallel iteration via Rayon.

---

### 4.4 Lazy Evaluation / Promises

**Status:** Not planned (not applicable)
**Impact:** None

**Contract:** R evaluates all `.Call()` arguments before entering C/Rust code. By the time miniextendr receives a value, promises have already been forced. This is an R-level guarantee, not a miniextendr limitation.

Implementing promise accessors would only be useful for manipulating promises passed inside list/environment containers, which is a niche use case better handled with raw SEXP manipulation.

**Recommended pattern:** For lazy evaluation needs, use R-level wrappers (e.g., `delayedAssign`, `substitute`) and pass the resulting values to Rust. If you need unevaluated expressions, work with `LANGSXP` and call `Rf_eval()` explicitly via the FFI.

---

## 5. Behavioral Contracts

### 5.1 Coercion Precedence

**Location:** `miniextendr-api/src/coerce.rs`

When multiple type conversions are available, the system uses trait-based precedence:

**Precedence order (highest to lowest):**
1. **`Coerce<R>`** - Infallible conversions (identity, widening)
2. **`TryCoerce<R>`** - Fallible conversions (narrowing, overflow-possible)

```rust
// Coerce takes precedence when both exist
impl Coerce<f64> for i32 { ... }      // i32 -> f64: infallible widening
impl TryCoerce<i32> for f64 { ... }   // f64 -> i32: fallible narrowing
```

The blanket impl ensures `Coerce` always wins:
```rust
impl<T, R> TryCoerce<R> for T where T: Coerce<R> {
    fn try_coerce(self) -> Result<R, Infallible> {
        Ok(self.coerce())
    }
}
```

See [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md#coercion-system) for the user-facing coercion guide and [COERCE.md](COERCE.md) for the full coercion trait design.

---

### 5.2 NA Value Handling

**Location:** `IsNA` in `miniextendr-api/src/sexp_types.rs`

**NA constants:**
| Type | NA Value | Notes |
|------|----------|-------|
| Integer | `i32::MIN` (-2147483648) | Same as `NA_INTEGER` in R |
| Logical | `i32::MIN` | Same representation as integer |
| Real | `0x7FF00000000007A2` (bits) | IEEE 754 NaN whose low word is 1954 |

**Critical distinction - NA_REAL vs NaN:**
```rust
use miniextendr_api::{IsNA, RNativeType};

assert!(f64::R_NA.is_na());
assert!(!f64::NAN.is_na());
```

Regular `f64::NAN` values are preserved as valid data. Only values R considers NA are treated as NA, including computed ones: `NA_real_ * 1` has bits `0x7FF80000000007A2` (the NaN is quieted) and still reads as NA.

**Option-to-NA coercion:**
```rust
let x: Option<f64> = None;
let r: f64 = x.coerce();  // Returns NA_REAL

let x: Option<i32> = None;
let r: i32 = x.coerce();  // Returns NA_INTEGER
```

See [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md#na-value-representation) for the full NA handling guide with examples for all types.

---

### 5.3 SEXP Lifetime Assumptions

**Location:** `miniextendr-api/src/sexp_ext.rs`

**Contract:** SEXP lifetimes are tied to R's GC protection, not Rust's borrow checker. miniextendr uses `'static` as a convenience but the actual lifetime is the protection scope.

**The `'static` lifetime is a lie:**
```rust
/// # Safety
/// The returned slice has `'static` lifetime for API convenience, but this
/// is a lie - the actual lifetime is tied to the SEXP's protection status.
unsafe fn as_slice<T: RNativeType>(&self) -> &'static [T];
```

**Safe SEXP storage patterns:**

| Pattern | Safe? | Notes |
|---------|-------|-------|
| Return SEXP immediately from `.Call` | Yes | R receives it before another allocation can collect it |
| Store in an `ExternalPtr`'s protected slot | Yes | R traces the slot while the external pointer is reachable |
| Store in `Preserved` / `BuiltDataFrame` / `BuiltList` | Yes | The handle pairs `R_PreserveObject` with `Drop`; for many roots use `ProtectPool` |
| Store in `ProtectPool` | Yes | The preserved VECSXP traces occupied slots across calls |
| Store raw SEXP in Rust struct | **No** | Can be GC'd without warning |
| Store in `OwnedProtect` | Yes | Valid only while the guard and its PROTECT-stack order remain in scope |

There is no general string-lifetime exception: a borrowed `&str` points into a
CHARSXP and is valid only while that CHARSXP remains reachable. At a generated
`.Call` boundary, keep the borrow within the call. Only CHARSXPs deliberately
made permanent through symbols, as described in [CACHED_SEXPS.md](CACHED_SEXPS.md),
can be treated as session-long values.

**Recommended pattern:** Use `OwnedProtect` or `ProtectScope` for RAII-based SEXP protection within a call. A Rust structure that keeps SEXPs owns a `ProtectPool` and roots each with `root`, or holds a `Preserved` for one long-lived object. Never store raw SEXPs in long-lived Rust structures without protection.

See [GC_PROTECT.md](GC_PROTECT.md) for the full GC protection toolkit and [SAFETY.md](SAFETY.md) for safety invariants.

---

### 5.4 Mutable Receiver Semantics on ExternalPtr

**Location:** `miniextendr-api/src/externalptr.rs:667-683`

**Contract:** `ExternalPtr` wraps a heap-allocated Rust value behind an R external pointer. Mutation via `&mut self` affects the shared heap allocation directly -- both R and Rust see the same data. This is reference semantics, not copy-on-write.

```rust
impl MyStruct {
    #[miniextendr]
    pub fn increment(&mut self) {
        self.value += 1;  // Mutates Rust data
    }
}
```

**What actually happens:**
1. R's SEXP is `Copy` - the pointer value is copied
2. Rust gets exclusive mutable access to the pointed-to data
3. Mutation affects the underlying allocation
4. R's reference still points to the same allocation
5. Mutation IS visible to R (they share the allocation)

**The confusion:** It DOES work, but only because `ExternalPtr` stores a pointer to heap-allocated Rust data. The mutation is visible because both R and Rust point to the same heap location.

**What would NOT work:**
```rust
// DON'T DO THIS - trying to replace the ExternalPtr itself
pub fn replace(&mut self, new: Self) {
    *self = new;  // This replaces the Rust wrapper, not R's SEXP
}
```

See [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md#externalptr-semantics) for the ExternalPtr ownership model.

---

### 5.5 Thread Safety Checks

**Location:** `miniextendr-api/src/thread.rs`

**Contract:** R's C API is single-threaded. miniextendr enforces this with run-time checks on all checked FFI wrappers.

**Implication:** Raw SEXP accessors built on `*_unchecked` FFI do not check the
thread, so a `SEXP` moved to another thread and read there goes undetected.
Generated `#[miniextendr]` wrappers always run on R's main thread, so argument
and return conversions never hit this.

**Checked FFI (always active):** The checked FFI wrappers go through
`with_r_thread`. Calls on R's main thread execute inline; every off-main call
panics rather than touching R. The `*_unchecked` variants skip this check and
retain a caller-enforced main-thread precondition.

**Recommended pattern:** Use checked FFI by default. Use `*_unchecked` only
inside contexts the MXL301 lint recognizes as already main-thread-safe.

See [THREADS.md](THREADS.md) for the thread safety model, [SAFETY.md](SAFETY.md) for invariants, and [ERROR_HANDLING.md](ERROR_HANDLING.md#thread-safety) for thread-related error patterns.

---

### 5.6 Thread Panic Propagation Limitation

**Status:** Known limitation
**Impact:** Low (edge case)
**Location:** `rpkg/src/rust/panic_tests.rs`
**Tracking:** [#1349](https://github.com/A2-ai/miniextendr/issues/1349)

Panics from spawned threads cannot be cleanly propagated through `extern "C-unwind"` functions.

**The problem:**
```rust
#[miniextendr]
pub extern "C-unwind" fn problematic() -> SEXP {
    let result = std::thread::spawn(|| {
        panic!("error on spawned thread");
    }).join();

    // Trying to propagate the panic causes:
    // "fatal runtime error: failed to initiate panic, error 5"
    if let Err(e) = result {
        std::panic::resume_unwind(e);  // CRASHES
    }
    // ...
}
```

**Why:** The Rust panic runtime interacts poorly with miniextendr's panic handling when panics cross thread boundaries through FFI functions.

**Workaround:** Handle thread errors explicitly rather than propagating panics:
```rust
#[miniextendr]
pub fn safe_threaded_work() -> Result<i32, String> {
    let result = std::thread::spawn(|| {
        // work that might fail
        42
    }).join();

    match result {
        Ok(v) => Ok(v),
        Err(_) => Err("thread panicked".to_string()),
    }
}
```

**Tests:** See `test-errors-more.R` for skipped tests demonstrating this behavior.

See [ERROR_HANDLING.md](ERROR_HANDLING.md) for the full error handling model and [THREADS.md](THREADS.md) for the main-thread invariant.

---

## 6. Testing Coverage

### ~~6.1 No Property-Based Testing~~ RESOLVED

**Status:** Implemented
**Location:** `miniextendr-api/tests/roundtrip_properties.rs`

Property-based roundtrip tests using `proptest` verify `val → SEXP → val` preservation for:
- Scalar types: i32, f64, bool, String, u8
- Option types: Option<i32>, Option<f64>, Option<bool>, Option<String>
- Vector types: Vec<i32>, Vec<f64>, Vec<bool>, Vec<String>, Vec<u8>
- NA-aware vectors: Vec<Option<i32>>, Vec<Option<f64>>, Vec<Option<bool>>, Vec<Option<String>>
- i64 safe-range ([-2^53, 2^53])
- Edge cases: i32 boundaries, f64 special values, empty vectors, all-NA vectors, unicode strings

These run as part of `just test`.

---

### ~~6.2 Trybuild Tests Not Utilized~~ RESOLVED

**Status:** Implemented
**Location:** `miniextendr-macros/tests/ui/`

The trybuild test suite contains 23 compile-fail tests covering:
- Invalid `#[miniextendr]` attribute options
- Type mismatches (non-IntoR returns, non-RNative args)
- Module declaration errors
- Invalid attribute combinations (active on non-R6, etc.)
- Derive macro errors (RNativeType on enum, etc.)
- Trait definition errors (async methods, generic methods, etc.)

These run as part of `just test`.

---

### ~~6.3 Snapshot Testing~~ COVERED BY REGENERATION

**Status:** Exact generated-output checks are implemented

Generated R wrappers do not use an `insta`-style snapshot harness. Instead,
`just wrappers-sync-check` regenerates the wrappers and fails on drift in the
tracked `NAMESPACE` and `man/*.Rd` outputs; R integration tests exercise the
installed wrappers. That checks the actual shipped artifacts, so the absence of
a separate inline snapshot file is not a testing gap.

---

## 7. Documentation Status

### 7.1 User Guides

| Guide | Status |
|-------|--------|
| Getting Started | [docs/GETTING_STARTED.md](GETTING_STARTED.md) |
| Choosing a Class System | [docs/CLASS_SYSTEMS.md](CLASS_SYSTEMS.md) |
| Type Conversions | [docs/TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md) |
| ALTREP Tutorial | [docs/ALTREP.md](ALTREP.md) |
| Error Handling Best Practices | [docs/ERROR_HANDLING.md](ERROR_HANDLING.md) |
| Thread Safety Guide | Covered in Error Handling |
| Building a Package from Scratch | Covered in Getting Started |

### 7.2 API Documentation

| Topic | Status |
|-------|--------|
| Coercion precedence rules | [docs/TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md) |
| NA handling for each type | [docs/TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md) |
| SEXP lifetime rules | [docs/TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md) |
| Feature flag effects | [docs/FEATURES.md](FEATURES.md) |

### 7.3 Example Coverage

| Feature | Example Status | Location |
|---------|----------------|----------|
| R Connections | Complete | `rpkg/src/rust/connection_tests.rs` |
| vctrs custom types | Complete (`percent` class) | `rpkg/src/rust/vctrs_class_example.rs` |
| Cross-package traits | Complete | `tests/cross-package/` (producer.pkg + consumer.pkg) |
| ALTREP lazy vectors | Basic | `rpkg/src/rust/lib.rs` (altrep section) |

---

## Appendix: File Locations

### Macro Implementation
- `miniextendr-macros/src/miniextendr_fn.rs` - Function macro
- `miniextendr-macros/src/miniextendr_impl.rs` - Impl block macro
- `miniextendr-macros/src/factor_derive.rs` - RFactor derive
- `miniextendr-macros/src/rust_conversion_builder.rs` - Parameter conversion
- `miniextendr-macros/src/r_wrapper_builder.rs` - R wrapper generation
- `miniextendr-macros/src/return_type_analysis.rs` - Return type handling

### Core API
- `miniextendr-api/src/from_r.rs` - TryFromSexp implementations
- `miniextendr-api/src/into_r.rs` - IntoR implementations
- `miniextendr-api/src/coerce.rs` - Coercion traits
- `miniextendr-api/src/error.rs` - Error types
- `miniextendr-api/src/externalptr.rs` - ExternalPtr
- `miniextendr-api/src/factor.rs` - RFactor support
- `miniextendr-api/src/dots.rs` - Dots type

### Optional Features
- `miniextendr-api/src/connection.rs` - R connections (feature: `connections`)
- `miniextendr-api/src/vctrs.rs` - vctrs integration (feature: `vctrs`)

### Tests
- `miniextendr-api/tests/` - Rust integration tests
- `miniextendr-macros/tests/` - Macro tests
- `rpkg/tests/testthat/` - R package tests
- `tests/cross-package/` - Cross-package ABI tests
