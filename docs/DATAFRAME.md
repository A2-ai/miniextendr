# Data Frame Conversion in miniextendr

Use `DataFrame` for R inputs and Rust-built frames alike. Build a frame with
`rows.into_dataframe()?`, read its rows with `Vec::<Row>::from_dataframe(&df)?`,
or return it unchanged. Missing cells round-trip as `Option<T>` fields.

## Owned named lists and mixed columns

`NamedListBuilder` builds a named list from mixed Rust values and existing R
values. Its growing R list owns one precious-list root (`R_PreserveObject`),
so it can be moved, stored and dropped independently of other builders without
holding protect-stack entries. Use it on R's main thread; it is `!Send + !Sync`.

```rust
use miniextendr_api::NamedListBuilder;

let mut columns = NamedListBuilder::with_capacity(2);
columns.push("id", vec![1, 2, 3]);
columns.push("estimate", vec![0.5, 1.5, 2.5]);
columns.rename(1, "slope"); // names_mut() also permits editing in place
let frame = columns.into_data_frame()?; // owned DataFrame
```

Use `push_sexp(name, sexp)` for an existing R value: the builder roots it,
keeping classes such as factor and Date intact. Values must be live when passed
in, but need no separate root after the push. `len()` counts entries.

Return the builder directly from a `#[miniextendr]` function for a named list
via `IntoR`. To keep working with the list before returning it, finish with
`into_list()`: the `BuiltList` holds its own root like `DataFrame`,
dereferences to the `List` view, and its `set_class(&[..])` / `set_attr(name,
value)` allocate while the list stays rooted, so it can be classed, passed to R
code and read back first:

```rust
let out = columns.into_list().set_class(&["my_result", "list"]);
```

To change a list that R gave you, start from a copy of it. The copy keeps the
class and the other attributes, `set` replaces an entry or appends one, and the
list itself stays as it was, as with `x$name <- value` in R:

```rust
#[miniextendr]
pub fn with_label(model: List, label: &str) -> NamedListBuilder {
    let mut model = NamedListBuilder::from(model);
    model.set("label", label);
    model
}
```

`set_class(&[..])` works on the builder too.

There is no bare-`List` finish. `into_data_frame()` validates column row
counts against the first, reports every mismatch in one error, and sets
compact row names. As with R's `NROW`, a 3 × 2 matrix contributes three
rows, not six; a nested data frame contributes its row count, not the
number of its columns. Plain arrays need no cell reads. An empty builder produces `names = character(0)` for every
finish; its zero-column frame is identical to `data.frame()`.

For entries that are known in the source, `list!(id = 1, label = "a")` gives the
same `BuiltList`.

### Lazy fields from one row allocation

Return a plain `Vec<Row>` with `prefer = "lazy"` to use the schema from
`#[derive(DataFrameRow)]`.
The result is an ordinary R `data.frame`, not a list subclass. Its columns
share one row allocation. No row or field is cloned by the projection.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{DataFrameRow, miniextendr};

#[derive(DataFrameRow)]
pub struct Reading {
    #[dataframe(rename = "record.id")]
    id: i32,
    label: Option<String>,
    value: f64,
}

#[miniextendr(prefer = "lazy")]
pub fn readings(n: i32) -> Vec<Reading> {
    (0..n).map(|id| Reading {
        id, label: None, value: f64::from(id),
    }).collect()
}
```

Rust callers get the original vector. `-> Lazy<Vec<Reading>>` is the same export
with the marker in the signature. To build a rooted projected frame in Rust,
import `miniextendr_api::IntoLazy` and use `rows.into_lazy()?` on the R thread.
On return to R, non-generic
structs and tuples with `i32`, `f64`, `bool`, `String`, their optional forms,
raw `u8`, `as_factor` fields or supported fixed arrays can project columns.
Renames, skipped fields, fixed-array names and tag order follow the eager
writer. The constant tag is an ordinary column. An `Option<i32>` projection
still scans for the integer NA sentinel, as described below.

If a field requires a transformation such as `nan_as_na`, a list column,
flattening or dynamic expansion, `prefer = "lazy"` fails to compile rather
than quietly converting every column eagerly. Generic rows and enum rows
also require an explicit choice. Use `rows.into_dataframe()?` for the eager
writer, or mix `push_field` and `push` in a `NamedListBuilder` to project
only selected columns. `Altrep` is the explicit vector return marker.

Use `push_field` when the data already lives in a `Vec<Row>` and R might
read only some fields. Use `Rc::new(rows)` to preserve an existing `Vec`
allocation, or pass an existing `Rc<[Row]>` directly. The result is a normal
`data.frame` with ordinary R column names and row names. Neither the rows nor
the fields need `Clone` or a data-frame derive.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{DataFrame, DataFrameError, NamedListBuilder};
use std::rc::Rc;

struct Measurement {
    id: i32,
    label: Option<String>,
}

fn report(data: Vec<Measurement>) -> Result<DataFrame, DataFrameError> {
    let rows = Rc::new(data);
    let mut columns = NamedListBuilder::with_capacity(2);
    columns.push_field("id", &rows, |r| &r.id);
    columns.push_field("label", &rows, |r| &r.label);
    columns.into_data_frame()
}
```

A selector is a non-capturing `fn(&Row) -> &Field`. Always select the same
immutable field; do not make it depend on changing state. You can mix
`push_field` with ordinary `push` calls. Fixed-type fields require no scan at
construction. `Option<i32>` is the exception: the column must be inspected for
`Some(i32::MIN)` before choosing R integer or double storage. Factors keep
their declared levels even on a zero-row frame.

Reading one cell projects just that field. Requesting a contiguous pointer
materializes that column privately, never the struct layout. R edits do not
write into the rows. Saving the frame writes the current column values rather
than an external pointer or a recipe for reopening the producer.

**Retention:** one extracted projection keeps *all* rows alive. Forwarding or
cloning its rooted handle preserves identity and has the same retention cost.
If you only need the values of one native column, copy them directly into
independent R storage. This example preserves the difference between an
absent column and a conversion error:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{DataFrame, RVector, SexpError};

fn detached_ids(frame: &DataFrame) -> Result<Option<RVector<i32>>, SexpError> {
    frame.column::<RVector<i32>>("id")?
        .map(|ids| ids.try_copy_to_r(..))
        .transpose()
}
```

The result has no names, dimensions or class. Use `..n` for just the first
`n` entries. R can release the row allocation once the frame and every
original projection are unreachable. In R, `frame$id[]` need not detach;
`id <- integer(nrow(frame)); id[] <- frame$id` makes a separate unclassed
integer vector. Prefer eager `IntoDataFrame` if most columns will be fully
consumed and retaining the rows alongside them would cost too much.

## The two verbs

| Trait | Method | Direction | Scalar analogue |
|---|---|---|---|
| `IntoDataFrame` | `rows.into_dataframe()? -> DataFrame` | Rust → R | `IntoR` |
| `FromDataFrame` | `Vec::<Row>::from_dataframe(&df)? -> Vec<Row>` | R → Rust | `TryFromSexp` |

The verbs are implemented **on the data** (`Vec<Row>` / `&DataFrame`, and borrowed rows `&[Row]` / `&Vec<Row>` for `IntoDataFrame`), not on a companion type. There is one error type (`DataFrameError`) and one NA contract: a missing cell maps to `None` in an `Option<T>` field, and `None` maps back to `NA`.

For the full design rationale and the orphan-rule mechanics behind the blanket impls, see [`DATAFRAME_INTERFACE.md`](DATAFRAME_INTERFACE.md).

## Quick start

`#[derive(DataFrameRow)]` is the primary path: derive it on a row struct, then
return `DataFrame` from a `#[miniextendr]` function.

<!-- docs-examples-check: quickstart -->
```rust
use miniextendr_api::{
    DataFrame, DataFrameRow, FromDataFrame, IntoDataFrame, miniextendr,
};

#[derive(Clone, DataFrameRow)]
struct Measurement {
    time: f64,
    value: f64,
    sensor: String,
}

#[miniextendr]
fn get_measurements() -> DataFrame {
    let rows = vec![
        Measurement { time: 1.0, value: 10.0, sensor: "A".into() },
        Measurement { time: 2.0, value: 20.0, sensor: "B".into() },
        Measurement { time: 3.0, value: 30.0, sensor: "C".into() },
    ];
    rows.into_dataframe().unwrap()
}
```

If you produce owned rows one at a time, collect them directly into the
column vectors generated by the derive. There is no intermediate `Vec<Measurement>`.
This works with filtered iterators too: the lower size hint only reserves
capacity. The rows actually yielded determine the length.

<!-- docs-examples-check: quickstart -->
```rust
#[miniextendr]
fn even_samples() -> MeasurementDataFrame {
    (0..100)
        .filter(|i| i % 2 == 0)
        .map(|i| Measurement {
            time: f64::from(i),
            value: f64::from(i * 10),
            sensor: "A".into(),
        })
        .collect()
}
```

This is eager: the columns are complete when `collect()` returns. If you
already have a vector, `MeasurementDataFrame::from(rows)` uses the same fill.

The reverse direction reads a `DataFrame` argument back into rows:

<!-- docs-examples-check: quickstart -->
```rust
#[miniextendr]
fn round_trip(df: DataFrame) -> DataFrame {
    let rows: Vec<Measurement> = Vec::<Measurement>::from_dataframe(&df).unwrap();
    rows.into_dataframe().unwrap()
}
```

`DataFrame` implements both `TryFromSexp` and `IntoR`.
For an optional frame, take
`Option<DataFrame>`: `NULL` is `None`, and a data frame is `Some` of the same
object (its class, attributes, row names and `NA` cells untouched), refused in
the same words as a `DataFrame` parameter (`'df' must be NULL or a data frame:
got numeric`). `Option<Either<L, DataFrame>>` (feature `either`) works the same
way around an `Either`.

Every generated frame has its own `names` vector. Renaming a column in
place leaves earlier frames and later conversions unchanged. The derive
caches the UTF-8 strings for literal labels, including tags, fixed-width
fields and map keys and values. With `#[dataframe(expand)]` or nested
frames it computes the remaining names from the current input. This also
applies to the individual frames in a split enum result.

## Borrowed rows (`&[Row]`, `&Vec<Row>`)

A type that keeps its rows converts them without giving them up: `&[Row]` and
`&Vec<Row>` implement `IntoDataFrame` for every `#[derive(DataFrameRow)]` row,
struct or enum. From a `&self` method, borrow the rows explicitly:

```rust
#[derive(DataFrameRow)]
struct Obs {
    id: i32,
    label: String,
    note: Option<String>,
}

#[derive(ExternalPtr)]
struct Store {
    rows: Vec<Obs>,
}

#[miniextendr(env)]
impl Store {
    fn frame(&self) -> DataFrame {
        self.rows.as_slice().into_dataframe().unwrap()
        // or: (&self.rows).into_dataframe().unwrap()
    }
}
```

A bare `self.rows.into_dataframe()` picks the owned `Vec<Row>` impl, which
cannot move the rows out of `&self`.

The frame is the one the owned conversion builds from the same rows: column
names and order, column types, factor levels, the tag column, typed all-`NA`
columns and the 0-row frame of an empty slice. The derive runs one pass over
the rows into column vectors, then the same column assembly as the owned path.

The borrowed fill copies each string's bytes directly into R. It borrows
`&str` for `String` and `Option<String>` cells, including array elements,
`width` and `expand` columns, and the string keys and values of standard
maps. A plain enum field can share a column with an expanded element from
another variant. Columns that need `conflicts = "string"` formatting still
build the formatted strings.

Flattened structs and nested enums run their own borrowed fill, including
children of an `Option<Inner>` field. Neither the parent nor the child has
to implement `Clone`. The resulting frame owns its R columns and remains
valid after you drop the source rows.

Other cells, such as numbers, factors and structs written with `as_list`,
are cloned into their columns. If `Inner` is one of those list cells and
lacks `Clone`, the owned conversion still works. Asking for the borrowed
conversion reports the missing bound on `Inner`.

```text
error[E0277]: the trait bound `Inner: Clone` is not satisfied
```

`rows.as_slice().into_dataframe()` (or
`IntoDataFrame::into_dataframe(&rows)`) reports it this way.
`(&rows).into_dataframe()` on a `&Vec<Row>` falls through to the owned
`Vec<Row>` impl instead, so the error there is the move out of a shared
reference (E0507).

With `rayon`, `rows.as_slice().into_dataframe_par()` and
`(&rows).into_dataframe_par()` can share the input between workers. See
[Parallel fast paths](#parallel-fast-paths-feature-rayon) for the bounds.
An enum also supports `rows.as_slice().into_dataframe_split()` and
`(&rows).into_dataframe_split()`. The partitions own their contents.
You can keep using the rows or drop them before returning the frames to R.

## Rows from another crate

Put `#[dataframe(remote = "path::Type")]` on a local definition that
describes the public fields of a dependency's row type. The generated
companion implements `FromIterator` for both local and remote rows. No
trait implementation on the dependency's type is needed.

For example, the `num-complex` crate's `Complex<f64>` exposes `re` and
`im`. To return them as separate numeric columns, use this definition
in a package that depends on `num-complex`.

```rust
use miniextendr_api::{DataFrame, DataFrameRow, IntoDataFrame, miniextendr};
use num_complex::Complex;

#[derive(DataFrameRow)]
#[dataframe(remote = "num_complex::Complex<f64>")]
struct Coefficient {
    #[dataframe(rename = "real.part")]
    re: f64,
    im: f64,
}

#[miniextendr]
pub fn coefficients() -> DataFrame {
    let rows = vec![Complex::new(1.0, -2.0), Complex::new(3.0, 4.0)];
    let columns: CoefficientDataFrame = rows.into_iter().collect();
    columns.into_dataframe().unwrap()
}
```

Collecting owned rows fills the Rust columns directly. `into_dataframe()`
then converts the companion into a rooted R frame. If the definition sets
`#[dataframe(name = "Columns")]`, collect into `Columns` instead.

To keep the input, use `Coefficient::from_remote_ref(&rows)?`. This path
borrows strings and needs the same field bounds as the borrowed row
conversions above. Neither path builds a vector of local rows. The resulting
frame owns its R columns. A struct tag uses the local definition's name.
Enum tags use variant names.

The local definition can be a named or tuple struct or an enum. Include
every field and variant, even a field marked `skip`. Named fields match
by Rust name, tuple fields by position. The local definition chooses
column order and R labels. Rust checks the complete shape and field
types when compiling the derive. Supply concrete type arguments in
the path. For borrowed fields, declare the matching lifetimes on the
definition, for example `#[dataframe(remote = "std::ops::Range<&'a str>")]`
on a `struct Labels<'a>` with `start: &'a str` and `end: &'a str`.

The remote type must allow exhaustive matching and moving its fields.
For private fields, a non-exhaustive type or a type whose destructor
prevents those moves, use the dependency's getters to construct ordinary
local rows. The regular local row conversions remain available. A
reader, where supported, reads the local definition.

## Keeping a frame or column alive

`DataFrame` holds an `RObject` root. `df.clone()` and `df.group_by("site")?`
share that root and keep the original R object alive even if you drop `df`.
Cloning does not copy the columns. Use these handles on R's main thread.

`object.dataframe()?` validates metadata and reuses an existing `RObject`
root. `RObject::from(df)` takes it back. Returning the frame unchanged
preserves the original object, attributes and lazy columns.

`drop`, `select`, `select_rows`, `prepend_column`, `with_column`, `rename` and
`strip_prefix` borrow their input and return rooted frames. No-op edits can
share the input. Editing a frame leaves the original intact.

Raw `as_sexp()`, `as_list()` and `column_raw()` results have no independent
root. To keep a column after dropping the frame, use a typed handle:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{DataFrame, RVector, SexpError};

fn labels(frame: DataFrame) -> Result<Option<RVector<Option<String>>>, SexpError> {
    frame.column("label")
}
```

`with_column` and `prepend_column` accept `impl IntoR`. Pass a Rust collection
or move an `RVector` directly, without copying its R storage or extracting a SEXP.
Both methods require a vector with exactly one row
per frame row. They use R's `NROW` semantics, so a three-row matrix or packed
data frame fits a three-row frame regardless of its number of columns. A
length-one vector fits a one-row frame. A mismatch raises an error naming the
column and reporting both row counts.

### Selecting and filtering rows

`filter_rows` scans a native or nullable key column once to determine which
rows to keep. The closure can borrow local data. It runs during the call, not
when R reads the result. Missing values go to the closure, not automatically
into or out of the result.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{DataFrame, SexpError};

fn above(df: &DataFrame, cutoff: f64) -> Result<DataFrame, SexpError> {
    df.filter_rows("score", |v: &Option<f64>| v.is_some_and(|x| x > cutoff))
}
```

Both row operations fix the output order and length up front. Nonempty
columns are ALTREP views, not detached copies. Each keeps its source column
alive, which for a projected field can retain the underlying Rust rows.
A selection of equally spaced distinct rows stores a range or stride, even
when supplied as indices or discovered by a filter. For irregular matches,
filters and strictly increasing indices use a bitmap when it takes less
space than a list of positions. Only the span between the first and last
match needs bits. Filters stage sparse matches after a gap until there are
enough to justify extending the bitmap. A cumulative count per 512 rows lets a read
seek to an output position without rescanning the key. Repeated or reordered
indices stay in a list to preserve their order and multiplicity. Nested frames
and all slices of an array column share the same selection. Row names and
axis labels use the same positions and can stay lazy. Reading a value later can
run its provider again, including on the key column. R assignments copy the
source first, but a later Rust write through `&mut [T]` changes the source in
place and shows in the selected rows. Before storing a small table cut from a
large one, call `selected.detach()?`: it copies the lazy columns, character,
factor and list columns included, so that R can free the large ones.
`RVector::detach()` does the same for one vector.

`select_rows(&[usize])` (0-based row indices, in output order; also what
`group_by` sub-frames are cut with) takes a row of every column, as
`df[idx, , drop = FALSE]` does. A matrix column (`I(matrix(...))`) is subset
along its first dimension, with its row names, and a packed data.frame column
is subset recursively; arrays of three or more dimensions are sliced along
their first dimension too (`vctrs::vec_slice()`; base `[` subsets those by
element). Each column keeps every other attribute, the `vctrs::vec_slice()`
rule. So a `POSIXct` column keeps its `tzone`, a `difftime` its `units`, and a
plain column its label. Base `[` drops the last one. Element names are subset
with the values.

```rust
let df: DataFrame = rows.into_dataframe()?;

df.nrow();                       // row count
df.ncol();                       // column count
df.names()?;                     // Vec<String> of column names (Err for a name marked as bytes)
df.contains_column("sensor");    // bool

let values: Vec<f64> = df.column("value")?.expect("value column");
let raw: SEXP = df.column_raw("sensor").unwrap();      // untyped column SEXP

let df = df
    .rename("value", "reading")  // return the renamed frame
    .drop("time")                // remove a column
    .select(&["sensor", "reading"]); // keep/reorder a subset — still a rooted DataFrame
```

Use `DataFrame::from_sexp(sexp)` to validate an arbitrary SEXP, and `as_sexp()` / `as_list()` to drop down to the raw representation when you need it.

`column` and `column_index` return `Result<Option<T>, T::Error>`. A missing
name or out-of-range index gives `Ok(None)`. A present column that cannot be
converted gives the original `Err`. Neither admission nor a positional read
visits the column names; a name search stops at the first nonempty match.
For many repeated lookups, build a `NamedList` index explicitly.

To forward a column without decoding the strings, request a rooted handle.
The handle keeps that column alive independently of the frame. A projected
column may in turn retain all source rows. Use `Vec::try_from(&column)` for a detached
Rust copy. The inner `Option<String>` below represents a missing **cell**.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{DataFrame, RVector, SexpError};

fn labels(frame: DataFrame) -> Result<Option<RVector<Option<String>>>, SexpError> {
    frame.column("label")
}
```

### Frame attributes

Every new-frame producer keeps the attributes of the frame itself, not only
those of its columns. That is everything except `names` and `row.names`: the
`class`, a `units` map that describes some columns, a package's metadata. This
is the rule of `dplyr_reconstruct()`, `vctrs::vec_slice()` and tibble's `[`.
Filtering keeps character row names lazy, including for sparse matches.
With character row names, `select_rows` keeps the selected labels in order and
repairs duplicates with base R's `make.unique()`, matching `[.data.frame`.
For example, selecting the first row twice from a frame with row names `"A"`
and `"B"` gives `"A"` and `"A.1"`. Integer row names use a fresh compact
sequence. The column producers (`drop`, `select`, `prepend_column`, `with_column`) keep the
row names they were given.

dplyr's grouping is the exception. A `grouped_df` or `rowwise_df` caches its
groups in a `groups` attribute. That attribute holds each group's row indices
and names the key columns, so it is only copied while it still fits the new
frame:

| Producer | dplyr `grouped_df` / `rowwise_df` input |
|---|---|
| `select_rows` | always returned ungrouped: the selected rows no longer match the cached row indices |
| `drop`, `select`, `prepend_column`, `with_column` (replace), `rename`, `strip_prefix` | grouping kept while every grouping column stays unchanged; ungrouped when a key is renamed, removed or replaced |
| `with_column`, appending | grouping kept (a new column is never a grouping column) |

"Ungrouped" means the `groups` attribute and the `grouped_df` / `rowwise_df`
class are gone. A dplyr input comes back as a tibble that keeps its other
attributes, never as a grouped frame whose groups are stale. dplyr itself
recomputes the groups in `dplyr::slice()`, and its `[` regroups by the
grouping columns that remain (#1701). To keep a row subset grouped, read
`group_declaration()` from the input and regroup the result by its `vars`:
with `group_by_multi` in Rust, or with
`dplyr::grouped_df(out, dplyr::group_vars(df))` in R.

Any other attribute indexed by row is copied as it is. A package that keeps
one has to rebuild it after a row subset, as `?dplyr_row_slice` asks of its
methods.

## `#[derive(DataFrameRow)]` in depth

### Heterogeneous types

The derive supports different types in different fields; each field keeps its R type:

```rust
#[derive(Clone, DataFrameRow)]
struct Person {
    name: String,      // character in R
    age: i32,          // integer in R
    height: f64,       // numeric in R
    is_student: bool,  // logical in R
}
```

### Datetime columns

A datetime field is one column and `Option<T>` an NA-able one (`None` is
`NA`). Both directions work, so the rows read back. The `jiff` and `time` types
need miniextendr-api's feature of that name, `std::time::Duration` needs none:

| Field type | R column |
|---|---|
| `jiff::Timestamp`, `time::OffsetDateTime` | `POSIXct`, `tzone = "UTC"` |
| `jiff::Zoned` | `POSIXct`, `tzone` of the first non-missing value |
| `jiff::civil::Date`, `time::Date` | `Date` |
| `std::time::Duration`, `time::Duration`, `jiff::SignedDuration` | `difftime` in seconds; read in the unit its `units` names |

The `DataFrameDateTime` trait marks these types. A field of one of them while
its feature is off is a compile error that names the feature.

R stores one display zone per `POSIXct` vector. In a `jiff::Zoned` column,
the first non-missing value sets the display zone. All instants survive a
round trip, but the original zone names of later values can be lost. To
keep a zone per row, store a single-element `Vec<jiff::Zoned>` in each
row. Each list cell then has its own `tzone`. Another option is a separate
string column containing the zone names.

```rust
use miniextendr_api::{jiff, time};

#[derive(DataFrameRow)]
struct Reading {
    at: jiff::Timestamp,              // POSIXct
    seen: Option<jiff::Timestamp>,    // POSIXct, NA for None
    day: Option<jiff::civil::Date>,   // Date
    stamp: time::OffsetDateTime,      // POSIXct
}
```

The derive recognizes `jiff::Timestamp`, `::jiff::Timestamp` and
`miniextendr_api::jiff::Timestamp` by path and reports a missing feature at
the field. A bare name such as `Timestamp` or `Duration` still denotes a nested
row by default. For a local module that shadows a datetime crate, write
`self::time::Date` or `crate::time::Date` to flatten the local type.

Use `#[dataframe(datetime)]` on an imported datetime type or an alias of
one. Rust checks the resolved type against the datetime types above.
Struct fields can also use `Option<T>`. An enum uses optional values
automatically because other variants may omit the field. An annotated
`Timestamp` and a fully qualified `jiff::Timestamp` can share a column.

```rust
use miniextendr_api::jiff::{self, Timestamp};

#[derive(DataFrameRow)]
struct Schedule {
    #[dataframe(datetime)]
    start: Timestamp,
    stops: Vec<jiff::Timestamp>,
    holidays: Option<Vec<jiff::civil::Date>>,
}
```

For any datetime type `T` in the table, `Vec<T>` creates one list cell per
row. In a struct, `Option<Vec<T>>` distinguishes a missing collection
(`NULL`) from a present, typed vector of length zero. Enum rows missing a
`Vec<T>` field also have `NULL` in that cell.

Arrays, `width` and `expand` produce suffixed datetime columns. Map values
keep their datetime classes both in a string-keyed struct field's named
list and in the paired `_keys` and `_values` columns of other maps.

### Treating NaN as missing

By default, an `f64` NaN stays `NaN` in R. Use `nan_as_na` when a data
source uses NaN for missing measurements.

```rust
#[derive(DataFrameRow)]
struct Measurement {
    raw: f64,
    #[dataframe(nan_as_na)]
    value: Option<f64>,
    #[dataframe(expand, nan_as_na)]
    samples: Vec<f64>,
}
```

Here, `Some(f64::NAN)` and `None` both produce `NA_real_` in `value`.
NaNs in `samples_1`, `samples_2` and subsequent columns do too. The same
NaN in `raw` still satisfies `is.nan()`. R's `is.na()` is true in both cases.
Infinities, signed zero, finite numbers and existing missing values keep
their meaning.

Put `#[dataframe(nan_as_na)]` on a struct or enum to select all its
`f64` columns, including fixed arrays and expanded vectors and slices.
For a shared enum column, opting in on any contributing field selects
the column across variants, including split output. List cells, nested
rows with their own derive and nonnumeric columns keep their own
conversion rules. The option applies only when writing the R frame.
Reading a frame and converting between Rust rows and the companion
type are unchanged.

### Collection expansion

Fixed-size arrays `[T; N]` are **automatically expanded** into N suffixed columns. `#[dataframe(expand)]` / `#[dataframe(unnest)]` request it explicitly, though arrays expand by default.

```rust
#[derive(Clone, DataFrameRow)]
struct Point3D {
    label: String,
    coords: [f64; 3],  // → coords_1, coords_2, coords_3
}
```

For `Vec<T>`, `Box<[T]>`, and `&[T]`, two expansion modes are available:

**Fixed width** (`width = N`): expands into exactly N columns at compile time.

```rust
#[derive(Clone, DataFrameRow)]
struct Scored {
    name: String,
    #[dataframe(width = 3)]
    scores: Vec<f64>,  // → scores_1, scores_2, scores_3 as Option<f64>
}
```

- Shorter vecs: padded with `NA`.
- **Longer vecs: truncated to N** (extra elements silently dropped).

**Auto-expand** (`expand` or `unnest`): column count determined at runtime from the maximum length across all rows.

```rust
#[derive(Clone, DataFrameRow)]
struct Measured {
    name: String,
    #[dataframe(expand)]       // or: #[dataframe(unnest)]
    readings: Vec<f64>,        // → readings_1, readings_2, ... (as many as needed)
}
```

- Shorter vecs: padded with `NA`.
- All elements preserved (no truncation).
- If all vecs are empty: no expansion columns produced.

`Box<[T]>` and `&[T]` work identically to `Vec<T>` for all expansion modes. Without `width` or `expand`/`unnest`, `Vec<T>`, `Box<[T]>`, and `&[T]` stay as opaque single columns (list columns in R).

Borrowed fields keep their lifetime parameters on the companion (for example,
`FooDataFrame<'a>`). A borrowed fixed array (`&[T; N]`) or a slice with `width`
clones its elements into owned columns, so `T: Clone` is required. A zero-sized
marker preserves any lifetime no longer present in those columns. A slice with
`expand` stays borrowed in the companion and clones elements when the R columns
are built. This applies to struct and enum rows; borrowed fields have no from-R
reader.

### Field-level attributes

```rust
#[derive(Clone, DataFrameRow)]
struct Row {
    #[dataframe(skip)]           // Omit from data frame
    internal_id: u64,

    #[dataframe(rename = "lbl")] // Custom column name
    label: String,

    #[dataframe(as_list)]        // Suppress expansion (keep as single column)
    coords: [f64; 3],

    #[dataframe(width = 5)]      // Expand Vec to 5 columns
    scores: Vec<f64>,
}
```

| Attribute | Effect | Valid On |
|-----------|--------|----------|
| `skip` | Omit field from data frame | Any field |
| `rename = "name"` | Custom column name | Any field |
| `flatten` | Keep inner column names without a prefix | Nested `DataFrameRow` structs and enums |
| `datetime` | Read and write a datetime column | An imported datetime type, or a struct field with an optional datetime |
| `nan_as_na` | Write NaN as `NA_real_` | `f64`, `Option<f64>`, expanded `f64` arrays, vectors and slices |
| `as_list` | Suppress expansion (keep one list-column) | `[T; N]`, `Vec<T>`, `Box<[T]>`, `&[T]`, maps, wrapper types; a struct or enum type that implements `IntoList` |
| `expand` | Explicit expansion (default for `[T; N]`; auto-expand for `Vec<T>`/`Box<[T]>`/`&[T]`) | `[T; N]`, `Vec<T>`, `Box<[T]>`, `&[T]` |
| `unnest` | Alias for `expand` | `[T; N]`, `Vec<T>`, `Box<[T]>`, `&[T]` |
| `width = N` | Pin expansion width (truncates longer vecs/slices) | `Vec<T>`, `Box<[T]>`, `&[T]` |

`rename` and `tag` take R column labels. Any nonempty string without a NUL
byte works, including spaces, dots and quotes. For example, fields named
`a_b` and `#[dataframe(rename = "a.b")] value` produce two distinct
columns, `df[["a_b"]]` and `df[["a.b"]]`. Enum variants share a column when
their final labels match, including expansion suffixes such as `a.b_1`.

The Rust companion keeps a label as its field name when Rust permits it,
using raw identifiers for keywords such as `r#gen`. Other labels get
generated Rust field names. These also avoid an enum companion's `_tag`
field when a tag is present. Use the original labels in R.

Use `datetime` on its own or with `rename`. Combining it with `as_list`, `as_factor`, `expand`, `unnest` or `width` is a compile error. The derive also rejects `as_list` with expansion or a fixed width.

**Round-tripping:** fixed-width and auto-expanded fields are read by regrouping
their suffixed columns. Trailing `NA` padding is removed, so a ragged `Vec<T>`
round-trips to its original length. Borrowed fields (`&[T]`, `&[T; N]`) and explicitly
opaque `as_list` fields have no reader because owned R data cannot recreate the
borrow or infer the opaque element shape.

### Other collection types

Non-expanded collection fields work natively for both struct and enum `DataFrameRow`s:

```rust
use std::collections::{HashSet, BTreeSet};

#[derive(Clone, DataFrameRow)]
struct ComplexRow {
    measurements: Vec<f64>,      // opaque list column
    data: Box<[i32]>,            // opaque list column
    tags: HashSet<String>,       // opaque list column
    categories: BTreeSet<i32>,   // opaque list column
}
```

In **struct** `DataFrameRow`s the columns land as `Vec<C>` and convert to a VECSXP list-column. In **enum** `DataFrameRow`s they land as `Vec<Option<C>>` with `None` for variants that don't carry the field — these convert to a VECSXP list-column with `NULL` for absent rows. See [`CONVERSION_MATRIX.md`](CONVERSION_MATRIX.md#optional-collections-as-vector-elements) for the full set of supported `C`.

Each list-column cell is the R vector the field's own value converts to: a
`Vec<T>` / `Box<[T]>` / `[T; N]` field works for every element type with a
`Vec<T>: IntoR` conversion, and a borrowed `&[T]` field for every `T` with
`&[T]: IntoR`. The wide integers (`usize`, `u64`, `i64`, `isize`, `u32`) choose
per row, as a returned `Vec<usize>` does: a cell is an integer vector when every
value fits in R's integer range and a double vector otherwise, so one column can
hold both, and an empty row is `integer(0)`:

```rust
#[derive(Clone, DataFrameRow)]
struct Row {
    #[dataframe(as_list)]
    starts: Vec<usize>,
}
// rows [1, 5], [], [3_000_000_000]
// R: df$starts is list(c(1L, 5L), integer(0), 3e9)
```

List columns have no strict mode. When an out-of-range value must be an error,
return the rows from a `#[miniextendr(strict)]` function as `Vec<Vec<usize>>`
(see [STRICT_MODE.md](STRICT_MODE.md)).

`HashMap<K, V>` / `BTreeMap<K, V>` variant fields expand to two parallel list-columns (see [Map fields](#map-fields-parallel-list-column-expansion) below). Struct-typed and nested-enum variant fields are covered in [Nested enum fields](#nested-enum-fields-flatten-and-opt-outs) below.

### Map fields: parallel list-column expansion

`HashMap<K, V>` and `BTreeMap<K, V>` fields on enum variants expand to two parallel list-columns named `<field>_keys` and `<field>_values`. Each cell holds a vector of K and a vector of V respectively, in the same entry order:

```rust
#[derive(Clone, DataFrameRow)]
#[dataframe(align, tag = "_type")]
enum Event {
    Tally { label: String, tally: BTreeMap<String, i32> },
    Empty { label: String },
}
// In R (BTreeMap, sorted key order):
//   _type   label  tally_keys    tally_values
//   Tally   "a"    c("a","b")    c(1L, 2L)
//   Empty   "b"    NULL          NULL
```

Absent-variant rows produce `NULL` in both columns (not NA). An empty map produces `character(0)` / `integer(0)`, not `NULL`.

**HashMap ordering**: `HashMap` iteration order is non-deterministic. Keys and values are parallel within a single row, but the key order may differ across rows and runs. Use `setequal` or sort-based comparison in R tests, never `expect_equal` on unsorted key vectors.

**BTreeMap ordering**: keys are always in sorted order per the `BTreeMap` contract. `expect_equal` is safe.

**`as_list` opt-out**: annotate the field with `#[dataframe(as_list)]` to keep it as a single opaque named-list column (the pre-expansion behavior). Only use this when the named-list per-row shape is needed directly in R.

**Detection caveats**: `classify_field_type` detects `HashMap` / `BTreeMap` by matching the last path segment (`HashMap` or `BTreeMap`) and requiring exactly two generic type arguments. It also detects struct-typed fields by matching bare path types (single- or multi-segment, e.g. `Point` or `crate::geom::Point`) whose last segment has no generic arguments.

#### Rejected wrapper types

The following shapes produce a compile error (since #484) because they cannot be automatically expanded and would otherwise silently produce a confusing opaque list-column:

- `Option<T>` around a map or collection such as `HashMap<K, V>` or `Vec<f64>`. Struct fields accept [optional nested rows](#optional-nested-rows) and [optional datetime vectors](#datetime-columns).
- `Cow<T>`, `Rc<T>`, `Arc<T>`, `RefCell<T>`, `Cell<T>`, `Mutex<T>`, `RwLock<T>`

For all of these, use `#[dataframe(as_list)]` to opt into an explicit opaque list-column, or unwrap to the inner type (e.g. store `HashMap<K,V>` directly and use an empty map for the absent case):

```rust
#[derive(Clone, DataFrameRow)]
struct Row {
    id: i32,
    // `counts: Option<HashMap<String, i32>>` → compile error without `as_list`.
    #[dataframe(as_list)]
    counts: Option<HashMap<String, i32>>,
}
```

**Type aliases** are not automatically unwrapped — `type Counts = HashMap<String, i32>; field: Counts` has `Counts` as the last segment, so map expansion is not triggered. Use the concrete type directly (`field: HashMap<String, i32>`), or annotate with `#[dataframe(as_list)]`. See [#604](https://github.com/A2-ai/miniextendr/issues/604).

A nested type such as `std::ffi::CString` that does not implement `DataFrameRow` produces a compile-time error at the field. `#[dataframe(as_list)]` does not help there unless the type implements `IntoList` (see [List-columns of struct or enum values](#list-columns-of-struct-or-enum-values)), which `CString` doesn't: store a `String` instead, or wrap the value in a newtype that implements `IntoList`.

### Keeping a nested row's own names

A nested field normally contributes a prefix. To keep the inner column names,
put `#[dataframe(flatten)]` on that field.

```rust
#[derive(Clone, DataFrameRow)]
struct Point {
    x: f64,
    y: f64,
}

#[derive(DataFrameRow)]
struct Segment {
    id: i32,
    #[dataframe(flatten)]
    start: Point,
    end: Point,
}
```

The columns are `id`, `x`, `y`, `end_x` and `end_y`. The reader uses the
same names to reconstruct each point. Sibling fields share one scan of the
parent names, starting when the reader first needs a nested field. Each field
keeps its own column order and schema. A rename inside `Point` changes the
corresponding column in both points. Deeper fields keep their own prefix
rules. The attribute also works on tuple fields and enum payloads, including
the per-variant frames returned by `into_dataframe_split()`.

Use `flatten` alone. Variants that share a nested field must agree on it.
The derive rejects duplicate names at compile time. For example, putting
`flatten` on both points would give two columns called `x`. A variable-width
field such as `#[dataframe(expand)] samples: Vec<f64>` reserves `samples_1`,
`samples_2` and every subsequent positive index, even for empty input.
Names such as `samples_note` remain available.

### Optional nested rows

A struct field of type `Option<Inner>` contributes the same columns as
`Inner`. Use `rename` to change the prefix or `flatten` to omit it.

```rust
#[derive(DataFrameRow)]
struct Address {
    city: String,
    number: Option<i32>,
}

#[derive(DataFrameRow)]
struct Customer {
    id: i32,
    address: Option<Address>,
}
```

With `address: None`, the columns `address_city` and `address_number` get
`NA_character_` and `NA_integer_`. With a city and no number, only the
number is missing. Empty input and all-`None` input keep the declared
column types and factor levels. A missing list cell is `NULL`.

The reader treats a nested row as absent when all its cells are missing.
Ordinary `NaN` counts as a value. A present row with only missing cells
also reads as `None`, as does an expansion that contributes no columns
when it is the row's only field.
Include a field with a nonmissing value in each present row if this
distinction matters. The inner type must support reading, even when every
row is missing. For example, an inner type with skipped fields remains
write-only.

### Nested enum fields: flatten and opt-outs

A variant field whose type is itself a `DataFrameRow` enum flattens into prefixed columns by default. The inner enum must `#[derive(DataFrameRow)]`; the outer field's name acts as a prefix. The inner enum should use `#[dataframe(tag = "variant")]` so that its discriminant column merges cleanly as `<field>_variant`:

```rust
#[derive(Clone, DataFrameRow)]
#[dataframe(align, tag = "variant")]  // inner enum's own discriminant is "variant"
enum Status { Ok, Err { code: i32 } }

#[derive(Clone, DataFrameRow)]
#[dataframe(align, tag = "_type")]
enum Event {
    Tracked { id: i32, status: Status },
    Other   { id: i32 },
}
// Columns in R:
//   _type          character ("Tracked" / "Other")
//   id             integer
//   status_variant character ("Ok" / "Err" / NA for Other rows)
//   status_code    integer   (NA for Ok rows and Other rows; error code for Err rows)
```

Absent-variant rows (e.g. `Other` above, which has no `status` field) produce `NA` in all prefixed columns.

**Inner tag naming**: use `#[dataframe(tag = "variant")]` on the inner enum — the outer prefix then produces `<field>_variant` (single underscore). Using `#[dataframe(tag = "_variant")]` (with leading underscore) produces `<field>__variant` (double underscore). Avoid leading underscores on inner tags.

#### `as_factor` — unit-only inner enum

When the inner enum has only unit variants (no payload), annotate the field with `#[dataframe(as_factor)]` to emit a single R factor column instead of flattening. The inner enum does **not** need `DataFrameRow` for this path — only `UnitEnumFactor`, which is auto-emitted by `#[derive(DataFrameRow)]` for unit-only enums:

```rust
#[derive(Clone, Copy, DataFrameRow)]
#[dataframe(tag = "variant")]
enum Direction { North, South, East, West }

#[derive(Clone, DataFrameRow)]
#[dataframe(align, tag = "_type")]
enum Move {
    Step { id: i32, #[dataframe(as_factor)] dir: Direction },
    Stop { id: i32 },
}
// R column: dir — integer factor with levels c("North","South","East","West")
// Stop rows have NA in dir.
```

The same attribute works on named and tuple struct fields, including
`rename`. For example:

```rust
#[derive(DataFrameRow)]
struct Step {
    id: i32,
    #[dataframe(as_factor, rename = "direction")]
    dir: Direction,
}
// Columns: id (integer), direction (factor), with no direction_variant column.
```

The companion stores the enum values themselves, so the enum needs neither
`Clone` nor `Copy`. A struct's factor column has no missing rows, so its reader
checks the factor's levels and reports every `NA` or invalid code in one error.
A struct field written `Option<Direction>` makes the column NA-able: `None` is
an `NA` code, and the reader reads `NA` back as `None` and reports every
invalid code. An enum variant's factor field can't be an `Option`: rows of the
other variants already fill its column with `NA`, so `None` could not be told
apart from them, and the derive refuses it at the field.
The parallel reader delegates to the sequential one, which moves the values, as
enum readers do for flattened and factor fields. An empty column still carries
every level. Tuple structs and `#[dataframe(tag)]` structs stay write-only, as
for every field type. A struct with a factor field can itself be flattened into
an enum variant; rows of the other variants get `NA` in its factor column.

Factor levels are the variant idents in declaration order. `is.factor(df$dir)` returns `TRUE`. Annotating a payload-bearing enum with `as_factor` is a compile error (missing `UnitEnumFactor` implementation).

**Generic unit enums**: `#[derive(DataFrameRow)]` rejects enums with type or const generic parameters, so it never emits `UnitEnumFactor` for one. A generic unit enum must implement `UnitEnumFactor` by hand if `as_factor` is needed.

#### `as_list` — opaque list-column

Use `#[dataframe(as_list)]` to keep an inner enum as a single opaque VECSXP list-column. Each present row gets a list cell; absent-variant rows get `NULL`:

```rust
enum Event {
    Move { id: i32, #[dataframe(as_list)] dir: Direction },
    Stop { id: i32 },
}
// R column: dir — list-column; Move rows have a list cell, Stop rows have NULL.
```

The cell is the value's `IntoList` list, so the inner type must implement
`IntoList`; see [List-columns of struct or enum values](#list-columns-of-struct-or-enum-values).

#### `<field>_variant` collision detection

When a field `kind: Inner` is flattened, the macro detects a compile-time collision if any sibling field in the same variant produces a column named `kind_variant` (the name that the inner enum's discriminant column will receive after prefixing). Rename the colliding field or change the inner enum's tag:

```rust
// ERROR: kind_variant is both the flatten discriminant and a sibling field name.
enum Bad {
    Wrap { kind: Inner, kind_variant: String },
}

// OK: rename sibling field, or change inner tag.
enum Good {
    Wrap { kind: Inner, #[dataframe(rename = "kind_type")] kind_type: String },
}
```

### Enum align mode

Enums build a unified schema where each variant's fields contribute columns. Fields absent in a variant are filled with `None` (→ NA in R):

```rust
#[derive(Clone, DataFrameRow)]
#[dataframe(tag = "_type")]
enum Event {
    Click { id: i64, x: f64, y: f64 },
    Impression { id: i64, slot: String },
    Error { id: i64, code: i32, message: String },
}

#[miniextendr]
fn get_events() -> DataFrame {
    let rows = vec![
        Event::Click { id: 1, x: 1.5, y: 2.5 },
        Event::Impression { id: 2, slot: "top_banner".into() },
        Event::Error { id: 3, code: 404, message: "not found".into() },
    ];
    rows.into_dataframe().unwrap()
}

// In R:
//   _type       id    x     y   slot        code  message
//   Click       1     1.5   2.5 NA          NA    NA
//   Impression  2     NA    NA  top_banner  NA    NA
//   Error       3     NA    NA  NA          404   not found
```

**Key points:**
- All enum columns are `Vec<Option<T>>` (absent fields get `None`).
- `tag = "col"` adds a variant discriminator column.
- `align` is implicit for enums (accepted but not required).
- Borrowed fields (`&'a str`, `&'a [T]`) work in enum variants — the same lifetime propagates through the companion struct. Explicit lifetime params on `#[miniextendr]` fns/impls are allowed too (only type and const generics are rejected).

#### Fields that share a column

Same-named fields of different variants share one column, typed as the first
variant writes it. Each field joins its column through a hidden identity trait
(`SameColumn`), so rustc decides whether the types are one type, not the
derive: a type alias, a renamed import, a module-relative path
(`primitive::i32`) or a standard-library path (`::std::string::String`) joins
the column. A field of another type is a compile error at that field:

```text
error[E0277]: a `String` field can't share a column of `f64`
   = note: to keep fields of different types in one column as text, put
           `#[dataframe(conflicts = "string")]` on the enum
```

The same holds for the elements of an expanded field (`[T; N]`,
`width = N`, `expand`), a map's keys and values, and a nested struct (#2141).
An auto-expanded field also keeps one container (`Vec<T>`, `Box<[T]>` or
`&[T]`) in every variant.

The fields must be the same kind of column, too: a value, an `as_factor`
value, or a nested struct flattened into `<field>_*` columns; the derive
refuses a mix. A bare type name other than a primitive or `String` is read as
a nested struct, so `id: i32` in one variant and `id: Id` in another are
refused as a value column and a nested struct, whatever `Id` is. For an
imported datetime type, `#[dataframe(datetime)]` selects a value column.

If two variants use the same field name with different types, use
`conflicts = "string"` to store them as text. That choice is made while the
derive expands, before rustc sees the types, so here it compares spellings: a
standard-library path to a prelude type matches its bare name (`i32` and
`::core::primitive::i32`, `String` and `std::string::String`, and likewise
`Vec`, `Box` and `Option`, inside type arguments, slices, arrays and
references too; a datetime crate path matches itself behind `::` or
`miniextendr_api::`), and anything else whose spelling differs, an alias included,
becomes a `String` column. Arrays and pinned-width fields convert each
conflicting slot independently. Auto-expanded fields convert their elements
to text and keep their usual missing-value padding. For a map's key or
value list-column, or a flattened nested struct, use the same type across
variants or rename the field to keep its columns separate.

```rust
#[derive(Clone, DataFrameRow)]
#[dataframe(conflicts = "string")]
enum Mixed {
    A { value: f64 },
    B { value: String },  // value column becomes String for all variants
}
```

#### Enum field attributes

Enum variant fields can use `skip`, `rename`, `as_list`, `as_factor`, `expand`
(also spelled `unnest`) and `width`. The field type determines which options apply.

```rust
#[derive(Clone, DataFrameRow)]
#[dataframe(tag = "_type")]
enum Observation {
    Point { id: i32, coords: [f64; 2] },          // coords → coords_1, coords_2
    Measurement { id: i32, #[dataframe(width = 3)] readings: Vec<f64> },
}
```

### Enum split mode (`into_dataframe_split`)

Alongside the aligned form (`into_dataframe()`, which produces a single data frame with `NA`/`NULL` fill for variants that don't carry a field), enums also get `rows.into_dataframe_split()` — the `IntoDataFrameSplit` trait, re-exported from `miniextendr_api::prelude` next to `IntoDataFrame`/`FromDataFrame` — which partitions the rows by variant. Each partition is a data frame with **only that variant's own columns** — no `NA`-filled columns from sibling variants. The trait applies to an enum's `Vec<Row>`, `&[Row]` and `&Vec<Row>`. Borrowed splits read plain strings through `&str`, run a nested row's own borrowed fill, and clone other cells, including map keys and values. The enum itself needs no `Clone` implementation. It returns a `DataFrameShape` (the same type the serde `vec_to_dataframe_split` returns), so a `#[miniextendr]` function returns `DataFrameShape`:

| Variants × rows in input | `DataFrameShape` variant | R return |
|--------------------------|--------------------------|----------|
| **Single-variant enum**, any number of rows | `Bare(DataFrame)` | bare `data.frame` |
| **Multi-variant enum**, mixed rows | `PerVariantList(Vec<(String, DataFrame)>)` | named `list` of data frames, one per variant in `snake_case` |

Every partition is a rooted `DataFrame`, so the result can be held across R allocations (building another frame, calling back into R) before it is returned; it is not a convert-immediately view (#1750). Match on the variant to read a partition from Rust.

```rust
use miniextendr_api::{DataFrameShape, IntoDataFrameSplit};

#[miniextendr]
fn split_events() -> DataFrameShape {
    let rows = vec![
        Event::Click { id: 1, x: 1.5, y: 2.5 },
        Event::Impression { id: 2, slot: "top_banner".into() },
        Event::Error { id: 3, code: 404, message: "not found".into() },
    ];
    rows.into_dataframe_split()
    // In R: list(click = <1-row df with id, x, y>,
    //            impression = <1-row df with id, slot>,
    //            error = <1-row df with id, code, message>)
}
```

Variants absent from the input still appear in the result as 0-row data frames carrying that variant's column shape. Unit variants produce a 0-column data frame with the correct row count. Tuple variants name positional columns `_0`, `_1`, … . See the cardinality matrix in `rpkg/tests/testthat/test-dataframe-enum-payload-matrix.R` for the full set of guarantees (PR #463).

### Container attributes

<!-- docs-examples-check -->
```rust
use miniextendr_api::DataFrameRow;

#[derive(DataFrameRow)]
#[dataframe(name = "Readings", tag = "kind", conflicts = "string")]
pub enum Reading {
    Count { value: i32 },
    Label { value: String },
}
```

`name` sets the Rust companion type and must be a Rust identifier. The
default here is `ReadingDataFrame`.
The `kind` column contains `"Count"` or `"Label"`. On a struct, `tag` fills
the column with the struct name. The `value` column holds strings for both
variants because of `conflicts = "string"`. Enum rows already align by field
name and fill absent fields with missing values. `#[dataframe(align)]`
explicitly requests that default layout.

In Rust, the enum companion stores `_tag` as a `Vec<&'static str>` of
variant names. A struct companion has no `_tag` field. It fills the constant
tag when building the R data frame. Both produce a character column, including
for zero rows.

### Requirements

A row needs no trait besides the derive. Of each field type the derive asks
only what turning that field into columns needs, and a missing impl is
reported at the field:

| Field | What its type needs |
|---|---|
| scalar or opaque column (`i32`, `String`, `Vec<T>`, `HashMap<K, V>`, …) | its column converts to R (`Vec<T>: IntoR`; in an enum, `Vec<Option<T>>`) |
| datetime column (`jiff::Timestamp`, `Option<time::Date>`, …) | miniextendr-api's `jiff` or `time` feature; none for `std::time::Duration` |
| `[T; N]`, or `width` / `expand` over an owned `Vec<T>` / `Box<[T]>` | `T`'s columns convert to R; the elements are moved, so `T` needs no `Clone` or `Copy` |
| the same over a borrowed `&[T; N]` / `&[T]` | also `T: Clone`: each element is cloned out of the borrow |
| flattened struct, nested enum | `#[derive(DataFrameRow)]`; no `Clone`: values are moved into their columns, and out of them when an enum is read back |
| `as_factor` | `UnitEnumFactor`, which `#[derive(DataFrameRow)]` on a unit-only enum and `#[derive(RFactor)]` both provide; no `Clone` or `Copy` |
| `as_list` | `IntoList` (see below) |
| `skip` | nothing |

The rest of what the derive generates exists only where the field types allow
it, so it never adds a requirement:

- The `{Row}DataFrame` companion is `Debug` / `Clone` when every column type
  is (for a `Vec<T>` column, when `T` is).
- A named-field struct companion without expansion iterates its rows
  (`companion.into_iter().collect::<Vec<_>>()`) when every `skip` field's type
  is `Default`: the skipped fields are rebuilt with `Default::default()`.
  The iterator is double-ended: use `companion.into_iter().rev()` to read rows
  in reverse, or mix `next()` and `next_back()` without buffering rows. It is
  fused and reports the exact remaining length from either end. For edited
  columns, use `ReadingDataFrameIterator::try_from(columns)?` (`Reading` is
  the row type, and the iterator name appends `Iterator` to the companion
  name). It returns `DataFrameError::UnequalLengths` for mismatched columns.
  The infallible `into_iter()` panics on that error before yielding any row,
  rather than silently stopping at the shortest column.
- For owned rows with `rayon`, `from_rows_par` / `into_dataframe_par` fill the columns in
  parallel when the row type is `Send` and so are the column values, a struct's
  placeholder-filled columns (scalar and `[T; N]` columns) are `Default`, and
  flattened struct and `as_list` values are `Clone` (they are copied out before
  the rows move to other threads). Otherwise the same call fills the columns
  sequentially.
- Borrowed rows (`&[Row]` / `&Vec<Row>`, see "Borrowed rows" above) convert
  when each flattened child supports borrowed conversion and every cloned
  cell implements `Clone`. A skipped field can still prevent sharing the
  whole row across threads. In that case the parallel call falls back to
  the sequential fill.

Derive or write `IntoList` for the row only if you also return one row to R as
a list, and then any impl works, derived or hand-written.

#### List-columns of struct or enum values

A field whose type is a plain struct or enum path (`Point`, `geom::Point`,
`Direction`) and carries `#[dataframe(as_list)]` becomes a list-column whose
cells are the values' `IntoList` lists. That type must implement `IntoList`,
and a missing impl is reported at the field's type:

- a struct: `#[derive(IntoList)]`, or a hand-written impl;
- a unit-only enum: its own `#[derive(DataFrameRow)]` also emits `IntoR`
  (a one-element factor) and `IntoList`;
- a payload enum: a hand-written `impl IntoList` (`#[derive(IntoList)]` takes
  structs only).

```rust
#[derive(Clone, IntoList)]
struct Point { x: f64, y: f64 }

#[derive(Clone, DataFrameRow)]
struct Row {
    id: i32,
    #[dataframe(as_list)]
    origin: Point, // df$origin is list(list(x = 1, y = 2), ...)
}
```

## Reading data frames back (`FromDataFrame`)

`Vec::<Row>::from_dataframe(&df)?` transposes columns back into rows:

```rust
let rows: Vec<Measurement> = Vec::<Measurement>::from_dataframe(&df)?;
for m in &rows {
    println!("time {} value {}", m.time, m.value);
}
```

The reader covers scalar fields, `as_factor` fields, fixed/auto expansion, nested struct flattening,
tagged enums (including flattened payload enums and `as_factor` unit enums),
and enum map columns. Shapes that intentionally discard reconstruction
information still return `DataFrameError::Conversion`: borrowed or `skip`
fields, `as_list` and other opaque non-scalar collection columns,
`#[dataframe(tag)]` structs, conflict-string enums, and tagless/skip-field
enums. See [The DataFrame interface](DATAFRAME_INTERFACE.md) for the exact
contract.

## Group-level iteration

Two rungs, cheapest first.

### Typed rows: `group_rows`

Once rows are extracted, grouping is plain Rust. `group_rows` makes the idiom
discoverable and gives NA-able keys a defined home (key on `Option<T>` —
`None` sorts first — or a custom enum):

```rust
let rows: Vec<Measurement> = Vec::<Measurement>::from_dataframe(&df)?;
let by_sensor: BTreeMap<String, Vec<Measurement>> =
    group_rows(rows, |m| m.sensor.clone());
```

The result is plain Rust data — no SEXP contact — so stepping over groups with
rayon is safe:

```rust
let summaries: Vec<(String, f64)> = by_sensor
    .into_iter()
    .par_bridge()                       // rayon: rows are Send, no SEXPs held
    .map(|(sensor, ms)| (sensor, ms.iter().map(|m| m.value).sum()))
    .collect();
```

### Untyped frames: `DataFrame::group_by`

For heterogeneous frames where extracting typed rows is wasteful,
`group_by(col)` computes group indices in one pass (main thread, no row
copies) and returns a `GroupedDataFrame`:

```rust
let grouped = df.group_by("site")?;

// (key, row-indices) — zero-copy
for (key, rows) in grouped.iter() { /* key: &GroupKey, rows: &[usize] */ }

// per-group sub-frames — root each one as you go (push protects it)
let mut out = NamedListBuilder::with_capacity(grouped.len());
for (key, sub) in grouped.frames() {
    out.push(key.label(), sub);
}
let named_list_of_frames = out; // rooted until IntoR hands it to R

// or: one typed extraction, then an index move-partition (rayon-safe after)
let by_group: Vec<(GroupKey, Vec<Measurement>)> = grouped.extract()?;
```

Supported key columns: **factor** (fast path — levels are the keys, level
order kept, empty levels included, like `split()`), **character** (byte-order
sort), **integer** (numeric sort), **logical** (`FALSE`, `TRUE`), and
**double**, `Date` and `POSIXct` included (numeric sort, `NaN` after every
number). List columns and bit64 `integer64` columns (int64 bits stored in a
double vector) are an error.

**Double keys use dplyr's equality** (vctrs'): `-0` and `0` are one key, every
`NaN` is one key, and `NaN` and `NA` form separate groups — the same groups, in
the same order, as `dplyr::group_by()`. A double key is a
`GroupKey::Real(RealKey)`: `value()` is the (normalised) number — days since
1970-01-01 for a `Date`, seconds since the epoch for a `POSIXct` — and the label
is R's `as.character()` of the key, called with the column's attributes. That is
the text `factor()` / `split()` use for level names: `"0.1"`, `"1e+05"` and
`"NaN"` for plain doubles, `"2024-01-02"` for a `Date`, and for a `POSIXct` the
time in the column's time zone (`"2024-01-02 10:30:00"`, or just the date at
midnight). Classed non-factor integers also use `GroupKey::Real`. R formats the
keys with their original integer storage and class, so integer-backed dates
have the same labels as double-backed dates. Every integer key is represented
exactly by `value()`. Equality ignores the label.

**NA keys form one group, ordered last.** This deliberately deviates from R's
`split()`, which silently drops NA-keyed rows. A factor's literal `NA` level
(as created by `addNA()`) and its missing codes share that group, in input
row order. An unused `NA` level still contributes an empty group.

For malformed factors, out-of-range codes are reported by row and unreadable
labels by level, both numbered from one. The same check applies to each
factor used in a composite key.

### Composite keys: `DataFrame::group_by_multi`

`group_by_multi(&["a", "b"])` groups on several columns at once, keying each
group by a `GroupKey::Tuple` of the per-column scalar keys (same supported types
and errors as `group_by`):

```rust
let grouped = df.group_by_multi(&["site", "day"])?;
for (key, sub) in grouped.frames() {
    out.push(key.label(), sub); // label(): "site.day", "." separator
}
```

Non-NA groups match `split(df, interaction(a, b, …, drop = TRUE))` — the first
column varies fastest (R `interaction()`'s default, `lex.order = FALSE`), each
column ordered as `group_by` would order it alone. For character keys the match
is exact for keys whose byte order coincides with the session's collation —
always true in the C locale; single-case ASCII in practice (`en_US.UTF-8`
collates `a A b B` where byte order gives `A B a b`). This is inherited from
`group_by`'s byte-order sort for character keys (see above). Labels join
element labels with `.` (interaction's default separator).

**NA extends the single-column convention.** `interaction()` maps any row with
an NA in *any* component to NA and `split()` drops it; `group_by_multi` instead
keeps such rows, forming one trailing group per distinct NA-containing tuple, in
first-encounter row order. An **empty** column slice is an error; a
**single-column** slice delegates to `group_by` and yields scalar keys (never
1-tuples), so downstream matches on `GroupKey` never have to special-case them.

### Honoring a dplyr `grouped_df`: `DataFrame::group_by_metadata`

`group_by` / `group_by_multi` **compute** grouping from your chosen columns.
When a `#[miniextendr]` function receives a frame that dplyr has **already**
grouped (a `grouped_df`), `group_by_metadata()` reads that existing grouping —
**respecting the caller's grouping instead of recomputing it**:

```rust
// df arrived as dplyr::group_by(data, site, day)
let grouped = df.group_by_metadata()?;
for (key, sub) in grouped.frames() {
    out.push(key.label(), sub); // one entry per dplyr group, in dplyr order
}
```

dplyr stores the grouping in `attr(df, "groups")`: a data frame whose leading
columns are the group-key columns (one row per group, in dplyr's order) and
whose trailing `.rows` list-column holds each group's **1-based** row indices.
`group_by_metadata` ingests that verbatim into the same `GroupedDataFrame` the
compute verbs return — single key column → scalar `GroupKey`, multiple → a
`.`-joined `GroupKey::Tuple` (same supported key types as `group_by`, double,
`Date` and `POSIXct` included). It preserves the `groups`-frame order exactly
(no re-sorting, no NA reordering), converts every `.rows` index from 1-based to
0-based, and **keeps** `.drop = FALSE` empty groups as groups with empty index
vectors (mirroring `group_by`'s retention of empty factor levels).

An ungrouped frame gives a `NotGroupedDataFrame` error. Use `group_by` or
`group_by_multi` to group it. For a `grouped_df` or `rowwise_df`, the `groups`
attribute must pass the same structural checks as `group_declaration` below
(`GroupsNotDataFrame`, `MissingGroupRows`, `BadGroupRows`). A missing source
column gives `NoSuchColumn`. A key column with the wrong length gives
`UnequalLengths`, and an unsupported key type gives `UnsupportedGroupColumn`.

`group_by_metadata` checks that every cached index is in range
(`GroupIndexOutOfRange`) and every row occurs exactly once (`GroupRowUncovered`,
`GroupRowDuplicated`). It also reads each grouping column of the source frame
in turn and compares each row's key with the key of its assigned group.
If base R's `[.data.frame` kept the old `groups` attribute after a reorder,
`GroupRowKeyMismatch` identifies the row, group and column that disagree.
Reordering rows within a group preserves membership and passes these checks.

Degenerate edge: a `groups` frame with **zero** key columns (e.g. a dplyr
`rowwise_df`, whose `groups` frame is just `.rows`) yields empty-`Tuple` keys
with empty labels — that shape is outside the documented `grouped_df` scope, so
don't pass rowwise frames here.

### Reading only the declaration: `DataFrame::group_declaration`

A function that groups the frame's current rows itself only needs the
declaration — the grouping variables and the `.drop` policy.
`group_declaration()` returns, as a `GroupDeclaration`, exactly what dplyr's
`group_vars()` and `group_by_drop_default()` report: `Ok(None)` when the frame
is not grouped, and an error when its grouping is corrupt, where `group_vars()`
errors too. It
reads no row index and partitions nothing, so the key-column types and stale
metadata never matter:

```rust
// df arrived as dplyr::group_by(data, site, day, .drop = FALSE)
if let Some(decl) = df.group_declaration()? {
    // decl.vars == ["site", "day"]; decl.drop == false
    let vars: Vec<&str> = decl.vars.iter().map(String::as_str).collect();
    let grouped = df.group_by_multi(&vars)?; // recomputed from the current rows
}
```

A frame is grouped when it inherits from `grouped_df` or `rowwise_df`, whatever
its attributes (`dplyr::is_grouped_df()` is `inherits(x, "grouped_df")`); a
plain `data.frame` with a stray `groups` attribute is not. A grouped frame's
`groups` attribute must pass the structural checks of dplyr's
`validate_grouped_df()`, which `group_vars()` runs on a `grouped_df`:

| `groups` attribute | `group_declaration()` |
|---|---|
| missing, not a data frame, or no columns | `GroupsNotDataFrame` |
| last column not called `.rows` | `MissingGroupRows` |
| `.rows` not a list of integer vectors (a list of doubles is not one) | `BadGroupRows` |
| `.rows` indices out of bounds for the frame | read as usual: row bounds are not checked |

A `rowwise_df` gets the same checks. There dplyr is looser: `group_vars()`
reads a `rowwise_df`'s `groups` attribute without validating it, and
`validate_rowwise_df()` adds row-shape checks (one `.rows` element per row)
that `group_declaration` skips, as it skips row bounds.

`drop` follows `group_by_drop_default()`: for a `grouped_df`, `true` unless the
`groups` frame's `.drop` attribute is exactly `FALSE`
(`identical(attr(groups, ".drop"), FALSE)` — a length-1 logical `FALSE` with
no attributes); always `true` for a `rowwise_df`, which has no
`group_by_drop_default()` method of its own. `group_by_multi` is
not a dplyr reimplementation: it orders groups like `split(interaction())` and
applies its own empty-group rule (a single factor key keeps its empty levels,
composite keys keep only observed tuples) whatever `drop` says. For dplyr's
exact groups, regroup in R and read them with `group_by_metadata`.

## Parallel fast paths (`feature = "rayon"`)

Explicit `_par` variants produce the **same** `DataFrame` / `Vec<Row>` as the sequential verbs — parallelism is an opt-in method, not a hidden threshold:

```rust
let df   = rows.into_dataframe_par()?;             // parallel fill by row
let rows = Vec::<Measurement>::from_dataframe_par(&df)?; // off-main-thread row assembly
```

Without the `rayon` feature, call `into_dataframe()` and `from_dataframe()`.

For borrowed rows the workers share a slice and write disjoint row indices
into preallocated columns. This requires `Row: Sync` and `Send` column cells.
A required struct cell filled by cloning also needs a `Default` placeholder.
Missing enum cells use `None`. Flattened children are shared by reference.
A row type missing a parallel bound still supports the same call through
the sequential borrowed fill. For example, an `Rc` in a skipped field makes
the row ineligible for sharing.

Workers can run Rust code such as a cell's `Clone` or `Display`, so keep
R calls out of those implementations. Only after the workers join does
the calling R thread flatten children, allocate R vectors and assemble
the frame. For small inputs or cheap cells the sequential path can be
faster. Measure both with representative rows.

```rust
#[miniextendr]
fn big_points() -> DataFrame {
    let points: Vec<Point> = (0..100_000)
        .map(|i| Point { x: i as f64, y: (i * 2) as f64 })
        .collect();
    points.into_dataframe_par().unwrap()  // explicit parallel fill
}
```

The `dataframe` benchmark's `borrowed` group compares both calls on the
same rows. The `formatted` case converts conflicting enum fields to text
on workers. In `mixed` and `events` the workers mostly copy numbers and
borrow strings, so even many rows can be cheaper to fill sequentially.

## Heterogeneous columns without a row type

When you are filling columns directly (not transposing a `Vec<Row>`), use `DataFrame::builder(nrow)`. `column::<T>` takes a native element type (`f64` / `i32` / `RLogical` / `u8` / `Rcomplex`) and a chunk-fill closure, whose chunk starts as `NA` (`0` for raw); `column_str` builds a character column from a per-row closure returning `Option<String>` (`None` → `NA_character_`). `build()` yields a rooted `DataFrame`:

```rust
let df = DataFrame::builder(nrow)
    .column::<f64>("x", |chunk, offset| {
        for (i, slot) in chunk.iter_mut().enumerate() {
            *slot = (offset + i) as f64;
        }
    })
    .column_str("label", |i| Some(format!("p{i}")))
    .build();
```

The builder is always available. With the `rayon` feature, column buffers are
filled in parallel over disjoint row ranges; without it, each column is filled
serially. Both paths assemble the same rooted `data.frame` on the R thread.

## serde rows

Types that derive `serde::Serialize` / `Deserialize` convert through the `SerdeRows<T>` newtype, which keeps the serde path from colliding with the derive's concrete `Vec<Row>` conversions:

```rust
use miniextendr_api::serde::SerdeRows;
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize)]
struct LogEntry {
    timestamp: f64,
    level: String,
    message: String,
}

#[miniextendr]
fn get_logs() -> DataFrame {
    let logs = vec![
        LogEntry { timestamp: 1.0, level: "INFO".into(), message: "started".into() },
        LogEntry { timestamp: 2.0, level: "ERROR".into(), message: "failed".into() },
    ];
    SerdeRows(logs).into_dataframe().unwrap()
}

// Reading back:
//   let logs = SerdeRows::<LogEntry>::from_dataframe(&df)?.into_inner();
```

For scalar fields, serde infers each column type from the values the rows serialize.

| Rust type | R column |
|-----------|----------|
| `bool` | logical |
| `i8` / `i16` / `i32` | integer |
| `i64` / `u64` / `f32` / `f64` | numeric |
| `String` / `&str` | character |
| `Option<T>` | `NA` in the observed scalar type. All-`None` values produce a logical column |

For a row with an `id: i32` and a `note: Option<String>`, the R result depends on how the schema is chosen.

| Input | `#[derive(DataFrameRow)]` | serde `vec_to_dataframe` |
| --- | --- | --- |
| Two rows with `note = None` | `note` is `c(NA_character_, NA_character_)` | `note` is `c(NA, NA)` |
| Empty input | `id` is `integer(0)` and `note` is `character(0)` | Zero rows and zero columns |

Use the derive when consumers need the declared columns even for empty or all-missing data. It generates a typed companion and a reader for converting the frame back to rows. Its `IntoDataFrame` implementation accepts owned rows and borrowed slices or vectors. To reuse an existing `Serialize` implementation, pass a slice to `vec_to_dataframe(&rows)` with the `serde` feature enabled. For nested and omitted fields, see [columnar serde assembly](SERDE_R.md).

## Missing data

Use `Option<T>` for nullable **scalar** fields. `None` becomes the typed `NA`
in R (`NA_real_`, `NA_integer_`, `NA_character_`, `NA`), and `NA` reads back
as `None`; the column type is unchanged, so an all-`None` column is still a
double / character / logical / integer vector:

```rust
#[derive(Clone, DataFrameRow)]
struct Record {
    id: i32,
    value: Option<f64>,  // NA in R when None
}
```

Accepted payloads: `bool`, `f32`, `f64`, `i8`..`i128`, `u16`..`u128`, `isize`,
`usize`, `String` (the reader covers the same set as bare scalars: `u64`,
`isize`, `usize` are write-only; `i128` and `u128` are character columns), and the datetime types spelled by crate path
(see [Datetime columns](#datetime-columns)). Struct fields also accept
[optional nested rows](#optional-nested-rows). For other wrappers see
[Rejected wrapper types](#rejected-wrapper-types). In enum row types the
variant fields are already optional across variants, so write the bare
field type there.

`u8` has no `NA`: R stores it in a raw vector. A column that would need an
`NA` cell can't hold `u8`, and the derive rejects it at the field, suggesting
`u16` or `i32`. That covers `Option<u8>`, raw columns inside an optional
nested row, any `u8` in an enum variant (scalar,
fixed array, `width` or `expand`), and `width` / `expand` over a `u8` slice
in a struct, all of which pad with `NA`. Struct fields of type `u8`,
`[u8; N]` and `Vec<u8>` still work, and so does a plain `Vec<u8>` variant
field, which stays a list-column of raw vectors.

## `DataFrameError`

A single error type covers every failure mode of both verbs:

| Variant | Meaning |
|---------|---------|
| `NotList(actual)` | The SEXP is not a VECSXP; carries the SEXPTYPE it was. |
| `NotDataFrame` | The object does not inherit from `data.frame`. |
| `NoNames` | The list has no `names` attribute (columns must be named). |
| `BadRowNames(msg)` | Could not extract `nrow` from the `row.names` attribute. |
| `UnequalLengths { expected, columns }` | Every mismatched column and its actual length, compared to the first column. |
| `UnnamedColumns` | A row could not be turned into named columns. |
| `NoSuchColumn(name)` | `group_by` referenced a column name that does not exist. |
| `EmptyGroupColumns` | `group_by_multi` was called with an empty column slice. |
| `UnsupportedGroupColumn { column, type_of }` | A key column has no grouping semantics (list-column, `integer64`, …). |
| `NotGroupedDataFrame` | `group_by_metadata` on a frame that does not inherit from `grouped_df` or `rowwise_df`. |
| `GroupsNotDataFrame` | A `grouped_df` / `rowwise_df` whose `groups` attribute is missing or is not a data frame with at least one column. |
| `MissingGroupRows` | The last column of the `groups` frame is not called `.rows`. |
| `BadGroupRows { group, type_of }` | The `.rows` column is not a list (`group: None`), or one of its elements is not an integer vector (`group: Some(g)`; doubles are rejected, as in dplyr). |
| `GroupIndexOutOfRange { group, value, nrow }` | A `.rows` index is `< 1` or `> nrow`: the grouping metadata is stale. |
| `GroupRowUncovered { row, nrow }` | No group's `.rows` holds a row of the frame: the grouping metadata is stale. |
| `GroupRowDuplicated { row, first_group, second_group }` | Two `.rows` entries hold the same row: the grouping metadata is stale. |
| `GroupRowKeyMismatch { row, group, column }` | The row’s current value in a grouping column differs from the cached key for its assigned group. |
| `Conversion(msg)` | A serde or other conversion failure, carried as a message (also covers "this shape has no reader"). |

It implements `std::error::Error` and `From<RSerdeError>`, so `?` works in functions that mix serde and data-frame conversions.

As a `#[miniextendr]` argument, `NotList` and `NotDataFrame` become `SexpError::Class` and are worded `'df' must be a data frame: got list`; the other variants keep their own message.

## Migration from the legacy surface

The redundant public types below were **removed** (#781) — there is no backwards-compat shim. If you have older code, map it to the façade:

| Was | Now |
|---|---|
| `DataFrameView`, `convert::DataFrame<T>` | rooted `DataFrame` |
| `DataFrame::from_rows(rows)` (typed row buffer) | `rows.into_dataframe()?` |
| `ToDataFrame<Companion>` wrapper + `value.to_data_frame()` | `rows.into_dataframe()?` |
| `convert::SerializeDataFrame<T>` / `AsSerializeRow<T>` / `from_serialize()` | `serde::SerdeRows(rows).into_dataframe()?` |
| `impl IntoDataFrame for X { fn into_data_frame(self) -> List }` | derive `DataFrameRow`, or build a `DataFrame` via `DataFrame::builder(n)` |
| `Row::try_from_dataframe(sexp)` (bare `String` error) | `let df = DataFrame::from_sexp(sexp)?; Vec::<Row>::from_dataframe(&df)?` (`DataFrameError`) |
| `RDataFrameBuilder::new(n)` | `DataFrame::builder(n)` |
| four conversion error types | one `DataFrameError` |

The companion type that `#[derive(DataFrameRow)]` generates (`{Name}DataFrame`,
with `From<Vec<Row>>`, `IntoIterator` and, with `rayon`,
`ColumnarFrame::from_rows_par`) still exists as the engine the façade verbs
delegate to. It takes the row type's visibility, so a private row struct gets a private companion. The
serde columnar path (`serde::vec_to_dataframe` and friends) produces the same
`DataFrame` handle — there is no separate `ColumnarDataFrame` type; the
naming convergence was completed in #783.

If you edit a companion's public vectors before conversion, keep their outer
lengths equal. The first stored column (the tag for a tagged enum) sets the row
count. `into_dataframe()` and `try_into_sexp()` return
`DataFrameError::UnequalLengths` with every mismatched column and its actual
length. This includes nested fields and `expand` fields, even if they produce
no R columns. Individual rows of an `expand` field can still have different
widths.

For paired map columns, keep the same number of keys and values in each row
and do not repeat a key within a row. After the outer lengths agree, both
conversions check all map fields before building the R frame. They report the
same field names and one-based row numbers as the reader. A tagged enum only
checks maps belonging to that row's variant. Store an empty map as two empty
vectors, not as absent cells. Without a tag, two absent cells are allowed,
but a single absent cell is an error.

## Feature flags

- **Base functionality**: no features required.
- **`serde`**: enables `AsSerialize<T>` (any `Serialize` value to R data), the `SerdeRows<T>` wrapper, and `#[derive(Serialize, DataFrameRow)]`.
- **`rayon`**: enables the `_par` verbs and parallelizes `DataFrame::builder`;
  the builder itself remains available without this feature.

## Examples

See [rpkg/src/rust/dataframe_examples.rs](../rpkg/src/rust/dataframe_examples.rs) for complete working examples.
