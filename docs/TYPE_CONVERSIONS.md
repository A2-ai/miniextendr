# Type Conversions in miniextendr

This guide documents how miniextendr converts between R and Rust types, including NA handling, coercion rules, and edge cases.

## Basic Type Mappings

### Scalar Types

| R Type | Rust Type | Notes |
|--------|-----------|-------|
| Non-factor `integer` (length 1) | `i32` | Reads one integer element. NA produces a conversion error. |
| `numeric` (length 1) | `f64` | NA preserved as `NA_REAL` |
| `logical` (length 1) | `bool` | NA → panic |
| `character` (length 1) | `String`, `&str` | NA → `""` (lossy); use `Option` to preserve NA |
| `raw` (length 1) | `u8` | No NA in raw |
| `complex` (length 1) | `Rcomplex` | Has real/imag NA |
| `difftime` (length 1) | `std::time::Duration` | Read in its `units`, returned in seconds. NA and negative values → error; use `Option` for NA |

A plain `i32` parameter accepts `7L`. It rejects `TRUE`, `NA_integer_` and a factor, ordered factors included. Every native scalar (`i32`, `f64`, `bool` / `RLogical`, `u8`, `Rcomplex`) reads its one value through R's element accessor (`INTEGER_ELT`, `REAL_ELT`, ...), so an ALTREP class that supplies elements but no data pointer converts too.

### Vector Types

| R Type | Rust Type | Notes |
|--------|-----------|-------|
| Non-factor `integer` | `Vec<i32>`, `&[i32]` | NA = `i32::MIN` |
| `numeric` | `Vec<f64>`, `&[f64]` | NA = special bit pattern |
| `logical` | `Vec<bool>` | NA → error; use `Vec<Option<bool>>` to preserve it |
| `character` | `Vec<String>` | NA → `""` (lossy); use `Vec<Option<String>>` to preserve it |
| `raw` | `Vec<u8>`, `&[u8]` | No NA |
| `difftime` | `Vec<std::time::Duration>` | NA → error; use `Vec<Option<Duration>>` to preserve it |
| `list` | Various | See Lists and Collections sections |

No integer conversion reads a factor, whose values are level codes. `i32`,
`Option<i32>`, `&[i32]`, `Vec<i32>` and the containers read through it,
`Vec<Option<i32>>`, `RArray<i32, N>`, and the integer input of the wider
numeric types (`i64`, `Vec<i64>`, `Option<u32>`, ...) refuse it with
`got a factor`, also in a direct `.Call`. Take the codes with `as.integer(f)` in R, or a numeric label
such as `"42"` with [AsNumeric](#numbers-from-text-factors-or-numbers-asnumeric)
or [AsInteger](#integers-from-text-factors-or-numbers-asinteger).

On **return**, a plain native `Vec<T>` or `Box<[T]>` copies into R by default.
The exporting crate can [transfer large native buffers by size](ALTREP.md#native-vector-returns-by-size)
with `altrep_min_bytes`. This setting does not affect input conversion.

For Rust-to-R returns, `[T; N]` uses the same conversion as `&[T]`, without
an intermediate `Vec<T>`. This includes native values, smart integers
(`i64`, `u64`, `isize`, `usize`, `u32`), 128-bit integers, coerced numbers,
`String`, `&str`, `bool` and `Rboolean`. Arrays produce a vector, including typed empty vectors
for `N = 0`; they do not add a `dim` attribute. Direct `IntoR` conversion of
`Option<[T; N]>` maps `None` to `NULL` and `Some` through the array conversion.

### Durations

A `difftime` stores a number and its unit. `std::time::Duration` converts to
and from it without a Cargo feature, in every shape: `Duration`,
`Option<Duration>`, `Vec<Duration>`, `Vec<Option<Duration>>`, `Box<[Duration]>`
and `[Duration; N]`.

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;
use std::time::Duration;

#[miniextendr]
pub fn time_left(budget: Duration, used: Vec<Duration>) -> Option<Duration> {
    budget.checked_sub(used.iter().sum())
}
```

```r
time_left(as.difftime(1, units = "hours"), as.difftime(c(10, 20), units = "mins"))
#> Time difference of 1800 secs
time_left(as.difftime(5, units = "mins"), as.difftime(1, units = "hours"))
#> Time difference of NA secs
time_left(as.difftime(-5, units = "mins"), 0)
#> Error: 'budget' must be a single difftime or number: difftime must not be negative, got -300 seconds
```

A number without a class counts seconds, and an object of another class (a
`Date`, say) is refused. `time::Duration` and `jiff::SignedDuration` convert the
same way under their features and hold negative values too. See
[Durations](CONVERSION_MATRIX.md#durations-difftime) in the conversion matrix.

### 128-Bit Integers

`i128` and `u128` convert as decimal text, since no R type holds them. A
returned value is always `character`, even one an R integer could hold.
An argument takes that text, or whole numbers in an integer or double vector:

```rust
#[miniextendr]
pub fn next_id(id: u128) -> u128 { id + 1 }
```

```r
next_id("18446744073709551615")
#> [1] "18446744073709551616"
next_id(41)
#> [1] "42"
next_id("-1")
# Error: 'id' must be a single non-negative whole number or integer string:
#   invalid non-negative integer: invalid digit found in string
```

`Option<T>`, `Vec<T>`, `Vec<Option<T>>`, `Box<[T]>` and `[T; N]` work both ways,
with `None` as `NA_character_`. A fraction, a value outside the type's range,
empty or other text, and logical or raw input are errors; a vector's error
lists every failing element. A number above 2^53 may already have been rounded
when R read it, so write it as text. `#[derive(DataFrameRow)]` stores such a
field as a character column.

### Nested Collection Types

miniextendr supports converting nested collections to R lists:

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Vec<Vec<T>>` | list of vectors | Any `T` with `Vec<T>: IntoR`; each element is what `Vec<T>` gives |
| `Vec<Option<Vec<T>>>` / `Vec<Option<Box<[T]>>>` | list of vectors | As `Vec<Vec<T>>`; `None` → `NULL` |
| `Vec<&[T]>` / `Vec<Option<&[T]>>` | list of vectors | Any `T` with `&[T]: IntoR`; slices are copied |
| `Vec<Box<[T]>>` | list of vectors | Boxed slices → vectors (any `T` with `Vec<T>: IntoR`) |
| `Vec<[T; N]>` | list of vectors | Fixed arrays → vectors (any `T` with `Vec<T>: IntoR`) |
| `Vec<HashSet<T>>` | list of vectors | Sets → unordered vectors |
| `Vec<BTreeSet<T>>` | list of vectors | Sets → sorted vectors |

These are particularly useful with `#[derive(DataFrameRow)]` where row fields can contain collections.
For the wide integers (`usize`, `u64`, `i64`, `isize`, `u32`) each element decides on its own:
integer when all its values fit, double otherwise.

### Option Types (NA-Safe Scalars)

Use `Option<T>` to handle NA safely on both input and output.

**Input (R → Rust):** NA becomes `None`; non-NA becomes `Some(value)`.
**Output (Rust → R):** `None` becomes the appropriate R NA; `Some(v)` converts normally.
**NULL:** `Option<T>` also maps R's `NULL` to `None` on input.

| R Type | Rust Type | Input NA | Input NULL | Output None |
|--------|-----------|----------|------------|-------------|
| `integer` | `Option<i32>` | `None` | `None` | `NA_integer_` |
| `numeric` | `Option<f64>` | `None` | `None` | `NA_real_` |
| `logical` | `Option<bool>` | `None` | `None` | `NA` (logical) |
| `character` | `Option<String>` | `None` | `None` | `NA_character_` |
| `character` | `Option<&str>` | `None` | `None` | `NA_character_` |
| `character` | `Option<Cow<str>>` | `None` | `None` | `NA_character_` |
| `difftime` | `Option<std::time::Duration>` | `None` | `None` | `NA`, a `difftime` in seconds |

Note: `i32` rejects `NA_integer_` (= `i32::MIN`) on input; you must use `Option<i32>` to receive integer NA.
Note: `bool` rejects logical NA on input; use `Option<bool>` to receive logical NA.
Note: a plain `NA` (R's untyped missing value, a logical `NA` of length one)
reads as `None` for every row, `Option<i32>` and `Option<String>` included, as
`NULL` does (#2305). An optional vector (`Option<Vec<i32>>`) reads it as a value.

**This table covers owned scalars only.** A reference return
(`Option<&i32>`) or a container return (`Option<Vec<T>>`,
`Option<HashMap<...>>`) maps `None` to `NULL` instead of NA — same for
`Result::Err` in most shapes. See the full "Absence Contract" table in
[CONVERSION_MATRIX.md](CONVERSION_MATRIX.md#the-absence-contract-what-none-becomes-in-r)
for every return-type category, including the `Result` side.

### Choosing a Vector Input

R often passes ALTREP vectors, which hold no buffer until something asks for
one: `1:10`, `seq_len(n)`, `as.character(1:n)`, or a vector a Rust function
returned as `Altrep(...)`. Every type below accepts them. They differ in what
they hold and in what they make R build.

| Rust type | What the function gets | An ALTREP input |
|-----------|------------------------|-----------------|
| `RVector<T>` | A rooted handle that reads elements when asked | Requests elements or blocks of at most 256; the provider may materialize |
| `Vec<T>` | Its own copy, free to change and send to a thread | A native `T` (`i32`, `f64`, `u8`, `RLogical`, `Rcomplex`): R builds the whole buffer and keeps it with the vector, then it is copied. Any other `T` reads the elements |
| `&[T]`, `&mut [T]` | A borrow of R's contiguous buffer | R builds the whole buffer and keeps it with the vector |
| `RArray<T, N>` / `RMatrix<T>` | Rooted vector plus checked dimensions; `RArray1D<T>` also accepts a vector without `dim` | [Read cells, rows or columns](RARRAY.md) without requesting a slice of the whole input |
| `SEXP` | The object | R builds the buffer (`ensure_materialized`) |
| `AltrepSexp` | The object, refused if it is not ALTREP | Unchanged until a `materialize_*` call |

An integer `NA` is a sentinel in `RVector<i32>`, `None` in
`RVector<Option<i32>>`, and a conversion error in `RVector<i64>` when you
read that position. `Vec<i64>` checks every position immediately. It also
accepts whole doubles: the double `-2147483648` is a number, not a missing
integer. Neither reader treats factor codes as numbers.

For numeric conversions that decode slots (such as `Vec<i16>`,
`Vec<Option<i64>>` and `Vec<bool>`), ordinary inputs are read in place.
ALTREP inputs are read in blocks of at most 256 into the final Rust
collection without requesting a contiguous source buffer. The provider
can still choose to materialize. A failed conversion reports positions
in the original vector, not offsets within the block.

`Altrep<C>` goes the other way. It returns a Rust value to R as a lazy vector.

Take `RVector<T>` when a function reads part of a vector, stops early, hands
the vector back, or keeps it in a struct. Take `Vec<T>` for an owned copy and
`&[T]` for the fastest pass over a whole vector. `Vec::try_from(&x)` on an
`RVector<T>` also makes an owned copy, without requiring an R buffer. It can be
slower than `Vec<T>` on a long lazy vector (6 ms against 1 ms for ten million
integers of `1:n`), so choose it to save memory.

A struct that keeps an `RVector<T>` or `RObject` can derive `Debug`, whatever
`T` is. The output gives the storage type, the length (`RVector` only), whether
the object is ALTREP and its address. It never reads an element, so printing a
lazy vector leaves it lazy.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RObject, RVector, SexpError, miniextendr};

/// The first value above `limit`. Reads nothing after it.
#[miniextendr]
pub fn first_above(x: RVector<f64>, limit: f64) -> Result<Option<f64>, SexpError> {
    for value in &x {
        let value = value?;
        if value > limit {
            return Ok(Some(value));
        }
    }
    Ok(None)
}

/// Sum non-missing values in order, reading up to 256 slots at a time.
#[miniextendr]
pub fn block_sum(x: RVector<Option<f64>>) -> Result<f64, SexpError> {
    x.try_fold(0.0, |sum, value| Ok(sum + value.unwrap_or_default()))
}

/// The integer vectors in a list, each read only as far as its length.
#[miniextendr]
pub fn integer_lengths(items: RVector<RObject>) -> Result<Vec<i32>, SexpError> {
    let mut lengths = Vec::new();
    for item in items {
        if let Ok(ints) = item?.vector::<i32>() {
            lengths.push(i32::try_from(ints.len()).unwrap_or(i32::MAX));
        }
    }
    Ok(lengths)
}
```

`for value in &x` borrows the handle. `for value in x` moves the handle
into the iterator. Both yield `Result<T, SexpError>` in R order, without
copying the vector. A failed read is one item, not the end of the sequence.
Use `?` to stop there or `RVector::from_results` to collect all errors.

`x.iter()` and `x.into_iter()` are exact-size, double-ended and fused. The
cursor can jump directly to an index: `nth`, `nth_back` and `last` request
only the selected element; `count` uses the length without reading. This
skips errors at unrequested positions. The provider can still do more work:
[a one-pass iterator](ALTREP.md#iterator-backed-altrep) generates the prefix
through the requested index. Cloning the cursor doesn't clone any elements.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn every_other_reversed(x: RVector<f64>) -> Result<RVector<f64>, SexpError> {
    RVector::from_results(x.into_iter().rev().step_by(2))
}
```

When Rust already owns the collection and will keep working with it, use
`RVector::try_from(values)?`. It chooses the element reader and roots the
existing ALTREP conversion in one step. No bare R handle crosses your code.
Use `Altrep(values)` instead if the next step is simply returning it to R.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};
use std::collections::VecDeque;

fn total(samples: VecDeque<Option<i32>>) -> Result<i64, SexpError> {
    let x = RVector::try_from(samples)?;
    x.try_with_slices(|front, back| {
        front.iter().chain(back).flatten().copied().map(i64::from).sum()
    })
}
```

This is different from `values.into_iter().collect::<RVector<_>>()`, which
writes an ordinary R vector. The owner determines what can be reused: a
native `Vec` or `BinaryHeap` keeps its buffer, a native `VecDeque` can stay
split, and sets and linked lists move into indexed storage in iteration
order. Nullable integer deques scan both segments for `Some(i32::MIN)` without
rotating. `try_with_slices` visits the two segments without joining them.
`try_with_slice` takes a snapshot when the values are split. After a writable
pointer or R edit, both methods use current values rather than stale storage.
A supported string-keyed map becomes a named `RVector<RObject>` (a list);
`RVector::try_from(NamedVector(map))?` chooses an atomic vector instead.
For a custom owner or a different compatible reader, name the reader in
`RVector::<T>::try_from(Altrep(owner))?`.

`RVector::try_from` accepts half-open and inclusive integer ranges over
`i8`, `i16`, `i32`, `i64`, `isize`, `u8`, `u16`, `u32`, `u64` and `usize`,
including `0..x.len()` and partially consumed iterators. It keeps only the
remaining range. The reader matches the endpoint type. Bytes (`u8`) use raw
storage. Other integers use R integer slots: `i32::MIN` is the native missing
sentinel, while a non-native reader cannot read missing slots. The direct
conversion therefore rejects non-native integer ranges with values outside
`-2147483647..=2147483647` up front. For a `Range<i64>`, use
`RVector::<Option<i32>>::try_from(Altrep(range))?` to read those slots as missing.
Half-open `Range<f64>` steps by one, with the length rounded up.
All conversions check R's vector length limit.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn last_pair() -> Result<Vec<i32>, SexpError> {
    let x = RVector::try_from(0..1_000_000)?;
    x.try_copy(999_998..)
}
```

A half-open `usize` range can also carry `rev`, `skip`, `take` and `step_by`
in any order. Only the remaining positions must fit. A contiguous run keeps
the compact range representation. A stride computes positions on demand with
no prefix cache; R serialization saves its values. To use positions to read
*another* vector, use `x.project(...)` instead. Arbitrary callbacks such as
`inspect` can have side effects and are not positional adapters.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn newest_positions(n: usize) -> Result<RVector<usize>, SexpError> {
    RVector::try_from((0..n).rev().step_by(4).take(1000))
}
```

When Rust can compute each position independently, use `RVector::indexed_fn`.
The closure takes a zero-based index. Capture owned Rust data, not R roots:
R cannot trace a Rust closure. No index vector or prefix cache is needed.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError, miniextendr};

#[miniextendr]
pub fn alternating(n: usize) -> Result<RVector<bool>, SexpError> {
    RVector::indexed_fn(n, |i| i % 2 == 0)
}
```

`alternating(1000000L)[[1000000L]]` asks for just the last value. R can
request it again, in any order, so the answers must be repeatable. For a
stateful iterator use `RVector::lazy` instead. For already contiguous native
storage prefer `Altrep(values)`.

To specialize bulk reads, give `RVector::indexed` an owned `IndexedSource`
with `len` and `get` methods. No per-source registration is needed.
For native, logical and nullable map outputs, the default `region` calls
`get` for each requested position. Override it for chunked data:
`fn region(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = Self::Item> + '_`
can return an iterator borrowing the source. Yield exactly the requested
values, in order, or the read fails. Single-slot reads use `get`.

Use `source.iter()` before moving the source into R. It borrows the provider
and uses `get` only on visited positions, without calling `region`. `nth`,
`nth_back` and `last` request just the chosen item, and `count` uses the
remaining length. Ordinary Rust adapters may evaluate more items. The
iterator itself needs neither a running R session nor an owned source;
any requirements of the provider still apply.

If a lookup can fail, use `RVector::try_indexed_fn` or set
`type Item = Result<T, E>` on an `IndexedSource` and call `RVector::try_indexed(source)`. The constructor
checks the length, not every item. Reading position 100 need not evaluate
a failing position 2. A failed read is retryable; `try_lazy` instead
remembers the error in a one-pass prefix. In a custom atomic `region`,
yield a `Result` per requested position, including every failure. Errors
in the request are reported together with one-based positions in the source.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn parsed(cells: Vec<String>) -> Result<RVector<i32>, SexpError> {
    RVector::try_indexed_fn(cells.len(), move |i| cells[i].parse::<i32>())
}
```

For `String`, `RString`, either optional form and `RObject` (an R list),
R asks for individual children, not regions. The first successful `get`
at each index installs that child in R-traced storage. Reading the last
child first does not generate its predecessors. Repeated reads and lazy
duplicates share the same child, even for an R environment, `NULL` or `NA`.
The cache indexes regular scans (including reverse and strided reads) as
runs and keeps a sparse table for irregular positions. This compresses the
index, not the children: a complete scan still retains every child in R.
An edit materializes a private vector. A failed string conversion is not
cached; a later read can retry it. Keep Rust data, not R roots, in the
provider itself. Serialization saves the values, not the Rust provider.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{IndexedSource, RVector, SexpError};

struct Labels(usize);
impl IndexedSource for Labels {
    type Item = String;
    fn len(&self) -> usize { self.0 }
    fn get(&self, i: usize) -> String { format!("observation-{}", i + 1) }
}

fn last_label(source: &Labels) -> Option<String> {
    source.iter().last()
}

fn labels(n: usize) -> Result<RVector<String>, SexpError> {
    RVector::indexed(Labels(n))
}
```

When the result depends on an existing vector and R may only need a
few positions, `map` returns another `RVector`, backed by ALTREP. Constructing
it reads no elements. A scalar lookup transforms one element; an atomic region read
uses input blocks of at most 256 slots. Character and list inputs read one
child at a time. A provider can still materialize its
own data. Each map keeps its source reachable through R, so retaining a map
also retains its input chain. Use `try_copy_to_r(..)` for an independent copy.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, miniextendr};

#[miniextendr]
pub fn scale_values(x: RVector<f64>, scale: f64) -> RVector<f64> {
    x.map(move |value| value * scale)
}
```

The result has the same length but no names, dimensions or class. A map can
change the element type. Native `i32`, `f64`, `RLogical`, `Rcomplex` and `u8`
pass their slots through as stored. For instance, `x.map(f64::from)` on an
integer vector converts `NA_integer_` to the number −2147483648.

A `#[repr(transparent)]` newtype deriving `RNativeType` can appear on
both sides of a map. Use the same type directly with `indexed_fn`,
`lazy` or `chain`. Rust retains the distinction between newtypes; R sees
the underlying integer, double, logical, raw or complex vector. Use
`miniextendr_api::rvector::MapElement` for atomic results and both sides of
`zip_map`. Unary `map` and `try_map` accept `LazyElement` inputs, including
`String`, `RString`, their optional forms and `RObject` for list elements.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RString, RVector};

fn blank(labels: RVector<Option<RString>>) -> RVector<Option<bool>> {
    labels.map(|label| label.map(|s| s.is_empty()))
}
```

Use `RString` to retain the R string rather than copy it into a Rust `String`.
A closure like `x.try_map(|s| s.parse::<f64>())` on `RVector<String>` uses
Rust's parser, not R's coercion rules.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RNativeType, RVector, SexpError};

#[repr(transparent)]
#[derive(Clone, Copy, RNativeType)]
struct Metres(f64);

fn distances(n: usize) -> Result<RVector<Metres>, SexpError> {
    let steps = RVector::indexed_fn(n, |i| Metres(if i % 2 == 0 { 0.5 } else { 1.0 }))?;
    Ok(steps.map(|step| Metres(step.0 * 2.0)))
}
```

`bool` maps to logical slots and rejects missing inputs.
To handle missing values as `None`, use `Option<i32>`, `Option<f64>`,
`Option<bool>`, `Option<RLogical>` or `Option<Rcomplex>` on either side of
`map`, `try_map`, `zip_map` or `try_zip_map`. The closure receives every successfully decoded value, including
`None`: use `Option::map` to propagate it, or `unwrap_or` to replace it.
Ordinary double `NaN` is `Some(NaN)`, not `None`. Outer `Option` means `NULL`:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, miniextendr};

#[miniextendr]
pub fn roots(x: Option<RVector<Option<f64>>>) -> Option<RVector<Option<f64>>> {
    x.map(|values| values.map(|v| v.map(f64::sqrt)))
}
```

A lazy `Option<i32>` **map result always uses R doubles**. This stores every
`i32` exactly, including `Some(i32::MIN)`, without inspecting future results
or running the closure twice. In contrast, an already populated `Vec<Option<i32>>`
only needs doubles if a present value collides with R's integer NA. On input,
a fractional or out-of-range double is an error when that position is read.

`x.try_map(f)` applies a fallible function by position. Construction reads no
values. Asking for position 500,000 does not call `f` on the preceding
positions, even if some of those would fail. An error is reported when that
position is read; it is not an NA. A region groups failures of the function
by one-based input position. When maps are composed, a rejected input skips
that call to the next closure. The other requested positions still contribute
to the same diagnostic. After `select`, a downstream map numbers its input in
selection order, including repeated positions. Reading a position again can
run `f` again.
A source that itself generates a sequential prefix still has to advance it.

<!-- docs-examples-check -->
```rust
use miniextendr_api::RVector;

fn checked_roots(x: &RVector<Option<f64>>) -> RVector<Option<f64>> {
    x.try_map(|value| match value {
        Some(v) if v < 0.0 => Err("negative input"),
        other => Ok(other.map(f64::sqrt)),
    })
}
```

Use `RVector::try_lazy` instead for a one-pass iterator that caches results
and errors. Use `try_update` to validate all elements before replacing a handle.

`x.select(&[4, 0, 4])?` selects positions in the given order without reading
other values. `x.filter(|v| *v > 0.0)?` scans a native or nullable vector in
bounded blocks first, because R needs the length. Only membership is stored
(a range, sparse positions or an indexed bitmap), never the predicate.
Reading a region walks just the matching positions, so a mapped source need
not evaluate the skipped values again.
Both return a view that preserves storage type, selected names and attributes
such as factor levels. Indices are zero-based; on an array these operations
return a flat vector in column-major order. For example:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn roots(x: RVector<f64>) -> Result<RVector<f64>, SexpError> {
    Ok(x.filter(|v| *v > 0.0)?.map(f64::sqrt))
}
```

If you only need a total, put the condition inside `try_fold`. This reads
one column once, without building a selection or rereading the matches:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn positive_total(x: &RVector<f64>) -> Result<f64, SexpError> {
    x.try_fold(0.0, |sum, value| {
        Ok(if value > 0.0 { sum + value } else { sum })
    })
}
```

This comparison skips both `NA` and `NaN`. For a replayable indexed source
with `n` values and `k` matches, a successful conditional fold requests `n`
values. `filter` followed by a full fold requests `n + k`. Scattered matches
can turn the second pass into many single-element reads. Keep `filter` when
you need a vector: the predicate runs once, and later reads use the original
positions even if the underlying values change. A conditional fold instead
makes the decision as it accumulates. The two forms need not agree if the
source changes or the callbacks have side effects.

`x.chain(&y)?` returns an indexed, unnamed ALTREP vector for native,
logical and nullable map outputs of the same Rust element type. It checks
the combined length without reading either input. Unlike a sequential
iterator chain, a read in `y` never advances through `x`. A range crossing
the join reads just the overlapping part of each input. A one-pass source
can still generate a prefix within the requested input. As in `map`,
`Option<i32>` output uses doubles and attributes are not copied.

A read passes through every `map`, `zip_map` and `chain` step below it, and
each step needs some of the C stack. When you build a vector in a loop, copy
it with `try_copy_to_r(..)` every few hundred steps. Reading a vector of a
thousand or more steps is an error.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn joined_readings(
    earlier: &RVector<Option<f64>>,
    later: &RVector<Option<f64>>,
) -> Result<RVector<Option<f64>>, SexpError> {
    earlier.chain(later)
}
```

Keep `x.iter().chain(y.iter())` for ordinary Rust traversal. Standard
adapters may visit skipped positions: for example, `inspect` must observe
items passed over by `nth`. For sparse reads from a pure transformation,
apply `map`, `chain`, `zip_map` or `project` to the vector before calling
`iter()`. This keeps position-based access without changing the order or
side effects of Rust iterator closures.

`x.zip_map(&y, f)` combines two vectors lazily by position. Lengths
must match, or one input must have length one. A scalar paired with an empty
vector gives an empty vector. There is no truncation or other recycling:
length 2 paired with length 4 is an error before any element is read. Both
inputs remain reachable from the result. A region request reads a broadcast
scalar once, not once per output element.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError, miniextendr};

#[miniextendr]
pub fn differences(x: RVector<f64>, y: RVector<f64>) -> Result<RVector<f64>, SexpError> {
    x.zip_map(&y, |a, b| a - b)
}
```

When both arguments are the same R object with the same Rust element type,
`zip_map` and `try_zip_map` read each requested position once and pass the
value twice. This also applies to cloned handles, not to different views
of the same storage. A later request reads the source again.

To reduce two columns to one value, `try_zip_fold` reads both in blocks
of at most 256 slots. It does not construct an intermediate vector or read
any other column. For example, a dot product on two double columns is:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn dot(x: &RVector<f64>, y: &RVector<f64>) -> Result<f64, SexpError> {
    x.try_zip_fold(y, 0.0, |sum, a, b| Ok(sum + a * b))
}
```

This uses Rust arithmetic, not R's `sum` missing-value rules. Use
`RVector<Option<f64>>` to handle `NA` explicitly. Lengths count cells, not
matrix rows. `try_zip_fold` follows the same pairing rules as `zip_map`,
reading a broadcast scalar once for the whole reduction. The closure can
borrow local state and call R. A reducer error stops immediately, though the
current block may already have been read. Recoverable input failures are
collected across both columns without resuming the reducer. For exact
single-cell stopping use `x.iter().zip(y)` after checking the lengths:
ordinary iterator `zip` stops at the shorter input and does not broadcast.

`try_zip_map` checks the same length rules at construction, but the closure
can reject individual pairs. The example below returns `NA` if either value
is missing and raises an error for a zero divisor in a complete pair. Reading
another position does not evaluate the rejected pair. Repeating a read can
run the closure again.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError, miniextendr};

#[miniextendr]
pub fn ratios(
    x: RVector<Option<f64>>,
    y: RVector<Option<f64>>,
) -> Result<RVector<Option<f64>>, SexpError> {
    x.try_zip_map(&y, |a, b| match a.zip(b) {
        Some((_, 0.0)) => Err("zero divisor"),
        pair => Ok(pair.map(|(a, b)| a / b)),
    })
}
```

A region read groups closure failures and slot decoding failures by one-based
output position. If either slot cannot be decoded, the closure skips that
pair. The diagnostic distinguishes the left and right inputs. An error from
an upstream provider that cannot supply a region still stops that read.

As with `map`, the vector result has no attributes. Use [array maps](RARRAY.md)
to preserve shape and axis labels.

Consecutive maps can share a scalar or region read. A scalar read can go
straight to the preceding Rust producer even when storage types change;
it still encodes and decodes each intermediate slot, including R missing values. For example, in
`x.zip_map(&y, |a, b| a - b)?.map(|v| v * v)` on doubles, the subtraction
fills the requested output slots and the square updates them in place. This
saves a trip through R for each intermediate block, not the arithmetic itself.
Nullable inputs are decoded as the closure runs, without staging a block of
Rust `Option` values. Keeping an intermediate handle is safe: if it acquires
an R buffer, subsequent reads use that buffer, including any edits.

Use a deterministic `Fn + 'static`: R may skip, repeat or reorder reads. Move
owned Rust data into the closure, not borrowed data, bare R pointers or rooted
R handles. R can trace the source but not roots captured by a Rust closure.
Ordinary R assignment uses copy-on-write. An R pointer request materializes
the mapped values; subsequent reads see that buffer, including edits. Saving
writes the values, not the closure. For exactly-once computation or batched
conversion errors, generate an ordinary vector instead.

### Collecting an iterator

To generate values by index, map a range and collect it directly into R:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn squares() -> RVector<i32> {
    (0..10).map(|i| i * i).collect()
}

fn scale(x: &RVector<f64>) -> Result<RVector<f64>, SexpError> {
    RVector::from_results(x.iter().map(|value| value.map(|v| v * 2.0)))
}
```

Unlike `RVector::map` and `RVector::filter`, collection is eager. The
iterator runs once and can borrow local data. When `size_hint()` gives
matching bounds (as for a mapped range), values go straight into R storage.
For unknown lengths, numeric and logical slots grow in a Rust `Vec` before
the final copy. Character and list slots grow in a rooted R vector so R can
trace every child. Neither path reserves a filter's upper bound. If you want
to transfer the Rust allocation instead, collect into a `Vec` and return
`Altrep(values)`.

Collection and array generators use the element type for encoding. A `bool` becomes a logical,
`Option<String>` uses `NA_character_` for `None`, and `RObject` builds a list.
`MatchArg` writes canonical labels and `RFactor` writes codes with **all**
declared levels, including for an empty iterator. `Option<i32>` writes integers,
like `Vec<Option<i32>>`, and doubles only when a present `Some(i32::MIN)` has to
stay distinct from `None`. A lazy map can't know that in advance, so it always
declares doubles. Other non-native integers must fit non-missing
R integer slots so the same reader can read them back. Use `f64` explicitly
for wider numeric storage. Native slots keep their R sentinels. An ordinary
NaN is not `NA_real_`.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn labels(count: usize) -> Result<RVector<Option<String>>, SexpError> {
    RVector::try_from_iter((0..count).map(|i| (i != 0).then(|| format!("row {i}"))))
}
```

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError, miniextendr};

#[miniextendr]
pub fn even_squares(n: i32) -> Result<RVector<f64>, SexpError> {
    RVector::try_from_iter((0..n).step_by(2).map(|i| f64::from(i).powi(2)))
}
```

`collect::<RVector<_>>()` panics on a construction error. For plain values,
use `RVector::try_from_iter(iter)` to propagate it instead. For an iterator
of `Result<T, SexpError>`, `RVector::from_results(iter)` reports all failing
positions in the collected order, starting at one. Rust's standard
`collect::<Result<RVector<_>, _>>()` stops at the first returned error.
An R exit interrupts either operation. Neither returns a partial vector.

### Editing without changing the input

A cloned handle shares an R object. Even the last Rust handle can have aliases
in R. `make_mut()` on a native vector or array therefore **always detaches**:
it copies current values into fresh ordinary R storage, shallow-copies R
attributes (including names and dimensions), then lends an exclusive native
slice. Use one borrow for all edits. The original, its clones and any lazy
computations over it keep seeing their old values. An error while detaching
leaves the handle unchanged. No check of a Rust reference count alone can
establish R-side uniqueness.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError, miniextendr};

#[miniextendr]
pub fn shift(mut x: RVector<f64>, by: f64) -> Result<RVector<f64>, SexpError> {
    for value in x.make_mut()?.iter_mut() {
        *value += by;
    }
    Ok(x)
}
```

`iter_mut()` belongs to the detached slice, not the shared handle. Logical
`bool`, `Option<T>`, strings and enums are decoded values, not mutable Rust
slots in R memory. To edit those values, call `update` on the vector or
array. It eagerly writes the replacement into fresh R storage. The closure
can borrow local state and runs once per readable element, in column-major
order for arrays.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn normalize(labels: &mut RVector<Option<String>>) -> Result<(), SexpError> {
    labels.update(|label| label.map(|s| s.trim().to_uppercase()))
}

fn roots(x: &mut RVector<Option<f64>>) -> Result<(), SexpError> {
    x.try_update(|value| match value {
        Some(v) if v < 0.0 => Err("negative value".into()),
        other => Ok(other.map(f64::sqrt)),
    })
}
```

Both methods combine read and encoding errors with any errors returned by
`try_update`, by one-based position. Only a complete success replaces the
handle. For live ALTREP inputs, each readable value reaches the closure
before the next read. An edit that materializes the source can therefore
change what the next read sees. Atomic, character and list producer failures skip the closure
and are grouped by their positions in the vector being edited. For example,
if a selection repeats one failing child at positions 2 and 5, a copy or
edit reports both positions together. A single lookup still identifies
the failing child in the source.
This does not roll back side effects of the closure or deep-copy
list children. Use class-specific operations for data frames and S4 objects.

When the R storage type stays the same, all attributes carry over, including
unused levels and ordering for `RFactor`. The caller must maintain any
class-specific constraints. When storage changes, only names, dimensions
and dimension labels carry over: `MatchArg` writes character labels even for a
factor, and `Option<i32>` turns an integer input into doubles when an edit
returns `Some(i32::MIN)`. A double input stays double, whatever the values.

Use `map` instead for a lazy, replayable computation on supported types,
or `RVector::from_results` to build a new vector without source attributes.

### Reusing R strings

Use `RString` when a character element must survive its source vector or
when most labels can be returned unchanged. A handle roots one immutable
R string, even when a lazy provider does not cache it. It borrows UTF-8
text directly and owns a UTF-8 translation if needed. Returning the handle
reuses the original element, including its encoding mark, rather than
interning the translation. A vector edit still allocates a new character
vector for the result.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RString, RVector, SexpError};

fn trim(labels: &mut RVector<RString>) -> Result<(), SexpError> {
    labels.try_update(|s| {
        let trimmed = s.trim();
        if trimmed.len() == s.len() { Ok(s) } else { RString::new(trimmed) }
    })
}
```

`RString` rejects missing or byte-marked text. Use `Option<RString>` for
`NA_character_`, including in scalar arguments and returns. Each live handle
uses a root pool slot on R's thread. Prefer `&str` for a call-scoped borrow
and `String` for owned Rust text that can travel to another thread.

### Inspecting strings and list children without retaining them

For a scan, `try_for_each` lends `&str` for `String` and `RString`, and
`Option<&str>` for their optional forms. An `RVector<RObject>` lends a
`Root` for each list child. On arrays, scan `array.values()` in column-major
order. The visitor can call R. The first read or visitor error stops the
scan; it does not batch failures like a transactional `try_update`.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RObject, RString, RVector, SexpError, TryFromRoot};

fn prefix_count(labels: &RVector<Option<RString>>) -> Result<usize, SexpError> {
    let mut count = 0;
    labels.try_for_each(|s| {
        count += usize::from(s.is_some_and(|s| s.starts_with('h')));
        Ok(())
    })?;
    Ok(count)
}

fn count_integers(children: &RVector<RObject>) -> Result<usize, SexpError> {
    let mut count = 0;
    children.try_for_each(|child| {
        count += <&[i32]>::try_from_root(child)?.len();
        Ok(())
    })?;
    Ok(count)
}
```

The scan reuses one protection slot, including for uncached ALTREP elements.
A UTF-8 translation, if needed, lives only through the callback. Neither the
text nor the child's root can escape. To retain an element independently,
use `get()` or `iter()` with `RString` or `RObject` instead.

### Editing borrowed strings and list children

Use `try_update_with` to edit the same views that `try_for_each` lends.
For `String` and `RString`, return `Cow<str>`: `s.trim().into()` borrows a
slice and `s.to_uppercase().into()` owns the replacement. Returning borrowed
text equal to the full input reuses the original R string and its encoding
mark. A shorter slice, different text or an owned result is interned instead.
For nullable strings, `None` writes `NA_character_`.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RObject, RVector, SexpError};

fn trim(labels: &mut RVector<Option<String>>) -> Result<(), SexpError> {
    labels.try_update_with(|s| Ok(s.map(|s| s.trim().into())))
}

fn replace_nulls(items: &mut RVector<RObject>, default: RObject) -> Result<(), SexpError> {
    items.try_update_with(|child| Ok(child.get().is_nil().then(|| default.clone())))
}
```

For **lists**, `None` keeps the exact child just read. `Some(obj)` replaces
it, even if `obj` holds R `NULL`. Neither removes a slot. The result is a
fresh vector with the same attributes; arrays are edited in column-major
order. As with `try_update`, errors are collected across all positions and
the handle changes only on success. Side effects in the callback, including
changes to shared objects such as environments, are not rolled back.

### Reading a typed vector

To use a different reader for an existing vector or array, borrow it:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RMatrix, RVector, SexpError};

fn nullable(x: &RMatrix<i32>) -> Result<RMatrix<Option<i32>>, SexpError> {
    RMatrix::try_from(x)
}

fn checked(x: &RVector<f64>) -> Result<RVector<Option<i32>>, SexpError> {
    RVector::try_from(x)
}
```

This shares the root, length and any dimensions. The result can outlive the
original handle. It checks storage and class, not individual values: `checked`
accepts double storage, but reading a fraction fails at that position. No
coercion or new buffer is involved. Editing either handle detaches it.

For a list child, move a vector or array into `RObject` with `x.into()`.
Use `x.clone().into()` to keep the original handle too. This transfers or
shares the root without stripping attributes. `child.vector::<T>()?` opens
the stored object again with a checked reader.

`T` decides how an element reads:

| `T` | R vector | `NA` |
|-----|----------|------|
| `i32`, `f64`, `RLogical`, `Rcomplex`, `u8` | The same storage type | Read as R stores it |
| `bool`, `String`, `RString` | logical or character | An error at that element |
| `Option<f64>`, `Option<bool>`, `Option<String>`, ... | As without `Option` | `None`. A `NaN` that is not `NA` stays `Some` |
| `Option<i32>` | integer, or double holding whole numbers | `None`. The double `-2147483648` is `Some(i32::MIN)` |
| An `RFactor` enum, or `Option` of one | A factor with exactly that enum's levels | An error, or `None` |
| A `MatchArg` enum, or `Option` of one | character, or a factor of its choices | An error unless `NA` is a choice, or `None` |
| `RObject` | A list | A `NULL` element is an object (`is_null()`) |

R reserves the lowest integer code for `NA_integer_`. To return a present
`Some(i32::MIN)`, miniextendr writes the exact double `-2147483648` and
uses `NA_real_` for `None`. To read that result back, use `RVector<Option<i32>>`
or opt into `coerce` on `Option<i32>` or `Vec<Option<i32>>`. Without `coerce`,
those two eager types still require integer storage for non-`NULL` values.
Ordinary `NaN`, fractional doubles and values outside the `i32` range are
errors even with `coerce`.

A derived `RFactor` checks the ordered levels once when the vector is
opened. A range copy checks codes only in that range and reports positions
in the original vector. A `MatchArg` without `RFactor` matches labels instead,
so changing the order of the factor levels does not change their meaning.

A factor is refused for `i32`, as it is for `Vec<i32>`. `Option<RVector<T>>`
reads and returns `NULL` as `None`. An empty vector is still `Some`.

- `get(i)` and `iter()` read one element at a time and report its error alone.
- `try_copy(range)` copies to a Rust `Vec<T>`; `Vec::try_from(&x)` copies the whole
  vector. One conversion error names all invalid positions in the requested
  range, numbered from one in the source vector.
- `try_copy_to_r(range)` (native `T`) copies directly into a new, ordinary
  `RVector<T>` with no attributes or reference to the original owner. Both
  range methods take zero-based Rust bounds: `..` for everything, `..3` for
  the first three, `2..=4` for positions 3 through 5 in R. Out-of-bounds
  requests fail rather than clipping. A provider may still choose to build
  its own buffer, but the copy never asks it for a full pointer.
- `try_fold(init, reduce)` passes each decoded numeric, logical, raw or
  complex value to `reduce` in order. It accepts the same element types as
  `map`, including nullable values. It reads up to 256 slots at a time and
  never requests a full pointer. A reducer error stops further calls, but
  the provider may already have supplied the rest of the block. A failed
  block is not visited. If a slot cannot be decoded, the fold stops calling
  the reducer and reports all invalid slots together. Use
  `x.iter().try_fold(init, |acc, item| ...)` to read just one element at a
  time; the closure then receives a `Result` for each element.
- `try_for_each_region` (native `T`) calls the closure with a block of Rust
  memory, so the closure may call R.
- `try_with_slice` calls a closure once with contiguous `&[T]` values, or
  reports conversion errors before calling it. The slice cannot escape.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError};

fn checksum(x: &RVector<u8>) -> Result<u64, SexpError> {
    x.try_with_slice(|bytes| bytes.iter().copied().map(u64::from).sum())
}
```

A matching `Vec<T>`, `Box<[T]>`, `Rc<[T]>` or `Arc<[T]>` ALTREP from this
package can lend its Rust allocation. This includes converted values such as
strings, factors and optional integers, even when R uses doubles to distinguish
`Some(i32::MIN)` from `None`. A shared owner need not detach just to read it.
The owner stays borrowed during the closure: a conflicting request to write
that allocation is refused. To edit the same input during a computation, use
`Vec::try_from(&x)` first.

Ordinary R vectors, foreign classes and incompatible owners use a temporary
Rust `Vec<T>`. So do edited caches and native buffers for which R already
requested a writable pointer: the pointer may still be in use. The temporary
also preserves R's interpretation when a Rust value would decode differently,
for example `Some(NA_real_)` becoming `None`. Use `try_for_each_region` for
native vectors when a full temporary would be too large.

The handle roots the original object, so returning it gives R back the same
vector with its attributes. A list element read as `RObject` has its own root
and outlives the list. Both stay on R's main thread (`!Send + !Sync`).

A range read probes for an existing buffer but never demands one. The class
decides how it answers. It may allocate for each read, or build its data and
keep it. The vectors R wraps when it sets an attribute (`structure(1:n, a = 1)`)
would do that for a block read from R 4.6.2 on, so `RVector` reads the vector
inside the wrapper instead.

See [Receiving ALTREP from R](ALTREP_SEXP.md) for `SEXP` and `AltrepSexp`.

---

## NA Value Representation

### Integer NA

```rust
pub const NA_INTEGER: i32 = i32::MIN;  // -2147483648
```

In R, `NA_integer_` is represented as `i32::MIN`. This means:
- Valid integers: `-2147483647` to `2147483647`
- `i32::MIN` is reserved for NA

**Implication:** You cannot represent `i32::MIN` as a valid value in R integers.

### Logical NA

```rust
pub const NA_LOGICAL: i32 = i32::MIN;  // Same as integer
```

R logicals are stored as integers internally:
- `TRUE` = 1
- `FALSE` = 0
- `NA` = `i32::MIN`

### Real (Double) NA

```rust
pub const NA_REAL: f64 = f64::from_bits(0x7FF0_0000_0000_07A2);
```

R's `NA_real_` is an IEEE 754 NaN whose low 32-bit word is 1954.

**Critical:** This is different from regular `f64::NAN`:

```rust
use miniextendr_api::{IsNA, RNativeType};

let na = f64::R_NA;
let nan = f64::NAN;

assert!(na.is_na());
assert!(!nan.is_na());
assert!(na.is_nan() && nan.is_nan());
```

Only the low word is compared because arithmetic on `NA_real_` quiets the NaN:
`NA_real_ * 1` (and so any computed NA, such as `c(1, NA) * 2`) has bits
`0x7FF8_0000_0000_07A2`, not `NA_REAL`'s `0x7FF0_0000_0000_07A2`, and R still
reports it as `NA`. A bit-exact comparison against `NA_REAL` would read it as a
plain NaN.

**Implication:** When working with `f64` vectors, regular NaN values pass through unchanged. Only values R considers `NA` are treated as NA.

`IsNA` is the native missing-value capability bound for `i32`, `f64`,
`RLogical` and `Rcomplex`. Use `T: IsNA` for generic native NA handling
and `T::R_NA` to construct a missing value. Raw `u8` has no NA and
does not implement it. Types without an in-band NA use `Option<T>` at
conversion boundaries.

For a transparent native newtype, derive `RNativeType` and `IsNA`
together to forward its missing-value check. Generic wrappers get the
`IsNA` implementation only where their field implements it; a raw-byte
instantiation remains usable as native storage. `RNativeType::Storage`
is the underlying physical scalar even for nested wrappers. A mapped,
filtered or edited view reads those slots directly and wraps successful
values, so provider errors retain the same positions as on the scalar view.

`IsNA` follows `R_IsNA`. R's `is.na()` / `anyNA()` and ALTREP
`no_na` hints also count ordinary NaNs; their real/complex checks must
continue to use `is_nan()`.

### String NA

R's `NA_character_` is a special `CHARSXP` pointer (`R_NaString`).

Plain `String` / `&str` conversion maps string NA to `""`, which loses the
distinction between NA and an empty string. Use `Option<String>` for NA-safe
access:

```rust
#[miniextendr]
pub fn handle_string(s: Option<String>) -> String {
    s.unwrap_or_else(|| "was NA".to_string())
}
```

---

## Coercion System

miniextendr provides automatic type coercion for numeric types.

### Coercion Precedence

Two traits control coercion:

1. **`Coerce<R>`** - Infallible (always succeeds)
2. **`TryCoerce<R>`** - Fallible (can fail)

When both exist for a type pair, `Coerce` takes precedence:

```rust
// Blanket impl ensures Coerce always wins
impl<T, R> TryCoerce<R> for T where T: Coerce<R> {
    fn try_coerce(self) -> Result<R, Infallible> {
        Ok(self.coerce())
    }
}
```

### Infallible Coercions (Coerce)

| From | To | Notes |
|------|-----|-------|
| `i32` | `f64` | Widening (no precision loss) |
| `i32` | `i32` | Identity |
| `f64` | `f64` | Identity |
| `Option<T>` | `T` | `None` → NA value |

### Fallible Coercions (TryCoerce)

| From | To | Fails When |
|------|-----|------------|
| `f64` | `i32` | NaN, infinity, fractional, overflow |
| `i32` | `u32` | Negative value |
| `i32` | `NonZeroI32` | Zero value |
| `f64` | `u64` | Negative, NaN, overflow |

### Enabling Coercion

Use `#[miniextendr(coerce)]` to enable automatic coercion:

```rust
// Without coerce: f64 parameter requires numeric input
#[miniextendr]
pub fn square(x: f64) -> f64 { x * x }

// With coerce: accepts integer, coerces to f64
#[miniextendr(coerce)]
pub fn square_coerce(x: f64) -> f64 { x * x }
```

```r
square(2L)        # Error: expected numeric
square_coerce(2L) # 4.0 (integer coerced to double)
```

### Per-Parameter Coercion

```rust
#[miniextendr]
pub fn mixed(
    #[miniextendr(coerce)] x: f64,  // Coerce this one
    y: i32,                          // No coercion
) -> f64 {
    x + y as f64
}
```

### Coercion on access

Choose `Vec<T>` to convert and validate the entire argument before Rust runs.
Choose `RVector<T>` to check the input storage now and convert elements only
when requested. For example, this function can read the last value of `1:1000000`
without building a million doubles:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, SexpError, miniextendr};

#[miniextendr]
pub fn last_number(
    #[miniextendr(coerce)] x: RVector<Option<f64>>,
) -> Result<Option<f64>, SexpError> {
    x.iter().next_back().transpose().map(Option::flatten)
}
```

- `f64` and `i32` accept integer, double, logical and raw storage, not
  factors or text. Narrowing to `i32` rejects fractional, non-finite and
  out-of-range numbers. `NA` passes through as the native sentinel.
- `bool` accepts logicals and integer zeros and ones. Missing values are
  errors unless the element is optional.
- `RVector<Option<T>>` reads `NA` as `None`. For `Option<i32>`, a double
  `-2147483648` is a present integer, distinct from `NA`.

Returning the coerced vector to R returns **converted values** without names,
dimensions or class. Invalid positions can therefore raise an error later, even
in R. Reading a valid position does not check the other positions. Explicit
`no_na` still checks the whole input at the boundary. The lazy reader can retain
the original storage, so do not pass it alongside a mutable slice of that storage.

---

## Option-to-NA Conversion

When returning `Option<T>`, `None` converts to R's NA for the corresponding R type.
When accepting `Option<T>`, R's NA (or NULL) becomes `None` in Rust.

```rust
#[miniextendr]
pub fn maybe_value(x: i32) -> Option<i32> {
    if x > 0 { Some(x) } else { None }
}
```

```r
maybe_value(5L)   # 5L
maybe_value(-1L)  # NA_integer_
```

String NA round-trip:

```rust
#[miniextendr]
pub fn handle_na_string(s: Option<String>) -> Option<String> {
    s.map(|x| x.to_uppercase())
}
```

```r
handle_na_string("hello")     # "HELLO"
handle_na_string(NA_character_)  # NA_character_
```

NULL on input:

```rust
#[miniextendr]
pub fn nullable(x: Option<i32>) -> i32 {
    x.unwrap_or(-1)
}
```

```r
nullable(NULL)        # -1
nullable(NA_integer_) # -1
nullable(42L)         # 42
```

### Coercion for Options

`Option<T>` coerces to `T` with `None` → NA:

```rust
// This works with coercion enabled:
// R's NA_integer_ → None → coerced to NA_real_
#[miniextendr(coerce)]
pub fn option_coerce(x: f64) -> f64 { x }
```

---

## Vector NA Handling

### NA-Aware Vector Types

Both `Vec<Option<T>>` and `Box<[Option<T>]>` are supported for reading and writing
NA-aware vectors. Element-level semantics: `None` ↔ NA, `Some(v)` ↔ concrete value.

**Input (R → Rust):**

| R Type | Rust Type | NA sentinel mapped to `None` |
|--------|-----------|------------------------------|
| INTSXP | `Vec<Option<i32>>`, `Box<[Option<i32>]>` | `i32::MIN` (`NA_integer_`) |
| REALSXP | `Vec<Option<f64>>`, `Box<[Option<f64>]>` | `NA_real_`, including computed NAs (a NaN with low word 1954, as `R_IsNA` checks) |
| LGLSXP | `Vec<Option<bool>>`, `Box<[Option<bool>]>` | `i32::MIN` (`NA_logical_`) |
| STRSXP | `Vec<Option<String>>`, `Box<[Option<String>]>` | `R_NaString` (`NA_character_`) |

Coerced numeric types also support `Vec<Option<T>>` (accepts INTSXP, REALSXP, RAWSXP, LGLSXP):

| Rust Type | Accepted R Types | NA handling |
|-----------|-----------------|-------------|
| `Vec<Option<i64>>` | INTSXP, REALSXP, RAWSXP, LGLSXP | `NA_integer_`/`NA_real_` → `None` |
| `Vec<Option<u64>>` | INTSXP, REALSXP, RAWSXP, LGLSXP | `NA_integer_`/`NA_real_` → `None` |
| `Vec<Option<i8>>`, `Vec<Option<i16>>`, etc. | INTSXP, REALSXP, RAWSXP, LGLSXP | NA → `None` |
| `Vec<Option<i128>>`, `Vec<Option<u128>>` | STRSXP, INTSXP, REALSXP | NA of any of them → `None` |

**Output (Rust → R):**

| Rust Type | R Output | `None` becomes |
|-----------|----------|----------------|
| `Vec<Option<i32>>` | INTSXP | `NA_integer_` |
| `Vec<Option<f64>>` | REALSXP | `NA_real_` |
| `Vec<Option<bool>>` | LGLSXP | `NA` (logical) |
| `Vec<Option<String>>` | STRSXP | `NA_character_` |
| `Vec<Option<i128>>`, `Vec<Option<u128>>` | STRSXP | `NA_character_` |

### Reading Vectors with NA

For vectors with potential NA values, use `Option` element type:

```rust
#[miniextendr]
pub fn count_na(x: Vec<Option<i32>>) -> i32 {
    x.iter().filter(|v| v.is_none()).count() as i32
}
```

Use `Box<[Option<T>]>` when you prefer a fixed-size owned slice over `Vec`:

```rust
#[miniextendr]
pub fn sum_non_na(x: Box<[Option<f64>]>) -> f64 {
    x.iter().filter_map(|v| *v).sum()
}
```

### Writing Vectors with NA

Return `Vec<Option<T>>` to include NA values:

```rust
#[miniextendr]
pub fn add_na_at_end(x: Vec<i32>) -> Vec<Option<i32>> {
    let mut result: Vec<Option<i32>> = x.into_iter().map(Some).collect();
    result.push(None);  // Adds NA
    result
}
```

### Partial-results pattern

```rust
#[miniextendr]
pub fn parse_numbers(strings: Vec<String>) -> Vec<Option<f64>> {
    strings.iter()
        .map(|s| s.parse().ok())  // failed parses become None (NA in R)
        .collect()
}
```

### Numbers from text, factors, or numbers (`AsNumeric`)

Data read from CSV files or spreadsheets often arrives as character, with
numbers mixed with tokens such as `"n/a"` or `"<0.1"`, or as a factor whose
labels are the numbers. `AsNumericVec` (and the length-1 `AsNumeric`) read such
an argument the way `as.numeric()` does, and fail with the offending values
instead of turning them into `NA`:

```rust
use miniextendr_api::AsNumericVec;

#[miniextendr]
pub fn total(x: AsNumericVec) -> f64 {
    x.0.into_iter().flatten().sum()
}
```

```r
total(c(1.5, NA))                  # 1.5    doubles as is
total(c(2L, NA))                   # 2      integer and logical widened
total(c(" 1.5 ", "1e3", "0x10"))   # 1017.5 parsed like as.numeric()
total(factor(c("10", "2")))        # 12     factor labels, not codes
total(c("", "NA", NA))             # 0      blank, "NA" and NA are NA
total(c("1", "n/a", "3", "<0.1"))
#> Error: ... non-numeric value(s): "n/a", "<0.1" (elements 2, 4)
total(list(1))
#> Error: 'x' must be numeric: got list
```

| Input | Result |
|-------|--------|
| double | as is; `NA_real_` → `None`, `NaN` stays `Some(NaN)` |
| integer, logical | widened to `f64`; `NA` → `None` |
| character | R's `R_strtod` on each value, the rest must be blank (surrounding spaces, `Inf`, `-inf`, `NaN`, `1e3`, hex such as `0x1A` all accepted); `NA_character_`, blank strings and the token `"NA"` → `None` |
| factor | each label (`levels(x)[x]`) parsed as character; code `NA` → `None` |
| raw, complex, list, … | refused by the type check, and by the conversion (`SexpError::Type`) |

When a factor has lazy ALTREP levels, the numeric and integer readers fetch
only labels used by nonmissing codes. Repeated codes reuse the parsed result.
An unused level cannot trigger a label lookup, even for an empty factor.

Malformed codes and recoverable failures from indexed character providers
are reported alongside invalid text. Positions refer to input rows, not
level numbers: if rows 1 and 4 use a failed level, both appear in `index`.
An R error or interrupt from a callback still stops the read.

Every value that is not a number is reported in one error, with 1-based element
numbers and at most 10 values listed (the rest counted as `and N more`).
The condition's [`index` field](CONDITIONS.md) lists all the failing
positions, including those omitted from the message. The
token `"NA"` follows `scan()` / `type.convert()`: `as.numeric("NA")` also gives
`NA`, but with a coercion warning. `Option<AsNumeric>` / `Option<AsNumericVec>`
additionally accept `NULL` as `None`.

`#[miniextendr(no_na)]` refuses everything the markers read as missing, not
only what R's `anyNA()` sees: after the conversion the C wrapper also refuses
the token `"NA"`, blank strings, factor labels among those, and `NaN` read from
the text `"NaN"` (as the R guard refuses a numeric `NaN`), with the same
`'x' must not be NA` / `'x' must not contain NA` condition. On
`Option<AsNumeric>`, `NULL` still passes as `None`.

A marker converts to R as its inner `Vec<Option<f64>>` / `Option<f64>`, which
it reads back unchanged, so a `#[miniextendr]` trait method can take one as a
parameter (the trait ABI converts each argument both ways). Returning `.0`
stays the idiom for a function.

### Parsing only the positions you need

For a sparse read, take an `RObject` and call `parse_numeric()` or
`parse_integer()`. They return `RVector<Option<f64>>` and
`RVector<Option<i32>>` respectively. The rules are those of `AsNumericVec`
and `AsIntegerVec`, not Rust's `str::parse` or numeric storage `coerce`.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RObject, SexpError};

fn last_number(input: RObject) -> Result<Option<f64>, SexpError> {
    let numbers = input.parse_numeric()?;
    match numbers.len().checked_sub(1) {
        Some(i) => numbers.get(i),
        None => Ok(None),
    }
}
```

An unsupported input type fails immediately. Invalid values fail when read:
`get` can skip an invalid earlier value, and `try_copy` reports all failures
in the requested range at their original one-based positions. Use the eager
markers to validate the entire argument before entering the function.

The result has no names, class or dimensions. A parsed factor retains its
codes and the levels vector present at admission. Missing codes require no
label lookup. Within a read, runs of equal codes reuse a successful parse;
no lookup table proportional to the number of levels is built. The source
provider can still do its own caching or materialization.

### Integers from text, factors, or numbers (`AsInteger`)

`AsIntegerVec` (and the length-1 `AsInteger`) are `AsNumericVec`'s integer
siblings: they read the same inputs the same way, then store each number as an
`i32`. Where `as.integer()` would lose information, the marker refuses the
value: `as.integer(3.5)` truncates to `3`, and `as.integer(3e10)` gives `NA`
with a warning.

```rust
use miniextendr_api::AsIntegerVec;

#[miniextendr]
pub fn total(x: AsIntegerVec) -> i64 {
    x.0.into_iter().flatten().map(i64::from).sum()
}
```

```r
total(c(2, NA))                    # 2      whole doubles as is
total(c(" 1 ", "0x10", "NaN"))     # 17     parsed like as.numeric(); NaN is NA
total(factor(c("10", "2")))        # 12     factor labels, not codes
total(c("1", "n/a", "3.5", "1e10"))
#> Error: ... non-integer value(s): "n/a", "3.5", "1e10" (elements 2, 3, 4)
total(c(1, 2.5, -2^31))
#> Error: ... non-integer value(s): "2.5", "-2147483648" (elements 2, 3)
```

| Input | Result |
|-------|--------|
| integer, logical | as is; `NA` → `None` |
| double | a whole number in R's integer range as is; `NA` and `NaN` → `None` (`as.integer(NaN)` is `NA`) |
| character | parsed as for `AsNumericVec`, then read as a double |
| factor | each label (`levels(x)[x]`) read as character; code `NA` → `None` |
| raw, complex, list, … | refused by the type check, and by the conversion (`SexpError::Type`) |

R's integer range is `-2147483647` to `2147483647`: `-2147483648` is
`NA_integer_`'s bit pattern, so it is refused as out of range. Every refused
value (not a number, not whole, or out of range) is reported in one error, the
text as given and a double as `as.character()` shows it, with 1-based element
numbers and at most 10 values listed. `no_na`, `Option` and the trait ABI work
as for `AsNumeric`; `no_na` also refuses the text `"NaN"`, which the marker
reads as `None`.

For parsing into an arbitrary `T: FromStr`, use `AsFromStr<T>` /
`AsFromStrVec<T>`: character input only, `NA` refused, and each failing value
quoted in the error with its 1-based position
(`"n/a": invalid digit found in string (element 2)`). They convert to R as
their `Display` text.

### Labels from any atomic vector (`AsCharacter`)

Identifiers in R data are often numbers or factors: subject IDs, visit numbers,
grouping columns read by `read.csv()`. A `Vec<String>` parameter accepts
character input only. `AsCharacterVec` (and the length-1 `AsCharacter`) take
any atomic vector and read it the way `as.character()` does, so the strings are
the ones R produces elsewhere:

```rust
use miniextendr_api::AsCharacterVec;
use std::collections::HashSet;

#[miniextendr]
pub fn n_subjects(ids: AsCharacterVec) -> i32 {
    let distinct: HashSet<String> = ids.0.into_iter().flatten().collect();
    i32::try_from(distinct.len()).expect("fewer than 2^31 subjects")
}
```

```r
n_subjects(c(101L, 102L, 101L))        # 2
n_subjects(factor(c("S1", "S2", NA)))  # 2  factor labels, not codes
n_subjects(c(0.1 + 0.2, 0.3))          # 1  both read as "0.3"
n_subjects(list(1))
#> Error: 'ids' must be coercible to character: got list
```

| Input | Result |
|-------|--------|
| character | as is; `NA_character_` → `None`, `"NA"` and `""` stay values |
| integer, double | R's formatting (doubles to 15 significant digits): `0.1 + 0.2` → `"0.3"`, `1e6` → `"1e+06"`, `100` → `"100"`, `NaN` → `"NaN"`; `NA` → `None` |
| logical | `"TRUE"` / `"FALSE"`; `NA` → `None` |
| complex, raw | `"1+2i"`, `"ff"` (as `as.character()`) |
| classed vector (factor, `Date`, `POSIXct`, …) | its `as.character()` method: factor labels, `"2024-01-15"` for a `Date` |
| list, data frame, `NULL`, … | refused by the type check, as `is.atomic(x)` would, and by the conversion (`SexpError::Type`) |

The text always comes from R, never from Rust formatting (`format!("{}", 0.1 +
0.2)` is `"0.30000000000000004"`). A plain vector goes through R's
`coerceVector()`, as the `as.character()` primitive does. A vector with a class
attribute is passed to `as.character(x)` itself, because `coerceVector()` on the
double underneath a `Date` would give its day count (`"19737"`); an error in
that method becomes the conversion error. Names and `dim` are dropped, as
`as.character()` drops them: a matrix is read in column-major order.

The method's warnings and messages reach the caller's handlers, as those of a
top-level `as.character(x)` do, and their call names `x` rather than the data:

```r
x <- structure(0, class = c("POSIXct", "POSIXt"), tzone = "Foo/Bar")
n_subjects(x)                                         # warns: unknown timezone 'Foo/Bar'
suppressWarnings(n_subjects(x))                       # 1, silently
tryCatch(n_subjects(x), warning = function(w) "tz")   # "tz"
```

That holds for a `#[miniextendr]` function's arguments, which convert inside
the call's boundary. Code that converts outside a boundary (an ALTREP callback
with the `unsafe` guard, a finalizer) runs the method isolated from the
caller's handlers, as `RCall::eval` does: nothing there could carry a
handler's exit past the Rust frames.

Unlike `AsNumeric`, which reads the token `"NA"` and blank strings as missing,
`AsCharacter` keeps `"NA"` and `""` as strings, as `as.character()` does: only
`NA` itself is `None`. `NaN` becomes `"NaN"`; `#[miniextendr(no_na)]` refuses it
along with `NA`, since `anyNA()` counts it. `no_na` also refuses an `NA` that
only the conversion produces, checked after it: a factor `NA` level
(`factor(x, exclude = NULL)`, whose code is not `NA`) and a class's
`as.character()` method returning `NA`. `Option<AsCharacter>` /
`Option<AsCharacterVec>` also accept `NULL` as `None`. Like `AsNumeric`, the
markers convert to R as their inner `Vec<Option<String>>` / `Option<String>`
(for trait-method parameters); returning `.0` stays the idiom.

---

## Slice Lifetimes

When using slice parameters (`&[T]`), be aware of lifetime implications:

```rust
// SAFE: Slice is only used during function execution
#[miniextendr]
pub fn sum(x: &[f64]) -> f64 {
    x.iter().sum()
}
```

Generated wrappers and trait shims convert explicit shared native slices,
and `Vec`s of them, through `TryFromRoot`, tying the borrow to the rooted call
argument. Use the
slice during that call; copy to `Vec` when the data must outlive it.

A bare `SEXP` cannot supply a borrow lifetime. Read shared slices with
`TryFromRoot`. A generated wrapper also checks for overlapping mutable
borrows before constructing references. A root alone only keeps the input
alive.

---

## String Lifetimes

Borrowed strings point directly into a `CHARSXP`; they do not own or root the
R object. When you get a `&str` from R:

```rust
#[miniextendr]
pub fn process_string(s: &str) -> String {
    // s is valid for this .Call while the argument remains reachable
    s.to_uppercase()
}
```

Generated wrappers and trait shims bind explicit `&str`, `Option<&str>`,
`Vec<&str>` and `Vec<Option<&str>>` inputs to the call's root through
`TryFromRoot`.

Use `TryFromRoot` to retain the selected `CHARSXP` for the whole borrow,
including when an ALTREP getter creates a temporary value. Copy to `String`
to keep text after the scope ends. `NA_character_` becomes `""` on the plain
borrowed/owned string paths. Use optional strings when NA must remain
distinguishable from an empty string.

---

## ExternalPtr Semantics

When using `#[derive(ExternalPtr)]`:

```rust
#[derive(ExternalPtr)]
pub struct MyData {
    values: Vec<f64>,
}
```

The Rust data is heap-allocated and owned by R:

1. `new()` allocates Rust data on heap
2. Pointer stored in R's external pointer SEXP
3. R's GC tracks the SEXP
4. When SEXP is collected, Rust `Drop` runs
5. Heap memory freed

**Thread safety:** `ExternalPtr<T>` is `!Send` and `!Sync`: its SEXP, root
and finalizer belong to R's main thread. An argument of that type needs no
`T: Send` (#2027). Move the value out with `into_inner` to hand it to another
thread.

---

## Complex Types

### Lists

Lists convert to various Rust types:

```rust
// Named list → HashMap
#[miniextendr]
pub fn process_map(x: HashMap<String, i32>) -> i32 {
    x.values().sum()
}

// List → Vec of heterogeneous items (requires SEXP)
#[miniextendr]
pub fn list_length(x: List) -> i32 {
    x.len() as i32
}
```

A `List` argument takes any R list, whatever its names. It refuses a pairlist
(`formals(f)`, `pairlist(...)`) with a type error, `'x' must be a list: got
pairlist, convert it with as.list()`, though R's `is.list()` is `TRUE` for one:
`List` is a view with no root of its own, and a coerced copy would be an object
nothing roots, which the function's first allocation could free (#1866). The
same holds for `Option<List>`, `NamedList` and `ListMut`. Call `as.list()` on
the R side.

R lets a name appear more than once (`list(a = 1, a = 2)`), and so does
`List`; `get_named` returns the first element with the name, as `x[["a"]]`
does. It gives `Ok(None)` when no element has the name, and an error that names
the entry when its value has the wrong type (`entry 'a': expected numeric, got
character`), so `x.get_named::<f64>("a")?.unwrap_or(1.0)` reads an optional
entry with a default. A function that needs unique names checks for them itself, with its own
message:

```rust
#[miniextendr]
pub fn settings_count(settings: List) -> i32 {
    if let Some(name) = settings.first_duplicate_name() {
        panic!("`settings` has the name {name:?} more than once");
    }
    settings.len() as i32
}
```

`first_duplicate_name` skips `NA` and empty names. The conversions that would
have to drop a value refuse a repeated name themselves: `HashMap` / `BTreeMap`
(via `TryFromSexp` or `TryFrom<List>`), `NamedVector`, `typed_list!` specs, and a
`#[derive(TryFromList)]` struct whose field name appears twice. `NamedVec<T>`
keeps every value and its name, repeated or not.

### Data Frames

Accept a rooted `DataFrame` and use its typed column accessors:

```rust
#[miniextendr]
pub fn get_column(df: DataFrame, name: &str) -> Result<Vec<f64>, String> {
    df.column::<Vec<f64>>(name)
        .map_err(|error| format!("column {name:?}: {error}"))?
        .ok_or_else(|| format!("missing column {name:?}"))
}
```

Rust-side constructors return the same rooted `DataFrame` type. See
[Data Frames](DATAFRAME.md) for the ownership and conversion traits.

### Dynamic R-native values (`RValue`)

`RValue` is an owned, `Send` value tree for dynamic base-R data. It covers
`NULL`, logical/integer/double/complex/character/raw vectors, and recursive
named or unnamed lists without carrying a live SEXP across threads:

```rust
use miniextendr_api::RValue;

let payload = RValue::List(vec![
    (Some("count".into()), RValue::from(3i32)),
    (Some("labels".into()), RValue::from(vec!["a", "b"])),
]);
```

A tuple whose fields convert to `RValue` becomes an unnamed `RValue::List`,
the same shape as the tuple's own `IntoR`: `RValue::from((1i32, "a"))` is
`list(1L, "a")`. To read an owned list, use `TryFrom` on a tuple of 1–12
fields. Names are ignored. The length must match exactly. Every field,
including a nested tuple, must implement `TryFrom<RValue, Error = SexpError>`.
A single error reports the one-based positions of the failed fields and
keeps their condition classes and data.

```rust
use miniextendr_api::RValue;

let value = RValue::from((1i32, "a"));
let (count, label) = <(i32, String)>::try_from(value).unwrap();
assert_eq!((count, label.as_str()), (1, "a"));
```

`RValue` implements `TryFromSexp` and `IntoR`, preserves NA in its typed vector
variants, and is the representation used by structured condition `data =`
payloads. It deliberately does not model closures, environments, language
objects, S4 objects, external pointers, or ALTREP internals.

### Calls as values (`RCallValue`)

`RCallValue` is the same for a call: an owned, `Send` function and its
arguments, each a symbol, another call or an `RValue` constant. It is how a
condition names its call
([CONDITIONS.md](CONDITIONS.md#conditions-with-a-given-call)), and it converts
both ways:

```rust
use miniextendr_api::{RCallPart, RCallValue};

// pkg::f(x[1, ], n = 2L, "s")
let call = RCallValue::with_function(
    RCallValue::new("::").arg(RCallPart::symbol("pkg")).arg(RCallPart::symbol("f")).into(),
)
.arg(RCallValue::new("[").arg(RCallPart::symbol("x")).arg(1.0).arg(RCallPart::symbol("")))
.named_arg("n", 2)
.arg("s");
```

- **From R** it reads a call (`is.call()`); its parts must be symbols, calls
  or values `RValue` reads. A symbol, a function object inside the call (as
  `do.call()` builds one) or an environment is refused.
- **To R** it builds the call. A symbol or argument name over R's 10000 bytes
  is an error (`RCallValue::unbuildable()` says which), checked before R is
  asked to build it.
- `.arg("x")` adds the string `"x"`, as R's `call("f", "x")` does; a name is
  `RCallPart::symbol("x")`, and the empty symbol is the empty argument.

### Functions (`RFunction`)

An `RFunction` parameter takes an R function, a closure, a builtin (`sum`) or
a special (`quote`), what `is.function()` accepts. Anything else is refused,
`'f' must be a function`; `Option<RFunction>` reads `NULL` as `None`.
`f.call()` starts an `RCall` with the function as its head:

```rust
use miniextendr_api::expression::{REnv, REvalError};
use miniextendr_api::{RFunction, SEXP, miniextendr};

/// `f(x)`; an error in `f` is raised with its own message and classes.
#[miniextendr]
pub fn call_on(f: RFunction, x: f64) -> Result<SEXP, REvalError> {
    f.call()
        .arg_value(x)
        .try_eval_with_handlers(REnv::base().as_sexp())
}
```

`try_eval_with_handlers` keeps the user's handlers: `withCallingHandlers()`
and `suppressWarnings()` see the function's warnings and messages, and its
error comes back as `Err`, raised again with its classes.
`eval_with_handlers` lets the error unwind instead. `RCall::eval` runs the
function at top level, where the user's handlers don't reach.

An `RFunction` is a view, like `List`: the `.Call()` keeps the function alive
for the call. Root it with `Preserved::new(f.as_sexp())` to keep it longer.
An R error cannot unwind through C, C++ or Fortran frames, so a function
called from a foreign library's callback goes through
`unwind_protect::call_unwinding`.

### Matrices

With the `ndarray` feature:

```rust
use ndarray::Array2;

#[miniextendr]
pub fn matrix_sum(x: Array2<f64>) -> f64 {
    x.sum()
}
```

Character matrices/arrays are supported through explicit element-wise
impls (R's STRSXP is a vector of CHARSXP pointers, not contiguous memory, so
the contiguous-copy path used for numeric arrays does not apply). Shape is
preserved as R's `dim` attribute with the same column-major contract as the
numeric conversions, and `Option<String>::None` maps to `NA_character_`:

```rust
use ndarray::Array2;

#[miniextendr]
pub fn label_grid(x: Array2<Option<String>>) -> Array2<Option<String>> {
    x // NA-safe round-trip: None <-> NA_character_
}
```

`Array<String, D>` (without `Option`) mirrors `Vec<String>`: reading maps
`NA_character_` to `""` (lossy). Writing never produces NA.

You can also convert a read-only string view (`ArrayView1`, `ArrayView2`,
`ArrayView3` or `ArrayViewD`) or a shared string array (`ArcArray1` or
`ArcArray2`) directly to R. For example, `labels.t().into_sexp()` writes
a transposed character matrix without cloning the Rust strings. R owns
the returned character data. Use an owned array for the reverse conversion.

---

## Error Cases

A value that fails its Rust-side conversion raises an R error with
`e$kind == "conversion"`, `e$param` set to the parameter's R name,
`e$rust_type` set to the Rust type, and a message in R terms:
`'<p>' must be <expected>: <reason>` (`invalid '<p>' argument: <reason>` for an
opaque custom type without an R-facing expectation). A vector reports every
failing element at once, by reason and 1-based position
(`NA is not allowed (elements 2, 4)`). Some wrappers check the type and length
with R guards first, which raise the same condition with their own message
(`'x' must have length 1`): methods, and the functions
[listed here](ARGUMENT_CHECKS.md#guards-that-stay-in-r). An argument type whose error implements
`RConditionData` contributes its own classes and fields; see
[ERROR_HANDLING.md](ERROR_HANDLING.md#type-conversion-errors) for the wording
table and [classed conversion errors](ERROR_HANDLING.md#classed-conversion-errors).

### Type Mismatch

When R type doesn't match expected Rust type:

```rust
#[miniextendr]
pub fn needs_integer(x: i32) -> i32 { x }
```

```r
needs_integer(1.5)
# Error: 'x' must be a single integer: got numeric
```

### NA in Non-Option

When NA is passed to non-Option parameter:

```rust
#[miniextendr]
pub fn needs_value(x: i32) -> i32 { x }
```

```r
needs_value(NA_integer_)
# Error: 'x' must be a single integer: NA is not allowed
```

### Coercion Failure

When coercion fails:

```rust
#[miniextendr(coerce)]
pub fn needs_int(x: i32) -> i32 { x }
```

```r
needs_int(1e20)
# Error: 'x' must be a single whole number: value out of range
```

---

## Feature-Gated Types

Many additional types are available via Cargo features:

| Feature | Types |
|---------|-------|
| `num-bigint` | `BigInt`, `BigUint` |
| `num-rational` | `Ratio<i32>`, `Ratio<i64>`; `BigRational` with `num-bigint` |
| `rust_decimal` | `Decimal` |
| `uuid` | `Uuid` |
| `time` | `Date`, `OffsetDateTime`, `Duration` |
| `jiff` | `Timestamp`, `Zoned`, `civil::Date`, `SignedDuration` |
| `ndarray` | `Array1`, `Array2`, etc. |
| `nalgebra` | `Matrix`, `Vector`, etc. |
| `indexmap` | `IndexMap`, `IndexSet` |
| `serde` | Native R serialization |
| `serde_json` | JSON string serialization (also enables `serde`) |

Enable in `Cargo.toml`:

```toml
[dependencies]
miniextendr-api = { version = "0.1", features = ["uuid", "time"] }
```

---

## Best Practices

1. **Use `Option<T>` for NA-safe parameters**
   ```rust
   pub fn safe(x: Option<i32>) -> i32 { x.unwrap_or(0) }
   ```

2. **Use slices for read-only vector access** (zero-copy)
   ```rust
   pub fn sum(x: &[f64]) -> f64 { x.iter().sum() }
   ```

3. **Use `Vec<T>` when you need to modify**
   ```rust
   pub fn double(x: Vec<i32>) -> Vec<i32> { x.into_iter().map(|v| v*2).collect() }
   ```

4. **Enable coercion for flexible numeric APIs**
   ```rust
   #[miniextendr(coerce)]
   pub fn flexible(x: f64) -> f64 { x }
   ```

5. **Return `Option<T>` to produce NA values**
   ```rust
   pub fn maybe(x: i32) -> Option<i32> { if x > 0 { Some(x) } else { None } }
   ```

---

## Named Lists

R lists with names can be accessed via `NamedList`, which builds a `HashMap` index for O(1) lookup:

```rust
use miniextendr_api::{NamedList, from_r::SexpError, miniextendr};

#[miniextendr]
pub fn get_option(config: NamedList) -> Result<Option<String>, SexpError> {
    config.get::<String>("name")
}
```

| Method | Description |
|--------|-------------|
| `get::<T>(name)` | O(1) lookup by name, converting to type `T`: `Ok(None)` when absent, an error that names the entry when `T` refuses it |
| `get_raw(name)` | O(1) lookup returning raw SEXP |
| `contains(name)` | Check if a name exists |
| `get_index::<T>(i)` | Positional access (no name lookup), with the same rules |
| `len()` / `is_empty()` | Size queries |

**When to use**: `List::get_named()` is fine for a single lookup. Use `NamedList` when you need multiple lookups on the same list (O(n) build + O(1) per lookup vs O(n) per lookup).

`NamedList` implements `TryFromSexp`, so it can be used directly as a function parameter. `NA` and empty-string names are excluded from the index; a repeated name resolves to its first occurrence, as `x[["name"]]` does in R.

### A vector and its names, in order (`NamedVec<T>`)

`NamedVec<T>` reads a vector together with its names and keeps both in
order, repeated names included. Use it when the order means something, such
as the state, derivative and tolerance order of an ODE system:

```rust
use miniextendr_api::{NamedVec, miniextendr};

#[miniextendr]
pub fn scaled(x: NamedVec<f64>, by: f64) -> NamedVec<f64> {
    let (values, names) = x.into_parts();
    NamedVec::new(values.into_iter().map(|v| v * by).collect(), names)
}
// scaled(c(y = 1, dy = 2, y = 3), 10)  #> c(y = 10, dy = 20, y = 30)
```

- **Values** convert as `Vec<T>` converts the vector, so `NA` follows `T`:
  `NamedVec<f64>` keeps `NA_real_`, `NamedVec<i32>` keeps `NA_integer_` as
  `i32::MIN`, `NamedVec<Option<f64>>` reads it as `None` and `NamedVec<bool>`
  refuses it. The R type must be the one `Vec<T>` takes, so an integer vector
  is not a `NamedVec<f64>`. A named list reads as `NamedVec<Vec<T>>` or
  `NamedVec<List>`.
- **Names** (`names()`) are `None` without a `names` attribute, else one
  `String` per value. Repeated names are kept; check uniqueness yourself if
  you need it. An empty name is `""`. An `NA` name has no `String` form, so it
  is refused, and the error lists every `NA` position.
- **Refused:** a matrix or array (a `dim` attribute) and a classed object (a
  factor, `Date`, `difftime`, ...), whose values would lose their meaning as
  plain numbers. The error says so; `c(x)` or `unclass(x)` passes the values.
  Other attributes are ignored.
- **`Option<NamedVec<T>>`** reads `NULL` as `None`.
- **Returned,** a `NamedVec<T>` gives the values (as `Vec<T>` returns them)
  with the names set. `sexp()` is the argument it was read from, valid for
  the call only.

`NamedVector<M>` (below) reads into a map instead, which needs unique names
and forgets their order.

### Returning named pairs

Choose the R representation for a `Vec<(K, V)>`, an array `[(K, V); N]`
or a slice `&[(K, V)]` (`K: AsRef<str>`):

- `#[miniextendr(prefer = "named_list")]` collects the returned pairs into a
  named list. `V` must implement `IntoR`. For borrowed pairs only `V` must
  also implement `Clone`; keys are read by reference.
- `#[miniextendr(prefer = "named_vector")]` gives a named atomic vector;
  `V` is `i32`, `f64`,
  `u8`, `bool`, `String` or an `Option` of `i32`, `f64`, `bool` or `String`
  (`None` is `NA`).

Both keep the pairs' order and every name, repeated ones included, as R's
`c()` and `list()` do:

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;

#[miniextendr(prefer = "named_vector")]
pub fn column_widths() -> Vec<(&'static str, i32)> {
    vec![("id", 8), ("name", 24), ("id", 4)]
}
// column_widths()  #> c(id = 8L, name = 24L, id = 4L)

#[miniextendr(prefer = "named_vector")]
pub fn readings() -> [(&'static str, Option<f64>); 2] {
    [("before", Some(1.5)), ("after", None)]
}
// readings()  #> c(before = 1.5, after = NA)

#[miniextendr(prefer = "named_list")]
pub fn bands() -> Vec<(String, Vec<f64>)> {
    vec![
        ("low".to_string(), vec![0.0, 0.5]),
        ("high".to_string(), vec![0.5, 1.0, 2.0]),
    ]
}
// bands()  #> list(low = c(0, 0.5), high = c(0.5, 1.0, 2.0))
```

When Rust needs the list itself, collect into `NamedList` on R's main thread.
Both `pairs.into_iter().collect::<NamedList>()` and
`pairs.iter().collect::<NamedList>()` work, as do iterator pipelines without
a known length. The resulting list is rooted. An empty iterator sets
`names = character(0)`. Use `RValue` for mixed types. Do not precompute raw
`SEXP` children: they could be collected before the list exists. For freshly
allocated raw children, use `NamedListBuilder::push_sexp` as each is made.

For an explicit named atomic return (including a nested value), use
`NamedVector(pairs)`. On input, `NamedVector<M>` converts a
`HashMap<String, V>` or `BTreeMap<String, V>` to and from a named atomic
vector: a map has one value per name, in its own order (sorted for a
`BTreeMap`, unspecified for a `HashMap`), and reading a vector with a
repeated name into one is an error.

A package type can be the value too: implement `AtomicElement`
(`miniextendr_api::named_vector`), which says how a `Vec` of it becomes an R
atomic vector and back.

List constructors check the requested length against R's vector limit before
allocating. A direct constructor raises an R error for an impossible length.
A fallible map conversion returns `IntoRError::LengthOverflow`.

Use `let values: Vec<i32> = list.try_into()?;` to read a `List` of integers.
`TryFrom<List>` also supports `HashSet`, `BTreeSet`, `HashMap<String, _>` and
`BTreeMap<String, _>`. All five report failed element conversions together,
using one-based R positions.
The rules for duplicate map keys still apply.

---

## Choosing the R Form at the Return

A type can have several R forms. A wrapper in the return type picks one for that
function, whatever the type's own `IntoR` does:

| Return type | R value |
|---|---|
| `AsList<T>` | list, through `IntoList` |
| `AsExternalPtr<T>` | external pointer |
| `AsRNative<T>` | length-one vector of the native type |
| `AsDataFrame<T>` | data frame, through `IntoDataFrame` |
| `AsVctrs<T>` (feature `vctrs`) | vctrs vector, through `IntoVctrs` |

Each wrapper also has `From<T>`, so `value.into()` works at the end of a chain.
`#[miniextendr(prefer = "...")]` picks the form without a wrapper in the type.

### Returning an iterator

Collect an iterator into an [`RVector`](ALTREP.md) to write it straight into a
new R vector, without a `Vec` in between:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RVector, miniextendr};

#[miniextendr]
pub fn squares(x: &[i32]) -> RVector<f64> {
    x.iter().map(|&x| f64::from(x).powi(2)).collect()
}
```

The item type picks the R type. `Option` items write `None` as `NA`, and the
iterator doesn't need to know its length.

---

## Mutable Input

There are two ways to mutate an R vector's contents from Rust.

### Copy-in / copy-out (`Vec<T>`)

`Vec<T>` copies the R vector on input (`TryFromSexp`), lets you mutate the owned
copy, and copies out to a *new* R vector on return (`IntoR`). The caller's
original vector is untouched:

```rust
#[miniextendr]
pub fn double(mut x: Vec<f64>) -> Vec<f64> {
    for v in x.iter_mut() {
        *v *= 2.0;
    }
    x // copies out to a new R vector on return
}
```

### In-place, zero-copy (`&mut [T]`)

`&mut [T]` (and `Option<&mut [T]>`) borrow R's data pointer *directly* and mutate
the caller's vector **in place** — no copy in, no copy out. This is faster for
large vectors but only works for the contiguous atomic types (`i32`, `f64`,
`u8`; not strings), and it mutates the object the caller passed:

```rust
#[miniextendr]
pub fn add_one_in_place(x: &mut [i32]) {
    for v in x.iter_mut() {
        *v += 1;
    }
}
```

Generated wrappers check native scalar and slice borrows **before conversion**,
in both debug and release builds (#1104, #1252, #1502). Passing the same R
vector to two borrowed parameters raises an error whenever either borrow is
mutable. This includes `&T` / `&mut T` for `i32`, `f64`, `u8`, `RLogical`, and
`Rcomplex`, and scalar/slice combinations. Scalar leaves require length one;
slice leaves require a non-empty vector.

The check follows the selected conversion trait's `NATIVE_BORROW` metadata
(`TryFromSexp` or `TryFromRoot`), so type aliases retain the same checks.
`Vec` and boxed-slice containers, nested lists,
optional values, forwarding newtypes, `Result<T, ()>`, `Missing<T>`, maps, and
borrowed `Cow` / `RCow` views forward the relevant metadata. Tuples describe
each field by position (#2014): a borrowed field is checked against the
tuple's other fields, the fields of nested tuples, and every other parameter,
while owned fields such as `i32` in `(i32, &mut i32)` never take part. A list
whose length differs from the tuple's keeps its length error. Duplicate mutable
leaves within one argument are rejected too. Every conflicting parameter pair
appears in one diagnostic before any reference conversion or user mutation.

Shared/shared aliases are allowed. Optional `NULL`s and empty slice buffers do
not overlap elements. NA scalar values still borrow their length-one buffer.
Wrong native types and wrong scalar lengths retain normal conversion errors.
Owned native containers such as `Vec<i32>` / `Box<[i32]>` and the independent
storage used by `match_arg` with `several_ok` do not retain input borrows.
Custom conversions default to no native borrow metadata; a converter retaining
a native reference must describe it, and forwarding converters must preserve
the delegated conversion's metadata.

An `Either<L, R>` borrows through whichever arm converts, so the check follows
the arm its conversion takes (#1504). It first takes both arms together. When
they meet another argument, the wrapper runs the `Either`'s conversion up to the
point where it would build a reference: the left arm's checks, then the right
arm's. An owned arm's value is kept, so it converts once. A borrowing arm builds
its reference only after the check, which now takes that arm alone:

```rust
#[miniextendr]
pub fn pick(a: Either<i32, &mut [f64]>, b: &[f64]) -> f64 { /* ... */ }
```

`pick(x, x)` with a double vector `x` is refused (the right arm would borrow `x`
mutably while `b` reads it), while `pick(1L, x)` is accepted. With
`a: Either<f64, &mut [f64]>`, passing one double scalar twice is accepted too:
the left arm copies it, so nothing borrows it mutably. This holds for
an `Either` under `Option`, `Missing`, `Result<_, ()>`, `Nullable`, a
`#[derive(TryFromSexp)]` newtype (but not an `Option` of one, which is checked
against both arms), a nested `Either`, a `match_arg` / `choices`
`Either` (whose arm the input's type decides), trait-method shims and the
default methods an impl inherits. A preparation's conversion error is reported
where the argument converts, so argument errors keep their order, but a warning
it defers or a panic it raises happens during the check, before the arguments
ahead of it convert.

Tuple fields and map values select their arms independently, including in
nested lists of those containers (#2340). For example, with
`a: (Either<i32, &mut i32>, String)` and `b: &i32`, the call
`pick(list(x, "s"), x)` accepts an integer scalar `x` because the first field
copies it. A map of `Either<i32, &mut [i32]>` may likewise copy one scalar
and borrow another, longer vector. Each borrowed element is still checked
against every other element and argument before the call. A hand-written
`TryFromSexp` for a type that wraps a borrowing `Either` is checked against both
arms unless it forwards the hidden `__mx_prepare` / `__mx_materialize` hooks.

An ALTREP list can supply a new object on each access. If an argument
borrows native storage from such a list, the wrapper retains each child
until the call returns. The alias check and conversion use the same child,
even for a list nested in an ordinary list, an optional parameter or the
non-choice arm of a `match_arg` parameter. A shared-only tuple also needs
this protection because the parent need not keep its children alive.
An undecided arm or custom converter that would still need to fetch a
borrowed child after the check is refused. Pass an ordinary list instead.
Borrowing a native ALTREP vector directly does not require this list step.

`RVector<T>` and `RObject` hold no pointer, but they read during the call, so
they are checked against every mutable borrow: `f(x, x)` with
`x: RVector<f64>, y: &mut [f64]` is refused, and so is a list that contains
the vector `y` borrows, at any depth. The check does not make a lazy argument
build a buffer. The elements of an ALTREP list are unknown until they are
read, so such a list is refused beside a non-empty mutable slice. An ALTREP
class that computes its values from another argument's vector without exposing
a buffer (`as.character(y)` before R expands it) can't be recognized: don't
write to `y` while reading it. The same goes for a handle kept in a struct
from an earlier call.

The wrapper checks object identity first. When a distinct ALTREP vector is
involved, it compares the byte ranges the native conversions will borrow.
Overlapping storage is allowed only for shared borrows. Mutable list conversions
(`Vec<&mut T>`, `Vec<&mut [T]>`, and their optional-element forms) also collect
and check every raw buffer range before constructing references. This rejects
distinct ALTREP objects exposing identical or partially overlapping storage.
Type, length, and overlap failures are reported together with element positions.
Direct callers must still keep the sources rooted and exclude borrows held
outside that conversion; the list check does not supply a lifetime. Accept
`Vec<T>` for copy-in/copy-out semantics when an input's ownership is uncertain.

---

## Borrowed vector roots

`StrVec<'a>`, `RCow<'a, T>`, `Cow<'a, [T]>`, `Cow<'a, str>` and the shared
references `&'a [T]` and `&'a str` borrow R storage, so their lifetime has to
come from whatever keeps that storage reachable. A `SEXP` is `Copy` and carries
no lifetime. Use `T::try_from_root(root)` with a `Root<'a>` from a
`ProtectScope`, or `ProtectedStrVec::as_strvec()` to borrow from an owned
character vector.

`StrVec` and `RCow` require roots. The `Cow` conversions return owned data
when given a bare SEXP and borrow when given a root. Shared references
use the same checks, errors and alias metadata as generated wrapper
arguments. The compiler rejects `try_from_sexp` for a type containing
a reference to R storage, including an optional value or a nested
container.

A `#[miniextendr]` parameter of one of these types (bare or path-qualified;
`Option<Cow<'_, str>>`, `Vec<Cow<'_, str>>` and `Vec<Option<Cow<'_, str>>>` too) is bound to the C
wrapper's argument slot through a `ProtectScope` that lasts until the result
is converted, so it and every string or slice read from it cannot outlive the
call. Functions with a view or `Cow` parameter run on R's main thread. Shared
references (`&[T]`, `&str`, `&i32`, `&f64`, `&u8`, `&RLogical`, `&Rcomplex`),
their `Option` forms and `Vec`s of them, nested `Vec`s included, are bound the
same way when the function runs on the main thread. A borrowed argument
wrapped in `Nullable` uses the same root or external-object borrow guard as
its `Option` counterpart. The trait-ABI shims bind
all of them through a local scope, after the arity check. When the argument is
an ALTREP list or character vector, the scope also keeps each element the
conversion borrows ([Borrowing transient ALTREP
elements](GC_PROTECT.md#borrowing-transient-altrep-elements)). A parameter that names `'static`
anywhere in its type is a compile error naming the fix: write `'_` or elide
the lifetime, or take an owned type (`ProtectedStrVec`, `Vec`, `String`) to
keep the data.

The macro recognizes these types by name. An alias or a newtype of a view has
to take a `SEXP` and call `try_from_root` in the body; one of a reference
converts through `TryFromSexp`.

Generated wrappers and trait shims bind mutable references to the call.
Rust checks the resolved argument type after alias preflight and conversion.
For example, `type Row<'a> = (String, &'a mut i32)` works with
`row: Row<'_>`. A parameter of type `Row<'static>` fails to compile.
The same check applies inside vectors, boxed slices, maps, named vectors,
`Option`, `Nullable`, `Missing`, `Result<_, ()>`, both arms of `Either`
and derived newtypes. Use `String` or `Cow<'_, str>` for a string in a
mixed tuple. A raw string converter cannot keep a transient ALTREP element
alive.

### Migrating a custom conversion

A manual implementation that returns an owned value adds one declaration
and keeps its safe method. This also works in a crate with
`#![forbid(unsafe_code)]`.

```rust
use miniextendr_api::{SEXP, SexpError, TryFromSexp};
use miniextendr_api::from_r::access::RawReadable;

struct Count(i32);

impl TryFromSexp for Count {
    miniextendr_api::owned_sexp!();
    type Error = SexpError;

    fn try_from_sexp(input: SEXP) -> Result<Self, Self::Error> {
        i32::try_from_sexp(input).map(Count)
    }
}

fn read<T: TryFromSexp<Access: RawReadable>>(input: SEXP) -> Result<T, T::Error> {
    T::try_from_sexp(input)
}
```

The generic bound proves that a bare SEXP suffices. A raw R handle still
needs its usual GC protection. A trait method that reads an R result after
a cross-package call must likewise return an owned value such as `String`.

Prefer `#[derive(TryFromSexp)]` for a newtype. The derive forwards the
inner conversion's access mode, native borrow metadata, validation and
preparation. Handwritten borrowing converters must forward those contracts
too. For example, a wrapper around a mutable integer can delegate to the
native reference converter.

```rust
use miniextendr_api::{SEXP, SexpError, TryFromSexp};
use miniextendr_api::from_r::NativeBorrow;

struct Slot<'a>(&'a mut i32);

impl<'a> TryFromSexp for Slot<'a> {
    type Access = <&'a mut i32 as TryFromSexp>::Access;
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = <&'a mut i32>::NATIVE_BORROW;

    fn try_from_sexp(input: SEXP) -> Result<Self, Self::Error> {
        // The trait requires RawReadable, which this borrowing mode lacks.
        unsafe { Self::__mx_read(input) }
    }

    unsafe fn __mx_read(input: SEXP) -> Result<Self, Self::Error> {
        // The wrapper has checked the native borrow and retained the input.
        unsafe { <&mut i32>::__mx_read(input) }.map(Slot)
    }
}
```

Use the checked argument path for this converter. The unsafe hook requires
the exact storage to remain rooted and exclusive through the borrow.
A character element that needs independent retention must be read through
`TryFromRoot`. In a mixed container use owned strings or `Cow`.

A `Missing<T>` parameter containing a view skips conversion when the caller
omits the argument. A `Result<T, ()>` containing a view reads `NULL` as
`Err(())`. Supplied values borrow from the original argument in both cases.
These wrappers can be combined as `Missing<Result<StrVec<'_>, ()>>` to
distinguish omission, explicit `NULL` and a supplied character vector.
With the `either` feature, `Either<L, R>` containing a view tries both arms
against the same root, left first. For example, `Either<RCow<'_, i32>, String>`
accepts an integer vector or a string. Both arms implement `TryFromRoot`;
owned numeric, logical and string scalars delegate to their usual input
conversion. A downstream type can implement `TryFromRoot` for its own arm.
The alias check considers both rooted arms when another argument borrows the
same storage mutably.

A trait View owns the R root for its return value only until the method
returns. Return `ProtectedStrVec` or an owned `Vec<T>` from the trait method
when the caller needs to keep the value.

---

## Known Limitations

- **Borrowed inputs** require a root or a checked wrapper argument. See [Borrowed vector roots](#borrowed-vector-roots).

See [GAPS.md](GAPS.md) for the full catalog of known limitations and workarounds.

---

## See Also

- [COERCE.md](COERCE.md) -- Type coercion trait design
- [R_COERCE.md](R_COERCE.md) -- `as.<class>()` coercion methods
- [CONVERSION_MATRIX.md](CONVERSION_MATRIX.md) -- R type x Rust type behavior reference
- [FEATURES.md](FEATURES.md) -- Feature-gated types (ndarray, nalgebra, uuid, time, etc.)
- [GC_PROTECT.md](GC_PROTECT.md) -- RAII-based GC protection for SEXP lifetimes
- [ERROR_HANDLING.md](ERROR_HANDLING.md#type-conversion-errors) -- Type conversion error messages
