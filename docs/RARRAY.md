# RArray: N-dimensional R arrays

`RArray<T, N>` is a rooted [`RVector<T>`](TYPE_CONVERSIONS.md) with a checked shape. `N` is the rank; `T` tells Rust how to read one cell. Ordinary and ALTREP inputs use the same API. A matrix is a vector with a `dim` attribute, not a separate ALTREP class.

## Type aliases

| Type | Meaning |
|---|---|
| `RArray1D<T>` | Rank one. Also accepts a plain vector without `dim`. |
| `RMatrix<T>` | `RArray<T, 2>` |
| `RArray3D<T>` | `RArray<T, 3>` |
| `RArray<T, N>` | Any fixed rank `N` |

## Quick start

<!-- docs-examples-check -->
```rust
use miniextendr_api::{miniextendr, RMatrix, RVector, SexpError};

#[miniextendr]
pub fn second_column(x: RMatrix<f64>) -> Result<RVector<f64>, SexpError> {
    x.column(1)?.try_copy_to_r()
}

#[miniextendr]
pub fn first_row(x: RMatrix<String>) -> Result<Vec<String>, SexpError> {
    x.row(0)?.try_to_vec()
}
```

```r
second_column(matrix(as.double(1:6), nrow = 2L))  # 3 4
first_row(matrix(letters[1:6], nrow = 2L))        # "a" "c" "e"
```

Rust indices are zero-based. R stores values in **column-major** order: `[row, col]` has offset `row + col * nrow`. The matrix `matrix(1:6, 2)` therefore has rows `1, 3, 5` and `2, 4, 6`.

## Creating arrays

### Generate values in final R storage

When the shape is known but the values have not been computed, use
`RArray::from_fn` or `RArray::try_from_fn`. The generator gets zero-based
coordinates with the first axis changing fastest. The destination is an
ordinary rooted R vector, not a new ALTREP class. There is no staging `Vec`
or preliminary NA fill.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{miniextendr, RArray3D, RMatrix, SexpError};

#[miniextendr]
pub fn transpose_values(x: RMatrix<f64>) -> Result<RMatrix<f64>, SexpError> {
    RMatrix::try_from_fn([x.ncol(), x.nrow()], |[row, col]| x.get([col, row]))
}

#[miniextendr]
pub fn diagonal_cube() -> Result<RArray3D<i32>, SexpError> {
    RArray3D::from_fn([3, 3, 3], |[i, j, k]| i32::from(i == j && j == k))
}
```

Both constructors check the shape before visiting any cells. An empty axis
keeps the requested dimensions and calls the generator zero times. As with
[`RVector::try_from_fn`](TYPE_CONVERSIONS.md), returned errors are collected
by one-based linear position: `[1, 2]` is position 6 in a 2 × 3 matrix.
An R exit interrupts generation. Neither failure returns a partial array.
Only the shape and values are generated: the transpose above does not copy
labels or other attributes from `x`.

### Generate cells on demand

`RArray::indexed_fn` accepts the same coordinates as `from_fn` but does
not visit cells during construction. R can request any cell first or ask
again. Capture owned Rust data and return repeatable answers. Use
`try_indexed_fn` for retryable failures, or `lazy` for a one-pass iterator.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RMatrix, SexpError};

fn diagonal(n: usize) -> Result<RMatrix<bool>, SexpError> {
    RMatrix::indexed_fn([n, n], |[i, j]| i == j)
}
```

Atomic region reads decode the starting coordinate once, then walk in
column-major order. Errors within a requested region are grouped by
one-based linear position. Other cells remain readable.

### Transfer existing values

Attach dimensions when handing off an owned Rust value. `Altrep` and `Lazy` use the same methods. The return type selects the element reader, so use an annotation when a local binding has no other type context.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{miniextendr, Altrep, Lazy, RArray3D, RMatrix, SexpError};

#[miniextendr]
pub fn grid() -> Result<RMatrix<i32>, SexpError> {
    Altrep(1..7).with_dimnames([2, 3], [None, Some(&["a", "b", "c"])])
}

#[miniextendr]
pub fn cube() -> Result<RArray3D<Option<f64>>, SexpError> {
    Lazy::new(vec![Some(1.0), None, Some(3.0), Some(4.0)])
        .with_dim([2, 1, 2])
}
```

```r
x <- grid()
is.matrix(x)           # TRUE
x[, "b"]              # 3 4
dim(x) <- c(3L, 2L)   # normal R reshaping
```

The dimensions must fit R integers and their product must match the logical length. An empty axis is valid. Rank zero, an overflowing product, or the wrong number of labels for any named axis is an error. `None` leaves an axis unnamed. Like R's `dim<-`, setting the shape removes flat names. Shape is metadata: it does not transpose, recycle, request a data pointer or change the [storage's serialization policy](ALTREP.md). The underlying conversion may still inspect values, e.g. to choose the storage type for `Option<i32>`.

`with_dim` and `with_dimnames` take a fresh output. For an existing rooted vector, `v.array::<2>()?` **checks** its real `dim` attribute without changing it. It does not call S3 `dim()` methods. `matrix.values()` reads the flat storage order and preserves the original object, including its dimensions and names.

### Transform existing arrays lazily

`map` keeps the input's shape and axis labels. `zip_map` pairs cells at the
same coordinates, requires **identical dimensions** (not just equal lengths),
and keeps the left input's labels. Labels do not reorder the right input.
Neither operation copies a class or other unrelated attributes. Plain rank-one
vectors stay plain, with their names. Both inputs stay reachable through R.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RMatrix, SexpError, miniextendr};

#[miniextendr]
pub fn squared_residuals(x: RMatrix<f64>, y: RMatrix<f64>) -> Result<RMatrix<f64>, SexpError> {
    let residuals = x.zip_map(&y, |a, b| a - b)?;
    Ok(residuals.map(|r| r * r))
}
```

For fallible closures use `x.try_map(f)` or `x.try_zip_map(&y, f)?`.
The latter checks both shapes immediately, even for a one-cell input. It
keeps the left axis labels. Closure failures refer to one-based column-major
positions and are raised only when those positions are requested.

To scale a matrix by one Rust scalar, use `x.map(move |v| v * scale)`.
For flat pairing with length-one broadcasting and no shape, use
`x.values().zip_map(y.values(), f)`. The [vector rules](TYPE_CONVERSIONS.md)
for nullable elements and deterministic closures apply in both cases.
`Option<RMatrix<Option<f64>>>` distinguishes `NULL` (no matrix) from a
matrix containing `NA` cells. The outer `Option` works on return too.

## Reading data

### Dimensions

Admission checks the storage, rank and dimension product against the vector length. It doesn't validate every decoded cell. `dims()`, `dim(axis)`, `len()`, `is_empty()`, `nrow()` and `ncol()` read cached metadata. `dim(axis)` requires `axis < N`. A zero-length column of a `0 × n` matrix is valid; a row is not. Don't resize, reshape or change the class through another native handle while a view is live.

### Element access

`x.get([i, j])?` checks each index before translating it to a linear offset. It asks for one element. For an integer vector with factor levels, use its matching `RFactor` enum, not `i32`. To keep missing strings or logicals, use `Option<String>` or `Option<bool>`. A list matrix reads as `RMatrix<RObject>`; a selected child owns its own R root.

`RMatrix<i8>` reads integer storage and narrows only the selected cells. A single invalid cell doesn't invalidate other rows. A bulk decoding error reports every failing position using one-based offsets in the original R vector. Provider errors can stop a read; the `SexpError` retains the R condition as its parent. See [R conditions](CONDITIONS.md).

### Rows and columns

`column(j)?` selects a contiguous range in R's storage order. `row(i)?` selects a stride, not a Rust slice. Neither reads data at selection time. Both borrow the array and support `len`, `is_empty`, `get`, fallible `iter` and `try_to_vec`.

Use `RVector::from` to return a selection to R or keep it after dropping
its matrix handle. The vector has no dimensions. A row gets the column
labels as names, and a column gets the row labels. As in R, a single cell
gets a name only when exactly one axis is named. Nonempty results keep
the source reachable without copying its cells. Use `try_copy_to_r()` for
an independent, unnamed copy of native values instead.

For atomic rows, both `try_to_vec()` and `try_copy_to_r()` read just the
selected cells. A Rust indexed producer can return errors for several cells.
Both copies group these by their one-based positions in the original matrix,
not their positions within the row. For example, the fourth cell in row
`1` of a three-row matrix is element 11 in R's column-major order.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RMatrix, RVector, SexpError};

fn labels(m: RMatrix<Option<String>>, i: usize) -> Result<RVector<Option<String>>, SexpError> {
    Ok(m.row(i)?.into())
}
```

`rows()` and `columns()` yield checked selections in order. Both are
exact-size, double-ended iterators. Skipping and counting work on positions,
not on cells. A 3 × 0 matrix has three empty rows and no columns.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RMatrix, RVector};

fn last_column(m: &RMatrix<f64>) -> Option<RVector<f64>> {
    m.columns().next_back().map(RVector::from)
}
```

A selection iterates over positions before reading cells. `nth`, `nth_back`
and `last` request only the chosen cell; `count` reads none. `for cell in row`
and `for cell in &row` both yield `Result<T, SexpError>`. The cursor borrows
the matrix, so it can outlive a temporary selection. A one-pass source can
still generate a prefix to supply a requested cell.

These read counts apply to the selection cursor itself. Standard adapters
can visit more cells. To check how many cells remain without consuming them,
use `cells.len()`, not `cells.by_ref().count()`. To read from either end,
use `cells.next()` or `cells.next_back()`.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RMatrix, SexpError};

fn last_in_row(x: &RMatrix<f64>, i: usize) -> Result<Option<f64>, SexpError> {
    x.row(i)?.iter().last().transpose()
}
```

<!-- docs-examples-check -->
```rust
use miniextendr_api::{RMatrix, SexpError};

fn total(m: &RMatrix<f64>, j: usize) -> Result<f64, SexpError> {
    let mut sum = 0.0;
    m.column(j)?.try_for_each_region(|block| {
        sum += block.iter().sum::<f64>();
        Ok(())
    })?;
    Ok(sum)
}
```

This is an arithmetic example, not a replacement for R's missing-value or rounding rules. For native elements (`i32`, `f64`, `RLogical`, `Rcomplex`, `u8` and transparent `RNativeType` derives), `try_for_each_region` passes bounded Rust-owned blocks to the visitor. A visitor can enter R or return an error to stop. A column uses available contiguous storage or bounded `*_GET_REGION` reads; short reads continue and stalled or oversized replies fail. Strided rows read just the selected cells. A foreign provider decides how much work it does to answer a request and may materialize its own data.

## Ownership, mutation and threads

| Operation | Lifetime and cost |
|---|---|
| `m.clone()` | Shares the GC root and the R object, not an independent editable copy. |
| `m.row(i)?.iter()` | Reads on demand while the matrix stays alive. |
| `RVector::from(m.row(i)?)` | Keeps a lazy, rooted selection with R’s dropped-dimension names. |
| `m.column(j)?.try_copy_to_r()` | Fills an independent, ordinary unnamed R vector directly. No intermediate Rust vector or retained parent. Native elements only. |
| `m.values().try_to_vec()` | Copies the entire payload to Rust in column-major order. |
| `unsafe { m.as_slice() }` | Requires a contiguous pointer and can materialize the entire input. |

R handles stay on R's thread. Copy a selection to owned, `Send` Rust data before handing it to workers. The generated wrapper checks lazy matrix arguments against competing mutable borrows before entering the function.

If an algorithm needs a readable mutable slice during construction, use
`unsafe { RMatrix::<f64>::new([2, 3], |slots| slots[0] = 1.0) }` on R's main
thread. Unlike a generator, the initializer can read any slot, so every slot
starts as NA (zero for raw). `zeros` fills the shape directly with defaults.

A GC root is not permission to mutate a shared R value. `as_slice_mut`, `column_mut`, `set` and `set_rc` are unsafe: establish exclusive ownership and prevent R reentry and pointer invalidation for the borrow. A cloned handle or an argument borrowed from R is not evidence of exclusivity. Prefer a new result instead. The raw attribute getters (`get_class`, `get_dimnames`) do not root the returned pointers separately.

## Read labels without copying the axis

`matrix.axis_names(0)?` reads row names, `matrix.axis_names(1)?` reads column
names, and higher ranks use the same zero-based indexing. An invalid axis is an
error. A valid axis without labels gives `None`. A named axis returns an
independently rooted `RVector<Option<RString>>`, which can outlive the array.
A missing string is `None` at its position, distinct from an empty name.
`List::axis_names` also works on list arrays. For `RVector` use `names()`.

```rust
use miniextendr_api::{RMatrix, RString, SexpError};

fn row_label(m: &RMatrix<f64>, row: usize) -> Result<Option<RString>, SexpError> {
    match m.axis_names(0)? {
        Some(labels) => labels.get(row),
        None => Ok(None),
    }
}
```
