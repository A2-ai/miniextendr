# Arrow Integration

Zero-copy conversions between R vectors and Apache Arrow arrays.

## Quick Reference

```rust
use miniextendr_api::{miniextendr, SEXP};
use miniextendr_api::optionals::arrow_impl::*;

// R numeric → Arrow Float64Array → back to R: zero-copy both directions
#[miniextendr]
pub fn passthrough_numeric(x: Float64Array) -> Float64Array {
    x
}

// R integer → Arrow Int32Array → back to R: zero-copy both directions
#[miniextendr]
pub fn passthrough_integer(x: Int32Array) -> Int32Array {
    x
}

// Compute on Arrow, return to R (copies on return - new data)
#[miniextendr]
pub fn doubled(x: Float64Array) -> Float64Array {
    x.iter().map(|v| v.map(|f| f * 2.0)).collect()
}

// RecordBatch round-trip: primitive columns zero-copy per-column
#[miniextendr]
pub fn passthrough_df(df: RecordBatch) -> RecordBatch {
    df
}
```

## Zero-Copy String Vectors

R stores strings as STRSXP (array of CHARSXP pointers). Each CHARSXP is interned,
GC-managed, and has a known `LENGTH`. Instead of copying into `String`, borrow directly.

### `Cow<'_, str>`: scalar

```rust
#[miniextendr]
pub fn greet(name: Cow<'_, str>) -> String {
    // name is Cow::Borrowed - points directly into R's CHARSXP data
    // No allocation unless you call .to_mut()
    format!("Hello, {}!", name)
}
```

`Option<Cow<'_, str>>` borrows the same way and reads `NULL` and `NA` as `None`.
As a return value, `None` is `NA_character_`.

### `Vec<Cow<'_, str>>`: vector, zero-copy per element

```rust
#[miniextendr]
pub fn upper_first(words: Vec<Cow<'_, str>>) -> Vec<String> {
    // Each element is Cow::Borrowed (zero-copy from R's CHARSXP pool)
    words.iter().map(|w| {
        let mut s = w.to_string();
        if let Some(c) = s.get_mut(0..1) {
            c.make_ascii_uppercase();
        }
        s
    }).collect()
}

// NA-aware variant: None for NA_character_
#[miniextendr]
pub fn count_non_na(words: Vec<Option<Cow<'_, str>>>) -> i32 {
    words.iter().filter(|w| w.is_some()).count() as i32
}
```

### `Cow<'_, [T]>`: numeric slices

```rust
#[miniextendr]
pub fn sum_cow(x: Cow<'_, [f64]>) -> f64 {
    // Cow::Borrowed - x points directly into R's REALSXP data
    x.iter().sum()
}

// Round-trip: input is zero-copy (Cow::Borrowed into R's INTSXP), but the
// IntoR direction copies into a fresh R vector. Unlike Arrow buffers, a bare
// &[T] carries no provenance to prove it points at an R vector start, so a
// borrowed sub-slice can't be told apart from a full borrow — the copy is the
// only sound choice (see #880).
#[miniextendr]
pub fn passthrough_cow(x: Cow<'_, [i32]>) -> Cow<'_, [i32]> {
    x  // zero-copy in; copy back out
}
```

### `RCow<'_, T>`: safe zero-copy round-trip

When you want the round-trip back to R to *also* be zero-copy, use `RCow`
instead of `Cow`. `RCow`'s borrowed arm remembers the source SEXP it was read
from, so `IntoR` returns that exact R object: no copy. A plain `Cow<[T]>`
has nowhere to keep the source, so it always copies (#880):

```rust
use miniextendr_api::RCow;

// Zero-copy BOTH directions: returns the original R vector unchanged.
#[miniextendr]
pub fn passthrough_rcow(x: RCow<'_, f64>) -> RCow<'_, f64> {
    x
}

// Mutation triggers copy-on-write, then materializes a fresh R vector.
#[miniextendr]
pub fn doubled_rcow(mut x: RCow<'_, f64>) -> RCow<'_, f64> {
    for v in x.to_mut() {
        *v *= 2.0;
    }
    x
}
```

A borrowed `RCow` (its `RBorrow` arm) can only be produced by reading an R
vector (its fields are private), so — unlike `Cow::Borrowed(&slice[2..5])` — it can never be a
sub-slice. That structural invariant is what makes returning the stored SEXP
sound. Slice it via `Deref` to get a plain `&[T]`; use `to_mut()` /
`into_owned()` when you need to mutate or keep the data past the call.

### `ProtectedStrVec` vs `StrVec`

`ProtectedStrVec` and `StrVec` both wrap an R STRSXP and provide zero-copy
`&str` access to its elements. They differ in GC safety:

| | `StrVec` | `ProtectedStrVec` |
|---|---|---|
| Storage | SEXP and lifetime marker | SEXP, length and owned-root state |
| Copy | `Copy` | `!Copy` |
| GC protection | Borrows a root (call argument, `ProtectScope`, owner) | Preserved until drop |
| Borrow lifetime | The view's `'a` | Borrow of `&self` |
| `iter()` | `StrVecIter<'a>` | `ProtectedStrVecIter<'a>` |
| `iter_cow()`, which also reads strings that need translation | `StrVecCowIter<'a>` | `ProtectedStrVecCowIter<'a>` |

`ProtectedStrVec` keeps its source alive across `.Call` boundaries and supports
arbitrary drop order. Its accessors tie strings and views to `&self`:

```rust
let dangling: &str;
{
    let sv = unsafe { ProtectedStrVec::new(sexp) };
    dangling = sv.get_str(0).unwrap();
}
// Using dangling here fails to compile: sv does not live long enough.
```

`StrVec<'a>` is a lightweight view for an already-rooted character vector.
`owner.as_strvec()` binds its lifetime to a `ProtectedStrVec` owner. The raw
`TryFromSexp` conversion is unavailable for `StrVec` and `RCow`: use
`try_from_root(root)` with a `ProtectScope` root. Generated wrappers bind their
view to the live argument slot. `TryFromRoot` also supplies zero-copy `Cow`
inputs, including `Option<Cow<'_, str>>`, `Vec<Cow<'_, str>>` and `Vec<Option<Cow<'_, str>>>`.
Raw `TryFromSexp` for those Cow types returns owned data, so it may safely
outlive the source. Main-thread wrappers bind shared `&[T]` and `&str`
parameters to the argument slot the same way. Generated wrappers also
check mutable references and containers for overlapping borrows before
constructing the references.

**Usage examples:**

```rust
use miniextendr_api::ProtectedStrVec;
use std::collections::HashSet;

#[miniextendr]
pub fn count_unique(strings: ProtectedStrVec) -> i32 {
    // Lifetimes tied to &self - compiler enforces GC safety
    let unique: HashSet<&str> = strings.iter()
        .filter_map(|s| s)  // skip NA
        .collect();
    unique.len() as i32
}

// Can't return &str - ProtectedStrVec is consumed by IntoR, so there's
// nothing to borrow from. Return String or the whole ProtectedStrVec.
#[miniextendr]
pub fn first_non_na(strings: ProtectedStrVec) -> String {
    strings.iter()
        .find_map(|s| s)
        .unwrap_or("")
        .to_owned()
}
```

```rust
use miniextendr_api::StrVec;

#[miniextendr]
pub fn has_empty(strings: StrVec<'_>) -> bool {
    // The wrapper binds the view to the call's argument, so neither it nor
    // a &str read from it can outlive the call.
    strings.iter().any(|opt| opt == Some(""))
}
```

## Arrow Arrays

### R → Arrow (already zero-copy for primitives)

```rust
use miniextendr_api::optionals::arrow_impl::*;

#[miniextendr]
pub fn arrow_mean(x: Float64Array) -> f64 {
    // x.values() points directly into R's REALSXP data (zero-copy)
    // NA values are tracked in Arrow's null bitmap, not in the data
    let sum: f64 = x.iter().flatten().sum();
    let count = x.len() - x.null_count();
    sum / count as f64
}

#[miniextendr]
pub fn arrow_filter_positive(x: Int32Array) -> Int32Array {
    // Arrow compute - result is a new array (Rust-allocated)
    x.iter()
        .map(|v| v.filter(|&i| i > 0))
        .collect()
}
```

### Which array each R type gives

| Rust type | R type | Missing values and limits |
|-----------|--------|---------------------------|
| `Float64Array`, `Int32Array` | double, integer | NA is a null slot in both directions |
| `UInt8Array` | raw | Raw has no NA, so a null slot returns as `00` |
| `BooleanArray`, `StringArray` | logical, character | NA is a null slot in both directions |
| `StringDictionaryArray` | factor | NA is a null slot in both directions. A returned dictionary needs string values |
| `Date32Array` | `Date`, double or integer | NA and NaN are null slots, a null slot returns as NA. A fractional day takes the floor, the day R prints. An infinite date, one outside the `i32` range and a number without the class are refused |
| `TimestampSecondArray`, `TimestampMillisecondArray`, `TimestampMicrosecondArray`, `TimestampNanosecondArray` | `POSIXct` (return-only) | A null slot returns as NA; the array's time zone becomes `tzone`. To read a `POSIXct`, call `posixct_to_timestamp()` |
| `ArrayRef` | double, integer, logical, character or raw | Picks the array [from the class, then the R type](#an-arrayref-or-column-follows-the-class), and refuses any other type, `NULL` included. Returns [by its Arrow type](#arrow-types-and-their-r-equivalents) |
| `RecordBatch` | data frame, or a named list of equal-length columns | Each column converts as an `ArrayRef` does. A field is nullable when its column holds an NA. Returns as a data frame, [column by column](#arrow-types-and-their-r-equivalents) |
| `RecordBatches` | None (return-only) | Any number of batches with one schema. Returns as [one data frame](#many-record-batches-as-one-data-frame) |

`posixct_to_timestamp()` returns a `TimestampMicrosecondArray`. It rounds each
time to the nearest microsecond, reads integer-backed times as well as doubles,
and keeps the time zone in `tzone` unless that is empty. A double holds a time
of today to about a quarter of a microsecond, so a time that came from whole
microseconds returns unchanged. An infinite time, or one past the year 294247,
is refused.

`difftime_to_duration()` does the same for a `difftime` and returns a
`DurationMicrosecondArray`. It reads the numbers in the unit that `units()`
gives, from seconds to weeks, and refuses any other unit.

A refusal lists the positions, and for a `RecordBatch` every refused column:

```text
column 'day': infinite date (elements 2, 5); column 'time': infinite time (element 1)
```

### An ArrayRef or column follows the class

Some classes give a vector's numbers another meaning, so an `ArrayRef` argument
and a data frame column look at the class first:

| Class | Array |
|-------|-------|
| factor | `StringDictionaryArray` |
| `Date` | `Date32Array` |
| `POSIXct` | `TimestampMicrosecondArray` |
| `difftime` | `DurationMicrosecondArray`, whatever its units |
| `integer64` (bit64) | `Int64Array`. The vector is a double one whose elements hold int64 bits, so its doubles mean nothing. `NA_integer64_` is a null slot |

A vector without one of these classes keeps the array of its R type, without a
copy for double, integer and raw. Any other class is ignored.

The way back is not symmetric for two of them. A duration returns as a
`difftime` in seconds, so `as.difftime(5, units = "mins")` comes back as 300
seconds. An `Int64Array` returns as a plain double vector, rounded beyond 2^53,
because base R has no 64-bit integer.

### Arrow types and their R equivalents

The columns of a returned `RecordBatch` or `RecordBatches`, and a returned
`ArrayRef`, convert by their Arrow type:

| Arrow type | R value | Null slot |
|------------|---------|-----------|
| `Boolean` | logical | `NA` |
| `Null` | logical | `NA` |
| `Int8`, `Int16`, `Int32`, `UInt16` | integer | `NA` |
| `UInt8` | raw | `00`, since raw has no NA |
| `Float16`, `Float32`, `Float64` | double | `NA` |
| `Int64`, `UInt32`, `UInt64` | double, rounded beyond 2^53 | `NA` |
| `Decimal32`, `Decimal64`, `Decimal128`, `Decimal256` | double, the nearest one | `NA` |
| `Utf8`, `LargeUtf8`, `Utf8View` | character | `NA` |
| `Dictionary`, any integer key, string values | factor | `NA` |
| `Binary`, `LargeBinary`, `BinaryView`, `FixedSizeBinary` | list of raw vectors | `NULL` |
| `Date32`, `Date64` | `Date` | `NA` |
| `Timestamp`, any unit | `POSIXct`, the time zone as `tzone` | `NA` |
| `Time32`, `Time64`, `Duration`, any unit | `difftime` in seconds | `NA` |
| `List`, `LargeList`, `FixedSizeList` | list with one converted vector per row | `NULL` |
| `Struct` | nested data frame | `NA` in every field |

A dictionary that repeats a string gives one factor level for it, and a null
in the dictionary itself is `NA`.

Any other type is an error, never a column of `NA`: a dictionary with other
values, `Interval`, `Map`, `Union`, run-end encoded arrays and list views. The
error names every such column of the batch, a field of a struct as
`struct$field`:

```text
no R conversion for column 'gap' of Arrow type Interval(DayTime), column 's$m' of Arrow type Interval(YearMonth)
```

Cast such a column to a type of the table before returning it. In DataFusion SQL
that is `CAST(x AS DOUBLE)` or `arrow_cast(x, 'Utf8')`.

### Arrow → R (automatic SEXP recovery)

When an Arrow array's data buffer came from R (via `sexp_to_arrow_buffer`),
`IntoR` returns the original SEXP instead of copying. The buffer was recorded
in a registry when it was made, so this is a lookup, not a guess (see
[Buffer registry](#buffer-registry-zero-copy-recovery) below). No wrapper types
needed.

```rust
// This is zero-copy BOTH directions:
#[miniextendr]
pub fn identity(x: Float64Array) -> Float64Array {
    x  // R→Arrow (zero-copy) → Arrow→R (registry hit, zero-copy)
}

// This copies on return (new data, not from R):
#[miniextendr]
pub fn squares(x: Float64Array) -> Float64Array {
    x.iter().map(|v| v.map(|f| f * f)).collect()
}
```

### RecordBatch (data.frame)

```rust
use arrow_array::cast::AsArray;

#[miniextendr]
pub fn df_add_column(df: RecordBatch) -> RecordBatch {
    let col0: &Float64Array = df.column(0).as_primitive();

    // Compute new column
    let new_col: Float64Array = col0.iter()
        .map(|v| v.map(|f| f * 2.0))
        .collect();

    // Build new batch - original columns return to R zero-copy,
    // new column copies (it's Rust-allocated)
    let mut fields = df.schema().fields().to_vec();
    fields.push(Arc::new(Field::new("doubled", DataType::Float64, true)));
    let schema = Arc::new(Schema::new(fields));

    let mut columns = df.columns().to_vec();
    columns.push(Arc::new(new_col));

    RecordBatch::try_new(schema, columns).unwrap()
}
```

### Many record batches as one data frame

A file reader, a query or a simulation gives its result in several batches.
Return them as `RecordBatches`, which holds the batches with their schema and
becomes one data frame.

`RecordBatches::try_from_reader()` reads any `RecordBatchReader`, the trait
that the readers of the `parquet`, `arrow-ipc` and `arrow-csv` crates
implement. miniextendr needs none of these crates. Add the one you read with to
the package's `Cargo.toml`, in the same major version as miniextendr's Arrow
crates (58):

```toml
[dependencies]
arrow-ipc = { version = "58", features = ["lz4", "zstd"] }
parquet = { version = "58", default-features = false, features = ["arrow", "snap", "zstd"] }
```

The features are the compressions a file may use.

An Arrow IPC file, which `arrow::write_feather()` writes in R:

```rust
use miniextendr_api::{arrow_impl::RecordBatches, condition::RError, miniextendr};
use std::{fs::File, io::BufReader};

#[miniextendr]
pub fn read_arrow_file(path: &str) -> Result<RecordBatches, RError> {
    let file = BufReader::new(File::open(path)?);
    let reader = arrow_ipc::reader::FileReader::try_new(file, None)?;
    Ok(RecordBatches::try_from_reader(reader)?)
}
```

`arrow_ipc::reader::StreamReader` reads the streaming format the same way.

A Parquet file, only the columns asked for:

```rust
use parquet::arrow::{ProjectionMask, arrow_reader::ParquetRecordBatchReaderBuilder};

#[miniextendr]
pub fn read_parquet(path: &str, columns: Vec<String>) -> Result<RecordBatches, RError> {
    let builder = ParquetRecordBatchReaderBuilder::try_new(File::open(path)?)?;
    let names = columns.iter().map(String::as_str);
    let mask = ProjectionMask::columns(builder.parquet_schema(), names);
    let reader = builder.with_projection(mask).with_batch_size(65_536).build()?;
    Ok(RecordBatches::try_from_reader(reader)?)
}
```

An error of the reader, also one in the middle of the file, is the error of the
constructor, and the batches read before it are dropped.

Code that makes its own batches adds them one by one:

```rust
use miniextendr_api::arrow_impl::{ArrayRef, DataType, Field, Float64Array, RecordBatch, Schema};
use std::sync::Arc;

#[miniextendr]
pub fn simulate(chunks: i32, rows: i32) -> Result<RecordBatches, RError> {
    let schema = Arc::new(Schema::new(vec![Field::new("conc", DataType::Float64, true)]));
    let mut result = RecordBatches::try_new(Arc::clone(&schema), [])?;
    for chunk in 0..chunks {
        let conc: Float64Array = (0..rows).map(|row| Some(f64::from(chunk * rows + row))).collect();
        result.push(RecordBatch::try_new(Arc::clone(&schema), vec![Arc::new(conc) as ArrayRef])?)?;
    }
    Ok(result)
}
```

`RecordBatches::try_new(schema, batches)` takes batches that exist already.
There is no conversion for `Vec<RecordBatch>`: an empty one would have no
columns. With a schema and no batches, or batches without rows, the data frame
has zero rows and every column its type.

- **Columns** convert as those of a single `RecordBatch`, by the table
  [above](#arrow-types-and-their-r-equivalents) and with the same errors. The
  dictionaries of a column can differ from batch to batch. They give one
  factor with the strings of all of them as levels, in order of appearance.
- **Schema**: every batch needs the columns of the schema, with the same names
  and types in the same order. The nullability and metadata of a column are not
  compared: a null converts as usual, also in a column the schema declares
  non-nullable. The fields inside a list or struct are part of its type, their
  nullability and metadata included. An error names the batch, counted from 1,
  and every column that differs:

  ```text
  Schema error: batch 2 does not match the schema: column 'id' has type Float64, not Int32
  ```

- **Memory**: all batches are in memory before the first R vector is made. R
  allocates each column once, at its full length, and it is filled batch by
  batch, without a joined Arrow copy. The Arrow arrays of a column are dropped
  before the next column is converted. That frees their memory if they own it,
  as those of a Parquet reader do. The arrays of an uncompressed Arrow IPC
  batch are slices of one buffer, which stays until its last column is
  converted.
- **Rows**: at most `i32::MAX`, as for a single `RecordBatch`.

There is no conversion from R. A data frame argument is one `RecordBatch`, which
`RecordBatches::from(batch)` holds, and `RecordBatchIterator::new([Ok(batch)],
schema)` (in `arrow_impl::arrow_array`) makes a reader of it for code that wants
one.

### To and from a C library

A library with an [Arrow C stream interface](https://arrow.apache.org/docs/format/CStreamInterface.html)
takes and gives tables as an `ArrowArrayStream` struct. `RecordBatches` converts
to one and from one, and no column is copied on the way:

```rust
use miniextendr_api::arrow_impl::{
    RecordBatch, RecordBatches, arrow_array::ffi_stream::FFI_ArrowArrayStream,
};
use miniextendr_api::{condition::RError, miniextendr};

unsafe extern "C" {
    /// Reads `records`, writes its result to `out`, and returns 0 if that worked.
    fn engine_run(records: *mut FFI_ArrowArrayStream, out: *mut FFI_ArrowArrayStream) -> i32;
}

#[miniextendr]
pub fn run(records: RecordBatch) -> Result<RecordBatches, RError> {
    let mut records = FFI_ArrowArrayStream::from(RecordBatches::from(records));
    let mut out = FFI_ArrowArrayStream::empty();
    if unsafe { engine_run(&mut records, &mut out) } != 0 {
        return Err(RError::new("the engine failed"));
    }
    Ok(RecordBatches::try_from(out)?)
}
```

`FFI_ArrowArrayStream` is the C struct, so generated bindings can name it in
place of a struct of their own. It comes with miniextendr's `arrow` feature
through `arrow_impl::arrow_array`: a package that uses that path needs no Arrow
crate of its own whose version has to match. The library may read and release
the stream on another thread, also when a column borrows an R vector.

### `alloc_r_backed_buffer`: Rust→Arrow→R zero-copy

Allocate the array in R memory and fill it before Arrow reads it. For a
nonempty array that still covers the entire original buffer, conversion back
to R can return the same vector. A length of zero gives an aligned empty
buffer and a rooted empty R vector. Empty buffers have no unique address
for the registry, so the returned empty vector can be a new one.

`alloc_r_backed_buffer` returns a `Result`. It rejects lengths above R's
vector limit and buffers too large for a Rust slice before allocation.
An actual R allocation failure keeps R's original error.

```rust
use miniextendr_api::{IntoR, SEXP, SexpExt, miniextendr};
use miniextendr_api::condition::RError;
use miniextendr_api::arrow_impl::{
    Float64Array, alloc_r_backed_buffer, arrow_buffer::ScalarBuffer,
};

#[miniextendr]
pub fn generate_sequence(n: i32) -> Result<SEXP, RError> {
    let len = usize::try_from(n).map_err(|_| RError::new("n must be nonnegative"))?;
    // SAFETY: this wrapper runs on R's main thread.
    let (buffer, sexp) = unsafe { alloc_r_backed_buffer::<f64>(len)? };
    for i in 0..n {
        sexp.set_real_elt(isize::try_from(i)?, f64::from(i));
    }

    let values = ScalarBuffer::<f64>::from(buffer);
    Ok(Float64Array::new(values, None).into_sexp())
}
```

### `RStringArray`: string round-trip tracking

Arrow's StringArray and R's STRSXP have incompatible layouts (contiguous data+offsets
vs per-element CHARSXPs). Automatic recovery can't work for strings.
`RStringArray` explicitly tracks the source STRSXP.

```rust
use miniextendr_api::optionals::arrow_impl::RStringArray;

#[miniextendr]
pub fn string_passthrough(x: RStringArray) -> RStringArray {
    // x.source is Some(strsxp) - IntoR returns original STRSXP
    x
}

#[miniextendr]
pub fn string_lengths(x: RStringArray) -> Vec<i32> {
    // Deref to StringArray - all Arrow APIs work
    x.iter().map(|opt| opt.map(|s| s.len() as i32).unwrap_or(-1)).collect()
}
```

`RPrimitive<T>` does the same for a primitive array: `RPrimitive<Float64Type>`,
`RPrimitive<Int32Type>` and `RPrimitive<UInt8Type>` read a double, integer or
raw vector. A plain `Float64Array` already returns the vector its buffer came
from. The wrapper also does so for an empty vector and an ALTREP vector, whose
buffers name no vector, so their attributes survive too.

Both wrappers dereference to the Arrow array and implement `RSourced`:
`r_source()` is the R vector, and `nulls_from_sentinels()` says whether the
nulls are R's own `NA`s. The vector stays alive as long as the wrapper does, in
an `ExternalPtr` as well. `from_arrow(array)` wraps a computed array, which has
no source and is copied when it returns to R.

### ALTREP for Cow string vectors

`Vec<Cow<'static, str>>` supports ALTREP and saves as ordinary R strings. Borrowed input tied to
one call must become owned before it can back a persistent ALTREP object;
static Rust strings can remain borrowed:

```rust
use miniextendr_api::IntoRAltrep;
use std::borrow::Cow;

#[miniextendr]
pub fn lazy_strings(prefix: &str, n: i32) -> SEXP {
    let strings: Vec<Cow<'static, str>> = (0..n)
        .map(|i| Cow::Owned(format!("{}_{}", prefix, i)))
        .collect();
    strings.into_sexp_altrep()
    // R sees a character vector; elements computed on demand via ALTREP Elt
    // readRDS restores a character vector without a Rust owner.
}
```

## How It Works

### Buffer registry (zero-copy recovery)

`sexp_to_arrow_buffer` wraps an R vector's data in an Arrow buffer without
copying. It preserves the vector (`R_PreserveObject`) for as long as the
buffer lives, and, for a standard (non-ALTREP) vector, records the buffer in
a registry: data address and byte length → the SEXP. The buffer's guard
removes the entry when it drops.

`IntoR` for `Float64Array`, `Int32Array` and `UInt8Array` hands back the source
vector only on an exact registry hit, pointer and byte length. Anything else is
copied into a fresh R vector:

- buffers Arrow or DataFusion allocated, such as the `vec![v; 1]` of a
  one-row aggregate column;
- a slice of an R-backed buffer, such as DataFusion's contiguous-run filter
  output, which starts or ends elsewhere (#867);
- a buffer over an ALTREP vector, such as `1:n`. An ALTREP vector's data can
  be another object's memory (the vector R's wrapper class wraps, or the Rust
  buffer behind an Arrow ALTREP vector), so two live vectors can share one
  data address. A standard vector's data lies inside its own allocation, which
  is what lets the registry key name exactly one SEXP;
- an R-backed buffer under a null mask whose null slots do not already hold
  R's NA (`0` for raw). Arrow kernels can keep the values buffer and swap only
  the mask: arrow-select's `nullif` does, so a `NULLIF` result is still an
  exact registry hit. Handing back the source vector would lose those nulls.
  An array read from R builds its nulls from R's NAs, so it passes this check
  and stays zero-copy.

Earlier versions guessed instead. They read the bytes in front of the data
pointer as an R vector header and accepted them if the type, ALTREP bit and
length matched, behind a check that the buffer was unsliced with capacity
exactly its length. That check assumed buffers Arrow allocates itself are
rounded up to 64 bytes, which a `Vec`-backed buffer is not. So a one-row
aggregate's column went through the header read on every conversion, and
heap bytes that happened to look like a header made the data.frame point into
freed Rust memory. The registry reads no memory the buffer does not own.

### String conversion (`try_charsxp_to_str`)

`try_charsxp_to_str()` reads `R_CHAR` + `LENGTH` without copying for UTF-8
and ASCII strings and for native strings in a UTF-8 session, then validates the
bytes in O(n) time. Latin-1 strings, and native non-ASCII strings in a session
whose locale isn't UTF-8, are translated with `Rf_translateCharUTF8`, and a
`bytes` string (or one that is not valid UTF-8) is refused with an `Err`: a
`StringArray` or dictionary conversion lists every refused element in one
error. `try_charsxp_to_cow()` returns `Cow::Borrowed` for the fast path and
`Cow::Owned` when translation is required.

## Type Decision Tree

```text
Need strings from R?
├── Scalar → Cow<'_, str>                     (zero-copy for UTF-8/ASCII)
├── Vector, need ownership → Vec<String>      (copies, lossy NA→"")
├── Vector, read-only → Vec<Cow<'_, str>>     (zero-copy per UTF-8/ASCII element)
├── Vector, NA-aware → Vec<Option<Cow<'_, str>>>
├── View with GC safety → ProtectedStrVec
└── Lightweight view → StrVec<'_>             (Copy, borrows the call's argument)

Need numerics from R?
├── As Rust slice → &[f64] / &[i32]           (zero-copy, borrows the call's argument)
├── Copy-on-write → Cow<'_, [f64]>            (zero-copy, copies on .to_mut())
├── As Arrow array → Float64Array             (zero-copy both directions)
└── Owned copy → Vec<f64>                     (copies)

Need data frames?
├── As Arrow → RecordBatch                    (primitive cols zero-copy both ways)
├── From a file reader or in batches → RecordBatches  (return-only, one data frame)
└── As Arrow (string cols too) → use RStringArray per column
```

The Cow and slice parameters above borrow through `TryFromRoot`; their
lifetimes end with the call. A raw `TryFromSexp` conversion returns owned Cow
data. Read a slice through a root or copy the values into an owned vector.
