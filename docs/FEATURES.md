# Feature Flags Reference

miniextendr-api uses Cargo feature flags to enable optional integrations.
Only `default` features are enabled automatically.

## Quick Reference

| Feature | What it enables | Dependencies added |
|---------|----------------|-------------------|
| **Default** | | |
| `doc-lint` | Build-time lint checking `#[miniextendr]` source-level attributes | (forwarded to miniextendr-macros) |
| **Core / R Integration** | | |
| `nonapi` | Non-API R symbols (mutable `DATAPTR`, `ATTRIB` / `SET_ATTRIB`) | (none) |
| `rayon` | Parallel iterators via Rayon | rayon |
| [`tokio`](#tokio) | Async functions and inherent methods with interruptible waits | tokio (rt, time) |
| `connections` | Experimental custom R connection framework | (none) |
| `indicatif` | Progress bars via R connections / console | indicatif (implies `connections`, `nonapi`) |
| `vctrs` | vctrs class construction + `#[derive(Vctrs)]` macro | (forwarded to miniextendr-macros) |
| **Error reports** | | |
| `rootcause` | `rootcause::Report` as an R error with causes and visible attachments | rootcause 0.13 (Rust 1.89 or later) |
| `exn` | `exn::Exn<E>` as an R error with causes and frame locations | exn 0.3 |
| **Serialization** | | |
| `serde` | Direct Rust-R serialization (`RSerializeNative`, `RDeserializeNative`) | serde |
| `serde_json` | JSON string serialization (`RSerialize`, `RDeserialize`) | serde, serde_json |
| `toml` | TOML value conversions | toml |
| **Matrix / Array** | | |
| `ndarray` | N-dimensional array conversions (`Array1`..`Array6`, views) | ndarray |
| `nalgebra` | Linear algebra types (`DVector`, `DMatrix`, `SVector`, `SMatrix`) | nalgebra 0.35 (Rust 1.89 or later) |
| `blas-lapack` | Matrix products, linear solves, factorisations, SVD and eigenvalues with R's BLAS/LAPACK | (none; links R's `libRblas` / `libRlapack`) |
| **Numeric Types** | | |
| `num-bigint` | Arbitrary-precision integers and exact arithmetic (`BigInt`, `BigUint`) | num-bigint, num-integer |
| `num-rational` | Exact fractions (`Ratio<i32>`, `Ratio<i64>`; `BigRational` with `num-bigint`) | num-rational |
| `rust_decimal` | Fixed-point decimals (`Decimal`) | rust_decimal |
| `ordered-float` | Order or reject NaN values (`OrderedFloat`, `NotNan`) | ordered-float |
| `num-complex` | Complex numbers (`Complex<f64>`) | num-complex |
| **Adapter Traits** | | |
| `num-traits` | Generic numeric operations (`RNum`, `RSigned`, `RFloat`) | num-traits |
| `bytes` | Byte buffer operations (`RBuf`, `RBufMut`) | bytes |
| **String / Text** | | |
| `uuid` | UUID conversions (`Uuid`, `Vec<Uuid>`) | uuid (with `v4` feature) |
| `regex` | Compiled expressions and sets (`Regex`, `RegexSet`) | regex |
| `url` | Validated URL conversions (`Url`, `Vec<Url>`) | url |
| `aho-corasick` | Multi-pattern search with byte or character offsets | aho-corasick |
| `globset` | Path-aware glob matching with reusable path candidates | globset |
| **Date / Time** | | |
| `time` | `OffsetDateTime`, `Date`, `Duration` conversions | time (with formatting/parsing/macros) |
| `jiff` | `Timestamp`/`Zoned`/`civil::Date`/`SignedDuration` conversions + ALTREP + vctrs | jiff 0.2 (bundled tzdb) |
| **Random Number Generation** | | |
| `rand` | Wraps R's RNG with `rand` traits (`RRng`) | rand |
| `rand_distr` | Sample distributions with R's RNG and query moments | rand, rand_distr |
| **Collections** | | |
| `indexmap` | Order-preserving maps (`IndexMap<String, T>`) | indexmap |
| `tinyvec` | Small-vector optimization (`TinyVec`, `ArrayVec`) | tinyvec (with `alloc`) |
| **Either / Sum Types** | | |
| `either` | `Either<L, R>` sum type conversions | either |
| **Binary Serialization** | | |
| `borsh` | Borsh binary serialization (`Borsh<T>` wrapper) | borsh (with `derive`) |
| **Bit Manipulation** | | |
| `bitflags` | Bitflags-integer conversions (`RFlags<T>`) | bitflags |
| `bitvec` | Packed logical vectors (`RBitVec`, `RBitVecNA`) | bitvec |
| **Binary Data** | | |
| `raw_conversions` | POD types via bytemuck (`Raw<T>`, `RawSlice<T>`) | bytemuck (with `derive`) |
| `sha2` | SHA-256/SHA-512 hashing helpers | sha2 |
| `blake3` | BLAKE3 hashing (hex + 32-byte digest), keyed hashing, key derivation | blake3 (default-features off) |
| `md5` | MD5 hashing helpers (interop only — broken crypto) | md5 |
| `zstd` | Buffer and stream compression, bounded decompression | zstd (bundled C via zstd-sys) |
| **Temporary storage** | | |
| `tempfile` | R session temporary names, files and directories | tempfile |
| **Formatting** | | |
| `tabled` | ASCII/Unicode table formatting | tabled |
| **Arrow / DataFusion** | | |
| `arrow` | Zero-copy R vector / data.frame to Apache Arrow array conversions | arrow-array, arrow-buffer, arrow-schema |
| `datafusion` | Sessions and data frames (implies `arrow`) | arrow-select, datafusion, tokio |
| `datafusion-sql` | SQL queries over Arrow batches | datafusion/sql |
| `datafusion-default` | All upstream DataFusion defaults, including SQL | datafusion/default |
| **Logging** | | |
| `log` | Routes Rust `log` macros (`info!`, `warn!`, `error!`) to R console | log |
| **Diagnostics** | | |
| `macro-coverage` | Macro expansion coverage module for auditing | (none) |
| `growth-debug` | Collection-growth counters and reports | (none) |
| **Project defaults** | | |
| `strict-default`, `coerce-default`, `no-preconditions-default` | Default conversion/wrapper policies | (forwarded to miniextendr-macros) |
| `r6-default`, `s7-default` | Default class system (mutually exclusive) | (forwarded to miniextendr-macros) |

---

## Default Features

### `doc-lint`

Enables the build-time lint that checks `#[miniextendr]` source-level attributes
for consistency. Warns on missing or mismatched annotations.

The advisories are delivered through rustc's `deprecated` lint (the macro emits a
`#[deprecated]` const that the generated code reads), so a crate that sets
`#![deny(deprecated)]` — or builds with `-D warnings` / `RUSTFLAGS=-Dwarnings` —
escalates them to hard errors. That is a reasonable strict mode, but be aware the
escalation is controlled by your lint configuration, not by this feature.

Forwarded to `miniextendr-macros/doc-lint`. Disable with `default-features = false` if
the lint causes issues during development.

---

## Choosing dependency features

Each optional integration requests only the dependency features its adapter
needs. For example, `rand` provides R's RNG, `rand-std-rng` adds `StdRng`, and
`rand-default` requests the complete upstream `rand` default set. Each switch
enables its parent integration, so one name is enough.

```toml
[dependencies]
miniextendr-api = { version = "0.1", features = ["datafusion-sql", "datafusion-parquet", "rand-std-rng"] }
```

For integrations with optional defaults, use `<crate>-default` for the whole
set or `<crate>-<feature>` for individual defaults. Keep the integration's
spelling and replace underscores in the upstream feature with hyphens, as
in `rust_decimal-serde` and `rand-thread-rng`. Required features stay enabled.
For example, the TOML adapter always needs parsing, display and Serde.

For an upstream feature outside the default set, add the same crate directly
to your package with a compatible version and `default-features = false`.
Cargo combines requests for the same dependency, so another crate may also
enable features. Check the resolved set with `cargo tree -e features -i datafusion`.

## Core / R Integration Features

### `nonapi`

Enables access to non-API R symbols that are not part of R's public C API. These
symbols may change between R versions and will cause `R CMD check` warnings.

**What it unlocks:**
- `DATAPTR` -- mutable data pointer (prefer `DATAPTR_RO` when possible)
- `ATTRIB`, `SET_ATTRIB` -- the raw attribute pairlist (prefer
  `SexpExt::has_attributes()`, `get_attr()` / `set_attr()` and
  `is_identical()`)
- `OBJECT`, `SET_OBJECT`, `LEVELS`, `SETLEVELS` -- SEXP header bits (prefer
  `SexpExt::is_object()`)

See [NONAPI.md](NONAPI.md) for the full tracking list.

### `rayon`

Parallel iterators via the Rayon crate, with R-safe interop.

**Provides:**
- `RParallelIterator` -- adapter trait for exposing parallel iterators to R
- `RParallelExtend` -- parallel collection building
- `with_r_vec()` -- zero-copy parallel fill into R vectors
- `with_r_matrix()` -- parallel matrix fill
- `reduce()` -- parallel reductions returning R scalars

See [RAYON.md](RAYON.md) for the full guide.

### `tokio`

Enable `tokio` on `miniextendr-api` to export an `async fn`. An R caller
waits for the return value. Use `tokio-macros` to overlap two operations
in the same call. For example, the following function reads two files
concurrently with `features = ["tokio-fs", "tokio-macros"]`.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{miniextendr, tokio};

#[miniextendr]
pub async fn read_pair(first: &str, second: &str) -> Result<Vec<String>, std::io::Error> {
    let (a, b) = tokio::try_join!(
        tokio::fs::read_to_string(first),
        tokio::fs::read_to_string(second),
    )?;
    Ok(vec![a, b])
}
```

All switches below include `tokio`. The bridge always selects the current-thread
scheduler, including when another dependency enables a larger set of features.

| Feature | What it adds |
|---|---|
| `tokio-sync` | Channels, semaphores, mutexes and other synchronization primitives |
| `tokio-macros` | `join!`, `try_join!` and `select!` |
| `tokio-io-util` | Async read and write extensions, buffers and in-memory streams |
| `tokio-net` | Sockets and the I/O driver |
| `tokio-fs` | File operations using the blocking pool |
| `tokio-io` | `tokio-io-util`, `tokio-net` and `tokio-fs` together |
| `tokio-rt-multi-thread` | APIs for creating a separate multithreaded Rust runtime |
| `tokio-io-std`, `tokio-process`, `tokio-signal`, `tokio-parking-lot` | Corresponding upstream features, including `parking_lot` |
| `tokio-full` | Upstream `full` and all the switches above |

Keep R calls in the top-level future. Spawned tasks, even local ones, cannot
call R. Send Rust values back to the caller for [progress callbacks](THREADS.md#reporting-progress-from-a-task).

Use the narrowest set for a native R package. The I/O bundle and
`tokio-full` target native platforms. Leave SIGINT and the console to R.
A blocked stdin reader can prevent shutdown.

A Tokio signal listener can leave a process-wide handler installed after
the listener and runtime drop. Even without an explicit listener,
`tokio::process::Command` can install a SIGCHLD handler on Unix. A handler
can still point into the package DLL when R unloads it. Avoid these APIs
in an unloadable package. For subprocess work, let R launch the child.
See [Async calls](THREADS.md#async-calls) for interrupts, task lifetime
and R object ownership.

### Error reports

Enable `rootcause`, `exn` or both to return the corresponding crate's
`Result` directly from a `#[miniextendr]` function or method. The prelude
re-exports each enabled crate and its error type (`Report` or `Exn`).
See [Error reports in R](ERROR_HANDLING.md#error-reports-in-r) for examples
and the fields available to `tryCatch()` handlers.

### `connections`

Experimental R connection framework. Wraps R's internal connection system for
creating custom readable/writable connections from Rust types.

**Warning:** R explicitly reserves the right to change the connection ABI without
a compatibility layer. A compile-time version check catches mismatches. Gated behind
this feature flag to make the instability opt-in.

**Provides:**
- `RConnectionImpl` trait -- implement to define custom connection behavior
- `RCustomConnection` builder -- configure and create R connection objects
- `std::io` adapters (`IoRead`, `IoWrite`, `IoReadWrite`, `IoReadWriteSeek`, `IoBufRead`)
- `RConnectionIo` builder -- auto-wraps any `std::io` type with zero boilerplate
- Helper functions: `read_connection()` / `write_connection()` on a connection SEXP (every R), `get_connection()` for the raw handle (R >= 4.6)

Building a custom connection (`RCustomConnection`, `RConnectionIo`) needs R >= 4.6, or the `nonapi` feature on older R. On older R without `nonapi`, the `CustomConnections` bound rejects calls to the build methods at compile time. Gate those calls with `#[cfg(r_4_6)]`.

See [CONNECTIONS.md](CONNECTIONS.md) for the full guide with examples.

### `indicatif`

Progress bars rendered in the R console via the `indicatif` crate. Output is routed
through `ptr_R_WriteConsoleEx` (a non-API symbol), so this feature implies `nonapi`.

All output is a no-op when called off the R main thread.

**Provides:**
- `progress::RTerm` -- `TermLike` implementation for R's console and other R connections
- Convenience constructors: `term_like_stdout()`, `term_like_stderr()`, `term_like_connection()`, `term_like_*_with_hz()`

See [PROGRESS.md](PROGRESS.md) for the full guide with examples.

### `vctrs`

The `#[derive(Vctrs)]` proc macro for defining custom vctrs-compatible classes, and the
functions that build their objects.

**Construction helpers:**
- `new_vctr()`, `new_rcrd()`, `new_list_of()` -- the Rust counterparts of the vctrs functions

**Derive macro:**
- `#[derive(Vctrs)]` with `Vctr`, `Rcrd`, `ListOf` kinds
- `#[miniextendr(vctrs)]` impl blocks for methods
- `coerce = "type"` attribute for `vec_ptype2`/`vec_cast` generation
- `extends = "parent"` attribute for inheritance: prepends the parent into the
  class vector and generates child↔parent `vec_ptype2`/`vec_cast` stubs (the
  parent, as the supertype, wins coercion)

Requires the `vctrs` R package to be installed. See [VCTRS.md](VCTRS.md) for the full guide.

---

## Serialization Features

### `serde`

Direct Rust-R serialization with no JSON intermediate. Converts Rust structs to/from
native R objects (named lists, atomic vectors, etc.) using serde's `Serialize` and
`Deserialize` traits. Use `serde-std` or `serde-default` for standard-library
types such as `HashMap` and `HashSet`.

**Provides:**
- `RSerializeNative` / `RDeserializeNative` traits
- `AsSerialize<T>` wrapper for returning `Serialize` types from `#[miniextendr]` functions
- `Exact<T>` marker for arguments and return values that come back unchanged, 128-bit integers and maps with non-string keys included

**Type mappings:** structs become named lists, `Vec<primitive>` becomes atomic vectors,
`Option::None` becomes `NULL` (the type's `NA` in a field under an `as_*` helper).
See [SERDE_R.md](SERDE_R.md) for details.

### `serde_json`

JSON string serialization via `serde_json`. Implies `serde`.

**Provides:**
- `RSerialize` / `RDeserialize` traits (JSON-based)
- `JsonOptions`, `NaHandling`, `FactorHandling`, `SpecialFloatHandling`, `WholeNumberHandling`, `DataFrameHandling`, `ArrayHandling` configuration ([below](#json-options))
- `json_from_sexp()`, `json_into_sexp()` and variants (strict, permissive, custom)
- `JsonValue` / `RJsonValueOps` for working with JSON values
- `serde_json::Map<String, JsonValue>` as an argument and a return type for a
  named list ([conversion table](CONVERSION_MATRIX.md#json-values-and-objects-feature-gated)), and `json_object_from_sexp_with()` to read one with options
- `RJsonBridge` converts serializable structs to native R values and back.
  Use `value.to_r_list()?` to propagate serialization errors, including
  unsupported map keys. Both directions return the error message as a string.
  R has no scalars, so `from_r_list` reads a vector of length one as a single
  JSON value, and a `Vec` field refuses it. `serde::from_r` reads both.

#### JSON options

`json_from_sexp_with(sexp, &opts)` gives a `JsonValue` and
`json_object_from_sexp_with(sexp, &opts)` a `Map`. The conversions of arguments
use the defaults.

| Option | Applies to | Default | Other choices |
|---|---|---|---|
| `na` | `NA` | `NaHandling::Null` | `Error`, `String("NA".into())` |
| `nan` | `NaN` | `SpecialFloatHandling::Error` | `Null`, `String` (`"NaN"`) |
| `inf` | `Inf`, `-Inf` | `SpecialFloatHandling::Error` | `Null`, `String` (`"Infinity"`, `"-Infinity"`) |
| `factor` | factors | `FactorHandling::Label` | `Index` (the 1-based code), `Error` |
| `whole_number` | whole doubles such as `5` | `WholeNumberHandling::Float` (`5.0`) | `Integer` (`5`) |
| `data_frame` | data frames | `DataFrameHandling::Columns` (`{"id":["a","b"]}`) | `Rows` (`[{"id":"a"},{"id":"b"}]`) |
| `array` | JSON arrays, on the way to R | `ArrayHandling::Vector` (`[1, 2]` is `c(1L, 2L)`, `[1, "a"]` a list) | `List` (every array is a list) |

`array` is for `json_into_sexp_with(&value, &opts)`, the way back to R, which
reads no other option. Without it, `[1, 2]` gives a vector and `[1, "a"]` a
list, so the type in R depends on the values.

`JsonOptions::strict()` makes `NA` an error too, and `permissive()` makes `NaN`
and the infinities `null`. Both keep the other defaults.

R has no scalars, so a vector of length one is a single value: `"a"` is `"a"`,
and `c("a", "b")` is `["a","b"]`. `I()` marks a vector that is an array for any
length, as in jsonlite: `I("a")` is `["a"]`. The columns of a data frame are
always arrays, for one row too.

An error inside a list or a data frame says where the value is, the way R code
reaches it:

```text
entry 'visits[[2]]$dose': NA is not allowed
entry 'subjects$weight': NA is not allowed (elements 2, 5)
```

These options read a configuration of any shape, such as a plan whose fields
only the engine behind the package knows. Tables become lists of records, and
what the plan cannot hold is refused with its place:

```rust
use miniextendr_api::from_r::SexpError;
use miniextendr_api::serde_impl::{
    DataFrameHandling, FactorHandling, JsonOptions, json_object_from_sexp_with, serde_json,
};
use miniextendr_api::{SEXP, miniextendr};

#[miniextendr]
pub fn plan_json(plan: SEXP) -> Result<String, SexpError> {
    let opts = JsonOptions::strict()
        .factor(FactorHandling::Error)
        .data_frame(DataFrameHandling::Rows);
    let plan = json_object_from_sexp_with(plan, &opts)?;
    Ok(serde_json::Value::Object(plan).to_string())
}
```

```r
plan_json(list(times = I(0), arms = data.frame(id = c("a", "b"), dose = c(1, 2))))
#> [1] "{\"arms\":[{\"dose\":1.0,\"id\":\"a\"},{\"dose\":2.0,\"id\":\"b\"}],\"times\":[0.0]}"
```

A number typed in R without `L` is a double, so by default an R user's `5`
reaches JSON code as `5.0`: `value.as_u64()` is `None`, and
`serde_json::from_value()` refuses it for an integer field.
`WholeNumberHandling::Integer` writes such a number as an integer:

```rust
use miniextendr_api::serde_impl::{
    JsonOptions, JsonValue, WholeNumberHandling, json_object_from_sexp_with, serde_json,
};
use miniextendr_api::{SEXP, miniextendr};

#[derive(serde::Deserialize)]
struct Run { seed: u64, sizes: Vec<u32> }

#[miniextendr]
pub fn total(settings: SEXP) -> Result<f64, String> {
    let opts = JsonOptions::new().whole_number(WholeNumberHandling::Integer);
    let object = json_object_from_sexp_with(settings, &opts).map_err(|e| e.to_string())?;
    let run: Run =
        serde_json::from_value(JsonValue::Object(object)).map_err(|e| e.to_string())?;
    Ok(run.seed as f64 + f64::from(run.sizes.iter().sum::<u32>()))
}
```

```r
total(list(seed = 42, sizes = c(10, 20)))
#> [1] 72
```

- Only an exact conversion counts: no fractional part and a magnitude below
  2^53. `2.5`, `1e300` and `-0.0` stay floats.
- Each element of a vector is decided on its own, so `c(1, 2.5)` is `[1, 2.5]`.
  A JSON array has no element type, and a count doesn't turn back into a float
  because another element has a fraction or is `NA`.
- The class of a double vector is not read. A `Date` is its number of days, a
  `POSIXct` its number of seconds: whole seconds become integers, a time with a
  fraction of a second stays a float.
- Going back to R, an integer becomes an R integer when it fits, so `5` returns
  as `5L`.

When the target is a Rust type and not JSON, the native serde path needs no
option for most fields; see [SERDE_R.md](SERDE_R.md#whole-numbers).

The JSON and TOML adapters return `Option<usize>` from `array_len()`.
An empty array gives `Some(0)`. Other shapes give `None`. Returning the
length to R uses an integer when it fits and a double for a longer array.

### `toml`

TOML value conversions between R lists/strings and TOML.

| Rust Type | From R | To R |
|-----------|--------|------|
| `toml::Value` (`TomlValue`) | One string holding a TOML document; NA is refused | A named list. Integers past the `i32` range become doubles, date-times become strings, an empty array becomes `list()` |
| `Option<toml::Value>` | NULL -> `None` | `None` -> NULL |
| `Vec<toml::Value>` | A character vector, one document per element; NA is refused | A list of named lists |
| `Vec<Option<toml::Value>>` | NA -> `None` | A list with NULL for `None` |

The two directions are not inverses: text comes in and R data goes out. Return
`toml_to_string()` to give R the text.

**Provides:**
- `TomlValue` / `RTomlOps` type and adapter trait
- `toml_from_str()`, `toml_to_string()`, `toml_to_string_pretty()` helpers

---

## Matrix / Array Features

### `ndarray`

N-dimensional array conversions between R vectors/matrices and the `ndarray` crate.

**Supported types:**
- Owned: `Array0` through `Array6`, `ArrayD` (dynamic dimensions)
- Views: `ArrayView0`..`ArrayView6`, `ArrayViewD`
- Mutable views: `ArrayViewMut0`..`ArrayViewMut6`, `ArrayViewMutD`
- Shared: `ArcArray1`, `ArcArray2`
- R memory: `RndVec<T>` and `RndMat<T>` own a root on an R vector or matrix and
  give `view()` and `view_mut()` over its data, without a copy in either
  direction

**Adapter traits:** `RNdArrayOps`, `RNdIndex`, `RNdSlice`, `RNdSlice2D`

### `nalgebra`

The `nalgebra` feature converts R vectors and matrices to and from nalgebra 0.35 types. It requires Rust 1.89 or later.

**Supported types:**
- Dynamic: `DVector`, `DMatrix`
- Static: `SVector<T, N>`, `SMatrix<T, R, C>`. The R matrix must have exactly `R` rows and `C` columns
- Optional: `Option<SMatrix<T, R, C>>`, where `None` is `NULL` in both directions
- R memory: `RDVector<T>` and `RDMatrix<T>` are nalgebra matrices whose storage,
  `RVecStorage`, is an R vector. They take and return it without a copy, and
  `RVecStorage::new_vector` / `new_matrix` allocate a new one

A static vector is a column: it reads a plain vector or a one-column matrix and
returns a one-column matrix. Return a `DVector` for a plain vector.

**Adapter traits:** `RVectorOps`, `RMatrixOps`

### `blas-lapack`

Dense linear algebra with the BLAS and LAPACK that R itself uses, so a package
gets R's numbers without a second copy of either library.
The functions in `linalg` take column-major `&[f64]` buffers and return owned
results:

| Function | Computes | In base R |
|---|---|---|
| `matrix_product(m, n, k, a, b)` | `A B` | `%*%` |
| `matrix_vector_product(m, n, a, x, transpose)` | `A x` or `A' x` | `%*%`, `crossprod()` |
| `crossprod(m, n, a)`, `tcrossprod(m, n, a)` | `A' A`, `A A'` | `crossprod()`, `tcrossprod()` |
| `solve(n, nrhs, a, b, tol)` | `X` in `A X = B` | `solve()` |
| `reciprocal_condition(n, a, norm)` | The reciprocal condition number | `rcond()` |
| `triangular_solve(n, nrhs, a, b, triangle, transpose)` | `X` for a triangular `A` | `backsolve()`, `forwardsolve()` |
| `cholesky(n, a, triangle)` | `U` in `A = U' U`, or `L` in `A = L L'` | `chol()` |
| `cholesky_solve(n, nrhs, factor, b, triangle)`, `cholesky_inverse(n, factor, triangle)` | `X`, or the inverse of `A`, from its factor | `chol2inv()` |
| `pivoted_qr(m, n, a)` | A `PivotedQr` with `q()`, `r()`, `pivot()`, `rank(tol)`, `multiply_q()` and `least_squares(nrhs, b, tol)` | `qr(LAPACK = TRUE)` and the `qr.*()` functions |
| `svd(m, n, a, vectors)` | Singular values, and `U` and `V'` | `La.svd()` |
| `symmetric_eigen(n, a, vectors)` | Ascending eigenvalues, and orthonormal eigenvectors | `eigen(symmetric = TRUE)`, which is descending |
| `general_eigen(n, a, vectors)` | Complex eigenvalues and eigenvectors, unsorted | `eigen(symmetric = FALSE)` |

```rust
use miniextendr_api::linalg::{LinalgError, pivoted_qr};
use miniextendr_api::miniextendr;

/// Least squares coefficients of `y` on the columns of `x` (`n` rows).
#[miniextendr]
fn fit(n: i32, x: &[f64], y: &[f64]) -> Result<Vec<f64>, String> {
    let rows = usize::try_from(n).map_err(|e| e.to_string())?;
    let qr = pivoted_qr(rows, x.len() / rows.max(1), x).map_err(|e| e.to_string())?;
    match qr.least_squares(1, y, 1e-7) {
        Err(LinalgError::RankDeficient { rank, .. }) => {
            Err(format!("only columns {:?} are independent", &qr.pivot()[..rank]))
        }
        other => other.map_err(|e| e.to_string()),
    }
}
```

- The inputs are never modified. Every length and dimension is checked without
  overflow before Fortran is called, and a zero-size problem is answered
  without calling it.
- A problem without an answer is a `LinalgError` that says why: `Singular`,
  `ComputationallySingular` (below the `tol` of `solve`, as in base R),
  `NotPositiveDefinite`, `RankDeficient` or `NonConvergence`. Nothing falls
  back to a pseudoinverse or a regularised problem.
- The factorisations, eigenvalues, condition numbers and `solve` with a `tol`
  refuse NaN and infinite values. Products and solves from a factor or a
  triangle let them through, but a BLAS may skip a term whose multiplier is
  zero.
- `general_eigen` returns `Rcomplex`, which converts to an R complex vector.
  With the `num-complex` feature, `num_complex_impl::from_rcomplex` turns one
  into a `Complex<f64>`.
- Complex matrices are not covered.

The raw routines are in `sys`, under their Fortran names with an underscore
(`sys::dgemm_`, `sys::dgesv_`). Each CHARACTER argument has a hidden length
passed as `sys::FC_LEN_T` (`usize`). Besides the routines behind the functions
above, `sys` has `ddot_`, `daxpy_`, `dscal_`, `dnrm2_`, `dtrsm_` and `dsyevr_`.

Linking is not automatic for R packages: declare a package feature that
forwards to `miniextendr-api/blas-lapack`, which `configure` turns into
`$(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS)` in `PKG_LIBS`. Cargo-built tests and
binaries get the libraries from the build script, and must start R (via
`miniextendr-engine`) before calling them. See
[LINKING.md](LINKING.md#blas-and-lapack-blas-lapack).

---

## Numeric Type Features

### `num-bigint`

Arbitrary-precision integers via character string representation.

| Rust Type | R Type | Conversion |
|-----------|--------|------------|
| `BigInt` | `character(1)` | String parsing (signed) |
| `BigUint` | `character(1)` | String parsing (unsigned) |

**Adapter traits:** `RBigIntOps`, `RBigIntBitOps`, `RBigUintOps`, `RBigUintBitOps`

Pass large integers as decimal strings in R to keep every digit. Both
`RBigIntOps` and `RBigUintOps` provide these exact operations.

| Method | Result |
|--------|--------|
| `gcd_str(b)`, `lcm_str(b)` | Nonnegative greatest common divisor or least common multiple |
| `extended_gcd_str(b)` | Signed `(gcd, x, y)` satisfying `a * x + b * y == gcd`, even for unsigned inputs |
| `integer_root(degree)` | Root rounded toward zero. The degree must be positive. Negative inputs require an odd degree. |
| `binomial_str(k)` | Exact binomial coefficient for nonnegative decimal `k`. Negative upper arguments use the generalized coefficient. |

#### Example

<!-- docs-examples-check -->
```rust
use miniextendr_api::prelude::*;

#[miniextendr]
pub fn factorial_big(n: i32) -> BigInt {
    (1..=n).fold(BigInt::from(1), |acc, x| acc * BigInt::from(x))
}

#[miniextendr]
pub fn bigint_add(a: BigInt, b: BigInt) -> BigInt {
    a + b
}

#[miniextendr]
pub fn bigint_choose(n: BigInt, k: &str) -> Result<BigInt, String> {
    n.binomial_str(k)
}
```

In R:

```r
factorial_big(50)
#> [1] "30414093201713378043612608166979581188299763898377..."

bigint_add("12345678901234567890", "98765432109876543210")
#> [1] "111111111011111111100"

bigint_choose("100", "50")
#> [1] "100891344545564193334812497256"
```

### `num-rational`

Exact fractions as text.

| Rust Type | R Type | Conversion |
|-----------|--------|------------|
| `Ratio<i32>`, `Ratio<i64>` | `character(1)` | `"p/q"`, or `"p"` for a whole number |
| `BigRational` (`Ratio<BigInt>`, also needs `num-bigint`) | `character(1)` | Same, of any size |

`Option<T>`, `Vec<T>`, `Vec<Option<T>>`, `Box<[T]>` and `[T; N]` convert too,
with `NA` as `None`. A returned fraction is always character, in lowest terms
as the arithmetic of `num-rational` leaves it. Text is read as `"p/q"` or
`"p"` and reduced. Integers and whole doubles are read as `p/1`. A fractional
double is refused, because `1/3` computed in R is not exactly a third: write
`"1/3"`. A zero denominator, and a fraction whose reduced form does not fit the
integer type, are argument errors.

The feature adds conversions only. Use `num_rational`'s own methods for the
arithmetic; `Ratio<i64>` arithmetic overflows as `i64` does, and `BigRational`
doesn't.

#### Example

<!-- docs-examples-check -->
```rust
use miniextendr_api::prelude::*;

#[miniextendr]
pub fn add_fractions(a: Ratio<i64>, b: Ratio<i64>) -> Ratio<i64> {
    a + b
}

#[miniextendr]
pub fn total(x: Vec<BigRational>) -> Option<BigRational> {
    x.into_iter().reduce(|a, b| a + b)
}
```

In R:

```r
add_fractions("1/3", "1/6")
#> [1] "1/2"

add_fractions("1/3", 1L)
#> [1] "4/3"

add_fractions("1/3", 0.5)
# Error: 'b' must be a single whole number or "p/q" string: not a whole number,
#   write a fraction as text such as "1/3"

total(c("1/2", "1/3", "1/6"))
#> [1] "1"
```

### `rust_decimal`

Fixed-point decimal numbers via character string representation.

| Rust Type | R Type | Conversion |
|-----------|--------|------------|
| `Decimal` | `character(1)` | String parsing |

**Adapter trait:** `RDecimalOps`

#### Example

```rust
use rust_decimal::Decimal;
use std::str::FromStr;

/// Lossless addition -- pass values as strings to avoid f64 rounding.
#[miniextendr]
fn decimal_add(a: Decimal, b: Decimal) -> Decimal {
    a + b
}

#[miniextendr]
fn decimal_round(value: Decimal, dp: i32) -> Decimal {
    value.round_dp(dp.max(0) as u32)
}
```

In R:

```r
decimal_add("0.1", "0.2")
#> [1] "0.3"

decimal_round("3.14159", 2L)
#> [1] "3.14"
```

### `ordered-float`

Choose how your numeric input handles `NaN`. Both wrappers support scalars
and vectors and return R doubles.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `OrderedFloat<f64>`, `OrderedFloat<f32>` | `numeric` | NaN sorts after all other values |
| `Option<OrderedFloat<f64>>` | `numeric` | NA and `NULL` are `None`; `None` returns as `NA_real_` |
| `Vec<Option<OrderedFloat<f64>>>` | `numeric` | NA is `None` in both directions |
| `NotNan<f64>` | `numeric` | Rejects NA and NaN, accepts both infinities |
| `NotNan<f32>` | `numeric` | Also requires exact representation as an f32 |
| `Vec<NotNan<f64>>` | `numeric` | Rejects NA and NaN in any element |
| `Vec<Option<NotNan<f64>>>` | `numeric` | Preserves NA positions, rejects NaN |

Use `Option<NotNan<f64>>` for a scalar that may be missing. The same optional
forms work with `f32`. If multiple elements fail conversion, one error reports
their one-based positions.

**Adapter trait:** `ROrderedFloatOps`, with explicit Rust helper names such as
`r_round()` and `r_inner()`. Ordinary `.round()` still returns the inner float
type (`f32` or `f64`); the adapter returns `f64`.

#### Example

```rust
use ordered_float::OrderedFloat;

/// Sort floats with total ordering (NaN sorts last).
#[miniextendr]
fn sort_floats(x: Vec<OrderedFloat<f64>>) -> Vec<OrderedFloat<f64>> {
    let mut v = x;
    v.sort();
    v
}

/// Find the minimum value (NaN-safe).
#[miniextendr]
fn safe_min(x: Vec<OrderedFloat<f64>>) -> OrderedFloat<f64> {
    x.into_iter().min().unwrap_or(OrderedFloat(f64::NAN))
}
```

In R:

```r
sort_floats(c(3.1, 1.4, 2.7))
#> [1] 1.4 2.7 3.1

safe_min(c(5.0, 2.0, 8.0))
#> [1] 2
```

### `num-complex`

Complex number support using R's native `CPLXSXP`.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Complex<f64>` | `complex` | Native R complex type; NA is refused |
| `Option<Complex<f64>>` | `complex` | NA and `NULL` are `None`; `None` returns as `NA_complex_` |
| `Vec<Complex<f64>>` | `complex` | NA is refused, naming the elements |
| `Vec<Option<Complex<f64>>>` | `complex` | NA is `None` in both directions |

**Adapter trait:** `RComplexOps`

#### Example

```rust
use num_complex::Complex;

#[miniextendr]
fn complex_magnitude(z: Complex<f64>) -> f64 {
    z.norm()
}

#[miniextendr]
fn complex_multiply(a: Complex<f64>, b: Complex<f64>) -> Complex<f64> {
    a * b
}
```

In R:

```r
complex_magnitude(3+4i)
#> [1] 5

complex_multiply(1+2i, 3+4i)
#> [1] -5+10i
```

---

## Adapter Trait Features

### `num-traits`

Generic numeric operations via blanket implementations over `num_traits` traits.

**Provides:**
- `RNum` -- numeric identities (`r_zero`, `r_one`, `r_is_zero`, `r_is_one`)
- `RSigned` -- signed number operations (`r_abs`, `r_signum`, sign predicates)
- `RFloat` -- floating-point operations (`r_floor`, `r_ceil`, `r_round`, `r_sqrt`, etc.)

The `r_` prefix preserves standard numeric method lookup under glob imports.

#### Example

```rust
use miniextendr_api::num_traits_impl::RFloat;

/// Clamp a value to [0, 1] and return its square root.
#[miniextendr]
fn safe_sqrt(x: f64) -> f64 {
    let clamped = if x < 0.0 { 0.0 } else { x };
    RFloat::r_sqrt(&clamped)
}

/// Check if a number is a normal finite value (not zero, subnormal, inf, or NaN).
#[miniextendr]
fn is_normal(x: f64) -> bool {
    RFloat::r_is_normal(&x)
}
```

In R:

```r
safe_sqrt(2.0)
#> [1] 1.414214

is_normal(0.0)
#> [1] FALSE
```

### `bytes`

Byte buffer operations via the `bytes` crate.

**Provides:**
- `RBuf` -- read-only buffer adapter (wraps `Bytes`)
- `RBufMut` -- mutable buffer adapter (wraps `BytesMut`)
- Re-exports: `Buf`, `BufMut`, `Bytes`, `BytesMut`

#### Example

```rust
use bytes::Bytes;

/// Accept a raw vector and return its length.
#[miniextendr]
fn byte_length(data: Bytes) -> i32 {
    data.len() as i32
}

/// Concatenate two raw vectors.
#[miniextendr]
fn concat_bytes(a: Vec<u8>, b: Vec<u8>) -> Bytes {
    let mut combined = a;
    combined.extend_from_slice(&b);
    Bytes::from(combined)
}
```

In R:

```r
byte_length(charToRaw("hello"))
#> [1] 5

concat_bytes(as.raw(1:3), as.raw(4:6))
#> [1] 01 02 03 04 05 06
```

---

## String / Text Features

### `uuid`

UUID conversions between R character vectors and the `uuid` crate. Enables UUID v4
generation.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Uuid` | `character(1)` | Standard UUID format |
| `Vec<Uuid>` | `character` | Vector of UUIDs |

**Adapter trait:** `RUuidOps`
**Helpers:** `uuid_helpers` module

#### Example

```rust
use uuid::Uuid;

#[miniextendr]
fn generate_id() -> Uuid {
    Uuid::new_v4()
}

#[miniextendr]
fn batch_ids(n: i32) -> Vec<Uuid> {
    (0..n).map(|_| Uuid::new_v4()).collect()
}

#[miniextendr]
fn parse_uuid(s: String) -> Option<Uuid> {
    Uuid::parse_str(&s).ok()
}
```

In R:

```r
generate_id()
#> [1] "550e8400-e29b-41d4-a716-446655440000"

batch_ids(3)
#> [1] "a1b2c3d4-..." "e5f6a7b8-..." "c9d0e1f2-..."

parse_uuid("not-a-uuid")
#> [1] NA
```

### `regex`

Compiled regular expressions from R character patterns. Use `regex-unicode`
or `regex-default` for Unicode classes such as `\d` and `\s` in the example below.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Regex` | `character(1)` | Compiled on conversion |
| `RegexSet` | Nonempty `character` vector | Compiled as one set in pattern order |

Use `regexset_matches(&set, text)` to return the one-based indices of all
matching patterns. Each pattern contributes its own index at most once.
For example, the patterns `c("^a", "z", "a")` and text `"aaa"` give
`c(1L, 3L)`. Use `regexset_is_match(&set, &texts)` for one logical result
per input string. A missing pattern is an error. An empty string is a valid
pattern that matches every text.

**Adapter traits:** `RRegexOps`, `RCaptureGroups`
**Types:** `CaptureGroups`

#### Example

```rust
use regex::Regex;

/// Pattern is compiled automatically from an R string.
#[miniextendr]
fn extract_numbers(pattern: Regex, text: String) -> Vec<String> {
    pattern.find_iter(&text).map(|m| m.as_str().to_string()).collect()
}

/// Split text on whitespace runs.
#[miniextendr]
fn split_whitespace(text: String) -> Vec<String> {
    let re = Regex::new(r"\s+").unwrap();
    re.split(&text).map(|s| s.to_string()).collect()
}
```

In R:

```r
extract_numbers("\\d+", "abc123def456")
#> [1] "123" "456"

split_whitespace("hello   world  test")
#> [1] "hello" "world" "test"
```

Both `Regex` and `RegexSet` are input-only. To reuse compiled patterns across
calls, store them in a local struct with `#[derive(ExternalPtr)]`.

### `url`

Validated URL parsing via the `url` crate.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Url` | `character(1)` | Validated on conversion |
| `Vec<Url>` | `character` | Vector of validated URLs |

**Adapter trait:** `RUrlOps`
**Helpers:** `url_helpers` module

#### Example

```rust
use url::Url;

/// Extract the host from a URL, validating the input.
#[miniextendr]
fn get_host(url: Url) -> Option<String> {
    url.host_str().map(|s| s.to_string())
}

/// Filter a vector of URLs to only HTTPS.
#[miniextendr]
fn keep_https(urls: Vec<Url>) -> Vec<Url> {
    urls.into_iter().filter(|u| u.scheme() == "https").collect()
}

/// Join a relative path onto a base URL.
#[miniextendr]
fn join_path(base: Url, path: String) -> Result<Url, String> {
    base.join(&path).map_err(|e| e.to_string())
}
```

In R:

```r
get_host("https://example.com:8080/path")
#> [1] "example.com"

keep_https(c("https://a.com", "http://b.com", "https://c.com"))
#> [1] "https://a.com/" "https://c.com/"

join_path("https://example.com/api/", "v2/users")
#> [1] "https://example.com/api/v2/users"
```

### `aho-corasick`

Fast multi-pattern string search via the Aho-Corasick algorithm.

**Provides:**
- `AhoCorasick` type
- `aho_compile()` -- build automaton from patterns
- `aho_is_match()`, `aho_find_first()`, `aho_find_all()`, `aho_find_all_flat()`
- `aho_find_all_chars()` returns one-based character ranges for R
- `aho_count_matches()`, `aho_replace_all()`

**Adapter trait:** `RAhoCorasickOps`

For R's `substring()`, use `aho_find_all_chars(&ac, text)`. Its flat integer
vector contains triples of pattern ID, start and inclusive end. All three are
one-based. In `"é猫"`, the pattern `"猫"` spans character 2 through 2.
The existing `aho_find_all_flat()` reports bytes 3 through 5 instead.
An empty match ends one position before it starts. Matches that split a
UTF-8 character are skipped.

#### Example

```rust
use miniextendr_api::aho_corasick_impl::{aho_compile, aho_is_match, aho_replace_all};

#[miniextendr]
fn contains_any(patterns: Vec<String>, text: String) -> bool {
    let ac = aho_compile(&patterns).unwrap();
    aho_is_match(&ac, &text)
}

#[miniextendr]
fn censor_words(words: Vec<String>, text: String) -> String {
    let ac = aho_compile(&words).unwrap();
    aho_replace_all(&ac, &text, "***")
}
```

In R:

```r
contains_any(c("foo", "bar"), "hello foobar")
#> [1] TRUE

censor_words(c("bad", "ugly"), "the bad and the ugly")
#> [1] "the *** and the ***"
```

---

### `globset`

Shell-style glob matching (`*.R`, `**/*.rs`, `{foo,bar}/*`).

**Provides:**
- `GlobOptions` -- builder options (`literal_separator`, `case_insensitive`, `backslash_escape`)
- `build_globset(patterns, opts) -> Result<GlobSet, Error>`
- `globset_is_match(set, paths) -> Vec<bool>` -- TRUE if any pattern matches
- `globset_matches(set, path) -> Vec<usize>` returns one-based pattern indices.
  R receives integers unless a position exceeds `i32::MAX`, in which case
  the whole vector uses doubles.
- `globset_matches_candidate(set, &candidate)` reuses a prepared path
- `TryFromSexp for GlobSet` -- character vector of patterns, path-aware defaults

When checking one path against multiple sets, create a
`GlobCandidate::new(path)` once. Pass it by reference to
`globset_matches_candidate` for one-based pattern IDs or to
`set.is_match_candidate` for a boolean. Each set keeps its own matching
options. Converting an R character vector to `GlobSet` reports missing and
malformed patterns together with their positions.

**Default semantics are path-aware** (`literal_separator = TRUE`): `*.R`
matches `a.R` but not `sub/a.R`. This differs from raw globset. Backslash
escaping is on for all platforms.

#### Example

```r
globset_is_match("*.R", c("a.R", "a.Rmd", "sub/a.R"))
#> [1]  TRUE FALSE FALSE
```

---

## Date / Time Features

### `time`

Date and time conversions via the `time` crate. Enables formatting, parsing, and
macro features.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `OffsetDateTime` | `POSIXct` | Read and returned in UTC |
| `Date` | `Date` | Calendar date |
| `Duration` | `difftime` | Signed nanosecond-precision duration, read in its `units` and returned in seconds |

**Adapter traits:** `RDateTimeFormat`, `RDuration`

`std::time::Duration` converts to and from a `difftime` without a feature (see
[Durations](CONVERSION_MATRIX.md#durations-difftime)).

---

### `jiff`

Date and time conversions via the `jiff 0.2` crate with first-class IANA timezone
support. Uses a bundled timezone database (`tzdb-bundle-always`) so no system tzdata
is required.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Timestamp` | `POSIXct` (UTC) | Nanosecond-precision Unix timestamp |
| `Zoned` | `POSIXct` + `tzone` attr | Preserves IANA timezone identity |
| `civil::Date` | `Date` | Calendar date (no timezone) |
| `SignedDuration` | `difftime` | Signed nanosecond-precision duration, read in its `units` and returned in seconds |

**Adapter traits** (for `ExternalPtr` wrapping):
`RTimestamp`, `RDate`, `RZoned`, `RSignedDuration`, `RSpan`, `RDateTime`, `RTime`

**ALTREP:**
- `JiffTimestampVec` — lazy `Vec<Timestamp>`; elements projected on access, no upfront materialization.
- `JiffZonedVec` — lazy `Vec<Zoned>`; single-timezone strict (construction rejects heterogeneous timezones). Produces `POSIXct` with `tzone` attribute.

**vctrs rcrd constructors** (requires `vctrs` feature):
`span_vec_to_rcrd`, `zoned_vec_to_rcrd`, `datetime_vec_to_rcrd`, `time_vec_to_rcrd`

> **Timezone policy:** `Zoned → R` uses the element's IANA name; `R → Zoned`
> refuses unknown timezone names (no silent UTC fallback). `JiffZonedVec` enforces
> single-timezone invariant at construction time.

---

## Random Number Generation Features

### `rand`

Wraps R's built-in RNG with the `rand` crate's RNG traits, allowing use of
any `rand`-compatible distribution with R's RNG state.

**Provides:**
- `RRng` -- R's RNG implementing `rand::TryRng` (and so `rand::Rng`); made by
  `guard.rng()` from an `RngGuard`, which it borrows
- `RDistributions` -- direct access to R's native distributions (Normal, Uniform, etc.)

**Adapter traits:** `RRngOps`, `RDistributionOps`

### `rand_distr`

This feature enables `rand` and re-exports `rand_distr`. Inside a
`#[miniextendr(rng)]` function, use `guard.distribution(dist)` with any
owned or borrowed `Distribution<T>`. The adapter borrows the active guard,
so successive draws advance the same R stream.

```rust
use miniextendr_api::{RDistributionOps, RngGuard, miniextendr, rand_distr::Bernoulli};

#[miniextendr(rng)]
pub fn tosses(n: i32, p: f64, guard: &RngGuard) -> Result<Vec<bool>, String> {
    let coin = Bernoulli::new(p).map_err(|e| e.to_string())?;
    Ok(guard.distribution(coin).sample_n(n))
}
```

```r
set.seed(42)
first <- tosses(10L, 0.25)
set.seed(42)
identical(first, c(tosses(4L, 0.25), tosses(6L, 0.25)))
#> [1] TRUE
```

`RDistributionOps` provides `sample()` for one draw and `sample_n(n)` for
a vector. A nonpositive count gives an empty vector. R's `set.seed()` controls
reproducibility. The sampling algorithms can differ from R's native functions.

For theoretical moments, use `RDistribution::normal(guard, mean, scale)`,
`RDistribution::exponential(guard, rate)` or
`RDistribution::poisson(guard, lambda)`. Their `mean()`, `variance()` and
`std_dev()` methods return `Some(value)` without drawing any samples.
The generic `guard.distribution(dist)` returns `None` for these methods
because the upstream `Distribution` trait only specifies sampling.

---

## Collection Features

### `indexmap`

Order-preserving hash map conversions.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `IndexMap<String, T>` | named `list` | Preserves insertion order |

**Adapter trait:** `RIndexMapOps`

### `tinyvec`

Small-vector optimization types that avoid heap allocation for small collections.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `TinyVec<[T; N]>` | vector | Inline up to N, then spills to heap |
| `ArrayVec<[T; N]>` | vector | Fixed capacity N, never allocates; a longer R vector is refused |
| `Option<TinyVec<[T; N]>>`, `Option<ArrayVec<[T; N]>>` | vector or `NULL` | `None` is `NULL` in both directions |

NA passes through as `T`'s own bit pattern, as in `Vec<T>`.

---

## Either / Sum Type Features

### `either`

The `Either<L, R>` sum type from the `either` crate, with `TryFromSexp` and `IntoR` conversions.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Either<L, R>` | depends on variant | Left/Right converted via their own `IntoR`/`TryFromSexp` |

---

## Binary Serialization Features

### `borsh`

Binary Object Representation Serializer for Hashing (Borsh). Provides a `Borsh<T>` wrapper
for converting between Borsh-serialized binary data and R raw vectors.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `Borsh<T>` | `raw` | Binary serialization via borsh derive |

Borsh rejects NaNs, including R's `NA_real_`, even inside a vector.
Use `borsh_to_raw(&value)?` or `Borsh(value).try_into_sexp()?` to propagate
the serializer's message to R. For Rust bytes, `Vec::<u8>::try_from(Borsh(value))`
and `RBorshOps::borsh_serialize` return `std::io::Result<Vec<u8>>`.
`RBorshOps::borsh_size` runs the serializer without storing its output and
returns `std::io::Result<usize>`.

---

## Bit Manipulation Features

### `bitflags`

Integer-bitflag conversions via the `bitflags` crate.

**Provides:**
- `RFlags<T>` -- wrapper for `Flags` types with integer conversion
- Re-exports `Flags` trait

### `bitvec`

Choose how to handle missing values when packing an R logical vector.

| Rust Type | R Type | Notes |
|-----------|--------|-------|
| `RBitVec` (`BitVec<u8, Lsb0>`) | `logical` | One bit per value. Rejects any `NA`. |
| `BitVec<u8, Msb0>` | `logical` | The same, filling each byte from its highest bit. |
| `Option<RBitVec>`, `Option<BitVec<u8, Msb0>>` | `logical` or `NULL` | `None` is `NULL` in both directions. A lone `NA` is refused. |
| `RBitVecNA` | `logical` | One value bit and one missingness bit per element. |
| `Option<RBitVecNA>` | `logical` or `NULL` | Only `NULL` means the vector is absent. |

`RBitVecNA::iter()` yields `Option<bool>` with `None` at each `NA`. Collect
the same items into `RBitVecNA` to build a vector. To count missing values
directly, use `bits.na_mask().count_ones()`. For example, `c(TRUE, NA, FALSE)`
has one set bit in `values()` and one in `na_mask()`.

**Types:** `BitVec`, `Lsb0`, `Msb0`

---

## Binary Data Features

### `raw_conversions`

POD (Plain Old Data) type conversions via the `bytemuck` crate. Provides zero-copy
(when aligned) conversions between Rust structs and R raw vectors.

**Types:**
- `Raw<T>` -- single POD value (headerless)
- `RawSlice<T>` -- sequence of POD values (headerless)
- `RawTagged<T>` / `RawSliceTagged<T>` -- with header metadata

**Helpers:** `raw_from_bytes()`, `raw_to_bytes()`, `raw_slice_from_bytes()`, `raw_slice_to_bytes()`

**Re-exports:** `Pod`, `Zeroable` derive macros from bytemuck

**Note:** Not portable across architectures (native byte order, no endian conversion).

### `sha2`

Cryptographic hashing helpers.

**Provides:**
- `sha256_str(data) -> String (hex)` -- SHA-256 as 64-char hex string
- `sha256_bytes(data) -> String (hex)` -- SHA-256 of bytes, as 64-char hex string
- `sha512_str(data) -> String (hex)` -- SHA-512 as 128-char hex string
- `sha512_bytes(data) -> String (hex)` -- SHA-512 of bytes, as 128-char hex string

#### Example

```rust
use miniextendr_api::sha2_impl::{sha256_str, sha256_bytes};

#[miniextendr]
fn hash_string(s: String) -> String {
    sha256_str(&s)
}

#[miniextendr]
fn hash_raw(data: Vec<u8>) -> String {
    sha256_bytes(&data)
}
```

In R:

```r
hash_string("hello world")
#> [1] "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"

hash_raw(charToRaw("hello world"))
#> [1] "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
```

---

### `blake3`

Fast cryptographic hashing (SIMD-accelerated, 32-byte digests).

**Provides:**
- `blake3_str(s) -> String` -- BLAKE3 of a string, as 64-char hex
- `blake3_hex(data) -> String` -- BLAKE3 of bytes, as 64-char hex
- `blake3_bytes(data) -> Vec<u8>` -- BLAKE3 of bytes, raw 32-byte digest
- `blake3_keyed_str(key, s) -> Result<String, String>` -- keyed hash (MAC) of a string, as 64-char hex
- `blake3_keyed_hex(key, data) -> Result<String, String>` -- keyed hash of bytes, as 64-char hex
- `blake3_keyed_bytes(key, data) -> Result<Vec<u8>, String>` -- keyed hash of bytes, raw 32-byte digest
- `blake3_derive_key(context, key_material) -> Vec<u8>` -- 32-byte key derived from key material

The key of a keyed hash must be exactly 32 bytes; any other length is an `Err`
that names the length. It must be secret and random (or derived), not a password.

BLAKE3 requires the `context` of `blake3_derive_key` to be a hard-coded, globally
unique, application-specific string. Write it as a literal in the Rust source, for
example `"mypackage 2026-01-15 cache authentication key"`, and never take it from an
R argument. Data that varies goes in `key_material`.

#### Example

```rust
use miniextendr_api::blake3_impl::{blake3_bytes, blake3_keyed_str, blake3_str};

#[miniextendr]
fn hash_string(s: String) -> String {
    blake3_str(&s)
}

#[miniextendr]
fn hash_raw(data: Vec<u8>) -> Vec<u8> {
    blake3_bytes(&data)
}

#[miniextendr]
fn sign(key: Vec<u8>, message: String) -> Result<String, String> {
    blake3_keyed_str(&key, &message)
}
```

In R:

```r
hash_string("")
#> [1] "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
```

---

### `md5`

Legacy MD5 hashing.

> **Security note:** MD5 is cryptographically broken. This feature exists for
> interoperability only (ETags, cache keys, `digest::digest(algo = "md5")`
> compatibility). Use `sha2` or `blake3` for anything security-relevant.

**Provides:**
- `md5_str(s) -> String` -- MD5 of a string, as 32-char hex
- `md5_hex(data) -> String` -- MD5 of bytes, as 32-char hex
- `md5_bytes(data) -> Vec<u8>` -- MD5 of bytes, raw 16-byte digest

#### Example

```r
md5_str("")
#> [1] "d41d8cd98f00b204e9800998ecf8427e"
md5_str("abc")
#> [1] "900150983cd24fb0d6963f7d28e17f72"
```

---

### `tempfile`

Call these helpers on R's main thread. `r_tempdir(false)` returns the current
session's temporary directory as a `PathBuf`. Pass `true` to ask R to check
the directory and recreate it if necessary.

`r_tempfile(&["part-"], None, &[".bin"])` asks base R for candidate names.
R recycles the pattern, directory and extension vectors. A candidate name
does not reserve a file.

Use `scratch_file("part-")` or `scratch_dir("part-")` to create a resource
under the session's temporary directory. The prefix must be a single name
component. Keep the returned owner alive while using the resource. It can
move to another thread. Drop attempts cleanup, and `close()` reports any
cleanup errors. Finish using the resource before R exits.

`tempfile-getrandom` enables the crate's optional system randomness for
retried names. `tempfile-default` enables its upstream defaults.

---

### `zstd`

Use `zstd_compress(data, level)` for a byte buffer. Level `0` selects the
default (3). Negative levels favor speed. See
`zstd_impl::compression_level_range()` for the supported range.

Use `zstd_decompress_bounded(data, max_output)` to cap the total number of
decoded bytes across all frames. An exact fit succeeds. Exceeding the limit
returns an error and discards the buffer. The limit covers decoded output
only, so the decoder can still use additional working memory.
`zstd_decompress(data)` has no output limit.

For files and other Rust streams, use `zstd_compress_stream(reader, &mut writer, level)`
and `zstd_decompress_stream(reader, &mut writer, max_output)`. Both return
the byte count written on success. A failure may leave partial output in
the writer. Flush buffered writers after the call.

Builds the bundled zstd C library via `zstd-sys` (`cc` crate, pregenerated
bindings) — no cmake or pkg-config needed.

#### Example

```r
data <- serialize(mtcars, NULL)
compressed <- zstd_compress(data, 3L)
identical(unserialize(zstd_decompress_bounded(compressed, length(data))), mtcars)
#> [1] TRUE
```

---

## Formatting Features

### `tabled`

Table formatting for producing ASCII/Unicode tables from data.

A `tabled::Table` returned from Rust becomes one string, the text it renders
to. It has no conversion from R.

**Provides:**
- `table_to_string()`, `table_to_string_styled()`, `table_to_string_opts()`
- `table_from_vecs()`, `builder_to_string()`
- Re-exports: `Table`, `Tabled`, `Builder`, and in `tabled_impl` the settings
  `Alignment`, `Columns`, `Concat`, `Modify`, `Span`, `Style` and `Width`

#### Example

```rust
use tabled::Tabled;
use miniextendr_api::tabled_impl::table_to_string_styled;

#[derive(Tabled)]
struct Record { name: String, score: i32 }

#[miniextendr]
fn format_scores(names: Vec<String>, scores: Vec<i32>) -> String {
    let rows: Vec<Record> = names.into_iter().zip(scores)
        .map(|(name, score)| Record { name, score })
        .collect();
    table_to_string_styled(&rows, "markdown")
}
```

In R:

```r
cat(format_scores(c("Alice", "Bob"), c(95, 87)))
#> | name  | score |
#> |-------|-------|
#> | Alice | 95    |
#> | Bob   | 87    |
```

---

## Arrow / DataFusion Features

### `arrow`

Zero-copy conversions between R vectors/data.frames and Apache Arrow arrays/RecordBatch.
Foundation for DataFusion and other Arrow-based tools.

**Supported types (zero-copy where R memory layout matches Arrow):**
- Scalar arrays: `Float64Array`, `Int32Array`, `BooleanArray`, `StringArray`, etc.
- `RecordBatch` -- round-trips R data.frames column by column. Dates, times,
  factors, decimals, binary, list and struct columns convert too. On return to R,
  `try_into_sexp()` reports an `RError` if the row count exceeds `i32::MAX`, the
  limit for compact row names, or if columns have an Arrow type without an R
  equivalent, naming each of them.
- `RecordBatches` -- returns any number of batches as one data.frame. It reads
  every `RecordBatchReader`, such as those of the `parquet`, `arrow-ipc` and
  `arrow-csv` crates, and converts to and from the stream of a C library.

See [ARROW.md](ARROW.md) for the full guide.

### `datafusion`

The base integration enables Arrow, `RSessionContext` and `RDataFrame`.
Register Arrow batches or CSV files, wrap a DataFusion frame with
`RDataFrame::from_inner` and collect results on a current-thread Tokio runtime.

Use `datafusion-sql` for `RSessionContext::sql`, `sql_to_batches` and
`sql_to_record_batch`. The example R package's `datafusion` feature and
`full-integrations` both request SQL.

Each synchronous operation uses a current-thread Tokio runtime and waits
for its blocking workers to finish before returning to R. A session and its
lazy query plans can span multiple calls. Enabling `datafusion` alone
leaves async exports disabled. With `tokio` and `datafusion-sql`, await
`session.context().sql(query)` and the resulting frame's `collect()`
directly. The synchronous methods reject nested runtime entry.

Use `datafusion-default` for all DataFusion defaults, or combine individual
switches from this table.

| Capability | Features |
|---|---|
| SQL and query planning | `datafusion-sql`, `datafusion-recursive-protection` |
| File formats and compression | `datafusion-parquet`, `datafusion-compression` |
| Expressions | `datafusion-nested-expressions`, `datafusion-crypto-expressions`, `datafusion-datetime-expressions`, `datafusion-encoding-expressions`, `datafusion-regex-expressions`, `datafusion-string-expressions`, `datafusion-unicode-expressions` |

---

## Logging Features

### `log`

Routes Rust `log` macros (`info!`, `warn!`, `error!`, `debug!`, `trace!`) to R's
console output (`Rprintf`/`REprintf`). The logger is installed automatically during
`package_init()` -- no setup needed beyond enabling the feature.

Records logged on other threads (rayon, `std::thread`) cannot call R, so they are
sent to R's main thread over a `std::sync::mpsc` channel and printed when the
`#[miniextendr]` call returns, each thread's records in order. The channel holds
1024 records; past that, new records are dropped and a warning reports how many.

```rust
use log::{info, warn};

#[miniextendr]
pub fn process_data(n: i32) -> i32 {
    info!("Processing {} rows", n);
    if n > 10000 {
        warn!("Large input -- this may be slow");
    }
    n * 2
}
```

`log::LevelFilter` converts as a choice string in both directions: `"off"`,
`"error"`, `"warn"`, `"info"`, `"debug"` or `"trace"`. From R, a unique prefix
matches, `NULL` selects the first choice (`"off"`) and `NA` is refused.

---

## Diagnostic Features

### `macro-coverage`

Enables the `macro_coverage` module used for `cargo expand` auditing. This is a
development/testing feature for verifying macro expansion coverage across all
supported attribute combinations.

### `growth-debug`

Enables the `track_growth!` and `report_growth!` instrumentation used to find
unexpected collection reallocations. Both macros are no-ops when the feature is
disabled.

### Aggregate features (maintainer use)

The crate exposes four aggregates for CI and local maintenance:

| Feature | Contents |
|---|---|
| `full-integrations` | Every optional dependency integration |
| `full-codegen` | Runtime/codegen selectors using the `r6-default` side of the class-system mutex |
| `full-codegen-s7` | The same selectors using `s7-default` instead |
| `full` | `full-integrations` + `full-codegen` + diagnostic features |

Package authors should enable the individual features they use. `full` is a
local-check convenience, not a deployment recommendation, and cannot include
both `r6-default` and `s7-default`.

---

## Project-Wide Default Features

These features set project-wide defaults for `#[miniextendr]` options, so you don't
need to annotate every function. Individual items can opt out with `no_` prefixed keywords.

See [FEATURE_DEFAULTS.md](FEATURE_DEFAULTS.md) for the full guide with examples.

| Feature | Effect | Opt-out |
|---------|--------|---------|
| `strict-default` | Strict checked conversions for lossy types | `no_strict` |
| `coerce-default` | Auto-coerce parameters | `no_coerce` |
| `no-preconditions-default` | Drop the type guards that wrappers run in R ([which ones](ARGUMENT_CHECKS.md#guards-that-stay-in-r)) | `preconditions` |
| `r6-default` | R6 class system for impl blocks | `env`, `s7`, etc. |
| `s7-default` | S7 class system for impl blocks | `env`, `r6`, etc. |

**Note:** The tagged-condition transport (panics, `Err`, `None` → tagged SEXP → R wrapper
raises a structured `rust_*` condition) and main thread execution are **hardcoded
defaults** with no opt-out. The `unwrap_in_r` attribute is orthogonal (Result-as-value
vs Result-as-error-boundary).

**Mutual exclusivity:** `r6-default`/`s7-default` cannot be enabled simultaneously.

---

## Usage

Enable features in your `Cargo.toml`:

```toml
[dependencies]
miniextendr-api = { version = "0.1", features = ["rayon", "serde", "ndarray"] }
```

To disable default features:

```toml
[dependencies]
miniextendr-api = { version = "0.1", default-features = false, features = ["rayon"] }
```

### Prelude and crate re-exports

The prelude (`use miniextendr_api::prelude::*`) re-exports both the miniextendr
adapter types **and** the upstream dependency crates for every enabled feature.
You do **not** need to add optional crates as direct dependencies:

```toml
[dependencies]
# This is enough - no need for uuid = "1" or ndarray = "0.17"
miniextendr-api = { version = "0.1", features = ["uuid", "ndarray"] }
```

```rust
use miniextendr_api::prelude::*;

// Uuid type is available directly
let id = Uuid::new_v4();

// Full upstream crate is also accessible for advanced usage
let parsed = uuid::Uuid::parse_str("550e8400-e29b-41d4-a716-446655440000").unwrap();
```

Feature implications (automatically enabled):

| Feature | Also enables |
|---------|-------------|
| `serde_json` | `serde` |
| `rand_distr` | `rand` |
| `indicatif` | `connections`, `nonapi` |
| `datafusion` | `arrow` |

---

## Known Limitations

- **`connections` is experimental.** R reserves the right to change the connection ABI without backward compatibility. Always check `R_CONNECTIONS_VERSION`. See [GAPS.md, section 4.1](GAPS.md#4-incomplete-features).
- **Feature-gated modules** require path-based module switching with `#[cfg]` on `mod` declarations. See [GAPS.md, section 1.3](GAPS.md#1-macro-limitations).

See [GAPS.md](GAPS.md) for the full catalog of known limitations.

---

## See Also

- [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md) -- How feature-gated types convert to/from R
- [FEATURE_DEFAULTS.md](FEATURE_DEFAULTS.md) -- Project-wide defaults via Cargo features
- [THREADS.md](THREADS.md) -- The main-thread invariant and optional non-API stack controls
