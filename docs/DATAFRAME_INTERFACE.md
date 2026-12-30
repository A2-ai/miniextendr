# The DataFrame interface

`DataFrame` is a rooted handle for both input and output. Its two
conversion traits mirror the scalar/vector surface (`IntoR` / `TryFromSexp`):

| Trait | Method | Direction | Analogue |
|---|---|---|---|
| `IntoDataFrame` | `rows.into_dataframe()? -> DataFrame` | Rust → R | `IntoR` |
| `FromDataFrame` | `Vec::<Row>::from_dataframe(&df)? -> Vec<Row>` | R → Rust | `TryFromSexp` |

Both verbs live **on the data** (`Vec<Row>` / `&DataFrame`), not on a companion
type. Errors are a single [`DataFrameError`]. There is one NA contract: missing
cells round-trip as `Option<T>` fields.

## One rooted handle

A frame keeps its R object alive across allocations. Cloning the handle
shares its root. Reads borrow the frame, and edits return rooted results
without modifying the input. Returning the input through `IntoR` passes
back the original object without extracting rows. Convert to rows only
when you need owned Rust data, as here:

<!-- docs-examples-check -->
```rust
use miniextendr_api::dataframe::{DataFrame, FromDataFrame, IntoDataFrame};
use miniextendr_api::{DataFrameRow, miniextendr};

#[derive(Clone, DataFrameRow)]
pub struct Point { pub x: f64, pub y: f64, pub label: String }

// Rust → R: build a data.frame from a row vector.
#[miniextendr]
fn make_points(df: DataFrame) -> DataFrame {
    let rows: Vec<Point> = Vec::<Point>::from_dataframe(&df).unwrap();   // R → Rust
    rows.into_dataframe().unwrap()                                       // Rust → R
}
```

## Typed columns without decoding rows

Use `#[miniextendr(dataframe(columns))]` for a known set of columns. Unlike a `Vec<Row>`, this
projection can read one element of a lazy column without decoding the rest.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{SexpError, miniextendr, RVector};

#[miniextendr(dataframe(columns))]
pub struct Measurements {
    pub id: RVector<i32>,
    pub value: RVector<Option<f64>>,
    pub group: RVector<String>,
    pub flag: Option<RVector<Option<bool>>>,
}

#[miniextendr]
fn total(data: Measurements) -> Result<f64, SexpError> {
    data.value.try_fold(0.0, |sum, x| Ok(sum + x.unwrap_or_default()))
}

#[miniextendr]
fn project(data: Measurements) -> Measurements { data }
```

`value` is a required `RVector<Option<f64>>`. The outer `Option` on `flag` makes the
column itself optional; when present it can also contain missing cells.
`Measurements::try_from(&frame)?` checks the schema and roots each selected
column independently. Reading a field still uses the normal `RVector` cell
rules. The projection checks the first occurrence of each declared column and
reports duplicate names together with missing, mistyped or ragged columns.
Undeclared columns are ignored by default. `#[miniextendr(dataframe(columns, exact))]`
also reports undeclared columns in input order and the positions of names that
cannot be decoded as text.
Use `#[dataframe(rename = "dose.mg")]` on a field to read and return the same
R column name. Other field options apply only to row mode.

`Measurements::from_dataframe(&frame)?` uses the same checks as `try_from`.
Handwritten projections get `FromDataFrame` too: implement
`TryFrom<&DataFrame, Error = DataFrameError>` for the projection, not both
traits. A parallel read uses the same conversion for projections.

`nrow()` counts rows and `ncol()` counts present columns. Validation, `nrow()`
and writing all use R's `NROW` for each column. A 2 by 3 matrix is a two-row
column; the `RVector` still has six cells in R's column-major order, and writing
the projection preserves the dimensions. If every field is
optional, the macro adds a private row count so a projection with no columns
can still represent a nonempty frame. Put `#[derive(Default)]` below the
attribute to construct an empty projection in Rust and then set its fields.

Returning the struct or calling `data.into_dataframe()?` reuses the present
columns in declaration order. It builds a plain data frame with automatic row
names, not a copy of the input's class, custom row names or extra columns.
Use `DataFrame` when you need to keep those.

## Parallel fast paths (`feature = "rayon"`)

Explicit `_par` variants produce the **same** rooted `DataFrame` /
`Vec<Row>` as the sequential verbs — parallelism is an opt-in method, not a
hidden threshold:

```rust
let df   = rows.into_dataframe_par()?;          // #777 flattened (column,row-range) fill
let rows = Vec::<Point>::from_dataframe_par(&df)?; // #765 off-main-thread row assembly
```

The parallel reader converts and validates columns on R's main thread.
Workers then assemble the rows in input order. For a struct they move strings,
list cells, fixed arrays, `width` fields and runtime-width `expand` fields of
strings into the row. Maps, other `expand` fields and the fields of a tagged
enum are copied from shared columns by row index.
Rows containing nested structs or factors use the sequential reader so those
fields need not be `Send`.

Dropping `_par` (building without the `rayon` feature) degrades cleanly to the
sequential call — the verb name is stable across feature sets.

## Builder for heterogeneous columns

When you are filling columns directly (not transposing a `Vec<Row>`), use the
builder, which yields a rooted `DataFrame`:

```rust
let df = DataFrame::builder(nrow)
    .column::<f64>("x", |chunk, off| { /* fill */ })
    .column_str("label", |i| Some(format!("p{i}")))
    .build();
```

The builder exists without optional features and fills each column serially.
Enabling `rayon` changes the fill pass to parallel disjoint chunks without
changing the API or result type.

## How `#[derive(DataFrameRow)]` wires this up

The orphan rule forbids the derive from writing `impl IntoDataFrame for Vec<Row>`
in your crate (`IntoDataFrame` and `Vec` are both foreign there). Instead the
derive implements the trait `DataFrameRow` on your local `Row` type, and
`miniextendr_api` carries the blanket
`impl<T: DataFrameRow> IntoDataFrame for Vec<T>`. You still call the public
verbs. The trait's associated type `Companion` is the generated column struct
(`RowDataFrame`, or the name given with `#[dataframe(name = "...")]`), which
`From<Vec<Row>>` builds.

`FromDataFrame` is emitted for every **struct** row shape: simple scalar fields,
`as_factor` fields (the factor's levels are checked, and `NA` is an error),
column expansion (`[T; N]`, `Vec<T>` + `width`, `Vec<T>`/`Box<[T]>` + `expand`),
struct-flatten (nested `DataFrameRow` fields, including several levels of nesting),
map fields (`HashMap`/`BTreeMap`, a named-list column for string keys or paired
`<field>_keys` and `<field>_values` list-columns for other keys),
and opaque list-columns (un-annotated `Vec<scalar>` / `Box<[scalar]>` fields stored
as VECSXP list-columns — each row's element is deserialized via `Vec<elem>:
TryFromSexp` and `.into()`-converted to the field container type). Each reader is the
exact inverse of its writer — it regroups the suffixed expansion columns, reads each
`<field>_`-prefixed sub-frame back through the nested type's own reader, and
deserializes opaque list-column elements per row.

`FromDataFrame` is also emitted for **tagged enum** row shapes (enums with
`#[dataframe(tag = "...")]`): scalar `Single` fields (any variant mix of payload +
unit variants), column-expansion fields (`[T; N]` fixed-array and `Vec<T>` + `width`
in variants), struct-flatten variant fields (inner `DataFrameRow` structs), nested
payload-bearing enum flatten (inner enum that itself has a reader), `as_factor`
unit-only nested enums, and **map-column fields** (`HashMap`/`BTreeMap` with bare-scalar
keys and values — the `<field>_keys` / `<field>_values` list-columns are zipped back
into the map per row). Before reading payloads, both sequential and parallel readers
check the tag column against the enum's variant names. Unknown names and missing
(`NA`) tags are reported together with one-based row numbers. For example, two
occurrences of `Bogus` produce `unknown variant tag "Bogus" (rows 1, 3)`. Edited
enum companions also reject unknown tags before building R columns.

Struct-flatten/nested-enum paths densify the
sub-frame (keeping only present rows) before recursing into the inner reader. `BTreeMap`
round-trips byte-for-byte (sorted key order); `HashMap` preserves the key→value
associations but not the (non-deterministic) column order.

Fixed fields and `expand` fields in one row schema share a scan of the frame's
names. The first `expand` field finishes the scan, including names needed by
later fields. Each expansion uses its own numeric suffix order, starting at `_1`
and stopping at its first gap. For example, `x_1`, `x_3`, `y_2`, `y_1` yield
one value for `x` and two for `y`. Duplicate names use their first occurrence.

For paired map columns, each row that supplies the field must have as many keys as
values, and the keys must be unique within that row. Both readers report mismatched
counts and duplicate keys together, with the field names and one-based row numbers.
The same key can appear in different rows. Rows of enum variants without that field
are ignored.

A few shapes still have no reader and return a clear `DataFrameError` from
`from_dataframe` (rather than failing to compile): borrowed fields (`&[T]` /
`&str` — owned R data can't produce a borrow), `#[dataframe(skip)]` fields (the
column was never written), `#[dataframe(as_list)]` and opaque non-scalar collection
columns (`HashSet`, `Vec<Option<T>>` list-columns), `#[dataframe(tag)]`
structs, `#[dataframe(conflicts = "string")]` enums, and tagless or `skip`-field
enums.

Ragged `width`/`expand` columns round-trip losslessly because the writer only
ever pads *trailing* slots with `NA`: the reader flattens the present values back
into the `Vec`, and re-writing pads the same trailing slots again.

## serde rows

Types that derive `serde::Serialize` / `Deserialize` convert through the
`SerdeRows<T>` newtype (so the serde path never collides with the derive's
concrete `Vec<Row>` conversions):

```rust
let df   = SerdeRows(rows).into_dataframe()?;
let rows = SerdeRows::<Row>::from_dataframe(&df)?.into_inner();
```

## Migration from the legacy surface

| Was | Now |
|---|---|
| `DataFrameView`, `convert::DataFrame<T>` (duplicate historical types) | rooted `DataFrame` |
| `ToDataFrame<Companion>` return wrapper + `value.to_data_frame()` | `rows.into_dataframe()?` |
| `convert::SerializeDataFrame<T>` / `AsSerializeRow<T>` | `serde::SerdeRows(rows).into_dataframe()?` |
| `Row::try_from_dataframe(sexp)` (bare `String` error) | `Vec::<Row>::from_dataframe(&df)?` (`DataFrameError`) |
| `RDataFrameBuilder::new(n)` | `DataFrame::builder(n)` |
| four conversion error types | one `DataFrameError` |

The redundant public types above have been **removed** (#781) — there is no
backwards-compat shim. For a raw `SEXP`, validate it once with
`let df = DataFrame::from_sexp(sexp)?;`. Both `Vec::<Row>::from_dataframe(&df)?`
and, with `rayon`, `Vec::<Row>::from_dataframe_par(&df)?` borrow that rooted frame.

The derive now implements a single `DataFrameRow::rows_from_dataframe(df, mode)`
hook instead of separate sequential and parallel hooks. If you called those
hooks directly, use the `Vec::<Row>` calls above. For a manual implementation,
`miniextendr_api::dataframe::RowRead` selects `Sequential` or, with `rayon`,
`Parallel`. Decode and validate the columns on the R thread in either mode.
Only assembly of the Rust rows may run on workers.

The serde columnar assembler has been aligned with the façade (#783): there is
no separate columnar frame type, and all serde column helpers return
`DataFrame`. The streaming serde-row builder is `SerdeRowBuilder` (paired
with `SerdeRows`). Two builders remain distinct from
`DataFrame::builder`: `SerdeRowBuilder<T>` (serde feature) for incremental serde rows
assembled into one rooted frame, and `NamedListBuilder` (core, in
`list` and re-exported at the crate root) for a rooted named list of mixed
values, including frames from `group_by(...).frames()`. The latter implements
`IntoR` for a list return, `into_list()` for a rooted `BuiltList` to class or
pass to R first, and `into_data_frame()` for mixed columns with equal-length
validation. No finish hands back an unrooted `List` view.
