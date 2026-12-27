# ALTREP in miniextendr

ALTREP (Alternative Representations) is R's system for creating custom vector implementations. miniextendr provides a powerful, safe abstraction for creating ALTREP vectors from Rust.

**Additional Resources**:
- **[Quick Reference](ALTREP_QUICKREF.md)** - One-page cheat sheet
- **[Receiving ALTREP from R](ALTREP_SEXP.md)** - How `SEXP` and `AltrepSexp` parameters handle ALTREP input
- **[Practical Examples](ALTREP_EXAMPLES.md)** - Real-world use cases
- **[Test Suite](../rpkg/tests/testthat/)** - Working examples in `test-altrep*.R`

Shape is independent of storage. For example, return `Altrep(1..7).with_dim([2, 3])` as `Result<RMatrix<i32>, SexpError>`. Use `with_dimnames` to label axes. See [R arrays](RARRAY.md) for checked construction, strided rows and bounded column reads.

## What is ALTREP?

ALTREP allows you to create R vectors with custom internal representations. Instead of storing data in R's native format, you can:

- **Compute elements on demand** (lazy sequences)
- **Reference external data** without copying (zero-copy views)
- **Use compact representations** (constant vectors, arithmetic sequences)
- **Provide optimized operations** (O(1) sum for arithmetic sequences)

## Native vector returns by size

A generated wrapper normally copies a plain `Vec<T>` into R. To let large
results reuse their Rust allocation without changing function signatures,
set a positive decimal byte count in the exporting crate's `Cargo.toml`:

```toml
[package.metadata.miniextendr]
altrep_min_bytes = 131_072  # 128 KiB, an example, not a framework default
```

<!-- docs-examples-check: native-return-policy -->
```rust
use miniextendr_api::{IntoR, SEXP, miniextendr};

#[miniextendr]
pub fn doubled(mut values: Vec<f64>) -> Vec<f64> {
    values.iter_mut().for_each(|v| *v *= 2.0);
    values
}

#[miniextendr]
pub fn copied(values: Vec<f64>) -> SEXP {
    values.into_sexp() // explicitly copy into an ordinary R vector
}
```

With this setting, `doubled` can transfer the output at 16,384 doubles or
more. It still copies the **input** into a Rust `Vec`. To keep an existing R
object instead, take and return `RVector<T>`.

The threshold is inclusive and counts `len * size_of::<T>()`, not reserved
capacity. A `Vec` with more spare slots than live elements still copies, so
returning a truncated scratch buffer does not keep all that space alive.
`Box<[T]>` follows the same rule. `Some`, `Nullable` and successful `Result`
returns forward the choice. Absent containers and errors are unchanged.

Only `i32`, `f64`, `u8`, `RLogical` and `Rcomplex` have this automatic path.
Borrowed slices, `Vec<bool>`, strings, optional **elements**, nested conversions
and explicit `IntoR` calls keep their existing behavior. Use `Altrep(values)`
for an explicit ALTREP result at any size. A transfer uses the same native
class, copy-on-write and value serialization as that explicit return.

Choose the cutoff for the package's workload. Transferring avoids a second
payload allocation but retains Rust heap memory that R's GC does not count.
Many large, short-lived results can therefore increase peak memory. Operations
that repeatedly enter an ALTREP callback can cost more than an eager copy.
Do not explicitly [unload the DLL](THREADS.md#unload) with live ALTREP objects.
Omit the key to keep ordinary native returns independent of the DLL.

## Quick Start

Here's a minimal ALTREP example - a constant integer vector using the field-based derive (simplest approach):

```rust
use miniextendr_api::prelude::*;

// 1. Define your data type with derive - generates everything
#[derive(AltrepInteger)]
#[altrep(len = "len", elt = "value", class = "ConstantInt")]
pub struct ConstantIntData {
    value: i32,
    len: usize,
}

// 2. Export a constructor
#[miniextendr]
pub fn constant_int(value: i32, n: i32) -> SEXP {
    let data = ConstantIntData { value, len: n as usize };
    data.into_sexp()
}
```

Usage in R:
```r
x <- constant_int(42L, 1000000L)  # Creates 1M-element vector using O(1) memory
x[1]     # 42
x[500]   # 42
sum(x)   # 42000000 (uses default R sum)
```

---

## A Vector from a Slice Field

A struct with one array, `Vec<T>`, `Box<[T]>`, `&'static [T]` or
[shared snapshot](#shared-snapshots) field becomes an R vector with a bare
`#[derive(Altrep)]`. The element type picks the vector:

| Element | R vector |
|---|---|
| `i32`, `f64`, `u8`, `RLogical`, `Rcomplex`, a `#[derive(RNativeType)]` newtype | that type; R reads the Rust slice in place |
| `bool` | logical |
| `String` | character |
| a `#[derive(RFactor)]` enum | factor, with the enum's levels |
| a `#[derive(MatchArg)]` enum | character (the choice names) |
| `Option<T>` for `f64`, `Rcomplex`, `bool`, `RLogical`, `String` or a derived enum | the same vector, with `None` read as `NA` |

<!-- docs-examples-check: slice-field -->
```rust
use miniextendr_api::{Altrep, RFactor, miniextendr};

#[derive(Clone, Copy, RFactor)]
pub enum Die {
    One,
    Two,
    Three,
    Four,
    Five,
    Six,
}

/// A factor in R, with the levels One to Six.
#[derive(Altrep)]
pub struct Dice<const N: usize>([Die; N]);

#[miniextendr]
pub fn roll() -> Dice<3> {
    Dice([Die::Two, Die::Six, Die::One])
}
```

Any other element type is a compile error that names these options. For a
mapping only you know, implement `Coerce` for the element and derive the
family you want: `Coerce<i32>` with `AltrepInteger`, `Coerce<f64>` with
`AltrepReal`, `Coerce<Rboolean>` with `AltrepLogical`, `Coerce<u8>` with
`AltrepRaw`, `Coerce<Rcomplex>` with `AltrepComplex`, or `AsRef<str>` with
`AltrepString`. An element that already is the family's type (`i32` under
`AltrepInteger`) is read in place.

<!-- docs-examples-check: slice-field -->
```rust
use miniextendr_api::{AltrepInteger, Coerce};

impl Coerce<i32> for Die {
    fn coerce(self) -> i32 {
        match self {
            Die::One => 1,
            Die::Two => 2,
            Die::Three => 3,
            Die::Four => 4,
            Die::Five => 5,
            Die::Six => 6,
        }
    }
}

/// The pips, as an integer vector.
#[derive(AltrepInteger)]
pub struct Pips<const N: usize>([Die; N]);
```

The rest of the rules:

- **Which field.** A struct with several slice fields names one with
  `#[altrep(field = "name")]`; a tuple index (`field = "1"`) works too.
  `#[r_data]` fields are never read.
- **Writes.** R writes in place into an owned field of native elements. A
  `&'static [T]` field, and any field of non-native elements, is copied into
  an R vector the first time R asks to write, and R reads that copy from
  then on, so the Rust data is never written.
- **Generic structs.** Const and type parameters work: each instantiation is
  its own R class, named by the class name and the parameters (`Dice_3`),
  registered the first time a value of it converts. `#[altrep(serialize)]`
  is refused on a generic struct (#2364): R saves its vectors as plain
  vectors (a factor as a factor).
- **Lifetimes.** A lifetime parameter is refused: R keeps the struct in an
  external pointer, which needs `'static` data.
- **Registration only.** `#[derive(Altrep)]` with `#[altrep(manual)]` only
  registers the class, for a struct that implements the ALTREP traits itself.
  Without `manual`, such a struct gets a "conflicting implementations" error
  for `AltrepLen` that names `AltrepSlice` if it has a slice field, or "has
  none" if it doesn't; `manual` is the fix for both.
- **Other fields.** Deques, heaps, lists, sets and maps work too: see
  [Collection fields](#collection-fields).

### Shared snapshots

Use `Rc<Vec<T>>` or `Arc<Vec<T>>` for a growable producer, or `Rc<[T]>` or
`Arc<[T]>` for a fixed slice. The bare and family derives infer snapshot
semantics from the field. No `Clone` on the struct or duplication option is
needed.

<!-- docs-examples-check -->
```rust
use miniextendr_api::Altrep;
use std::rc::Rc;

pub struct Game {
    rolls: Rc<Vec<i32>>,
}

#[derive(Altrep)]
pub struct Rolls(Rc<Vec<i32>>);

impl Game {
    pub fn rolls(&self) -> Rolls {
        Rolls(Rc::clone(&self.rolls))
    }

    pub fn roll(&mut self, value: i32) {
        Rc::make_mut(&mut self.rolls).push(value);
    }
}
```

Return `Rolls` directly to R. It owns a strong reference to that generation,
not a borrow of `Game`. The game can grow or be dropped while R still uses
its snapshot. `Rc::make_mut` reuses exclusive storage or detaches before
changing a generation other snapshots still own.

- **Reads:** element and region callbacks read the source without copying the
  whole vector. The generated `RollsRef` borrows that source, not later R
  edits. There is no `RollsMut`. To read R's current values use normal vector
  conversion. `Arc` does not permit R callbacks on a worker thread.
- **Pointers:** a numeric pointer probe returns null until materialization.
  The first pointer request, even read-only, creates a private R vector in
  data2. Subsequent requests use the same storage. A pointer never aliases the
  producer. A pointer is not a Rust borrow: keep its R vector rooted and do
  not hold Rust slices across R calls that could write through it.
- **Duplication:** R can share the immutable source in data1. Each header has
  independent attributes and its own cache, including string writes. A copy
  made after materialization copies the current cache. `x[3:1] <- x` must
  still reverse three elements, not overwrite the input while reading it.
- **Serialization:** by default R saves the current vector values, not the
  live Rust producer or its sharing relationships.

### Collection fields

The same derives read a standard collection. The struct keeps the collection
as it is, and R sees the elements in the collection's own order.

| Field | Order in R | An element read |
|---|---|---|
| `VecDeque<T>` | front to back | reads the ring |
| `BinaryHeap<T>` | the heap's backing order, not sorted | reads the heap's slice |
| `LinkedList<T>`, `BTreeSet<T>`, `HashSet<T>` | iteration order | reads an index |
| `BTreeMap<String, V>`, `HashMap<String, V>`, `IndexMap<String, V>` | iteration order; the keys are the names | reads an index |
| `Cow<'static, [T]>` | slice order | reads the slice |

<!-- docs-examples-check -->
```rust
use std::collections::{BTreeMap, BTreeSet};
use miniextendr_api::{Altrep, AltrepReal};

/// A character vector, in tree order.
#[derive(Altrep)]
pub struct Tags(BTreeSet<String>);

/// A named double vector.
#[derive(AltrepReal)]
#[altrep(field = "prices")]
pub struct Prices {
    pub currency: String,
    pub prices: BTreeMap<String, f64>,
}
```

- **The index.** A list, set or map has no element `i`. Its first element read
  walks the collection once and keeps the R value of each element in Rust. The
  length never needs the walk, and duplicates share the index. A `HashMap` or
  `HashSet` has a different order in every run: use the tree, or an
  `IndexMap`, when the order matters.
- **Names.** A map's names are a lazy character vector of their own. No key is
  copied until R reads a name.
- **Writes.** All of these are snapshots, like the shared slices above: R
  writes to its own copy. `TagsRef` reads the Rust struct, and there is no
  `TagsMut`.
- **Options.** A list, set or map field takes `class`, `field` and `dataptr`.
  The other options need the struct's own ALTREP methods and are refused.
- **Key types.** R names are strings, so only maps with `String` keys count.

To return a collection you no longer need in Rust, no struct is needed: see
[Standard collections](#standard-collections).

### Projected slices

An existing `ExternalPtr<Game>` can expose `Game::rolls: Vec<i32>` without
changing the game to use `Rc` or cloning the vector in the getter.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{ExternalPtr, SliceView, miniextendr};

#[derive(ExternalPtr)]
pub struct Game { rolls: Vec<i32> }

#[miniextendr]
pub fn rolls(game: ExternalPtr<Game>) -> SliceView<Game, i32> {
    game.slice_view(|g| &g.rolls)
}
```

A `SliceView` holds a rooted handle and a field selector, not a `&[T]`.
It borrows the owner once per element or region read. Before granting the
next exclusive borrow, even one editing an unrelated field, the owner saves
the old R values for each surviving view. Each view then releases its owner.
A dropped view costs no copy: the owner tracks it weakly. Separate calls to
`slice_view` create separate snapshots. Prefer [shared snapshots](#shared-snapshots)
when you control the storage and often return the same large field.

Select a stable slice and mutate it **only through checked exclusive owner
access**. A selector whose result changes with time, interior mutability,
or a raw write bypasses the snapshot mechanism. For a live child rather
than an R value, use a [read-only field handle](EXTERNALPTR.md#read-only-field-handles).

The slice follows `AltrepElement` rules, including factors and `MatchArg`.
Neither the owner nor the element needs `Clone`. R pointers refer to private
materialized storage, never the owner's field. R assignment cannot change
the owner; `saveRDS` records current vector values, not the owner or selector.

---

## Choosing ALTREP vs Regular Conversion

miniextendr offers two conversion paths for Rust data:

### Regular Conversion (IntoR) - Copy to R

```rust
#[miniextendr]
fn get_data() -> Vec<i32> {
    vec![1, 2, 3, 4, 5]
}
// Or explicitly: vec.into_sexp()
```

**Behavior**:
- Data is copied to R's heap
- Original Vec is dropped
- R owns a regular integer vector (INTSXP)
- O(n) memory copy, O(n) memory allocation

**Best for**:
- Small data (<1000 elements)
- Data R will modify
- Temporary results
- When simplicity matters

### ALTREP Conversion (IntoRAltrep) - Move the vector

```rust
use miniextendr_api::prelude::*;

#[miniextendr]
fn get_data() -> SEXP {
    let vec = vec![1, 2, 3, 4, 5];
    vec.into_sexp_altrep()
}
// Or: Altrep(vec).into_sexp()
```

**Behavior**:
- R takes ownership of the Rust vector through an external pointer, without copying its elements.
- R can read native integers directly from the original allocation.
- `Altrep<Vec<T>>` also works for [derived `RFactor` and `MatchArg` enums](ENUMS_AND_FACTORS.md#move-a-vector-into-altrep). R reads codes or strings on demand. A contiguous pointer request materializes a private R buffer for these types.
- Duplication and writes preserve R value semantics and can require a copy.

**Best for**:
- Large vectors (>1000 elements)
- Lazy evaluation (compute on access)
- External data (files, APIs, databases)
- Zero-copy requirements

### Optional elements

Use `#[miniextendr(prefer = "lazy")]` on a function returning `Vec<Option<T>>`
to move the vector into R without first building an R buffer of values.
The explicit marker `Altrep<Vec<Option<T>>>` works too. Boxed slices and
fixed arrays use the same element rules. `None` is an R missing value, not
`NULL`, an extra factor level or the string `"NA"`.

<!-- docs-examples-check: optional-altrep -->
```rust
use miniextendr_api::{Altrep, RFactor, miniextendr};

#[derive(RFactor)]
pub enum Grade { Pass, Fail }

#[miniextendr]
pub fn grades() -> Altrep<Vec<Option<Grade>>> {
    Altrep(vec![Some(Grade::Pass), None, Some(Grade::Fail)])
}

#[miniextendr(prefer = "lazy")]
pub fn measurements() -> [Option<f64>; 3] {
    [Some(1.0), None, Some(f64::NAN)]
}
```

R reads `grades()` as a factor with levels `Pass` and `Fail`. The levels are
present even on an empty vector. `MatchArg` enums produce character vectors.
For doubles, `None` is `NA_real_` and an ordinary `NaN` stays `NaN`. For
`bool`, `RLogical`, `Rcomplex` and `String`, the result is logical, logical,
complex and character respectively. R raw vectors have no missing sentinel.

**Optional integers need a scan.** `Altrep<Vec<Option<i32>>>` uses the same
rule as eager conversion: R gets integers unless any `Some(i32::MIN)` is
present. In that case the *whole* result is double, so `-2147483648` and
`NA_real_` are distinct. R requires the vector type at creation. The scan
can take O(n) time but does not allocate a second element buffer. Use the
owned return form for this conversion, not a slice-field derive: each
derived class has one fixed R type. Bare `i32` retains its native sentinel.

Rust `Option` slots are never exposed as R storage. R reads elements on
demand; requesting a contiguous numeric pointer materializes a private R
buffer. Subsequent reads and serialization see R's edits.

### Performance Comparison (Measured)

**Pure Creation (No Access)**:
| Size | Copy | ALTREP | Speedup |
|------|------|--------|---------|
| 100 | 0.33 ms | 0.42 ms | 0.8x (copy faster) |
| 1,000 | 0.43 ms | 0.50 ms | 0.9x (similar) |
| 100,000 | 0.44 ms | 0.42 ms | 1.0x (similar) |
| 1,000,000 | 0.44 ms | 0.20 ms | **2.2x faster** |
| 10,000,000 | 4.16 ms | 1.90 ms | **2.2x faster** |

**Partial Access (Create 1M, Access First 10)**:
| Size | Copy | ALTREP | Speedup |
|------|------|--------|---------|
| 10,000 | 0.02 ms | 0.02 ms | 1.0x |
| 100,000 | 0.06 ms | 0.02 ms | **3.0x faster** |
| 1,000,000 | 0.42 ms | 0.20 ms | **2.1x faster** |
| 10,000,000 | 4.28 ms | 0.08 ms | **53.5x faster** |

**Memory**:
- Copy (1M elements): R heap +3.8 MB
- ALTREP (1M elements): R heap +0.0 MB (data in Rust heap)

*Benchmarks run on Apple M-series, R 4.5. Your results may vary.*

### Decision Guide

```text
Is your data > 1000 elements?
├─ Yes → Use .into_sexp_altrep()
└─ No
   └─ Will R modify it?
      ├─ Yes → Use .into_sexp() (copy)
      └─ No → Either works, .into_sexp() is simpler
```

### Examples

<!-- docs-examples-check -->
```rust
use miniextendr_api::{miniextendr, Altrep, RVector, SexpError};

// With the default package settings, return a small ordinary R vector.
#[miniextendr]
pub fn get_config() -> Vec<i32> {
    vec![1, 2, 3]
}

// Transfer the existing allocation to an ALTREP owner.
#[miniextendr]
pub fn get_large_data() -> Altrep<Vec<i32>> {
    Altrep(vec![0; 1_000_000])
}

// A one-pass iterator computes and caches the requested prefix.
#[miniextendr]
pub fn square_roots(n: i32) -> Result<RVector<f64>, SexpError> {
    RVector::lazy((0..n).map(|i| f64::from(i).sqrt()))
}

// A compact range can jump to any element without generating a prefix.
#[miniextendr]
pub fn int_range(from: i32, to: i32) -> Altrep<std::ops::Range<i32>> {
    Altrep(from..to)
}
```

### Migration from `Altrep(...)` to `.into_sexp_altrep()`

Both forms are equivalent and compile to identical code:

```rust
// Old style (still works!)
return Altrep(vec).into_sexp();

// New style (more explicit)
return vec.into_sexp_altrep();

// Both are valid - use whichever is clearer
```

---

## Architecture Overview

miniextendr's ALTREP system uses a single-struct pattern with two derive paths:

```text
┌─────────────────────────────────────────────────────────────────┐
│  Path A: Field-based derive (simplest)                          │
│  #[derive(AltrepInteger)] + #[altrep(len, elt, class)]         │
│  Generates EVERYTHING: traits, registration, IntoR, Ref/Mut    │
└─────────────────────────────────────────────────────────────────┘

┌─────────────────────────────────────────────────────────────────┐
│  Path B: Manual data traits (still one derive)                  │
│  #[derive(AltrepInteger)] + #[altrep(manual, class = "...")]    │
│  Generates registration (TypedExternal, RegisterAltrep, IntoR)  │
│  AND the low-level bridge. YOU implement AltrepLen, Alt*Data.   │
└─────────────────────────────────────────────────────────────────┘
                              ↓
┌─────────────────────────────────────────────────────────────────┐
│  High-Level Data Traits (you implement, or derive generates)    │
│  AltrepLen, AltIntegerData, AltRealData, etc.                   │
│  Safe, idiomatic Rust - no raw SEXP handling                    │
└─────────────────────────────────────────────────────────────────┘
                              ↓
┌─────────────────────────────────────────────────────────────────┐
│  Low-Level Traits (auto-generated unless #[altrep(no_lowlevel)])│
│  Implements Altrep, AltVec, AltInteger traits                   │
└─────────────────────────────────────────────────────────────────┘
```

No wrapper struct is needed. The data struct registers directly with R.

Path B used to be spelled with the generic `#[derive(Altrep)]` plus an explicit
`impl_alt*_from_data!(MyType)` call. The bare `#[derive(Altrep)]` now reads a
slice field (see [A Vector from a Slice Field](#a-vector-from-a-slice-field));
registration alone is `#[derive(Altrep)]` with `#[altrep(manual)]`. The macro
call still exists (it is what
`#[altrep(no_lowlevel)]` falls back to — see [Low-Level Trait
Macros](#low-level-trait-macros)), but every example below now uses the
per-family derive (`AltrepInteger`, `AltrepReal`, ...) with `#[altrep(manual)]`
instead: same registration, but the derive also auto-emits the low-level
bridge, so you never write the macro call yourself.

---

## R defaults and the miniextendr bridge

The defaults below were checked against R-devel's
[`src/main/altrep.c`](https://github.com/r-devel/r-svn/blob/cf22bdfad2161aa9b2f8e79b786b68588936d722/src/main/altrep.c)
on 2026-10-10. They are the defaults installed by R, before miniextendr registers
its callbacks.

| Callback / class | R default |
|---|---|
| All classes: `Length` | Error: the class must supply a length. |
| All classes: `Serialized_state`, `Duplicate`, `Coerce` | C null pointer, requesting the caller's ordinary-vector fallback. `Unserialize` itself errors. |
| All classes: `Inspect` | False, requesting ordinary inspection. |
| Vector `Dataptr` | Error. R does **not** provide an automatic materializer here. |
| `Dataptr_or_null`, `Extract_subset` | C null pointer. A declined subset must not return the R `NULL` object. |
| Integer, real, logical, raw, complex: `Elt` / `Get_region` | `Elt` reads through `DATAPTR`; `Get_region` loops through element access. Supplying a lazy `Elt` avoids forcing a pointer for region access. |
| Integer, real, logical, string: sortedness / missingness | Unknown sortedness and no guarantee of being NA-free. Raw and complex have no such callbacks. |
| Integer and real: `Sum`, `Min`, `Max`; logical: `Sum` | C null pointer, requesting ordinary reduction. |
| String and list: `Elt` / `Set_elt` | Error. Registering an element reader does not install a writer. Lists also have a separate erroring `Dataptr` default. |

Miniextendr's standard atomic bridge installs a materializing `Dataptr`
callback. When the backing value cannot supply a pointer, the bridge fills an
R vector and roots it in data2. Subsequent element, region, length, reduction
and serialization paths must agree with that cache. This is a framework
contract, not an R default; see [Bridge cache contract](#bridge-cache-contract).

### Numeric summaries without a full buffer

Use ordinary R calls on integer and double ALTREPs. For a projected numeric
column, `min(x)`, `max(x)`, integer `sum(x)` and the hints used by `anyNA(x)`
and `is.unsorted(x)` can scan the column under one owner borrow. They don't
request a flat pointer, read sibling fields, or save a result for later calls.
The same scans work on native buffers and split deques. A direct write changes
what the next scan sees. Once R can write to a separate cache, the bridge
instead lets R read the current values there.

These are shortcuts, not promises of constant time. R can scan again when a
hint cannot answer the question, for example for strict ordering or when
missing values are present. Both `NA_real_` and `NaN` count as missing.
`min` and `max` leave empty results to R for the usual warnings. For stored
doubles, `sum` uses R's own accumulator (which can have more precision than a
Rust `f64`); it can read a projected column in bounded regions. A custom
provider or arithmetic sequence can still supply a specialized `Sum` method.

For `Range<i32>` and `Range<i64>`, the values representable as nonmissing R
integers form a single interval. With `na.rm = TRUE`, `sum`, `min` and `max`
use its endpoints without scanning. An empty interval sums to zero; R handles
empty extrema so its usual warnings still appear. For `Range<f64>`, `sum`
uses the endpoint formula only when every term and partial sum is known to
be exact. Otherwise R sums the rounded values in regions without building a
full buffer.

For a Rust reduction, `RVector::try_fold` takes decoded values in index order.
For example, `x.try_fold(0.0, |acc, v| Ok(acc + v))` on `RVector<f64>`
uses Rust `f64` addition, not R's `sum` rules. The reader copies at most 256
slots into Rust storage before calling the reducer, so it can safely call R.
This bounds the reader's scratch space, not a one-pass provider's prefix cache.
Use `x.iter().try_fold(...)` if the provider must not be read ahead.

### Containers, ownership, and views

| Rust representation | Suitable R exposure | Required ownership rule |
|---|---|---|
| Owned `Vec<T>` / `Box<[T]>`, native element layout | Explicit ALTREP can retain the allocation; ordinary `IntoR` copies. | Once a pointer escapes, keep its allocation valid and preserve R aliasing semantics. |
| `Cow<[T]>` | Borrow for reads, own on writes through `to_mut()`. | Borrowed storage must remain rooted/alive. Deserialization must own its decoded data unless it explicitly retains the serialized state. |
| Iterator | `RVector::lazy(iter)` or `RVector::lazy_prefix(iter, n)` for atomic values, text or list children. | Shares a stable prefix and serializes values. Use a custom class for a different replay or skipping policy. |
| `HashMap<String, V>` | A named list ([`Altrep<HashMap<..>>`](#standard-collections)) or a named vector ([a map field](#collection-fields)). | Hash buckets have no element `i`: names and values come from one walk, so they line up. |
| `Read` / `Write` / `Seek` | A connection for stream semantics. | Preserve EOF, failure and position semantics; a stream is not inherently a random-access R vector. |

A `Vec` can grow before exposing its buffer, and a later callback can retrieve
the new pointer from the owning value. A replacement function that re-enters Rust
can grow the owned buffer; subsequent
`Length`, `Elt` and `Dataptr` callbacks can then expose the current allocation.
This requires a coordinated `Duplicate` policy: R can duplicate before invoking
the setter, and the default duplication may materialize an ordinary R vector.
A live-view class can deliberately preserve its owner, while a value class can
duplicate its ALTREP state and detach the storage on write. The latter must keep
an existing alias unchanged.

The derives offer `#[altrep(duplicate = "clone")]` for value semantics. It
requires `Clone`, clones the data1 ExternalPtr owner, and copies the
authoritative data2 cache, including a partial string cache. The copy stays
ALTREP, and R's default `DuplicateEX` copies the attributes onto it, so
`y <- x; y[1] <- 0L` leaves `x` unchanged. Omitting the option keeps R's
default. It composes with `dataptr`, `subset` and `serialize`; `no_lowlevel`
leaves the policy to your own `Altrep` impl.

A custom `Clone` must detach buffers exposed for R writes. `Vec` and owned
`Cow` clones do this; simply sharing an `Rc` allocation is not sufficient.

Derive-generated string and list classes take R's element writes
(`x[[i]] <- v`) without a `Dataptr`. The first write copies the values into a
plain vector in data2; from then on element reads, `Duplicate` and
serialization use it, and the Rust data stays as it was. So under
`duplicate = "clone"` a copy that R writes to stays ALTREP and leaves the
original unchanged, and a list or string saved after a write restores as an
ordinary vector holding the written values.

There is no derive option that returns the original object from `Duplicate`.
R's `DuplicateEX` then leaves the attributes alone, so every copy R makes is
the same SEXP: `y[1] <- 0L` writes into `x`, `names(y) <- ...` and
`class(y) <- ...` rename and reclass `x`, `as.vector(y)` strips `x`'s names,
and a function that modifies its argument modifies the caller's vector. A
hand-written `no_lowlevel` `Duplicate` can still do this, as the live view in
`tests/altrep/altrep_assignment.rs` does, but it gives up R's value semantics.
Sharing writable storage even between distinct headers breaks overlapping
assignment and sorting. Use [shared snapshots](#shared-snapshots) instead.

`AltrepBuffer<T>` is a growable native owner. Return
`Altrep(AltrepBuffer::new(values))` for `i32`, `f64`, `u8`, `Rcomplex` or
`RLogical`. The built-in classes clone on R duplication and serialize the
current values. How you edit a buffer is a separate choice:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{Altrep, AltrepBuffer};

fn appended(source: &AltrepBuffer<i32>, value: i32) -> Altrep<AltrepBuffer<i32>> {
    Altrep(source.edit_copy(|v| v.push(value)))
}

fn append_in_place(source: &mut AltrepBuffer<i32>, value: i32) {
    source.edit_in_place(|v| v.push(value));
}
```

**For repeated updates, use `edit_copy` and reassign the result in R.**
It always copies the current values, including R's writes, but none of the
previous allocations. Returning a fresh ALTREP leaves aliases unchanged and
lets R collect the old object when its last reference is gone. The new
object does not inherit R attributes. Set any needed attributes to match
its new length.

**Use `edit_in_place` only when every binding of the same object should
see the change.** This does not share writes across R duplicates. Before
pointer exposure the edit can reuse the allocation. After exposure it
copies the current values and retains the old allocation. R gives no notice
when a pointer expires, so alternating pointer requests and in-place edits
keeps one allocation per round until the owner is dropped
([#2052](https://github.com/A2-ai/miniextendr/issues/2052)). Do not resize
in place if it would invalidate names, dimensions or other attributes.

A native owner that controls **all** pointer users can call
`unsafe { buffer.release_exposed() }` after the last use of every old and
current pointer. This frees earlier allocations and lets the next edit
reuse the current allocation. Another pointer request starts retention
again. Neither an R call returning nor a collection proves that pointers
have expired. Keep the default behavior if any pointer could still be used.

Both duplication hooks are available today: implement `Altrep::duplicate` with
`HAS_DUPLICATE = true`, or `duplicate_ex` with `HAS_DUPLICATE_EX = true`.
The bridge registers those callbacks conditionally. R's default `DuplicateEX`
delegates to `Duplicate` and handles attributes on a returned copy; overriding
`DuplicateEX` means handling those attributes yourself. With a per-family derive,
`#[altrep(manual, no_lowlevel)]` leaves the low-level policy to your implementation.

R's own wrapper classes coordinate duplication with a data lock once a pointer
has been exposed (see
[`wrapper_Duplicate` and `wrapper_Dataptr`](https://github.com/r-devel/r-svn/blob/dcf54523d4f2d46295d3e817753b65da1de68928/src/main/altclasses.c#L1456-L1608)).
This is a useful model for ordinary value semantics: preserve the old object's
buffer and mutate a detached replacement. A live-view class has explicit
reference semantics and needs a more restrictive pointer/borrow protocol.

After an in-place edit detaches storage, an earlier pointer still refers to
**the old allocation at its old length**. Writes through it cannot update
the edited values. End Rust borrows before the edit and reacquire pointers
and lengths together afterwards.

Current design follow-ups include composing container duplication and mutation
policies [#1924](https://github.com/A2-ai/miniextendr/issues/1924), native-newtype
vector conversion coherence
[#1684](https://github.com/A2-ai/miniextendr/issues/1684), lifetimes tied to rooted
R inputs [#1427](https://github.com/A2-ai/miniextendr/issues/1427).

## Sidecars in callbacks

An ALTREP struct can hold R values in `#[r_data] Sidecar<T>` fields, as an
`ExternalPtr` struct can. The values live in the protection list of the data1
owner, so the ALTREP vector keeps them alive. The derive emits only the Rust
accessors: `T::field(&ptr)`, and `T::set_field(&mut ptr, value)` with `mut`.
An ALTREP vector has no R field methods, so `#[r_data]` takes only `ref` and
`mut`.

When a callback needs a sidecar, name a reader on the family derive. Implement
`AltrepLen` and the matching `Alt*Data` trait on the generated reader instead
of on the stored struct. For example, given an integer source:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{AltrepInteger, RNativeType, SEXP, SexpExt};
use miniextendr_api::altrep_data::{AltIntegerData, AltrepLen};
use miniextendr_api::externalptr::Sidecar;

#[derive(AltrepInteger)]
#[altrep(reader = SidecarReader)]
struct SidecarVector {
    #[r_data(ref)]
    values: Sidecar<SEXP>,
}

impl AltrepLen for SidecarReader<'_> {
    fn altrep_len(&self) -> usize {
        SidecarVector::values(&self.owner).len()
    }
}

impl AltIntegerData for SidecarReader<'_> {
    fn elt(&self, i: usize) -> i32 {
        i32::elt(SidecarVector::values(&self.owner), i.try_into().unwrap())
    }
}
```

`self.owner` is an `ExternalPtrRef<'_, SidecarVector>`: read Rust fields
through it directly, and pass `&self.owner` to the stored type's sidecar
getters. Each read borrows the current owner for that callback only. A nested
read gets its own owner. Region and summary methods use the same receiver,
so a bulk method can fetch a sidecar once before its loop.

`reader` implies manual data traits and requires the default `r_unwind`
guard and generated low-level callbacks. Don't specify field selectors.
The bridge handles materialization and R edits. The default integer pointer
path fills a separate R buffer, not the source vector. Custom pointer,
subset and serialization methods still belong to the stored type, not to
the temporary reader. See `rpkg/src/rust/altrep_sidecar_tests.rs`.

A class whose callbacks read only Rust fields can still use a sidecar to keep
an R value alive. A `duplicate = "clone"` copy clones the handle, so the copy
holds the same R values. Serialization never includes sidecars: R saves the
class's serialized state, or else the values.

## High-Level Data Traits

### Core Trait: `AltrepLen`

Every type using the high-level bridge implements `AltrepLen`:

```rust
impl AltrepLen for MyData {
    fn altrep_len(&self) -> usize {
        // Return the vector length
    }
}
```

### Type-Specific Traits

| R Vector Type | Rust Trait | Required Method |
|---------------|------------|-----------------|
| `integer` | `AltIntegerData` | `fn elt(&self, i: usize) -> i32` |
| `numeric` | `AltRealData` | `fn elt(&self, i: usize) -> f64` |
| `logical` | `AltLogicalData` | `fn elt(&self, i: usize) -> Logical` |
| `raw` | `AltRawData` | `fn elt(&self, i: usize) -> u8` |
| `character` | `AltStringData` | `fn elt(&self, i: usize) -> Option<&str>` |
| `complex` | `AltComplexData` | `fn elt(&self, i: usize) -> Rcomplex` |
| `list` | `AltListData` | `fn elt(&self, i: usize) -> SEXP` |

### Optional Methods

Each trait provides optional methods you can override:

```rust
impl AltIntegerData for MyData {
    fn elt(&self, i: usize) -> i32 {
        // Required: element access
    }

    fn no_na(&self) -> Option<bool> {
        // Optional: NA hint (enables optimizations)
        Some(true)  // No NAs in this vector
    }

    fn is_sorted(&self) -> Option<Sortedness> {
        // Optional: sortedness hint
        Some(Sortedness::Increasing)
    }

    fn sum(&self, na_rm: bool) -> Option<i64> {
        // Optional: O(1) sum (instead of element-by-element)
        Some(self.formula_based_sum())
    }

    fn min(&self, na_rm: bool) -> Option<i32> {
        // Optional: O(1) min
        Some(self.known_minimum())
    }

    fn max(&self, na_rm: bool) -> Option<i32> {
        // Optional: O(1) max
        Some(self.known_maximum())
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [i32]) -> usize {
        // Optional: bulk element access. The default fills from elt() in a
        // loop (shown here); override when a block can be filled cheaper
        // than n independent elt() calls. Clamp, fill, and return the count
        // written — see ALTREP_GET_REGION.md for the contract and patterns.
        let n = len.min(buf.len()).min(self.altrep_len().saturating_sub(start));
        for (k, slot) in buf[..n].iter_mut().enumerate() {
            *slot = self.elt(start + k);
        }
        n
    }
}
```

---

## Example: Arithmetic Sequence

A lazy arithmetic sequence that computes elements on demand. This uses the manual data-traits pattern (`#[altrep(manual)]` on the `AltrepReal` derive) since we need custom trait implementations with optimization hints:

```rust
#[derive(miniextendr_api::AltrepReal)]
#[altrep(manual, class = "ArithSeq")]
pub struct ArithSeqData {
    start: f64,
    step: f64,
    len: usize,
}

impl AltrepLen for ArithSeqData {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltRealData for ArithSeqData {
    fn elt(&self, i: usize) -> f64 {
        self.start + (i as f64) * self.step
    }

    fn no_na(&self) -> Option<bool> {
        Some(true)  // Arithmetic sequences never produce NA
    }

    fn is_sorted(&self) -> Option<Sortedness> {
        if self.step < 0.0 {
            Some(Sortedness::Decreasing)
        } else {
            Some(Sortedness::Increasing)
        }
    }

    fn sum(&self, _na_rm: bool) -> Option<f64> {
        // O(1) sum using arithmetic series formula: n*(first+last)/2
        let last = self.start + (self.len - 1) as f64 * self.step;
        Some(self.len as f64 * (self.start + last) / 2.0)
    }
}

// No explicit `impl_altreal_from_data!` call needed — `#[altrep(manual)]`
// on the `AltrepReal` derive auto-emits the low-level bridge.

#[miniextendr]
pub fn arith_seq(from: f64, to: f64, length_out: i32) -> SEXP {
    let len = length_out as usize;
    let step = if len > 1 { (to - from) / (len - 1) as f64 } else { 0.0 };
    ArithSeqData { start: from, step, len }.into_sexp()
}
```

---

## Lazy Materialization

For cases where you want lazy computation but also need to support `DATAPTR`:

```rust
use miniextendr_api::prelude::*;
use miniextendr_api::altrep_data::AltrepDataptr;

#[derive(AltrepInteger)]
#[altrep(manual, dataptr, class = "LazyIntSeq")]
pub struct LazyIntSeqData {
    start: i32,
    step: i32,
    len: usize,
    materialized: Option<Vec<i32>>,  // Lazily allocated
}

impl AltrepLen for LazyIntSeqData {
    fn altrep_len(&self) -> usize { self.len }
}

impl AltIntegerData for LazyIntSeqData {
    fn elt(&self, i: usize) -> i32 {
        // Compute on-the-fly (no materialization needed)
        self.start.saturating_add((i as i32).saturating_mul(self.step))
    }
}

impl AltrepDataptr<i32> for LazyIntSeqData {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        // Materialize on first DATAPTR access
        if self.materialized.is_none() {
            let data: Vec<i32> = (0..self.len)
                .map(|i| self.start.saturating_add((i as i32).saturating_mul(self.step)))
                .collect();
            self.materialized = Some(data);
        }
        self.materialized.as_mut().map(|v| v.as_mut_ptr())
    }

    fn dataptr_or_null(&self) -> Option<*const i32> {
        // Return pointer only if already materialized
        // Returning None tells R to use elt() instead
        self.materialized.as_ref().map(|v| v.as_ptr())
    }
}

// No explicit `impl_altinteger_from_data!` call — the `dataptr` key on
// `#[altrep(manual, dataptr, ...)]` auto-emits the low-level bridge wired to
// the `AltrepDataptr<i32>` impl above.
```

**Key behaviors:**
- `elt()` always works, no allocation needed
- `dataptr_or_null()` returns `None` until materialized
- `dataptr()` allocates on first call, caches result
- Operations like `x + y` trigger `dataptr()`, causing materialization

---

## Serialization Support

R already saves the current values by default. To save a **recipe** and
recreate a lazy object instead, add `serialize`
to the derive attribute from the previous section —
`#[altrep(manual, dataptr, serialize, class = "LazyIntSeq")]` — and implement
`AltrepSerialize`:

```rust
use miniextendr_api::altrep_data::AltrepSerialize;

impl AltrepSerialize for LazyIntSeqData {
    fn serialized_state(&self) -> SEXP {
        // Return a serializable representation (typically a simple vector)
        unsafe {
            use miniextendr_api::SEXPTYPE;
            use miniextendr_api::sys::{Rf_allocVector, SET_INTEGER_ELT};
            let state = Rf_allocVector(SEXPTYPE::INTSXP, 3);
            SET_INTEGER_ELT(state, 0, self.start);
            SET_INTEGER_ELT(state, 1, self.step);
            SET_INTEGER_ELT(state, 2, self.len as i32);
            state
        }
    }

    fn unserialize(state: SEXP) -> Option<Self> {
        unsafe {
            use miniextendr_api::sys::INTEGER_ELT;
            Some(LazyIntSeqData {
                start: INTEGER_ELT(state, 0),
                step: INTEGER_ELT(state, 1),
                len: INTEGER_ELT(state, 2) as usize,
                materialized: None,  // Fresh - not materialized
            })
        }
    }
}
```

No explicit macro call here either — the derive reads the `serialize` key the
same way it read `dataptr`.

### An `ExternalPtr` type's saved value

The same two callbacks carry a serde `ExternalPtr` type's value through a
save (#2186). `#[derive(ExternalPtr)]` registers, for a type that derives
`Serialize` and `Deserialize`, a zero-length raw ALTREP class
(`miniextendr_saved:<crate>::<Type>`, without the module path, so a type
moved to another module still finds its saves) through the same eager
registration as concrete `serialize` derives, and every pointer of the type keeps an
instance of it as the last element of its protection list. Its
`Serialized_state` encodes the value through the serde-to-R path, and its
`Unserialize` decodes it and never raises. A failure, kept with the object,
is raised at its first use. A save of a value that can't be encoded writes
the empty vector itself (a C null state). See
[EXTERNALPTR.md](EXTERNALPTR.md#a-serde-type-comes-back-after-readrds).

## Class Registration and Cross-Session readRDS

R identifies a saved ALTREP class by the pair `(class_name, pkg_name)`.
The call to `R_make_alt*_class(class_name, pkg_name, dll_info)` also ties
the class to the current DLL. R uses `dll_info` to reset that DLL's method
tables when the DLL is removed. miniextendr records this pointer during
`package_init` and passes it to each class constructor.

### What gets registered and when

| Source | Class registration | `readRDS()` result |
|---|---|---|
| `Vec`, `Box`, `Cow`, deques, shared slices, `AltrepBuffer`, Arrow, ordinary derives | First use | Ordinary R values, including R edits and attributes |
| Generic value type | First use per instantiation | Ordinary R values |
| Compact `Range`, concrete `#[altrep(serialize)]` | Package initialization | Lazy object reconstructed from its saved state |

R can duplicate a `Range` without expanding it, even if a reader already
requested a contiguous buffer. Copies share the immutable endpoints, not
buffers. After writable pointer access, R copies and saves the current
values instead of replaying the range.

An unmodified `Range` saves just its two endpoints. `Range<i32>` uses two
R integers. `Range<i64>` and `Range<f64>` use 16 raw bytes (start then end,
little-endian), so even text serialization keeps negative integer endpoints
and the exact bits of fractional values. This replaces the earlier pair of
R doubles for those two classes; regenerate older compact saves before use.

Calling `saveRDS()` on a value class may read the entire vector. It stores
neither a Rust owner nor a package-specific decoder. The result is portable
provided that any attributes and nested elements are portable too. Custom
recipes trade that portability for a compact file or a lazy restored object.

At `R_init`, the package invokes `MX_ALTREP_REGISTRATIONS` entries so readers
are available even before their first constructor call. Concrete hand-written
low-level classes (`no_lowlevel` or bare `Altrep` with `manual`) also register
at load because they can supply their own reader. Generic derives reject
`serialize`: a fresh process may not have registered that instantiation (#2364).

### Class handles and DLL reloads

For a hand-written `RegisterAltrep` implementation, use a static
`miniextendr_api::altrep::ClassCell` per concrete type. Its `get_or_init()`
returns a copy of the class handle and runs the supplied registration code
once per DLL load. Generic classes use `generic_altrep_class` to keep a
separate handle for each type instantiation.

R resets the class method tables when it removes the DLL. Each package
initialization clears the caches before registering fresh classes. This
works even if R skipped the unload hook and the operating system kept the
image in memory. This applies to new objects. Release native objects before
an explicit DLL unload.
See [DLL unload and live objects](THREADS.md#unload).

### What happens during readRDS

For a saved recipe, such as a `Range<i32>`, R looks up the class and
package. On a miss it tries loading the package namespace and looks again.
The package need not be attached with `library()`. If the class is still
missing, R can warn and return a **zero-length vector** instead of the data.

**File format change:** older files that stored container classes such as
`Vec_f64` require the producer version that wrote them. Before upgrading,
load those files with that version and resave the ordinary values. For a
plain numeric vector, `saveRDS(x, path, version = 2L)` in the old session
bypasses ALTREP recipes. Verify values and attributes in a fresh session;
this is not a migration method for package-specific external pointers.

### Adding serialization to new types

When you add serialization support to a new ALTREP type:

1. Implement `AltrepSerialize` for the type
2. Enable it — user types add `serialize` to the derive attribute
   (`#[altrep(manual, serialize, ...)]`); built-in types (in miniextendr-api
   itself, which don't go through the derive) call the macro directly:
   `impl_altreal_from_data!(MyType, serialize);`
3. For a built-in type, add a registration entry to
   `MX_ALTREP_REGISTRATIONS` so the class exists at initialization.

User types don't need step 3. The proc-macro generates `#[distributed_slice]`
entries automatically.

### Class names must be unique within the package

`R_make_alt*_class` expects a unique `(class_name, pkg_name)` pair. Two
registrations that pick the same name silently clobber each other. miniextendr
rejects a duplicate **before** calling R, whether during package initialization
or on a class’s first use:

```
miniextendr: duplicate ALTREP class name "MyClass" - each ALTREP type must have
a unique class name within the package
```

If you hit this, check every `#[altrep(class = "...")]` string in your crate
(derive-generated and manual paths combined). Two types share the same name.
Built-in classes (`Vec<i32>`, `Box<[f64]>`, etc.) are registered with names the
framework reserves; avoid reusing them in your own code.

---

## Mutable Vectors

Derive-generated string and list classes already take R's element writes:
the first one copies the values into data2, as described under
[Containers, ownership, and views](#containers-ownership-and-views). Write
`set_elt` yourself, on the **low-level** `AltString`/`AltList` traits, only when
R's writes should reach your Rust data instead.

**Important**: Only String and List types support `set_elt`. Numeric vectors
(Integer, Real, Logical, Raw, Complex) cannot be mutated through ALTREP.

`set_elt` is not a data-trait method and not an `impl_alt*_from_data!` macro
option — `AltStringData`/`AltListData` (the high-level traits the family
derives generate from) have no `set_elt` method at all, so there is no derive
attribute key for a custom one either. It lives one layer down, on the low-level
`AltString`/`AltList` traits (`miniextendr_api::altrep_traits`) as an optional
method gated by `const HAS_SET_ELT: bool`. Getting there means opting out of
*both* derive conveniences with `#[altrep(manual, no_lowlevel)]`:

- `manual` skips generating `AltrepLen`/`Alt*Data` — irrelevant here, since a
  mutable type doesn't build its low-level traits from those anyway.
- `no_lowlevel` skips the derive's automatic `impl_alt*_from_data!` call. That
  macro can't help you here — it's generated from `AltStringData`/`AltListData`,
  neither of which has `set_elt`.

What's left after both flags: `Altrep`, `AltVec`, and the family trait
(`AltString`/`AltList`) written by hand, operating directly on `SEXP` (no
`&self`). The derive still emits registration (`TypedExternal`,
`RegisterAltrep`, `IntoR`, the linkme entry) and the `AltrepExtract` blanket
impl that gets you `&Self`/`&mut Self` from the SEXP — you only write the
three traits below plus a one-line `impl_inferbase_*!` call (registration
needs an `InferBase` impl, which is otherwise emitted as part of the
suppressed low-level bridge).

### Mutable String Vectors

```rust
use miniextendr_api::R_xlen_t;
use miniextendr_api::altrep_traits::{Altrep as LowLevelAltrep, AltVec, AltString};
use miniextendr_api::altrep_data::AltrepExtract;
use miniextendr_api::prelude::*;
use std::cell::RefCell;
use std::ffi::CStr;

#[derive(AltrepString)]
#[altrep(manual, no_lowlevel, class = "MutableString")]
pub struct MutableStringData {
    strings: RefCell<Vec<Option<String>>>,
}

impl LowLevelAltrep for MutableStringData {
    fn length(x: SEXP) -> R_xlen_t {
        unsafe {
            MutableStringData::with_altrep_data(x, |data| {
                data.strings.borrow().len() as R_xlen_t
            })
        }
    }
}

impl AltVec for MutableStringData {}

impl AltString for MutableStringData {
    fn elt(x: SEXP, i: R_xlen_t) -> SEXP {
        unsafe {
            MutableStringData::with_altrep_data(x, |data| {
                match data.strings.borrow().get(i as usize).and_then(|s| s.as_deref()) {
                    Some(s) => SEXP::charsxp(s),
                    None => SEXP::na_string(),
                }
            })
        }
    }

    // Enable mutation
    const HAS_SET_ELT: bool = true;
    fn set_elt(x: SEXP, i: R_xlen_t, v: SEXP) {
        unsafe {
            MutableStringData::with_altrep_data_mut(x, |data| {
                if let Some(slot) = data.strings.borrow_mut().get_mut(i as usize) {
                    *slot = if v.is_na_string() {
                        None
                    } else {
                        // `v` is itself the CHARSXP being assigned — read it with
                        // `R_CHAR`, not `SexpExt::string_elt_str` (which indexes a
                        // STRSXP vector; `v` isn't one).
                        let cstr = CStr::from_ptr(miniextendr_api::sys::R_CHAR(v));
                        Some(cstr.to_string_lossy().into_owned())
                    };
                }
            })
        }
    }
}

// Registration still needs `InferBase`; `no_lowlevel` only suppresses the
// bridge that would otherwise emit it, so provide it directly.
miniextendr_api::impl_inferbase_string!(MutableStringData);
```

Unlike the earlier `(*ptr).get(i)`-through-a-raw-pointer approach, `elt` here
never aliases a live `&mut` — it borrows the `RefCell` immutably for the
duration of the match, and returns an owned `SEXP` (`SEXP::charsxp`/
`SEXP::na_string`) rather than a borrowed `&str`, so there's no lifetime
trick and no `dangerous_implicit_autorefs` risk.

### Mutable List Vectors

A list's elements are R objects, and R's garbage collector does not look
inside Rust memory, data1 included. So keep them in an R list that the class
roots, not in a `Vec<SEXP>`:

```rust
use miniextendr_api::R_xlen_t;
use miniextendr_api::altrep_traits::{Altrep as LowLevelAltrep, AltVec, AltList};
use miniextendr_api::altrep_data::AltrepExtract;
use miniextendr_api::prelude::*;

#[derive(AltrepList)]
#[altrep(manual, no_lowlevel, class = "MutableList")]
pub struct MutableListData {
    // An R list rooted for as long as the class holds it.
    elements: Preserved,
}

impl LowLevelAltrep for MutableListData {
    fn length(x: SEXP) -> R_xlen_t {
        unsafe {
            MutableListData::with_altrep_data(x, |data| {
                data.elements.xlength()
            })
        }
    }
}

impl AltVec for MutableListData {}

impl AltList for MutableListData {
    fn elt(x: SEXP, i: R_xlen_t) -> SEXP {
        unsafe {
            MutableListData::with_altrep_data(x, |data| {
                data.elements.vector_elt(i)
            })
        }
    }

    // Enable mutation
    const HAS_SET_ELT: bool = true;
    fn set_elt(x: SEXP, i: R_xlen_t, v: SEXP) {
        unsafe {
            MutableListData::with_altrep_data_mut(x, |data| {
                data.elements.set_vector_elt(i, v);
            })
        }
    }
}

miniextendr_api::impl_inferbase_list!(MutableListData);
```

### Safety Considerations

**1. R's Copy-on-Write**: R may copy your vector before calling `set_elt`, so mutations may not affect the original vector reference.

**2. GC Protection**: When storing SEXPs in mutable lists:
   - A SEXP stored in Rust memory, data1 included, is not protected; store it
     in an R list the class roots (a `Preserved`, or data2)
   - If you create new SEXPs, ensure they're returned to R immediately
   - Don't store raw SEXP pointers that outlive their protection

**3. Thread Safety**:
   - ALTREP callbacks run on R's main thread
   - Use `RefCell` (not `Mutex`) for interior mutability
   - No async/threading allowed inside ALTREP methods

**4. Materialization**:
   - R may materialize (copy to regular vector) when it needs a `dataptr`
   - After materialization, mutations go to the copy, not your ALTREP

### When to Use Mutable ALTREP

**Good use cases**:
- Lazy evaluation with caching
- Proxying to external mutable data sources
- Implementing special data structures (e.g., sparse vectors)

**Avoid for**:
- Regular data storage (use `Vec<T>` instead)
- Situations where you need `dataptr` (forces materialization)
- Performance-critical code (mutations have overhead)

---

## Standard Type Support

miniextendr provides built-in ALTREP support for common Rust types via `.into_sexp_altrep()`:

### `Vec<T>` (Owned Data)

```rust
#[miniextendr]
pub fn simple_vec_int(values: Vec<i32>) -> SEXP {
    values.into_sexp_altrep()
}
```

### Owned unsized strings

`Box<str>`, `Rc<str>` and `Arc<str>` convert to/from character scalars.
Their `Option` and `Vec<Option<...>>` forms preserve NA; the plain forms
follow `String` and map incoming NA to an empty string. `Cow<str>` keeps its
existing scalar conversion.

`Altrep<Vec<Box<str>>>`, `Altrep<Vec<Rc<str>>>` and `Altrep<Vec<Arc<str>>>`,
including optional elements, retain their string owners and create CHARSXPs on
demand. Reading or editing a few positions in a large vector does not allocate
one pointer per element. A full pointer request or sufficiently many distinct
positions switch the cache to a contiguous character vector. R edits survive
that switch. The UTF-8 bytes of a single `str` are never exposed as a mutable
R character-vector buffer.

### Sparse character reads

For bridge-generated character ALTREPs, including lazy map names, a scalar read
caches the requested R string without allocating a pointer for every element.
Up to 512 elements use one character vector. Longer vectors use a tree of R
lists and character pages, each with at most 512 slots. An unread slot is not
`NA_character_`: both missing and non-missing values are cached.

When R duplicates a built-in string vector (including a `Vec`, boxed slice,
array or `Rc`/`Arc` slice), the copy shares the immutable Rust source but
gets private copies of the populated pages. Unread strings stay unread.
After a pointer request the cache is flat, so a duplicate copies that entire
R buffer. Custom providers choose their own duplication policy.

A scalar write uses the same pages. A request for a contiguous pointer
switches to a flat character vector and fills every remaining gap. If you need the full
buffer, asking for it first avoids allocating both the pages and the flat
vector. This cache policy does not change how a sequential Rust iterator
reaches a requested position.

### Shared slices: `Rc<[T]>` and `Arc<[T]>`

`Altrep(Rc::<[i32]>::from(vec![1, 2, 3]))` and its `Arc` equivalent keep
the shared owner in the R vector. Supported elements are `i32`, `f64`, `u8`,
`Rcomplex`, `RLogical`, `bool` and `String`.

For nullable slices, `Rc`, `Arc` and `&'static` also accept `Option<T>` for
`i32`, `f64`, `RLogical`, `bool`, `Rcomplex` and `String`. Use the owner
directly with `#[miniextendr(prefer = "lazy")]` or `RVector::try_from`:

```rust
use miniextendr_api::RVector;
use std::sync::Arc;

let samples: Arc<[_]> = Arc::from([Some(i32::MIN), None]);
let x = RVector::<Option<i32>>::try_from(samples).unwrap();
assert_eq!(x.get(0).unwrap(), Some(i32::MIN));
assert_eq!(x.get(1).unwrap(), None);
```

Only optional integers need a scan at construction: `Some(i32::MIN)`
requires double storage to stay distinct from `NA_integer_`. Element reads
encode the requested values without copying the slice. An R duplicate shares
the immutable source, not a writable buffer. R never receives a pointer into
`Option<T>` slots. `try_with_slice` can lend the original Rust slice when it
matches the decoded values; after R writes it reads the edited values instead.

For native elements, element and region reads use the shared allocation. A
pointer to the whole buffer is different, because R may write through it:

- `Dataptr_or_null` returns the buffer only when the vector owns it alone (one
  strong reference, no weak ones). Otherwise R falls back to element and region
  reads.
- `Dataptr`, read-only included, calls `make_mut` first. If other `Rc`/`Arc`
  handles share the allocation, **this copies the whole buffer**: any C code
  that calls `DATAPTR_RO()`, `INTEGER()` or `REAL()` on the vector makes R's
  copy, and the other handles keep the old allocation and never see R's writes.
  A unique owner is used in place. The copy happens once; the read-only case
  copies too, so that a pointer R already holds stays valid if R later asks to
  write.
- `Duplicate` shares an owner that is still shared, since no pointer to it has
  been handed out. It copies a unique owner, which may have handed one out.
  That also copies a unique owner that never did; no extra state is kept.

`bool` and `String` vectors keep R's values in data2 (a logical vector, or the
string element cache). `Duplicate` copies data2's current values, NA included;
both share their immutable source even for a unique owner. Duplicating a fresh
`Altrep(Vec<bool>)` does not expand either copy into R logical slots. The same
applies to boxed, `Rc`, `Arc`, array and explicit `Altrep(&'static [bool])`
inputs. Ordinary borrowed boolean slices still convert eagerly.

A partly read string vector keeps its own cache and computes missing slots
from its owner. All shared slices save the current values as ordinary R
vectors, including partially cached strings and R-written missing values.

The owner is only safe to share while R can't write through it. Don't clone or
downgrade it through unsafe extraction (`with_altrep_data` /
`with_altrep_data_mut`) once R may hold its buffer: the Rust clone would see R's
writes, and `Duplicate`, finding a shared owner, would give the new R vector
the same buffer, so a write to one vector changes the other. An `Arc` doesn't
make writing to that buffer from another thread safe either.

### Standard collections

Use `prefer = "lazy"` to move a collection into the R vector without changing
the Rust return type. `Altrep(collection)` selects the same writer explicitly.
Without either, the collection converts at once to the same R value.

<!-- docs-examples-check -->
```rust
use std::collections::{BTreeMap, HashMap, VecDeque};
use miniextendr_api::{NamedVector, miniextendr};

#[miniextendr(prefer = "lazy")]
pub fn recent() -> VecDeque<f64> {
    VecDeque::from([1.5, 2.5])
}

/// A named list. Each vector converts when R first reads it.
#[miniextendr(prefer = "lazy")]
pub fn groups() -> BTreeMap<String, Vec<i32>> {
    BTreeMap::from([("a".to_string(), vec![1, 2])])
}

/// A named integer vector.
#[miniextendr(prefer = "lazy")]
pub fn counts() -> NamedVector<HashMap<String, i32>> {
    NamedVector(HashMap::from([("a".to_string(), 1)]))
}
```

| Rust value | R value | What moves |
|---|---|---|
| `VecDeque<T>` | the vector `Vec<T>` makes | the ring as it is |
| `BinaryHeap<T>` | the same, in backing order | the heap's allocation |
| `LinkedList<T>`, `BTreeSet<T>`, `HashSet<T>` | the same, in iteration order | the elements, once, into a `Vec` |
| `BTreeMap`, `HashMap`, `IndexMap` with `String` keys | a named **list** | the keys and values, into two `Vec`s |
| `NamedVector<map>` | a named **atomic** vector | the keys and values, into two `Vec`s |

A map **field** makes a named atomic vector, like `NamedVector`, because its
derive picks the vector from the element type. The map on its own makes a list.

Lazy names favor positional access and reading a few names. R's `x[["key"]]`
can read every name up to the match. In a release build on macOS arm64 with R
4.6.1, a named integer vector with one million 14-character keys took 98 ms to
return lazily versus 181 ms eagerly. Including `names(x)[1000]` took 105 vs
194 ms, but looking up the **last** key took 560 vs 197 ms and computing
`nchar(names(x))` took 405 vs 202 ms (medians of seven runs, #2867). These
are workload-specific measurements, not guarantees. Prefer an ordinary return
if R will scan all the names. The cost of lazy string reads is tracked in #2864.

A lazy named list works like this:

- **One conversion.** A value converts when R first reads that child, and R
  keeps the result. `NULL` children too. Large maps allocate R storage for
  children a page at a time. A request for the entire list pointer switches
  to one flat list, preserving already converted children and edits. Each
  512-slot Rust page is released as soon as every child on that page has
  converted successfully or been replaced. A failed child keeps its page
  until replaced; it does not pin the other pages.
  `DATAPTR_OR_NULL` returns a pointer only for a complete, flat list. It never
  converts children or flattens pages.
- **Edits.** The ALTREP setter replaces one slot without converting its old
  value. R can read that value before calling the setter (for example during
  `[[<-`), or copy the entire list when aliases exist. Those reads can still
  raise a conversion error. If a conversion sets its own slot and then
  returns an error, the current read reports that error. Later reads see
  the replacement, even when it is `NULL`.
- **Errors.** Until a slot is replaced, a failed conversion raises the
  error the ordinary list would have raised, on every read. The other
  children still work. A request for the entire list pointer tries all
  remaining conversions and reports every failed key in `e$errors`. Retrying
  reads the cached results, including the failures. For an unshared list,
  try `x[i] <- list(value)` to
  replace a failed child without reading it. `x[[i]] <- value` can read the
  old child first. Neither form guarantees recovery if R has to duplicate the
  list. To save only the good children, subset by position before serializing.
- **Values that can wait.** A child converts after the Rust call has
  returned, so the value must not need anything from that call. Types say so
  with `IntoR::OUTLIVES_CALL`. It is `true` for numbers, strings, vectors,
  collections and structs made of them, and for rooted `RVector<T>`, `RObject`
  and `ExternalPtr` handles. A map can forward the original rooted child,
  including its attributes, without copying its elements. The owned types of
  the optional crates promise it too, such as `ndarray` and `nalgebra` arrays,
  `JsonValue` and `Zoned`. It is `false`
  for `SEXP`, `List`, borrowed slices and **your own type with a handwritten
  `IntoR`**: `Altrep` of a map of those is a compile error. The same goes for
  `Bytes` and for `AsSerialize`, `AsJson` and `Borsh`, which can hold data
  borrowed from an argument. Return the map
  without `Altrep` to convert its values during the call, or add
  `const OUTLIVES_CALL: bool = true;` to your `IntoR` impl when the type owns
  its data. The error comes from code generation, so `cargo build` shows it
  and `cargo check` does not.

### `[T; N]` (Owned Fixed-Size Array)

`Altrep([1_i32, 2, 3])` retains the array itself in an external pointer.
Arrays of `i32`, `f64`, `u8`, `Rcomplex`, `RLogical`, `bool` and
`String` work for any length, including zero. Native layouts expose that
array's buffer; bool and string arrays materialize R storage when needed,
and subsequent callbacks read the materialized values, including R-written NA.

Each element type and length gets a separate class on first conversion.
Boolean and string arrays use the snapshot policy above; native arrays duplicate into
ordinary R vectors. All serialize as ordinary R vectors with their current
values. Serialized data therefore does not
depend on registering a particular array length in a fresh session.

`Altrep<T>` also allows `T: ?Sized` for borrowed views such as
`&Altrep<[i32]>`. Returning a value to R still requires an owned backing
type; both `Altrep<Box<[i32]>>` and `Box<Altrep<[i32]>>` transfer the
boxed slice without copying its allocation. The latter can be obtained by
unsizing `Box::new(Altrep([1_i32, 2, 3]))`.

`Altrep::into_boxed_inner` keeps the metadata of a custom trailing DST or a
trait object too. Such an owner still needs its own ALTREP class and data
traits. `AltrepExtract` accepts an unsized view. `AltrepSerialize` needs a
sized type with a working `unserialize`, because a class that saves its state
must be able to load it again. A type that can't rebuild itself leaves
serialization to R, which saves an ordinary vector.

A custom trailing DST works the same way:

```rust
struct Tagged<T: ?Sized> {
    tag: u32,
    values: T,
}

let value: Box<Altrep<Tagged<[i32]>>> =
    Box::new(Altrep(Tagged { tag: 7, values: [1, 2, 3] }));
```

The sized `Box<Tagged<[i32]>>` is the owner: it implements `TypedExternal`,
the data traits and `RegisterAltrep`. An `AltrepExtract` impl on
`Tagged<[i32]>` gives the callbacks the unsized view, which is valid only
while the R vector is. `miniextendr-api/tests/altrep/altrep_unsized.rs` has the
whole example.

### `Box<[T]>` (Immutable Owned Slice)

```rust
#[miniextendr]
pub fn boxed_ints(n: i32) -> SEXP {
    let data: Box<[i32]> = (1..=n).collect();
    data.into_sexp_altrep()
}
```

### Explicit conversion

`Altrep(owner).into_sexp()` requires an ALTREP implementation. For example,
`Altrep(42_i32).into_sexp()` does not compile: use `42_i32.into_sexp()` for
an ordinary R scalar or `Altrep([42_i32]).into_sexp()` for a one-element
ALTREP vector. Use `marker.0` to take back the Rust value before conversion.
To keep the R object across allocations, use a [rooted ALTREP handle](ALTREP_SEXP.md)
instead of retaining the raw `SEXP` returned by `into_sexp()`.

### Static Slices (`&'static [T]`)

```rust
use miniextendr_api::prelude::*;

static MY_DATA: &[i32] = &[10, 20, 30, 40, 50];

#[miniextendr]
pub fn static_ints() -> Altrep<&'static [i32]> {
    Altrep(MY_DATA)
}
```

For `i32`, `f64`, `u8`, `RLogical` and `Rcomplex`, read-only pointers borrow
the static storage. A writable pointer gets a private R buffer instead. Reads,
summaries and subsequent copies see those edits, never a modified static.
`bool`, `String` and `&'static str` use the logical and character caches because
their Rust layouts are not R slots. Nullable static slices follow the
same rules as nullable `Rc` and `Arc` slices above. Ordinary borrowed slices
need no static lifetime when returned eagerly without `Altrep`.

---

## Complex Numbers

```rust
use miniextendr_api::prelude::*;
use miniextendr_api::Rcomplex;

#[derive(AltrepComplex)]
#[altrep(manual, class = "UnitCircle")]
pub struct UnitCircleData {
    n: usize,  // Number of points on unit circle
}

impl AltrepLen for UnitCircleData {
    fn altrep_len(&self) -> usize { self.n }
}

impl AltComplexData for UnitCircleData {
    fn elt(&self, i: usize) -> Rcomplex {
        let theta = 2.0 * std::f64::consts::PI * (i as f64) / (self.n as f64);
        Rcomplex { r: theta.cos(), i: theta.sin() }
    }
}

#[miniextendr]
pub fn unit_circle(n: i32) -> SEXP {
    UnitCircleData { n: n as usize }.into_sexp()
}
```

---

## Logical Vectors

Use the `Logical` enum for proper NA handling:

```rust
use miniextendr_api::prelude::*;
use miniextendr_api::altrep_data::Logical;

#[derive(AltrepLogical)]
#[altrep(manual, class = "LogicalVec")]
pub struct LogicalVecData {
    data: Vec<Logical>,
}

impl AltrepLen for LogicalVecData {
    fn altrep_len(&self) -> usize { self.data.len() }
}

impl AltLogicalData for LogicalVecData {
    fn elt(&self, i: usize) -> Logical {
        self.data[i]
    }

    fn no_na(&self) -> Option<bool> {
        Some(!self.data.iter().any(|v| matches!(v, Logical::Na)))
    }

    fn sum(&self, na_rm: bool) -> Option<i64> {
        // Sum = count of TRUE values
        let mut total = 0i64;
        for v in &self.data {
            match v {
                Logical::True => total += 1,
                Logical::False => {}
                Logical::Na => if !na_rm { return None; }
            }
        }
        Some(total)
    }
}
```

---

## String Vectors

String ALTREPs return `Option<&str>` where `None` represents `NA`:

```rust
use miniextendr_api::prelude::*;

#[derive(AltrepString)]
#[altrep(manual, class = "StringVec")]
pub struct StringVecData {
    data: Vec<Option<String>>,
}

impl AltrepLen for StringVecData {
    fn altrep_len(&self) -> usize { self.data.len() }
}

impl AltStringData for StringVecData {
    fn elt(&self, i: usize) -> Option<&str> {
        self.data[i].as_deref()  // None = NA
    }

    fn no_na(&self) -> Option<bool> {
        Some(!self.data.iter().any(|v| v.is_none()))
    }
}
```

---

## Raw Vectors

```rust
use miniextendr_api::prelude::*;

#[derive(AltrepRaw)]
#[altrep(manual, class = "RepeatingRaw")]
pub struct RepeatingRawData {
    pattern: Vec<u8>,
    total_len: usize,
}

impl AltrepLen for RepeatingRawData {
    fn altrep_len(&self) -> usize { self.total_len }
}

impl AltRawData for RepeatingRawData {
    fn elt(&self, i: usize) -> u8 {
        self.pattern[i % self.pattern.len()]
    }
}
```

---

## List Vectors

List vectors (R's `list` type / VECSXP) can contain any R objects. The `AltListData` trait allows you to create lists that compute or fetch elements on demand.

```rust
use miniextendr_api::prelude::*;
use miniextendr_api::sys::Rf_ScalarInteger;

#[derive(AltrepList)]
#[altrep(manual, class = "IntegerSequenceList")]
pub struct IntegerSequenceListData {
    n: usize,  // Number of elements in the list
}

impl AltrepLen for IntegerSequenceListData {
    fn altrep_len(&self) -> usize {
        self.n
    }
}

impl AltListData for IntegerSequenceListData {
    fn elt(&self, i: usize) -> SEXP {
        // Each element is a scalar integer equal to its index
        unsafe { Rf_ScalarInteger((i + 1) as i32) }
    }
}

#[miniextendr]
pub fn int_seq_list(n: i32) -> SEXP {
    let data = IntegerSequenceListData { n: n as usize };
    data.into_sexp()
}
```

Usage in R:
```r
lst <- int_seq_list(5L)
length(lst)  # 5
lst[[1]]     # 1L
lst[[3]]     # 3L
lst[[5]]     # 5L
```

### List Safety Considerations

**Important**: List elements are SEXPs that must be properly protected from garbage collection. When implementing `AltListData::elt()`:

1. **Return stored SEXPs only if they are rooted**: R's garbage collector does not see SEXPs kept in Rust memory, data1 included. Keep them in an R list the class roots (a `Preserved`), or use `IterListData`, which roots the elements its iterator yields
2. **Create new SEXPs**: If you create SEXPs on-the-fly (like `Rf_ScalarInteger`), return them straight away; R protects the value `Elt` returns
3. **Avoid raw pointers**: Don't store raw SEXP pointers that might become invalid

### Practical List Examples

**Example 1: Repeating Element**
```rust
#[derive(miniextendr_api::AltrepList)]
#[altrep(manual, class = "RepeatedList")]
pub struct RepeatedListData {
    element: SEXP,  // Stored in data1 slot (protected)
    n: usize,
}

impl AltrepLen for RepeatedListData {
    fn altrep_len(&self) -> usize {
        self.n
    }
}

impl AltListData for RepeatedListData {
    fn elt(&self, _i: usize) -> SEXP {
        self.element  // Same element for all indices
    }
}
```

**Example 2: List of Named Lists**
```rust
impl AltListData for NamedListGenerator {
    fn elt(&self, i: usize) -> SEXP {
        // Create a named list for each element
        let names = vec!["x", "y"];
        let values = vec![
            unsafe { Rf_ScalarInteger(i as i32) },
            unsafe { Rf_ScalarReal(i as f64) },
        ];
        // Use miniextendr's list builder
        miniextendr_api::list::named_list(&names, &values).into_sexp()
    }
}
```

---

## Reference Types

When you need to pass an ALTREP back to Rust functions:

```rust
// The ALTREP derives generate these automatically:
// - ConstantIntDataRef: immutable reference to ALTREP data
// - ConstantIntDataMut: mutable reference to ALTREP data

#[miniextendr]
pub fn inspect_constant_int(x: ConstantIntDataRef) -> String {
    let data = x.borrow();
    format!("value={}, len={}", data.value, data.len)
}

#[miniextendr]
pub fn double_constant_int(x: ConstantIntDataMut) {
    x.borrow_mut().value *= 2;
}
```

A vector of any other class is an argument error. The classes miniextendr
defines itself have these types too, such as `JiffTimestampVecRef` and
`JiffZonedVecMut`.

---

## Low-Level Trait Macros

Every example above passes `dataptr` / `serialize` / `subset` as keys on the
`#[altrep(manual, ...)]` derive attribute, and the derive auto-emits the
matching `impl_alt*_from_data!` call for you. You do not need to call these
macros yourself in the normal flow.

The macros are still there as the escape hatch for `#[altrep(no_lowlevel)]`
(when you write the low-level `Altrep`/`AltVec`/`Alt*` traits by hand and only
want the macro for a specific family, or you're calling it from outside a
derive entirely — see [Mutable Vectors](#mutable-vectors) for a case
where you skip the macro altogether and hand-write the low-level traits). They
accept the same options as the derive keys:

```rust
// Basic (element access only)
miniextendr_api::impl_altinteger_from_data!(MyType);

// With dataptr support (enables DATAPTR method)
miniextendr_api::impl_altinteger_from_data!(MyType, dataptr);

// With a custom saveRDS/readRDS recipe
miniextendr_api::impl_altinteger_from_data!(MyType, serialize);

// With subset optimization (enables optimized x[i] for index vectors)
miniextendr_api::impl_altinteger_from_data!(MyType, subset);

// Combinations (canonical alphabetical order; `dataptr` and `subset` are
// mutually exclusive):
miniextendr_api::impl_altinteger_from_data!(MyType, dataptr, serialize);
miniextendr_api::impl_altinteger_from_data!(MyType, subset, serialize);

// Generic types use the `_generic!` sibling. The first brace group declares
// parameters; the second supplies the impl's where-clause.
miniextendr_api::impl_altinteger_from_data_generic!(
    {T} GenericInt<T> {T: Copy + Into<i32> + 'static}
);
```

Every family has a matching `_generic!` macro. Prefer the derive path for
concrete types; use this explicit form when a low-level implementation itself
must stay generic.

What the macros implement is one trait per layer of R's class hierarchy:
`Altrep` (length, duplication, serialization), `AltVec` (the data pointer and
subsetting), and one of `AltInteger`, `AltReal`, `AltLogical`, `AltRaw`,
`AltComplex`, `AltString` and `AltList` for the elements. Their methods take the
ALTREP `SEXP` itself. Its `data1` slot holds the Rust value, which
`AltrepExtract` reads, and the extension trait `AltrepSexpExt` reads and sets
its `data2` slot, the cache. Registration takes the class's name and its family,
an `RBase` value, from `AltrepClass`, which the derives implement too.

| Option | What it does | Requires |
|--------|--------------|----------|
| `dataptr` | Enables `DATAPTR` method | `impl AltrepDataptr<T>` |
| `serialize` | Saves custom state | `impl AltrepSerialize` |
| `subset` | Enables optimized subsetting | `impl AltrepSubset` |

---

## Sortedness and NA Hints

Providing hints enables R to optimize operations:

```rust
use miniextendr_api::altrep_data::Sortedness;

impl AltIntegerData for MyData {
    fn is_sorted(&self) -> Option<Sortedness> {
        match self.ordering {
            Ordering::Ascending => Some(Sortedness::Increasing),
            Ordering::Descending => Some(Sortedness::Decreasing),
            Ordering::Unknown => None,  // Don't know
        }
    }

    fn no_na(&self) -> Option<bool> {
        Some(true)  // Enables R to skip NA checks
    }
}
```

---

## Subsetting Optimization (Extract_subset)

The `extract_subset()` method allows you to optimize R's subsetting operations (`x[indices]`). Instead of R extracting elements one-by-one, you can return a new ALTREP object or optimized representation.

### When R Calls Extract_subset

R calls `extract_subset(x, indices, call)` when:
- User writes `x[c(1, 3, 5)]` - integer vector indices
- User writes `x[condition]` - logical vector indices
- Subsetting with names: `x[c("a", "b")]`

**Note**: Single element access `x[i]` or `x[[i]]` uses `elt()`, not `extract_subset()`.

### Example: Range Subsetting via `#[altrep(subset)]`

Add `subset` to the derive attribute (`AltIntegerData`/`AltComplexData` only —
`subset` and `dataptr` are mutually exclusive, and List rejects `subset`
entirely) and implement the high-level `AltrepExtractSubset` trait. The
bridge already validated `indices` as an integer vector and converted it to a
1-based `&[i32]` before calling you; return `None` to fall back to R's default
element-by-element extraction:

```rust
use miniextendr_api::prelude::*;
use miniextendr_api::altrep_data::AltrepExtractSubset;

#[derive(AltrepInteger)]
#[altrep(manual, subset, class = "RangeInt")]
pub struct RangeIntData {
    start: i32,
    len: usize,
}

impl AltrepLen for RangeIntData {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltIntegerData for RangeIntData {
    fn elt(&self, i: usize) -> i32 {
        self.start + i as i32
    }
}

impl AltrepExtractSubset for RangeIntData {
    fn extract_subset(&self, indices: &[i32]) -> Option<SEXP> {
        // Only optimize the common case: a contiguous ascending run
        // (e.g. `x[1:10]`). Anything else falls back to R's default,
        // element-by-element extraction.
        let is_contiguous_ascending = indices.windows(2).all(|w| w[1] == w[0] + 1);
        if indices.is_empty() || !is_contiguous_ascending {
            return None;
        }
        let new_start = self.start + (indices[0] - 1);
        Some(RangeIntData { start: new_start, len: indices.len() }.into_sexp())
    }
}

#[miniextendr]
pub fn range_int_altrep(from: i32, len: i32) -> SEXP {
    RangeIntData { start: from, len: len.max(0) as usize }.into_sexp()
}
```

### Performance Benefits

**O(1) Subset Creation**:
```r
x <- range_int_altrep(1L, 1000000L)  # O(1) - no allocation
y <- x[1:100000]                       # O(1) - returns new Range(1, 100001)
```

Without `extract_subset`, R would:
1. Allocate a 100,000-element vector
2. Call `elt()` 100,000 times
3. Fill the new vector

With `extract_subset`:
1. Return a new `Range` object (few bytes)
2. No element extraction
3. Lazy evaluation continues

### When to Implement Extract_subset

**Good candidates**:
- ✅ **Mathematical sequences**: Range, arithmetic sequences (subset is another sequence)
- ✅ **Constant vectors**: Subset is constant with different length
- ✅ **Views/windows**: Subset adjusts the window bounds
- ✅ **External data**: Subset delegates to underlying data source
- ✅ **Sparse vectors**: Subset maintains sparsity

**Not worth it for**:
- ❌ **Materialized data** (Vec, Box): R's default is already efficient
- ❌ **Complex computations**: Unless subset is much simpler than original
- ❌ **Small vectors**: Overhead not worth the optimization

### Index Types and the Fallback Strategy

`AltrepExtractSubset::extract_subset` only ever receives already-validated
integer indices (`&[i32]`) — the bridge checks `TYPEOF(indices) == INTSXP`
before calling you and returns `SEXP::null()` (R's "use the default"
sentinel) itself for any other index type (real, logical, character
indices all coerce to integer before reaching an ALTREP's `Extract_subset`
method in R's own subsetting machinery). You never need to branch on index
type yourself.

**Always provide a fallback**: return `None` from `extract_subset` for any
case you don't want to special-case, and R falls back to element-by-element
extraction via `elt()`:

```rust
impl AltrepExtractSubset for MyData {
    fn extract_subset(&self, indices: &[i32]) -> Option<SEXP> {
        // Try an optimized path; return None for anything else.
        self.try_optimized_subset(indices)
    }
}
```

This ensures correctness even when optimization isn't possible. If you write
the raw low-level `AltVec::extract_subset(x: SEXP, indices: SEXP, call: SEXP)
-> SEXP` yourself (the `#[altrep(no_lowlevel)]` escape hatch), the same
sentinel applies: return `SEXP::null()` to fall back.

---

## Performance Tips

1. **Implement `sum`/`min`/`max`** when you can compute them in O(1)
2. **Use `no_na()` hint** when you know there are no NAs
3. **Use `is_sorted()` hint** for sorted data
4. **Implement `get_region()`** for efficient bulk access — see
   [ALTREP_GET_REGION.md](ALTREP_GET_REGION.md) for when R calls it and
   cache-friendly filling patterns
5. **Delay materialization** - prefer `elt()` over `dataptr()`
6. **Return `None` from `dataptr_or_null()`** until actually materialized

---

## Common Patterns

### Pattern 1: Constant Vector

```rust
struct Constant<T> { value: T, len: usize }
// All elements return the same value
fn elt(&self, _i: usize) -> T { self.value }
```

### Pattern 2: Computed Sequence

```rust
struct Sequence { start: T, step: T, len: usize }
// Elements computed from formula
fn elt(&self, i: usize) -> T { self.start + i * self.step }
```

### Pattern 3: External Data View

```rust
struct ExternalView<'a> { data: &'a [T] }
// Zero-copy view into external data
fn elt(&self, i: usize) -> T { self.data[i] }
```

### Pattern 4: Lazy Computation with Cache

```rust
struct Lazy { params: Params, cache: Option<Vec<T>> }
// Compute and cache on first access
fn dataptr(&mut self) -> *mut T {
    if self.cache.is_none() { self.cache = Some(self.compute()); }
    self.cache.as_mut().unwrap().as_mut_ptr()
}
```

---

## Advanced Methods

These methods are rarely needed but available for special use cases.

### Inspect - Custom Debug Output

The `inspect()` method customizes the output of `.Internal(inspect(x))`, R's internal debugging tool.

```rust
impl Altrep for MyData {
    const HAS_INSPECT: bool = true;

    fn inspect(
        x: SEXP,
        pre: i32,
        deep: i32,
        pvec: i32,
        inspect_subtree: Option<unsafe extern "C-unwind" fn(SEXP, i32, i32, i32)>,
    ) -> bool {
        // Print custom information
        eprintln!("  MyData ALTREP");
        eprintln!("  - custom_field: {}", /* access your data */);

        // Optionally inspect child objects
        if let Some(inspect) = inspect_subtree {
            unsafe { inspect(/* child SEXP */, pre, deep, pvec); }
        }

        true  // Return true if inspection succeeded
    }
}
```

**When to use**:
- Debugging complex ALTREP structures
- Showing internal state in `.Internal(inspect())`
- Documenting ALTREP design for users

**When to skip**:
- Most use cases (R's default inspection is fine)
- Production code (debugging feature)

### Duplicate - Custom Object Duplication

A shallow duplicate may share immutable storage, but must isolate writes.
R relies on this for overlapping assignment; a deep duplicate can also be
scratch space for sorting. Prefer [shared snapshots](#shared-snapshots) for
reference-counted fields or `#[altrep(duplicate = "clone")]` on a family
derive for an owner whose `Clone` detaches writable storage. R's default
`DuplicateEX` copies attributes when `Duplicate` returns a new header.
Implement `duplicate_ex()` only if you also need to handle those attributes.

### Coerce - Custom Type Conversion

The `coerce()` method customizes how R converts your ALTREP to other types (e.g., integer → real, real → integer).

```rust
impl Altrep for ArithSeq {
    const HAS_COERCE: bool = true;

    fn coerce(x: SEXP, to_type: SEXPTYPE) -> SEXP {
        use SEXPTYPE::*;

        let handle = unsafe { altrep_data1_as::<ArithSeq>(x) }?;
        let data = handle.borrow();

        match to_type {
            REALSXP => {
                // Convert integer sequence to real sequence
                // Instead of materializing, return a new Real ALTREP
                let real_seq = RealArithSeq {
                    start: data.start as f64,
                    step: data.step as f64,
                    len: data.len,
                };
                real_seq.into_sexp()
            }
            _ => {
                // Let R handle other conversions
                std::ptr::null_mut()
            }
        }
    }
}
```

**When to use**:
- Converting between related ALTREP types (IntSeq → RealSeq)
- Avoiding materialization during coercion
- Preserving ALTREP properties after conversion
- Optimizing common conversion paths

**When to skip**:
- Default R coercion is acceptable
- Conversion requires materialization anyway
- Rare conversion path

**Return values**:
- Return new SEXP: Your custom coercion
- Return `NULL` (null_mut()): Let R use default coercion

---

## Materialization and DATAPTR

### Understanding Materialization

**Materialization** is the process of converting your lazy/compact ALTREP representation into a standard R vector with contiguous memory. This happens when R needs direct memory access to your data.

### When R Requests DATAPTR

R calls the `dataptr()` or `dataptr_or_null()` methods when:

1. **Operations requiring contiguous memory**:
   - `sort()`, `order()`, `unique()`
   - `.C()` or `.Fortran()` calls passing the vector
   - `as.vector()` with specific types
   - Some vectorized operations (`x + y`, `x * 2`)

2. **Serialization** (unless you provide `serialize()`)

3. **Interop with other packages** expecting raw pointers

### The Three Dataptr Strategies

#### Strategy 1: No DATAPTR (Lazy Forever)

**When to use**: Pure lazy evaluation, external data sources, mathematical sequences

```rust
// Don't implement AltrepDataptr - only provide elt()

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, class = "LazySequence")]
pub struct LazySequence {
    start: i32,
    step: i32,
    len: usize,
}

impl AltrepLen for LazySequence {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltIntegerData for LazySequence {
    fn elt(&self, i: usize) -> i32 {
        self.start + (i as i32) * self.step
    }
}

// No `dataptr` key, no explicit macro call — `#[altrep(manual)]` alone
// auto-emits the low-level bridge with a trivial materializing `AltrepDataptr`
// (always returns `None` until R itself forces materialization).
```

**Behavior**:
- ✅ O(1) creation
- ✅ O(1) element access
- ❌ Operations needing DATAPTR will materialize to regular R vector
- ❌ R owns the materialized copy (you lose control)

#### Strategy 2: Materialization on Demand

**When to use**: Lazy until needed, then cache the materialized form

```rust
use miniextendr_api::altrep_data::AltrepDataptr;
use std::cell::RefCell;

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, dataptr, class = "LazyWithCache")]
pub struct LazyWithCache {
    // Computation parameters
    start: i32,
    step: i32,
    len: usize,

    // Materialized cache (initially None)
    materialized: RefCell<Option<Vec<i32>>>,
}

impl AltrepLen for LazyWithCache {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltIntegerData for LazyWithCache {
    fn elt(&self, i: usize) -> i32 {
        self.start + (i as i32) * self.step
    }
}

impl AltrepDataptr<i32> for LazyWithCache {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        // Materialize on first call
        let mut mat = self.materialized.borrow_mut();
        if mat.is_none() {
            let vec: Vec<i32> = (0..self.len)
                .map(|i| self.start + (i as i32) * self.step)
                .collect();
            *mat = Some(vec);
        }

        // Return pointer to cached data
        mat.as_mut().map(|v| v.as_mut_ptr())
    }

    fn dataptr_or_null(&self) -> Option<*const i32> {
        // Return None if not yet materialized (saves memory)
        self.materialized
            .borrow()
            .as_ref()
            .map(|v| v.as_ptr())
    }
}

// No explicit macro call — `#[altrep(manual, dataptr, ...)]` wires the
// low-level bridge to the `AltrepDataptr<i32>` impl above.
```

**Behavior**:
- ✅ Lazy until DATAPTR requested
- ✅ Subsequent DATAPTR calls are O(1)
- ✅ You control the materialized form
- ⚠️ Uses memory after materialization

#### Strategy 3: Pre-Materialized (Vec/Box)

**When to use**: Data already in memory, just wrapping existing vector

```rust
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, dataptr, class = "VecWrapper")]
pub struct VecWrapper {
    data: Vec<i32>,
}

impl AltrepLen for VecWrapper {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltIntegerData for VecWrapper {
    fn elt(&self, i: usize) -> i32 {
        self.data[i]
    }
}

impl AltrepDataptr<i32> for VecWrapper {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        Some(self.data.as_mut_ptr())
    }

    fn dataptr_or_null(&self) -> Option<*const i32> {
        Some(self.data.as_ptr())
    }
}

// No explicit macro call — the derive auto-emits the low-level bridge.
```

**Behavior**:
- ✅ DATAPTR always available (O(1))
- ✅ No lazy evaluation overhead
- ❌ Memory used immediately
- ❌ No computation savings

### Materialization Trade-offs

| Aspect | No DATAPTR | On-Demand | Pre-Materialized |
|--------|------------|-----------|------------------|
| **Memory** | Minimal | Grows on use | Full upfront |
| **Speed** | Fast `elt()` | Fast after first | Fastest DATAPTR |
| **Use case** | Math sequences | Caching | Existing data |
| **Lazy eval** | ✅ Always | ✅ Until DATAPTR | ❌ Never |

### When to Provide DATAPTR

**Provide DATAPTR if**:
- ✅ Your data is already in memory (Vec, Box, slice)
- ✅ Users will frequently perform operations requiring contiguous memory
- ✅ You can efficiently materialize when needed
- ✅ You want to control the materialization process

**Skip DATAPTR if**:
- ✅ Data is external (database, file, network)
- ✅ Pure mathematical sequence (no need to materialize)
- ✅ Memory is at a premium
- ✅ R's default materialization is acceptable

### Safety Requirements

When implementing `dataptr()`:

1. **Pointer Validity**: Keep the allocation valid for callers using the returned pointer. Reallocating or replacing a `Vec` invalidates its old pointers; looking up the new pointer on a later callback does not repair an escaped C pointer.

2. **Lifetime**: Keep the buffer owned by the ALTREP, either in its data1 ExternalPtr or in an R vector rooted through data2. A borrowed `Cow` does not itself keep an R source object alive.

3. **Mutability**: If `writable=true`, the pointer must be mutable. R may modify the data.

```rust
// ❌ WRONG - pointer becomes invalid
fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
    let vec = vec![1, 2, 3];
    Some(vec.as_mut_ptr())  // vec is dropped! Pointer is now invalid!
}

// ✅ CORRECT - pointer remains valid
fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
    self.cached_data.as_mut().map(|v| v.as_mut_ptr())
}
```

### Bridge cache contract

The standard bridge reserves data2 for its R vector cache. Before materialization,
callbacks read the Rust value in data1. Once an atomic vector is materialized,
length, element access and region reads use data2, including writes made through
DATAPTR. Sortedness and NA hints become unknown, and summaries and serialization
return C NULL so R computes them from the current vector. This is different from
R's NULL value, which is not the fallback sentinel.

Direct native buffers (`Altrep<Vec<i32>>`, for example) keep their data in the
Vec instead: fresh callbacks query its current allocation. Rust mutation through
an explicit backing-data accessor must respect outstanding R/C pointers and R
aliases. For a materialized class, mutating data1 does not replace the R cache.
A shared growable container therefore needs an explicit snapshot or mutation
policy; the ALTREP callbacks alone cannot make reallocation transparent.

Built-in `Cow` containers restore as ordinary R vectors, not borrowed storage.

### Example: Controlling Materialization

```rust
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(manual, dataptr, class = "OptionallyMaterialized")]
pub struct OptionallyMaterialized {
    generator: Box<dyn Fn(usize) -> i32>,
    len: usize,
    cache: RefCell<Option<Vec<i32>>>,
}

// AltrepLen / AltIntegerData / AltrepDataptr<i32> impls as in
// "Strategy 2: Materialization on Demand" above.

impl OptionallyMaterialized {
    pub fn is_materialized(&self) -> bool {
        self.cache.borrow().is_some()
    }

    pub fn force_materialize(&mut self) {
        if self.cache.borrow().is_none() {
            let vec = (0..self.len).map(|i| (self.generator)(i)).collect();
            *self.cache.borrow_mut() = Some(vec);
        }
    }
}
```

**Key Insight**: Materialization is a one-way door. Once materialized, you typically stay materialized. Plan your memory strategy accordingly.

---

## Troubleshooting

### "Error: could not find function"
- Ensure constructor function has `#[miniextendr]` and is `pub`
- Run [`just build-rpkg`](https://github.com/A2-ai/miniextendr/blob/main/justfile) after adding new functions

### Elements return wrong values
- Check your `elt()` implementation
- Verify index bounds handling

### R crashes on access
- Ensure an ALTREP derive (`#[derive(AltrepInteger)]` etc., or the generic `#[derive(Altrep)]`) is on your data type
- Check that `into_sexp()` is called to create the ALTREP object

### Serialization fails
- Implement `AltrepSerialize` trait
- Add `serialize` to the derive attribute (`#[altrep(manual, serialize, ...)]`), or the `serialize` option to `impl_alt*_from_data!` if you're on the `no_lowlevel` escape hatch

### DATAPTR operations crash
- Implement `AltrepDataptr` trait
- Add `dataptr` to the derive attribute (`#[altrep(manual, dataptr, ...)]`), or the `dataptr` option to `impl_alt*_from_data!` if you're on the `no_lowlevel` escape hatch
- Ensure returned pointer is valid for the vector's lifetime

---

## Native logical containers

`Altrep<Vec<RLogical>>`, `Altrep<Box<[RLogical]>>` and
`Altrep<Cow<'static, [RLogical]>>` expose their existing native logical
storage. `RLogical` has R's `i32` layout and represents FALSE, TRUE and NA:

```rust,ignore
use miniextendr_api::{Altrep, RLogical};

let values = Altrep(vec![RLogical::FALSE, RLogical::NA, RLogical::TRUE]);
```

Element reads, region reads and pointer access use the same storage, including
raw nonzero logical values. Writes are visible to later reads and serialization.
`Cow::Borrowed` stays borrowed during read-only access and detaches on the first
writable pointer request. Deserialization restores an ordinary R vector.

Use a truly static slice for borrowed storage, or ensure an R-backed borrow stays
rooted for the entire ALTREP lifetime. The `Cow` itself does not root an R owner.

These classes retain the existing built-in duplication policy: R may materialize
a regular vector when duplicating. Rust structural mutations must reacquire the
current buffer; they cannot keep previously exposed pointers valid after growth.

## Ring-buffer containers

`Altrep<VecDeque<T>>` supports `i32`, `f64`, `u8` and `Rcomplex`:

```rust,ignore
use std::collections::VecDeque;
use miniextendr_api::{Altrep, miniextendr};

#[miniextendr]
fn queued_values() -> Altrep<VecDeque<i32>> {
    Altrep(VecDeque::from(vec![10, 20, 30]))
}
```

The deque remains the owner. Element access follows its logical order, and
region reads copy directly from its two segments without flattening it.
`Dataptr_or_null` returns a pointer only when all elements occupy one segment.
A `Dataptr` request calls `make_contiguous()` on the deque and exposes that
buffer through a mutable reference; it does not convert the deque to a Vec.
Writes through this pointer are visible to later reads and serialization.

As with the other built-in containers, ordinary R duplication uses R's default
policy and may materialize the replacement. A custom live-view or copy-on-write
policy still belongs on an explicit ALTREP class. Structural Rust mutations
must reacquire the current buffer; previously exposed pointers cannot survive
arbitrary growth or ring rearrangement.

## Iterator-Backed ALTREP

Use `RVector::lazy` to give an owned `ExactSizeIterator` to R. It reads the
remaining length, not the elements. `RVector::lazy_prefix(iter, n)` takes any
owned iterator, even an infinite one, and exposes exactly `n` slots. Both
constructors check the R length limit and return a registered ALTREP vector.
No wrapper struct, class registration or `Clone` implementation is needed.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError, miniextendr};

#[miniextendr]
pub fn descending_squares(n: i32) -> Result<RVector<f64>, SexpError> {
    RVector::lazy((0..n).rev().map(|i| f64::from(i).powi(2)))
}

#[miniextendr]
pub fn alternating(n: usize) -> Result<RVector<Option<bool>>, SexpError> {
    RVector::lazy_prefix([Some(true), None, Some(false)].into_iter().cycle(), n)
}
```

The atomic item types are the outputs of `RVector::map`: `i32`, `f64`, `u8`,
`Rcomplex`, `RLogical`, `bool`, and nullable forms except `Option<u8>`.
`Option<i32>` always uses doubles so `Some(i32::MIN)` and `None` remain
distinct. Character outputs accept `String`, `RString`, and their optional
forms. `RObject` yields a list. A generated child enters a growing R cache
before the next item can allocate. `None` for text is `NA_character_`; a
list child can be R `NULL` without ending the iterator.

`try_lazy` and `try_lazy_prefix` accept `Result<T, E>` items with displayable
errors. An error occupies one output position. Requesting the position again
reports the same error; requesting a later good position still works. A region
read reports the failures in that region. Use `RVector::from_results` for
eager validation instead. Unlike a returned `Err`, a panic stops the producer.

For both sequential and indexed providers, Rust reads return the error directly.
In R, `tryCatch(x[[i]], rust_error = function(e) e$kind)` distinguishes a
returned error (`"result_err"`) from a provider panic (`"panic"`). Only the
panic triggers panic telemetry.

`RArray::lazy` and `RArray::try_lazy` use the checked dimension product as
the prefix length. The first index varies fastest. Owned and borrowed array
iteration use the same flat cursor as `RVector`, without copying elements.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RMatrix, RVector, SexpError};

fn labels() -> Result<RMatrix<String>, SexpError> {
    RMatrix::lazy([2, 3], (1..).map(|i| format!("sample_{i}")))
}

fn readings() -> Result<RVector<f64>, SexpError> {
    RVector::try_lazy(["2", "bad", "4"].into_iter().map(str::parse::<f64>))
}
```

The iterator must be `'static`: move owned Rust data into it,
not borrowed slices or R roots invisible to the garbage collector.

R can read out of order. Asking for `x[[100]]` generates the first 100
items once. Reading `x[[1]]` afterwards reuses that prefix. R duplicates
share the producer and its cache, but a writable R buffer belongs only to
its copy. Serialization saves the values, not the iterator. A source that
ends early raises an error at the first missing slot; its valid prefix
stays readable. A panicking source cannot resume.

A last-element read costs a full traversal and a full prefix cache. Prefer
`Altrep(values)` for an existing native buffer, `x.map(f)` for indexed
reads of an R vector, or `RVector::try_from_iter` when the final length of
a finite filter is unknown. A size hint alone is not a length contract.

### Indexed projections without a prefix cache

For regularly spaced positions in an existing vector, run the standard
adapters on **indices**, not values. `project` calls the closure once with
`0..x.len()` and keeps the source visible to R's garbage collector.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn newest(x: &RVector<f64>, n: usize) -> Result<RVector<f64>, SexpError> {
    x.project(|indices| indices.rev().step_by(2).take(n))
}
```

For a million-element input, reading the last of 500,000 outputs reads
index 1 in Rust (position 2 in R). No other value is requested from the
source. The projection stores only a start, direction, step and length.
Names use the same lazy projection. `select` and `filter` also share their
positions with the names vector: reading a selected value does not read its
name. Repeated positions keep repeated names. An underlying one-pass producer may
still need to fill its own cache to reach a requested position.

For a selection directly over a fallible atomic producer, `try_copy` and
`try_copy_to_r` report recoverable element failures together, even across
separate runs. Positions are one-based in the producer, not the selection.
Repeated reads of the same failed position appear repeatedly. Skipped
positions do not contribute errors, even if a one-pass source cached them.
An R exception or a broken provider contract still interrupts the read.

`select` recognizes equally spaced distinct positions in either direction.
`filter` recognizes equally spaced matches during the scan. Both use the
same constant-size descriptor as `project` in those cases. The filter still
visits every input; it never replays the predicate.

Chaining regular projections over the same axis combines their indices. For
example, `x.project(|i| i.step_by(2))?.project(|i| i.rev())?` reads directly
from `x`. If the intermediate view already has an R buffer, the next view
reads that buffer instead so it sees edits. An arbitrary permutation or a
change of axis also keeps the intermediate view.

Combine `rev`, `skip`, `take` and `step_by` in any order. As in Rust,
`step_by` requires a positive step. Use `select` for arbitrary positions
or repetitions, `filter` for value predicates and `map` to transform values.
For a data frame, `frame.project_rows(|i| i.rev().take(100))` applies one
selection to every column, including the first axis of matrix columns.
Character row names and first-axis labels are projected lazily. Because a
stride visits a row at most once, unique row names remain unique without a
scan. `select_rows` still repairs duplicate row names for repeated indices.

### Custom classes and data adaptors

The `*Data` types below are **data adaptors**: they implement only the
data-level traits (`AltrepLen` + the matching `Alt*Data` trait) and cannot back
a live R vector by themselves (they do not implement `RegisterAltrep`). To
expose one to R, wrap it in a concrete struct deriving the matching
`#[derive(Altrep*)]` with `#[altrep(manual)]` and delegate the data-trait
methods to the inner adaptor — see the wrapper walkthrough in
[SPARSE_ITERATOR_ALTREP.md](SPARSE_ITERATOR_ALTREP.md) for a complete example.

### Constructing from any iterator

`AltrepIteratorExt` is blanket-implemented for every `Iterator`. Its
`into_altrep_data_exact()` constructor uses `ExactSizeIterator::len()`;
`into_altrep_data(n)` declares a finite prefix without consuming the source.
`AltrepIteratorItem` selects the data family for `i32`, `f64`, `u8`,
`Rcomplex`, `RLogical`, `bool` and `String`. Both logical types make an R
logical vector: `IterLogicalData` reads `bool`, which has no missing value, and
`IterRLogicalData` reads `RLogical`, which does. Items of another integer type
or `bool` can become R integers through `IterIntCoerceData` and
`IterIntFromBoolData`. For `Option<T>`,
`NullableIteratorItem::Slot` selects storage before the first read:

- `Option<i32>` always uses doubles. A one-pass source cannot be scanned for
  `Some(i32::MIN)` in advance. Doubles represent every `i32` exactly and keep
  that value distinct from `None` (`NA_real_`). Plain `i32` still uses R
  integer storage, where `i32::MIN` means `NA_integer_`.
- `Option<bool>` uses `RLogical` for `FALSE`, `TRUE` and `NA`.
- `Option<f64>`, `Option<RLogical>` and `Option<Rcomplex>` use their native
  NA sentinels. Raw bytes have no missing slot.

Local types can implement `AltrepIteratorItem` for their own data adapter.
For nullable items, implement `NullableIteratorItem` on the inner type and
choose a slot with an infallible `From` conversion. A native type implementing
`IsNA` and `AltrepIteratorItem` can use `type Slot = Self` if its sentinel
already means missing.
Because the item type picks the family, integer literals need a suffix
(`0..20i32`).

```rust
use miniextendr_api::{AltrepIteratorExt, AltIntegerData};

let data = (0..20i32).map(|x| x * 2).into_altrep_data_exact();
assert_eq!(data.elt(3), 6);
```

Coverage follows capabilities rather than a list of iterator type names:

| Iterator source or adapter | Construction |
|---|---|
| Exact-size collection iterators, arrays, supported finite ranges, and adapters retaining `ExactSizeIterator` | `into_altrep_data_exact()` |
| `filter`, `filter_map`, `flat_map`, `flatten`, `scan`, `take_while`, `chain`, other unknown-size sources | `into_altrep_data(n)` with a known output prefix length |
| `repeat`, `repeat_with`, `cycle`, `from_fn`, `successors`, random-distribution samples | Declare a finite prefix; construction never counts an unbounded source |
| `itertools` adapters | The same bounds apply; miniextendr needs no `itertools` feature or dependency |
| Borrowing or draining iterators | Usable locally; an R-owned class still needs an owned, `'static` source |
| Tuples, chunks, results and custom items | Map to a supported item, supply an item data-family implementation, or consume via `RIterator for RefCell<I>` |

`take(n)` alone does not make every source implement `ExactSizeIterator`.
Even `1..=4i32` lacks this trait; use `1..5i32` or `RVector::lazy_prefix(1..=4i32, 4)`.
`DoubleEndedIterator` does not imply cheap random access, and `Clone` does
not promise an independently replayable source. Construction does not infer
either property. The standard full-cache adapter treats the first `None` as
permanent exhaustion. When the declared length is longer than the source, the
numeric and logical iterator and stream adaptors read the elements the source
never produced as R's `NA` for the type (`NA_integer_`, `NA_real_`,
`NA_complex_`, logical `NA`), never as an ordinary `NaN`; raw elements read
`00`. Full materialization (`materialize_all()`, and so every string adaptor
read) panics instead.

String data still materializes all strings on the first element lookup to
provide stable borrowed `&str` storage. Native numeric/logical data caches
only the prefix reached so far. None of these constructors registers an R class
or supplies a source-restoration policy.

A `rand_distr` sample iterator works the same way:
`Normal::new(0.0, 1.0)?.sample_iter(rng).into_altrep_data(n)`. Its cache
gives repeated reads of an index the same value. To stream samples with no
fixed length instead, read them through a connection:
[CONNECTIONS.md](CONNECTIONS.md#iterator-and-random-streams).

The iterator data adaptors retain the concrete iterator type. A registered
class can use its capabilities and choose its own duplication and serialization
policy. Keep that type when operations such as cloning, skipping or restoring
the source depend on it.

Serializing a fully evaluated prefix preserves values, but restoring those
values does not reconstruct a lazy iterator. A class that needs to stay lazy
across serialization must encode enough source state to reconstruct it.

### `IterState` (Prefix Caching)

The default iterator state caches elements as a contiguous prefix. When you access element `i`, all elements `0..=i` are generated and cached.

```rust
use miniextendr_api::altrep_data::IterIntData;

// Create from an iterator
let data = IterIntData::from_iter((0..1000).map(|x| x * 2), 1000);

// Access element 100 - generates and caches elements 0-100
let elem = data.elt(100);

// Access element 50 - returns from cache (no computation)
let elem = data.elt(50);
```

**Characteristics:**
- Cache is contiguous `Vec<T>`
- All elements up to max accessed index are cached
- `as_slice()` available after full materialization
- Memory usage: O(max_accessed_index)

### `SparseIterState` (Skipping)

For sparse access patterns, use the sparse variants that skip intermediate elements using `Iterator::nth()`:

```rust
use miniextendr_api::altrep_data::SparseIterIntData;

// Create from an iterator
let data = SparseIterIntData::from_iter((0..1_000_000).map(|x| x * 2), 1_000_000);

// Access element 999_999 - skips directly there
let elem = data.elt(999_999);  // Only this element is cached

// Element 0 was skipped and is now inaccessible
let first = data.elt(0);  // Returns NA_INTEGER
```

**Characteristics:**
- Cache is sparse `BTreeMap<usize, T>`
- Only accessed elements are cached
- Skipped elements return NA/default forever
- The first `None` permanently ends the source, even if it is not fused
- Completing the declared prefix drops the source without an extra poll
- `as_slice()` always returns `None`
- Memory usage: O(num_accessed)

### Comparison

| Feature | `IterState` | `SparseIterState` |
|---------|-------------|-------------------|
| Cache storage | Contiguous `Vec<T>` | Sparse `BTreeMap<usize, T>` |
| Access pattern | Prefix (0..=i) cached | Only accessed indices cached |
| Skipped elements | All cached | Gone forever (return NA) |
| Memory for sparse access | O(max_index) | O(num_accessed) |
| `as_slice()` support | Yes (after full materialization) | No |

### Available Types

**Prefix caching (`IterState`):**
- `IterIntData<I>` - Integer vectors
- `IterRealData<I>` - Real (f64) vectors
- `IterLogicalData<I>` - Logical (bool) vectors
- `IterRawData<I>` - Raw (u8) vectors
- `IterStringData<I>` - Character vectors (stable, incrementally allocated string pages)
- `IterComplexData<I>` - Complex number vectors
- `IterListData<I>` - List vectors (SEXP elements)
- `IterIntCoerceData<I, T>` - Integer with coercion from other types
- `IterRealCoerceData<I, T>` - Real with coercion from other types

**Sparse/skipping (`SparseIterState`):**
- `SparseIterIntData<I>` - Integer vectors
- `SparseIterRealData<I>` - Real (f64) vectors
- `SparseIterLogicalData<I>` - Logical (bool) vectors
- `SparseIterRawData<I>` - Raw (u8) vectors
- `SparseIterComplexData<I>` - Complex number vectors

### When to Use Which

**Use `IterState` (prefix caching) when:**
- Access is mostly sequential (0, 1, 2, ...)
- You'll eventually access most/all elements
- You need `as_slice()` or full materialization later

**Use `SparseIterState` (skipping) when:**
- Access is sparse and moves forward (e.g., sorted sampling)
- Vector is very large but you only need a few elements
- You don't need skipped elements ever again
- Memory is constrained

### Serializing a concrete iterator cache

The atomic and string `Iter*Data<I>` adapters implement `AltrepSerialize`.
Saving reads the whole declared sequence; restoring builds an adapter of the
same concrete type that has no iterator and serves the saved values. `I` needs
neither `Default` nor a trait object. With `I: Clone`, the adapters implement
`Clone`, which copies the cached prefix and the remaining iterator without
advancing either.

A registered class picks its policies with the derive options:

```rust,ignore
#[derive(Clone, miniextendr_api::AltrepInteger)]
#[altrep(manual, serialize, duplicate = "clone", class = "RangeCache")]
struct RangeCache(IterIntData<std::ops::Range<i32>>);

impl AltrepLen for RangeCache {
    fn altrep_len(&self) -> usize { self.0.altrep_len() }
}
impl AltIntegerData for RangeCache {
    fn elt(&self, i: usize) -> i32 { self.0.elt(i) }
}
impl AltrepSerialize for RangeCache {
    fn serialized_state(&self) -> SEXP { self.0.serialized_state() }
    fn unserialize(state: SEXP) -> Option<Self> {
        IterIntData::unserialize(state).map(Self)
    }
}
```

After R writes into the vector, the bridge serializes R's values, not the
iterator's cache. A source that ends before the declared length has no
complete state to save: the adapter then declines, and R saves the values
the element reads give. String adapters materialize on first access, to hand
out stable borrowed strings.

`IterListData` keeps the elements it has yielded in one R list, allocated on
its first in-bounds read. Each yielded SEXP goes into that list before the
iterator runs again, so a mapping closure may return freshly allocated R
objects. The iterator must still root any objects it keeps between calls. The
adapter roots the list itself, in the same pool as owning `ExternalPtr`
handles, so it is safe before the adapter belongs to an ALTREP class, and
releases it on drop. That pool releases in O(1) in any order. R's finalizers
drop ALTREP owners newest first, and `R_ReleaseObject` scans its list from the
newest root. So `R_PreserveObject` roots for caches read in another order
would take quadratic time to release: 8 s instead of 0.03 s for 50,000 lists
read in reverse. Build, read, clone and drop the adapter on R's main thread
(`!Send + !Sync`).

A list adapter's `Clone` copies its cache list and clones the remaining
iterator without advancing it. The copies share their elements, as R's
`shallow_duplicate()` does: R copies an element that two lists hold before
changing it. Its `AltrepSerialize` saves the realized list; `unserialize`
keeps R's restored list as the cache, without constructing `I`. Unlike an
atomic adapter, which has no value to save for elements a short source never
produced, a list leaves those slots `NULL`, which is also what its element
reads return, so the list is saved as it is. A concrete list class delegates
the same three data traits as above, using `AltrepList`, `AltListData` and
`IterListData`.
