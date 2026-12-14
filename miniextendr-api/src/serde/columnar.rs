//! Columnar serializer for converting `Vec<T>` directly to R data.frames.
//!
//! Instead of serializing each struct as a named list (row-oriented), this
//! module transposes the data into column-oriented R vectors — one atomic
//! vector per field. This is more memory-efficient and produces native R
//! data.frames directly.
//!
//! Nested structs are recursively flattened into prefixed columns
//! (e.g., `metadata_size`). `#[serde(flatten)]` and `#[serde(skip_serializing_if)]`
//! are handled correctly.

use crate::NamedListBuilder;
use std::collections::HashMap;

use super::error::RSerdeError;
use crate::altrep_traits::NA_REAL;
use crate::dataframe::{BuiltDataFrame, DataFrameShape, SplitResults};
use crate::{Preserved, SEXP, SEXPTYPE, SexpExt};
use serde::ser::{self, Serialize};

/// Generate serde `Serializer` error stubs for methods that should reject non-struct input.
/// Accepts `struct`/`map` to allow, and an error message for the rest.
macro_rules! reject_non_struct {
    ($msg:expr, allow_some_none) => {
        fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), RSerdeError> {
            value.serialize(self)
        }
        fn serialize_none(self) -> Result<(), RSerdeError> {
            Err(RSerdeError::Message(concat!($msg, " (got None)").into()))
        }
        reject_non_struct!(@primitives $msg);
    };
    ($msg:expr) => {
        fn serialize_some<T: ?Sized + Serialize>(self, _: &T) -> Result<(), RSerdeError> {
            Err(RSerdeError::Message($msg.into()))
        }
        fn serialize_none(self) -> Result<(), RSerdeError> {
            Err(RSerdeError::Message($msg.into()))
        }
        reject_non_struct!(@primitives $msg);
    };
    (@primitives $msg:expr) => {
        fn serialize_bool(self, _: bool) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_i8(self, _: i8) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_i16(self, _: i16) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_i32(self, _: i32) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_i64(self, _: i64) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_u8(self, _: u8) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_u16(self, _: u16) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_u32(self, _: u32) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_u64(self, _: u64) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_f32(self, _: f32) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_f64(self, _: f64) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_char(self, _: char) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_str(self, _: &str) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_bytes(self, _: &[u8]) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_unit(self) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_unit_struct(self, _: &'static str) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_unit_variant(self, _: &'static str, _: u32, _: &'static str) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_newtype_struct<T: ?Sized + Serialize>(self, _: &'static str, _: &T) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_newtype_variant<T: ?Sized + Serialize>(self, _: &'static str, _: u32, _: &'static str, _: &T) -> Result<(), RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_tuple_struct(self, _: &'static str, _: usize) -> Result<Self::SerializeTupleStruct, RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_tuple_variant(self, _: &'static str, _: u32, _: &'static str, _: usize) -> Result<Self::SerializeTupleVariant, RSerdeError> { Err(RSerdeError::Message($msg.into())) }
        fn serialize_struct_variant(self, _: &'static str, _: u32, _: &'static str, _: usize) -> Result<Self::SerializeStructVariant, RSerdeError> { Err(RSerdeError::Message($msg.into())) }
    };
}

/// Convert a slice of serializable structs to an R
/// [`DataFrame`](crate::dataframe::DataFrame) in columnar layout.
///
/// Each field of `T` becomes a column (R atomic vector). Nested structs are
/// recursively flattened into prefixed columns (`parent_child` naming).
///
/// This is the serde column path's `Rust → R` entry point. It produces the same
/// rooted [`BuiltDataFrame`] the rest of the
/// unified interface uses (the same type returned by
/// [`IntoDataFrame`](crate::dataframe::IntoDataFrame)), so the result supports
/// post-assembly editing — every link of the chain is GC-rooted (#1247):
///
/// ```ignore
/// vec_to_dataframe(&rows)?
///     .rename("hashes_blake3", "hash")
///     .with_column("status", status_sexp)
///     .drop("internal_id")
/// ```
///
/// # Supported Field Types
///
/// | Rust Type | R Column Type |
/// |-----------|---------------|
/// | `bool` | `logical` |
/// | `i8/i16/i32` | `integer`, or `numeric` if any value is `i32::MIN` |
/// | `i64/u64/f32/f64` | `numeric` |
/// | `String/&str` | `character` |
/// | `Option<T>` | Same type with NA for `None` |
/// | `Option<T>` (every row `None`) | `logical` NA column — R coerces to the surrounding type on first use (`c(NA, 1L)` → integer, `c(NA, "x")` → character) |
/// | Nested struct | Recursively flattened with `parent_child` naming |
/// | Other | Falls back to per-element list column |
///
/// The columns are the union of every row's fields, at every depth: a field
/// that only some rows carry (an untagged enum variant's, one skipped with
/// `skip_serializing_if`, or one inside an `Option<Struct>` that is `None` in
/// some rows) gets a column that is NA on the other rows. Columns appear in
/// first-appearance order, and a nested struct's columns stay together, so a
/// nested field first seen in a later row joins its parent's block. Map keys
/// that supply column names must serialize as strings.
pub fn vec_to_dataframe<T: Serialize>(rows: &[T]) -> Result<BuiltDataFrame, RSerdeError> {
    if rows.is_empty() {
        // SAFETY: `empty_dataframe` returns a well-formed 0-row data.frame SEXP.
        return Ok(unsafe { BuiltDataFrame::adopt_sexp(empty_dataframe()) });
    }

    // Phase 1: Discover schema from ALL rows (union of fields across enum variants)
    let mut acc = SchemaAccumulator::new(SchemaMode::Union);
    for row in rows {
        acc.feed(row)?;
    }
    let schema = acc.finalize()?;
    let ncol = schema.fields.len();
    let nrow = rows.len();

    if ncol == 0 {
        return Err(RSerdeError::Message(
            "vec_to_dataframe: type has no fields".into(),
        ));
    }

    // Phase 2: Allocate column buffers
    let mut columns: Vec<ColumnBuffer> = schema
        .fields
        .iter()
        .map(|f| ColumnBuffer::new(f.col_type, nrow))
        .collect();

    // Roots every SEXP that lands in a `ColumnBuffer::Generic` (via
    // `RSerializer::serialize`) for the duration of this call. Without
    // this, the unprotected SEXPs in the generic-list buffer can be
    // GC'd before `assemble_dataframe` reads them — surfaced under
    // `gctorture(TRUE)` and on glibc-strict R runtimes. A pool, not the
    // protect stack: a list column holds one SEXP per row, and a frame may
    // have more rows than the stack has entries. Created with the first
    // Generic cell, so a frame without list columns allocates none.
    let mut roots: Option<crate::ProtectPool> = None;

    // Phase 3: Fill columns from all rows
    let mut filled = vec![false; ncol];
    for row in rows {
        let filler = ColumnFiller {
            columns: &mut columns,
            field_map: &schema.field_map,
            filled: &mut filled,
            col_start: 0,
            col_count: ncol,
            is_top_level: true,
            pending_key: None,
            roots: &mut roots,
            row_roots: None,
            strict: false,
        };
        row.serialize(filler)?;
    }

    // Phase 4: Assemble data.frame. `roots` keeps the `ColumnBuffer::Generic`
    // cells rooted while `set_vector_elt` copies them into the parent VECSXP,
    // and drops only after `adopt_sexp` has rooted the frame.
    // SAFETY: R main thread; every column buffer has `nrow` elements.
    let built =
        unsafe { BuiltDataFrame::adopt_sexp(assemble_dataframe(&schema.fields, &columns, nrow)) };
    drop(roots);
    Ok(built)
}

// region: Streaming serialize (iter_to_dataframe + SerdeRowBuilder)

/// Stream rows from an iterator into a columnar data.frame.
///
/// Schema is taken from the **first row**; subsequent rows must match that
/// schema. If a later row introduces a field not seen in the first row,
/// returns [`RSerdeError::Message`]. Fields present in the first row but
/// missing from a later row are NA-padded.
///
/// `nrow_hint` lets callers pre-size column buffers; `None` is fine — buffers
/// grow exponentially via `Vec::push`.
///
/// # When to use this vs [`vec_to_dataframe`]
///
/// Use [`vec_to_dataframe`] when you already have a `&[T]` in memory. Use
/// `iter_to_dataframe` when the rows arrive incrementally (a file iterator,
/// a DB cursor, a generator) — materialising into a `Vec` first would defeat
/// the purpose.
///
/// # Errors
///
/// - A row fails to serialize.
/// - A row introduces a field not present in the first row's schema.
/// - Column assembly fails.
///
/// # Example
///
/// ```rust,ignore
/// #[derive(serde::Serialize)]
/// struct Row { id: i32, name: String }
///
/// let rows = (0..10).map(|i| Row { id: i, name: format!("item_{i}") });
/// let df = iter_to_dataframe(rows, Some(10))?;
/// ```
pub fn iter_to_dataframe<T, I>(
    iter: I,
    nrow_hint: Option<usize>,
) -> Result<BuiltDataFrame, RSerdeError>
where
    T: Serialize,
    I: IntoIterator<Item = T>,
{
    let mut builder = SerdeRowBuilder::<T>::new(nrow_hint);
    for row in iter {
        builder.push(row)?;
    }
    Ok(builder.finish())
}

/// Parallel counterpart to [`iter_to_dataframe`]: fan row→column serialisation
/// out across rayon for CPU-bound row work.
///
/// # Strategy: per-thread scratch + merge
///
/// 1. **Materialise + discover** (main thread). The iterator is collected into
///    a `Vec<T>` and the schema is discovered from the **first row** — the same
///    homogeneous-schema contract as [`iter_to_dataframe`]. The collection is
///    necessary: rayon needs an indexed source to split into ordered chunks,
///    and the schema must be shared by every worker.
/// 2. **Fan out** (worker threads, zero R API). Rows are split into contiguous
///    chunks; each worker fills a *local* `Vec<ColumnBuffer>` against the shared
///    schema using pure-Rust serde extraction — no SEXP allocation, no
///    `ProtectScope`, no R main-thread contact. This mirrors the invariant of
///    the row-oriented serde paths: the parallel region touches only Rust data.
/// 3. **Merge in row order** (main thread). Chunk results come back ordered
///    (rayon's [`collect`](rayon::iter::ParallelIterator::collect) on an `IndexedParallelIterator` preserves index order), so
///    concatenating each chunk's column buffers reproduces the original row
///    order exactly. The merged buffers are assembled into a [`DataFrame`](crate::dataframe::DataFrame).
///
/// # Schema scope (homogeneous only)
///
/// Like [`iter_to_dataframe`], the schema is fixed from the first row. Two
/// shapes are **rejected** here because they need the R main thread or a
/// reconciliation step that defeats the per-thread-merge model:
///
/// - **Generic (list) columns** — a column whose values serialise to arbitrary
///   SEXPs (the `Generic` fallback) must allocate on the R main thread. Such a
///   schema returns an error pointing back to [`iter_to_dataframe`].
/// - **Growing / heterogeneous schema** — rows that introduce new fields under
///   parallelism would produce divergent per-thread schemas needing a union
///   merge. Out of scope for this homogeneous variant; use
///   [`par_iter_to_dataframe_growing`] (union-schema, still parallel) or
///   [`SerdeRowBuilder::grow_schema`] sequentially.
///
/// # Equivalence
///
/// For any input whose schema is fully atomic (no `Generic` column), the result
/// is identical column-for-column and row-for-row to
/// `iter_to_dataframe(rows, nrow_hint)`.
///
/// # Errors
///
/// - A row fails to serialize.
/// - A row introduces a field not present in the first row's schema.
/// - The discovered schema contains a `Generic` (list) column.
/// - Column assembly fails.
///
/// # Example
///
/// ```rust,ignore
/// use rayon::prelude::*;
///
/// #[derive(serde::Serialize)]
/// struct Row { id: i32, name: String }
///
/// let rows: Vec<Row> = (0..10_000)
///     .map(|i| Row { id: i, name: format!("item_{i}") })
///     .collect();
/// let df = par_iter_to_dataframe(rows, Some(10_000))?;
/// ```
#[cfg(feature = "rayon")]
pub fn par_iter_to_dataframe<T, I>(
    iter: I,
    nrow_hint: Option<usize>,
) -> Result<BuiltDataFrame, RSerdeError>
where
    // `Sync` (not just `Send`): rows are borrowed across rayon workers via
    // `par_chunks`, so `&T: Send`, i.e. `T: Sync`.
    T: Serialize + Send + Sync,
    I: IntoIterator<Item = T>,
{
    crate::optionals::parallel::ensure_pool();

    // 1. Materialise. rayon needs an indexed source for ordered chunking.
    let rows: Vec<T> = iter.into_iter().collect();
    let Some((schema, merged, nrow)) = par_build_columns(&rows, nrow_hint)? else {
        // Empty input: well-formed 0-row data.frame.
        // SAFETY: `empty_dataframe` returns a well-formed 0-row data.frame SEXP.
        return Ok(unsafe { BuiltDataFrame::adopt_sexp(empty_dataframe()) });
    };

    // Assembly allocates SEXPs and must run on the R main thread. The merged
    // buffers are pure Rust at this point (no Generic cells are held —
    // rejected by `par_build_columns`); `assemble_dataframe` guards its own
    // allocations.
    // SAFETY: caller invokes this on the R main thread; column lengths all
    // equal `nrow` (each row contributed exactly one element per column).
    Ok(unsafe { BuiltDataFrame::adopt_sexp(assemble_dataframe(&schema.fields, &merged, nrow)) })
}

/// Parallel, growing-schema counterpart to [`par_iter_to_dataframe`]: the
/// rayon-backed analogue of [`vec_to_dataframe`]'s union-schema path (#936).
///
/// Where [`par_iter_to_dataframe`] fixes the schema from the first row and
/// rejects rows that introduce new fields, this variant computes the **union**
/// of fields across *all* rows — rows may freely introduce fields the others
/// lack (heterogeneous structs via untagged enums, maps with divergent keys).
/// Fields a row doesn't carry are NA-padded, exactly like
/// [`vec_to_dataframe`].
///
/// # How it stays parallel
///
/// Divergent per-thread schemas are the hard part of a growing schema under
/// fan-out: one worker may discover field `x` while another discovers `y`,
/// and neither sees the other's columns. Instead of reconciling per-thread
/// column sets after the fact (re-indexing + NA back-fill per chunk), the
/// build separates discovery from fill:
///
/// 1. **Parallel union discovery.** Each worker probes its chunk's rows into a
///    local `SchemaAccumulator` (pure Rust, no R contact).
/// 2. **Global resolution** (main thread, cheap). The per-chunk accumulators
///    are merged in chunk (= row) order through the same lattice as
///    [`vec_to_dataframe`] — so cross-chunk type clashes behave identically to
///    the sequential union path: first-seen wins, a typed probe beats a
///    None-only (`Generic`) probe regardless of which chunk saw it, and nested
///    structs union key by key at any depth.
/// 3. **Parallel fill against the shared union schema.** Identical to the
///    homogeneous fan-out: every worker fills a local column set with one slot
///    per union field, NA-padding fields its rows lack. The ordered merge then
///    needs no reconciliation at all.
///
/// # Schema scope
///
/// **Generic (list) columns are rejected**, same as [`par_iter_to_dataframe`]:
/// per-cell SEXP allocation needs the R main thread. This includes the
/// all-`None` case — a field that is `None` in *every* row resolves to
/// `Generic` (nothing typed it) and is rejected here, where
/// [`vec_to_dataframe`] would downgrade it to a logical-NA column at assembly.
/// Fall back to [`vec_to_dataframe`] for such schemas.
///
/// # Equivalence
///
/// For any input whose union schema is fully atomic (no `Generic` column), the
/// result is identical column-for-column and row-for-row to
/// `vec_to_dataframe(&rows)`. Note this is the *union* semantics — it differs
/// from sequential [`SerdeRowBuilder::grow_schema`], which types each column
/// from its first-seen probe only (an early all-`None` window can lock a
/// column to `Generic` there; the union path resolves it from any later row).
///
/// # Errors
///
/// - A row fails to serialize during the fill pass.
/// - No row yields any fields (e.g. every row is a top-level `None`).
/// - The union schema contains a `Generic` (list) column.
/// - Column assembly fails.
///
/// # Example
///
/// ```rust,ignore
/// #[derive(serde::Serialize)]
/// #[serde(untagged)]
/// enum Row {
///     Old { id: i32 },
///     New { id: i32, score: f64 },
/// }
///
/// let rows: Vec<Row> = load_mixed_rows();
/// // Columns: id, score — `score` is NA on every `Old` row.
/// let df = par_iter_to_dataframe_growing(rows, None)?;
/// ```
#[cfg(feature = "rayon")]
pub fn par_iter_to_dataframe_growing<T, I>(
    iter: I,
    nrow_hint: Option<usize>,
) -> Result<BuiltDataFrame, RSerdeError>
where
    // `Sync` (not just `Send`): rows are borrowed across rayon workers via
    // `par_chunks`, so `&T: Send`, i.e. `T: Sync`.
    T: Serialize + Send + Sync,
    I: IntoIterator<Item = T>,
{
    crate::optionals::parallel::ensure_pool();

    let rows: Vec<T> = iter.into_iter().collect();
    let Some((schema, merged, nrow)) = par_build_columns_growing(&rows, nrow_hint)? else {
        // SAFETY: `empty_dataframe` returns a well-formed 0-row data.frame SEXP.
        return Ok(unsafe { BuiltDataFrame::adopt_sexp(empty_dataframe()) });
    };

    // SAFETY: caller invokes this on the R main thread; column lengths all
    // equal `nrow` (fill pads every union column on every row).
    Ok(unsafe { BuiltDataFrame::adopt_sexp(assemble_dataframe(&schema.fields, &merged, nrow)) })
}

/// Pure-Rust core of [`par_iter_to_dataframe`]: discover the schema, fan the
/// row→column fill out across rayon, and merge the per-thread chunk buffers
/// back into one column set in row order.
///
/// Returns `Ok(None)` for empty input (the caller emits a 0-row data.frame).
/// Contains **zero R-API contact** — no SEXP allocation, no `ProtectScope` —
/// so it is fully exercisable in a unit test without the R main thread, and the
/// rayon region is sound (all `ColumnBuffer` variants reached here are
/// `Send`-safe `Vec`s; `Generic` is rejected up front).
#[cfg(feature = "rayon")]
#[allow(clippy::type_complexity)]
fn par_build_columns<T>(
    rows: &[T],
    nrow_hint: Option<usize>,
) -> Result<Option<(Schema, Vec<ColumnBuffer>, usize)>, RSerdeError>
where
    T: Serialize + Sync,
{
    if rows.is_empty() {
        return Ok(None);
    }

    // Discover schema from the first row (homogeneous-schema contract). Schema
    // discovery is pure-Rust; doing it here keeps the Generic check before any
    // fan-out.
    let mut acc = SchemaAccumulator::new(SchemaMode::SingleRow);
    acc.feed(&rows[0])?;
    let schema = acc.finalize()?;

    // Reject schemas the parallel path can't honour: any `Generic` column needs
    // the R main thread to allocate per-cell SEXPs.
    if schema
        .fields
        .iter()
        .any(|f| f.col_type == ColumnType::Generic)
    {
        return Err(RSerdeError::Message(
            "par_iter_to_dataframe: schema contains a generic (list) column, which requires \
             the R main thread; use the sequential iter_to_dataframe instead"
                .into(),
        ));
    }

    let merged = par_fill_merge(rows, &schema, nrow_hint, /* strict */ true)?;
    Ok(Some((schema, merged, rows.len())))
}

/// Pure-Rust core of [`par_iter_to_dataframe_growing`]: union-discover the
/// schema across all rows in parallel, resolve it globally, then fan the fill
/// out and merge — see the public fn's docstring for the three-phase design.
///
/// Returns `Ok(None)` for empty input. Zero R-API contact, like
/// [`par_build_columns`].
#[cfg(feature = "rayon")]
#[allow(clippy::type_complexity)]
fn par_build_columns_growing<T>(
    rows: &[T],
    nrow_hint: Option<usize>,
) -> Result<Option<(Schema, Vec<ColumnBuffer>, usize)>, RSerdeError>
where
    T: Serialize + Sync,
{
    use rayon::prelude::*;

    if rows.is_empty() {
        return Ok(None);
    }

    // 1. Parallel union discovery: each worker probes its chunk into a local
    //    accumulator. Keep chunk order when reporting discovery errors.
    let chunk_size = par_chunk_size(rows.len());
    let chunk_accs: Vec<Result<SchemaAccumulator, RSerdeError>> = rows
        .par_chunks(chunk_size)
        .map(|chunk| {
            let mut acc = SchemaAccumulator::new(SchemaMode::Union);
            for row in chunk {
                acc.feed(row)?;
            }
            Ok(acc)
        })
        .collect();

    // 2. Global resolution: merge the per-chunk unions in chunk (= row) order
    //    through the same lattice as the sequential union path. Merging the
    //    unions (rather than laid-out per-chunk schemas) makes the result
    //    identical to feeding every row into one accumulator.
    let mut acc = SchemaAccumulator::new(SchemaMode::Union);
    for chunk_acc in chunk_accs {
        acc.merge(chunk_acc?);
    }
    let schema = acc.finalize().map_err(|_| {
        RSerdeError::Message(
            "par_iter_to_dataframe_growing: no fields discovered from any row".into(),
        )
    })?;

    // Reject Generic columns: per-cell SEXP allocation needs the R main
    // thread. A union-resolved Generic means either a genuinely generic field
    // (e.g. Vec<i32>) or a field that was None in every row — both belong on
    // the sequential path.
    if schema
        .fields
        .iter()
        .any(|f| f.col_type == ColumnType::Generic)
    {
        return Err(RSerdeError::Message(
            "par_iter_to_dataframe_growing: union schema contains a generic (list) column \
             (a list-typed field, or a field that is None in every row), which requires \
             the R main thread; use the sequential vec_to_dataframe instead"
                .into(),
        ));
    }

    // 3. Fill against the shared union schema. Non-strict, mirroring
    //    `vec_to_dataframe`: the union absorbed every row's keys at every
    //    depth, so an unmapped field can only come from a row whose probe
    //    failed — skip it rather than error.
    let merged = par_fill_merge(rows, &schema, nrow_hint, /* strict */ false)?;
    Ok(Some((schema, merged, rows.len())))
}

/// Chunk size for the parallel fan-outs: ~4 chunks per rayon thread for load
/// balancing, but never tiny chunks.
#[cfg(feature = "rayon")]
fn par_chunk_size(nrow: usize) -> usize {
    let nthreads = rayon::current_num_threads().max(1);
    nrow.div_ceil(nthreads * 4).max(1)
}

/// Shared fill + merge fan-out for [`par_build_columns`] /
/// [`par_build_columns_growing`]: split `rows` into contiguous chunks, fill a
/// local `Vec<ColumnBuffer>` per chunk against the shared `schema`, then
/// concatenate the chunk columns back in row order.
///
/// `strict` mirrors [`ColumnFiller`]'s flag: when true, a row touching a field
/// absent from `schema` errors (homogeneous first-row contract); when false it
/// is skipped (the union schema covers every row).
#[cfg(feature = "rayon")]
fn par_fill_merge<T>(
    rows: &[T],
    schema: &Schema,
    nrow_hint: Option<usize>,
    strict: bool,
) -> Result<Vec<ColumnBuffer>, RSerdeError>
where
    T: Serialize + Sync,
{
    use rayon::prelude::*;

    let ncol = schema.fields.len();
    let nrow = rows.len();
    let chunk_size = par_chunk_size(nrow);

    // Fan out. Split into contiguous chunks; each worker fills a local
    // Vec<ColumnBuffer> against the shared schema with zero R API contact.
    // `par_chunks` + `map` + `collect::<Vec<_>>` preserves chunk order
    // (rayon's IndexedParallelIterator::collect is order-preserving).
    let chunk_results: Vec<Result<Vec<ColumnBuffer>, RSerdeError>> = rows
        .par_chunks(chunk_size)
        .map(|chunk| {
            let mut filler = ParChunkFiller::new(schema, chunk.len(), strict);
            for row in chunk {
                filler.push(row)?;
            }
            Ok(filler.into_columns())
        })
        .collect();

    // Merge in row order. Seed with empty columns of the right variants,
    // then append each chunk's columns in iteration (= row) order.
    let mut merged: Vec<ColumnBuffer> = schema
        .fields
        .iter()
        .map(|f| ColumnBuffer::new(f.col_type, nrow_hint.unwrap_or(nrow)))
        .collect();

    for chunk in chunk_results {
        let chunk_cols = chunk?;
        debug_assert_eq!(chunk_cols.len(), ncol, "chunk column count mismatch");
        for (dst, src) in merged.iter_mut().zip(chunk_cols) {
            dst.append(src);
        }
    }

    Ok(merged)
}

/// Off-thread, scope-free column filler for [`par_iter_to_dataframe`] and
/// [`par_iter_to_dataframe_growing`].
///
/// Mirrors [`ColumnFiller`] but operates on an owned `Vec<ColumnBuffer>` with no
/// `ProtectScope` and rejects the `Generic` path — so it carries no R-side
/// state and is safe to run on a rayon worker. `strict` carries
/// [`ColumnFiller`]'s flag: the homogeneous path validates every row against
/// the first-row schema (an unknown field errors); the growing path fills
/// against the union of every row's fields, like [`vec_to_dataframe`].
#[cfg(feature = "rayon")]
struct ParChunkFiller<'a> {
    columns: Vec<ColumnBuffer>,
    field_map: &'a FieldMap,
    /// Per-row "did this column get a value?" tracking; reset each row by
    /// `pad_unfilled`.
    filled: Vec<bool>,
    ncol: usize,
    strict: bool,
}

#[cfg(feature = "rayon")]
impl<'a> ParChunkFiller<'a> {
    fn new(schema: &'a Schema, capacity: usize, strict: bool) -> Self {
        let columns = schema
            .fields
            .iter()
            .map(|f| ColumnBuffer::new(f.col_type, capacity))
            .collect();
        let ncol = schema.fields.len();
        Self {
            columns,
            field_map: &schema.field_map,
            filled: vec![false; ncol],
            ncol,
            strict,
        }
    }

    fn push<T: ?Sized + Serialize>(&mut self, row: &T) -> Result<(), RSerdeError> {
        let sub = ParColumnFiller {
            columns: &mut self.columns,
            field_map: self.field_map,
            filled: &mut self.filled,
            col_start: 0,
            col_count: self.ncol,
            is_top_level: true,
            pending_key: None,
            strict: self.strict,
        };
        row.serialize(sub)
    }

    fn into_columns(self) -> Vec<ColumnBuffer> {
        self.columns
    }
}

/// Borrowing serde `Serializer` that drives one row into a [`ParChunkFiller`]'s
/// column buffers. The scope-free twin of [`ColumnFiller`].
#[cfg(feature = "rayon")]
struct ParColumnFiller<'a> {
    columns: &'a mut [ColumnBuffer],
    field_map: &'a FieldMap,
    filled: &'a mut Vec<bool>,
    col_start: usize,
    col_count: usize,
    is_top_level: bool,
    pending_key: Option<String>,
    strict: bool,
}

#[cfg(feature = "rayon")]
impl ParColumnFiller<'_> {
    fn fill_field<T: ?Sized + Serialize>(
        &mut self,
        key: &str,
        value: &T,
    ) -> Result<(), RSerdeError> {
        match self.field_map.map.get(key) {
            Some(FieldMapping::Scalar { col_idx }) => {
                self.columns[*col_idx].push_value_pure(value)?;
                self.filled[*col_idx] = true;
            }
            Some(FieldMapping::Compound {
                sub_fields,
                col_start,
                col_count,
                ..
            }) => {
                let sub = ParColumnFiller {
                    columns: self.columns,
                    field_map: sub_fields,
                    filled: self.filled,
                    col_start: *col_start,
                    col_count: *col_count,
                    is_top_level: false,
                    pending_key: None,
                    strict: self.strict,
                };
                value.serialize(sub)?;
            }
            None => {
                // See ColumnFiller::fill_field — strict enforces the
                // homogeneous first-row contract; the union (growing) path
                // skips, since its schema absorbed every row's keys.
                if self.strict {
                    return Err(RSerdeError::Message(format!(
                        "par_iter_to_dataframe: row introduced field {key:?} not in initial schema"
                    )));
                }
            }
        }
        Ok(())
    }

    fn pad_unfilled(&mut self) {
        let start = self.field_map.col_start;
        let end = start + self.field_map.total_cols;
        if self.is_top_level {
            for i in start..end {
                if !self.filled[i] {
                    self.columns[i].push_na();
                }
                self.filled[i] = false; // reset for next row
            }
        } else {
            for i in start..end {
                if !self.filled[i] {
                    self.columns[i].push_na();
                }
                self.filled[i] = true;
            }
        }
    }
}

#[cfg(feature = "rayon")]
impl<'a> ser::Serializer for ParColumnFiller<'a> {
    type Ok = ();
    type Error = RSerdeError;
    type SerializeSeq = ser::Impossible<(), RSerdeError>;
    type SerializeTuple = ser::Impossible<(), RSerdeError>;
    type SerializeTupleStruct = ser::Impossible<(), RSerdeError>;
    type SerializeTupleVariant = ser::Impossible<(), RSerdeError>;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = ser::Impossible<(), RSerdeError>;

    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(self)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, RSerdeError> {
        Ok(self)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), RSerdeError> {
        if self.is_top_level {
            return Err(RSerdeError::Message("expected struct".into()));
        }
        value.serialize(self)
    }
    fn serialize_none(self) -> Result<(), RSerdeError> {
        if self.is_top_level {
            return Err(RSerdeError::Message("expected struct".into()));
        }
        for i in self.col_start..self.col_start + self.col_count {
            self.columns[i].push_na();
            self.filled[i] = true;
        }
        Ok(())
    }

    reject_non_struct!(@primitives "expected struct");
}

#[cfg(feature = "rayon")]
impl ser::SerializeStruct for ParColumnFiller<'_> {
    type Ok = ();
    type Error = RSerdeError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RSerdeError> {
        self.fill_field(key, value)
    }

    fn end(mut self) -> Result<(), RSerdeError> {
        self.pad_unfilled();
        Ok(())
    }
}

#[cfg(feature = "rayon")]
impl ser::SerializeMap for ParColumnFiller<'_> {
    type Ok = ();
    type Error = RSerdeError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), RSerdeError> {
        self.pending_key = Some(column_key(key)?);
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RSerdeError> {
        let key = self.pending_key.take().unwrap_or_default();
        self.fill_field(&key, value)
    }

    fn end(mut self) -> Result<(), RSerdeError> {
        self.pad_unfilled();
        Ok(())
    }
}

/// User-facing column type descriptor for [`SerdeRowBuilder::with_schema`].
///
/// Maps onto the internal `ColumnType` and unlocks an NA-tolerance hint via
/// `Optional(_)`. The wrapper does **not** change the underlying column type —
/// `Optional(Integer)` produces an integer column where `None` lands as
/// `NA_INTEGER`. Without the hint, an all-`None` column discovered from the
/// first row would otherwise degrade to a logical-NA column (see
/// `vec_to_dataframe` doc).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TypeSpec {
    /// R `logical` column (`bool`).
    Logical,
    /// R `integer` column (`i8`/`i16`/`i32`). A present `i32::MIN` widens it to `numeric`.
    Integer,
    /// R `numeric` column (`f32`/`f64`/`i64`/`u64`).
    Real,
    /// R `character` column (`String`/`&str`).
    Character,
    /// R generic list column (per-element SEXP fallback).
    Generic,
    /// NA-tolerance hint wrapping a base type. `Optional(Integer)` is an
    /// integer column where `None` is `NA_INTEGER`.
    Optional(Box<TypeSpec>),
}

impl TypeSpec {
    /// Collapse the user-facing spec to the internal `ColumnType`. The
    /// `Optional` hint is discarded — column types are already NA-tolerant
    /// at the R level (`NA_INTEGER` / `NA_REAL` / `NA_character_` are part
    /// of the corresponding atomic vector types).
    fn into_column_type(self) -> ColumnType {
        match self {
            TypeSpec::Logical => ColumnType::Logical,
            TypeSpec::Integer => ColumnType::Integer,
            TypeSpec::Real => ColumnType::Real,
            TypeSpec::Character => ColumnType::Character,
            TypeSpec::Generic => ColumnType::Generic,
            TypeSpec::Optional(inner) => inner.into_column_type(),
        }
    }
}

/// Stream a `Result`-yielding iterator into a named `list(ok = df, err = df)`.
///
/// Maintains two [`SerdeRowBuilder`]s and dispatches each row to the
/// appropriate one based on its `Result` variant. The output names default to
/// `"ok"` / `"err"`; pass [`DispatchNames`] to override.
///
/// Unlike a manual `iter.partition(Result::is_ok)` + two `iter_to_dataframe`
/// calls, this preserves the streaming property — rows are dispatched as they
/// arrive, no double-materialisation.
///
/// The returned [`NamedListBuilder`] owns the list's GC root. It can be
/// held across further R allocations; return it directly from a
/// `#[miniextendr]` function or convert it with [`IntoR`](crate::IntoR).
///
/// # Empty sides
///
/// A side that received zero rows produces a 0-row, 0-column data.frame in
/// the returned named list. The list always has both slots so downstream R
/// code can rely on a stable shape (`res$ok` / `res$err`).
///
/// # When to use this vs [`result_to_dataframe`]
///
/// Use [`super::result_to_dataframe`] when you already have a `&[Result<T, E>]`
/// in memory; it offers richer shape control (`Auto` / `Collated` / `Split`
/// with custom sentinel). Use `dispatch_to_dataframes` when the rows arrive
/// incrementally and you specifically want the streaming two-builder shape.
///
/// # Errors
///
/// - A row fails to serialize (propagates from either builder).
/// - Schema mismatch on later rows of the same variant.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::serde::dispatch_to_dataframes;
///
/// #[derive(Serialize)] struct Ok_ { id: i32, val: f64 }
/// #[derive(Serialize)] struct Err_ { id: i32, reason: String }
///
/// let rows = (0..10).map(|i| if i % 3 == 0 {
///     Err(Err_ { id: i, reason: "skip".into() })
/// } else {
///     Ok(Ok_ { id: i, val: i as f64 * 0.5 })
/// });
///
/// let named = dispatch_to_dataframes(rows, None, DispatchNames::default())?;
/// // named$ok  -> id, val
/// // named$err -> id, reason
/// ```
pub fn dispatch_to_dataframes<O, E, I>(
    iter: I,
    nrow_hint: Option<usize>,
    names: DispatchNames,
) -> Result<NamedListBuilder, RSerdeError>
where
    O: Serialize,
    E: Serialize,
    I: IntoIterator<Item = Result<O, E>>,
{
    let mut ok_builder = SerdeRowBuilder::<O>::new(nrow_hint);
    let mut err_builder = SerdeRowBuilder::<E>::new(nrow_hint);

    for row in iter {
        match row {
            Ok(o) => ok_builder.push(o)?,
            Err(e) => err_builder.push(e)?,
        }
    }

    // Consume each rooted frame into the preserved list. The returned builder
    // remains rooted while the caller does more R work before IntoR (#1811).
    let mut out = NamedListBuilder::with_capacity(2);
    out.push(names.ok, ok_builder.finish());
    out.push(names.err, err_builder.finish());
    Ok(out)
}

/// Custom slot names for [`dispatch_to_dataframes`]'s output list.
///
/// Defaults to `ok = "ok"`, `err = "err"`. Override either or both via
/// `DispatchNames { ok: "results".into(), err: "errors".into() }`.
#[derive(Debug, Clone)]
pub struct DispatchNames {
    pub ok: String,
    pub err: String,
}

impl Default for DispatchNames {
    fn default() -> Self {
        Self {
            ok: "ok".to_string(),
            err: "err".to_string(),
        }
    }
}

/// Builder for incremental data.frame assembly.
///
/// Three schema modes:
///
/// 1. **Default** ([`SerdeRowBuilder::new`]) — schema discovered from the
///    first [`push`](Self::push); subsequent rows that introduce new fields
///    are rejected.
/// 2. **Pre-declared** ([`SerdeRowBuilder::with_schema`]) — schema fixed at
///    construction; first push skips discovery; later pushes must conform.
/// 3. **Growing** ([`SerdeRowBuilder::grow_schema`]) — new fields seen in
///    later rows are added on-the-fly and back-filled with NA on prior rows.
///    Composes with [`with_schema`](Self::with_schema) to start from a
///    declared partial schema.
///
/// Call [`finish`](Self::finish) to produce a rooted
/// [`BuiltDataFrame`].
///
/// Use [`iter_to_dataframe`] when an iterator suffices; reach for this when
/// you need explicit control over push points (conditional skipping,
/// streaming from multiple sources, custom NA strategies).
///
/// # Examples
///
/// ```rust,ignore
/// # use miniextendr_api::serde::{SerdeRowBuilder, TypeSpec};
/// # use serde::Serialize;
/// #[derive(Serialize)]
/// struct Row { id: i32, label: Option<String> }
///
/// // Pre-declared schema. Optional(Character) keeps the column character-typed
/// // even if the first row's label is None.
/// let mut b = SerdeRowBuilder::<Row>::with_schema(
///     [
///         ("id", TypeSpec::Integer),
///         ("label", TypeSpec::Optional(Box::new(TypeSpec::Character))),
///     ],
///     None,
/// );
/// b.push(Row { id: 1, label: None }).unwrap();
/// b.push(Row { id: 2, label: Some("two".into()) }).unwrap();
/// let df = b.finish();
/// ```
pub struct SerdeRowBuilder<T: Serialize> {
    /// Schema set on first push (default mode), at construction
    /// ([`with_schema`](Self::with_schema)), or grown lazily ([`grow_schema`](Self::grow_schema)).
    schema: Option<Schema>,
    /// One buffer per column; lengths grow with each row.
    columns: Vec<ColumnBuffer>,
    /// Per-row "did this column get a value?" tracking; resized to ncol on first push.
    filled: Vec<bool>,
    /// Number of rows pushed so far.
    nrow: usize,
    /// Initial capacity hint; if `Some`, columns are allocated with this capacity.
    nrow_hint: Option<usize>,
    /// Roots the SEXPs of `ColumnBuffer::Generic` cells until `finish` assembles
    /// them: one per row, off the protect stack. Created with the first such
    /// cell.
    roots: Option<crate::ProtectPool>,
    /// Pool keys inserted by the current push, reusable across rows.
    row_roots: Vec<crate::ProtectKey>,
    /// When true, each push runs a Union-mode discovery pass and adds any
    /// previously-unseen fields (back-filling NA on existing rows).
    grow: bool,
    _marker: core::marker::PhantomData<fn(T)>,
}

impl<T: Serialize> SerdeRowBuilder<T> {
    /// Create a new builder with schema discovered on first [`push`](Self::push).
    ///
    /// `nrow_hint` pre-sizes column buffers; `None` is acceptable.
    pub fn new(nrow_hint: Option<usize>) -> Self {
        Self {
            schema: None,
            columns: Vec::new(),
            filled: Vec::new(),
            nrow: 0,
            nrow_hint,
            roots: None,
            row_roots: Vec::new(),
            grow: false,
            _marker: core::marker::PhantomData,
        }
    }

    /// Create a builder with a pre-declared flat schema.
    ///
    /// Skips the first-row discovery pass. All later pushes are validated
    /// against this schema by the strict `ColumnFiller`; fields not in
    /// the schema produce an error (unless [`grow_schema`](Self::grow_schema)
    /// is chained, in which case new fields are added on the fly).
    ///
    /// `schema` is an iterable of `(name, TypeSpec)` pairs. Order is
    /// preserved in the resulting data.frame's column layout.
    ///
    /// **Limitation**: this constructor takes a flat schema only — nested
    /// struct flattening (`parent_child` columns) is not supported here.
    /// Callers who need flattened nested structs either let default
    /// discovery handle it, or pre-flatten the names themselves
    /// (`"parent_child"` strings).
    ///
    /// # Examples
    ///
    /// ```rust,ignore
    /// # use miniextendr_api::serde::{SerdeRowBuilder, TypeSpec};
    /// # use serde::Serialize;
    /// #[derive(Serialize)]
    /// struct R { id: i32, name: String }
    ///
    /// let mut b = SerdeRowBuilder::<R>::with_schema(
    ///     [("id", TypeSpec::Integer), ("name", TypeSpec::Character)],
    ///     Some(100),
    /// );
    /// for i in 0..100 {
    ///     b.push(R { id: i, name: format!("row_{i}") }).unwrap();
    /// }
    /// let df = b.finish();
    /// ```
    pub fn with_schema<S, I>(schema: I, nrow_hint: Option<usize>) -> Self
    where
        S: Into<String>,
        I: IntoIterator<Item = (S, TypeSpec)>,
    {
        let mut fields: Vec<FieldInfo> = Vec::new();
        let mut map: HashMap<String, FieldMapping> = HashMap::new();
        for (name, spec) in schema {
            let name = name.into();
            let col_idx = fields.len();
            let col_type = spec.into_column_type();
            fields.push(FieldInfo {
                name: name.clone(),
                col_type,
            });
            map.insert(name, FieldMapping::Scalar { col_idx });
        }
        let total = fields.len();
        let cap = nrow_hint.unwrap_or(0);
        let columns: Vec<ColumnBuffer> = fields
            .iter()
            .map(|f| ColumnBuffer::new(f.col_type, cap))
            .collect();
        let filled = vec![false; total];
        let schema = Schema {
            fields,
            field_map: FieldMap {
                map,
                col_start: 0,
                total_cols: total,
            },
        };
        Self {
            schema: Some(schema),
            columns,
            filled,
            nrow: 0,
            nrow_hint,
            roots: None,
            row_roots: Vec::new(),
            grow: false,
            _marker: core::marker::PhantomData,
        }
    }

    /// Enable growing-schema mode: new fields discovered in later rows are
    /// added on the fly and back-filled with NA on prior rows.
    ///
    /// Composes with [`with_schema`](Self::with_schema) — call
    /// `SerdeRowBuilder::with_schema(...).grow_schema()` to start with a
    /// declared partial schema and let new fields appear as rows arrive.
    ///
    /// A new top-level field is appended as the last column. A new field of a
    /// nested struct joins its parent's columns (`metadata_message` lands
    /// next to `metadata_hash`), at any depth, as in [`vec_to_dataframe`].
    /// A column keeps the shape its first row gave it: a field first seen as
    /// one column (an `Option<Struct>` that was `None`) stays one column.
    ///
    /// Cost: O(new_fields × existing_nrow) on each push that introduces a
    /// new field. For row-by-row growing types this is amortised
    /// O(nrow × ncols) — the same shape as `vec_to_dataframe` today.
    ///
    /// **Type clashes**: a later row writing a `String` to a column whose
    /// first-seen value was an `Integer` follows today's union-path
    /// behaviour — the value is coerced or NA-filled by
    /// `ColumnBuffer::push_value`. No new error is raised. If your data
    /// is genuinely heterogeneous, declare the column as
    /// `TypeSpec::Generic` to get a list-column.
    ///
    /// # Examples
    ///
    /// ```rust,ignore
    /// # use miniextendr_api::serde::SerdeRowBuilder;
    /// # use std::collections::BTreeMap;
    /// // Heterogeneous rows: each row is a map; later rows introduce new keys.
    /// let mut b = SerdeRowBuilder::<BTreeMap<String, i32>>::new(None).grow_schema();
    ///
    /// let r1: BTreeMap<String, i32> = [("a".into(), 1)].into_iter().collect();
    /// let r2: BTreeMap<String, i32> = [("a".into(), 2), ("b".into(), 3)].into_iter().collect();
    /// b.push(r1).unwrap();
    /// b.push(r2).unwrap();  // adds column "b", back-fills NA on row 0
    /// let df = b.finish();
    /// ```
    pub fn grow_schema(mut self) -> Self {
        self.grow = true;
        self
    }

    /// Append a row.
    ///
    /// In default mode the first call discovers the schema. In
    /// [`with_schema`](Self::with_schema) mode the schema is fixed at
    /// construction. In [`grow_schema`](Self::grow_schema) mode each push
    /// also runs a discovery pass and absorbs any new fields, back-filling
    /// NA on prior rows. If serialization fails, the builder keeps only the
    /// previously accepted rows and their schema. A later push can retry.
    pub fn push(&mut self, row: T) -> Result<(), RSerdeError> {
        let previous = if self.schema.is_none() {
            let mut acc = SchemaAccumulator::new(SchemaMode::SingleRow);
            acc.feed(&row)?;
            let schema = acc.finalize()?;
            let ncol = schema.fields.len();
            let cap = self.nrow_hint.unwrap_or(0);
            self.columns = schema
                .fields
                .iter()
                .map(|f| ColumnBuffer::new(f.col_type, cap))
                .collect();
            self.filled = vec![false; ncol];
            Some(PreviousLayout {
                schema: self.schema.replace(schema),
                columns: Vec::new(),
                moves: Vec::new(),
            })
        } else if self.grow {
            self.absorb_new_fields(&row)?
        } else {
            None
        };

        let schema = self.schema.as_ref().expect("schema set above");
        let ncol = schema.fields.len();

        let filler = ColumnFiller {
            columns: &mut self.columns,
            field_map: &schema.field_map,
            filled: &mut self.filled,
            col_start: 0,
            col_count: ncol,
            is_top_level: true,
            pending_key: None,
            roots: &mut self.roots,
            row_roots: Some(&mut self.row_roots),
            strict: true,
        };
        // ColumnFiller::SerializeStruct::end calls pad_unfilled, which
        // NA-pads any column the row didn't touch and resets `filled` for
        // the next push — same flow as vec_to_dataframe.
        if let Err(error) = row.serialize(filler) {
            if let Some(mut previous) = previous {
                for (from, to) in previous.moves {
                    std::mem::swap(&mut previous.columns[from], &mut self.columns[to]);
                }
                self.columns = previous.columns;
                self.schema = previous.schema;
                self.filled.resize(self.columns.len(), false);
            }
            self.filled.fill(false);
            for column in &mut self.columns {
                column.truncate(self.nrow);
            }
            if let Some(pool) = &mut self.roots {
                for key in self.row_roots.drain(..) {
                    pool.release(key);
                }
            }
            return Err(error);
        }

        self.row_roots.clear();
        self.nrow += 1;
        Ok(())
    }

    /// Probe `row` and absorb the fields the current schema lacks, at any
    /// depth. A nested field joins its parent's block, so the schema is laid
    /// out again: existing columns keep their buffers and first-seen types,
    /// and each new one gets a fresh [`ColumnBuffer`] back-filled with
    /// `self.nrow` NA values, so the per-column length invariant holds going
    /// into the fill step.
    fn absorb_new_fields(&mut self, row: &T) -> Result<Option<PreviousLayout>, RSerdeError> {
        let mut discoverer = SchemaDiscoverer::default();
        row.serialize(&mut discoverer)?;
        let schema = self.schema.as_mut().expect("schema set by push gating");
        if !schema.field_map.lacks_any(&discoverer.shape) {
            return Ok(None);
        }

        let mut shape = ShapeUnion::from_layout(&schema.field_map, &schema.fields);
        shape.add_new_keys(discoverer.shape);
        let mut fields = Vec::new();
        let field_map = shape.layout(None, &mut fields);

        // Existing columns move to their new positions; the rest are new.
        let mut moves = Vec::new();
        schema.field_map.column_moves(&field_map, &mut moves);
        let mut old = std::mem::take(&mut self.columns);
        let mut columns: Vec<Option<ColumnBuffer>> = fields.iter().map(|_| None).collect();
        for &(from, to) in &moves {
            let empty = ColumnBuffer::new(schema.fields[from].col_type, 0);
            columns[to] = Some(std::mem::replace(&mut old[from], empty));
        }
        let cap = self.nrow_hint.unwrap_or(0);
        self.columns = columns
            .into_iter()
            .zip(&fields)
            .map(|(column, field)| {
                column.unwrap_or_else(|| {
                    let mut buf = ColumnBuffer::new(field.col_type, cap);
                    for _ in 0..self.nrow {
                        buf.push_na();
                    }
                    buf
                })
            })
            .collect();
        self.filled = vec![false; fields.len()];
        Ok(Some(PreviousLayout {
            schema: Some(std::mem::replace(schema, Schema { fields, field_map })),
            columns: old,
            moves,
        }))
    }

    /// Number of rows pushed so far.
    pub fn len(&self) -> usize {
        self.nrow
    }

    /// Whether no rows have been pushed yet.
    pub fn is_empty(&self) -> bool {
        self.nrow == 0
    }

    /// Consume the builder and produce the data.frame.
    ///
    /// An empty builder produces an empty 0-row 0-column data.frame
    /// (matching `vec_to_dataframe(&[])`).
    pub fn finish(self) -> BuiltDataFrame {
        let Some(schema) = self.schema else {
            // SAFETY: `empty_dataframe` returns a well-formed 0-row data.frame SEXP.
            return unsafe { BuiltDataFrame::adopt_sexp(empty_dataframe()) };
        };
        // SAFETY: nrow columns × matching lengths invariant maintained by push.
        // `self.roots` drops with `self`, after `adopt_sexp` has rooted the
        // frame that now holds every Generic cell.
        unsafe {
            BuiltDataFrame::adopt_sexp(assemble_dataframe(&schema.fields, &self.columns, self.nrow))
        }
    }
}

// endregion

// region: Field mapping (recursive name → column routing)

/// Maps a field name to its column location in the flat column array.
enum FieldMapping {
    /// Scalar field: writes directly to one column.
    Scalar { col_idx: usize },
    /// Compound field (flattened nested struct): spans multiple columns.
    Compound {
        col_start: usize,
        col_count: usize,
        sub_fields: FieldMap,
    },
}

/// Name-to-column mapping for one level of struct fields.
struct FieldMap {
    map: HashMap<String, FieldMapping>,
    col_start: usize,
    total_cols: usize,
}

impl FieldMap {
    /// True if `row` has a key, at any depth, that this level doesn't map. A
    /// key mapped to one column counts as present whatever `row`'s shape.
    fn lacks_any(&self, row: &ShapeUnion) -> bool {
        row.key_order
            .iter()
            .any(|key| match (self.map.get(key), &row.shapes[key]) {
                (None, _) => true,
                (Some(FieldMapping::Compound { sub_fields, .. }), KeyShape::Compound(sub)) => {
                    sub_fields.lacks_any(sub)
                }
                _ => false,
            })
    }

    /// Push the `(old, new)` column index of every leaf this level maps, in a
    /// layout `new` that kept each of this level's keys and its shape.
    fn column_moves(&self, new: &FieldMap, moves: &mut Vec<(usize, usize)>) {
        for (key, mapping) in &self.map {
            match (mapping, &new.map[key]) {
                (FieldMapping::Scalar { col_idx: from }, FieldMapping::Scalar { col_idx: to }) => {
                    moves.push((*from, *to));
                }
                (
                    FieldMapping::Compound {
                        sub_fields: old, ..
                    },
                    FieldMapping::Compound {
                        sub_fields: new, ..
                    },
                ) => old.column_moves(new, moves),
                _ => unreachable!("add_new_keys keeps every existing key's shape"),
            }
        }
    }
}

// endregion

// region: Schema discovery

#[derive(Debug, Clone, Copy, PartialEq)]
enum ColumnType {
    Logical,
    Integer,
    Real,
    Character,
    Generic,
}

struct FieldInfo {
    name: String,
    col_type: ColumnType,
}

/// Only needed when a push discovers or extends the layout.
struct PreviousLayout {
    schema: Option<Schema>,
    columns: Vec<ColumnBuffer>,
    moves: Vec<(usize, usize)>,
}

struct Schema {
    fields: Vec<FieldInfo>,
    field_map: FieldMap,
}

/// What the probes so far say about one key: a single column, or a nested
/// struct that flattens into its own keys' columns.
enum KeyShape {
    Scalar(ColumnType),
    Compound(ShapeUnion),
}

impl KeyShape {
    /// Fold another probe of the same key into this one.
    ///
    /// Lattice (highest wins):
    /// - `Compound` beats `Scalar`; two `Compound`s merge key by key, at any
    ///   depth, through this same lattice.
    /// - `Scalar(non-Generic)` beats `Scalar(Generic)` (a `None`-only probe).
    /// - Two `Scalar(non-Generic)` of different types: the first seen wins (no
    ///   widening).
    fn absorb(&mut self, probe: KeyShape) {
        match self {
            KeyShape::Compound(mine) => {
                if let KeyShape::Compound(theirs) = probe {
                    mine.merge(theirs);
                }
            }
            KeyShape::Scalar(col_type) => match probe {
                KeyShape::Compound(_) => *self = probe,
                KeyShape::Scalar(probed) if *col_type == ColumnType::Generic => *col_type = probed,
                KeyShape::Scalar(_) => {}
            },
        }
    }
}

/// The union of one struct level's keys across probed rows, in
/// first-appearance order. A nested struct's keys live in its
/// [`KeyShape::Compound`], so its columns stay one block in the layout.
#[derive(Default)]
struct ShapeUnion {
    key_order: Vec<String>,
    shapes: HashMap<String, KeyShape>,
}

impl ShapeUnion {
    /// Fold one probe of `key` into the union: a new key is appended, a known
    /// one goes through [`KeyShape::absorb`].
    fn absorb(&mut self, key: String, probe: KeyShape) {
        if let Some(shape) = self.shapes.get_mut(&key) {
            shape.absorb(probe);
        } else {
            self.key_order.push(key.clone());
            self.shapes.insert(key, probe);
        }
    }

    /// Fold `other` (later rows) into `self` (earlier rows). Folding rows
    /// chunk by chunk and merging the chunks in order gives the same union as
    /// folding every row into one.
    fn merge(&mut self, other: ShapeUnion) {
        let ShapeUnion {
            key_order,
            mut shapes,
        } = other;
        for key in key_order {
            let probe = shapes.remove(&key).expect("every ordered key has a shape");
            self.absorb(key, probe);
        }
    }

    /// Add the keys of `row` that this union lacks, at any depth, leaving the
    /// keys it has as they are (`SerdeRowBuilder::grow_schema` keeps each
    /// column's first-seen shape).
    fn add_new_keys(&mut self, row: ShapeUnion) {
        let ShapeUnion {
            key_order,
            mut shapes,
        } = row;
        for key in key_order {
            let probe = shapes.remove(&key).expect("every ordered key has a shape");
            match self.shapes.get_mut(&key) {
                None => {
                    self.key_order.push(key.clone());
                    self.shapes.insert(key, probe);
                }
                Some(KeyShape::Compound(mine)) => {
                    if let KeyShape::Compound(theirs) = probe {
                        mine.add_new_keys(theirs);
                    }
                }
                Some(KeyShape::Scalar(_)) => {}
            }
        }
    }

    /// The union a laid-out schema level describes: keys in column order,
    /// types from `fields`.
    fn from_layout(field_map: &FieldMap, fields: &[FieldInfo]) -> Self {
        let mut keys: Vec<(&String, &FieldMapping)> = field_map.map.iter().collect();
        keys.sort_by_key(|(_, mapping)| match mapping {
            FieldMapping::Scalar { col_idx } => *col_idx,
            FieldMapping::Compound { col_start, .. } => *col_start,
        });
        let mut union = ShapeUnion::default();
        for (key, mapping) in keys {
            let shape = match mapping {
                FieldMapping::Scalar { col_idx } => KeyShape::Scalar(fields[*col_idx].col_type),
                FieldMapping::Compound { sub_fields, .. } => {
                    KeyShape::Compound(ShapeUnion::from_layout(sub_fields, fields))
                }
            };
            union.key_order.push(key.clone());
            union.shapes.insert(key.clone(), shape);
        }
        union
    }

    /// Assign each leaf a column, depth first from `fields.len()`, naming a
    /// nested leaf `parent_child`. A nested struct's columns are contiguous,
    /// as [`FieldMapping::Compound`] requires.
    fn layout(mut self, prefix: Option<&str>, fields: &mut Vec<FieldInfo>) -> FieldMap {
        let col_start = fields.len();
        let mut map = HashMap::with_capacity(self.key_order.len());
        for key in self.key_order {
            let shape = self
                .shapes
                .remove(&key)
                .expect("every ordered key has a shape");
            let name = match prefix {
                Some(prefix) => format!("{prefix}_{key}"),
                None => key.clone(),
            };
            let mapping = match shape {
                KeyShape::Scalar(col_type) => {
                    let col_idx = fields.len();
                    fields.push(FieldInfo { name, col_type });
                    FieldMapping::Scalar { col_idx }
                }
                KeyShape::Compound(sub) => {
                    let sub_fields = sub.layout(Some(&name), fields);
                    FieldMapping::Compound {
                        col_start: sub_fields.col_start,
                        col_count: sub_fields.total_cols,
                        sub_fields,
                    }
                }
            };
            map.insert(key, mapping);
        }
        FieldMap {
            map,
            col_start,
            total_cols: fields.len() - col_start,
        }
    }
}

/// Mode controls the final empty-schema error wording.
///
/// `SingleRow` produces the `SerdeRowBuilder: first row has no fields` error; `Union`
/// produces the `vec_to_dataframe: no fields discovered from any row` error.
/// Field collection itself is identical — both fold probes into the same
/// [`ShapeUnion`]. SingleRow callers feed exactly once; Union callers feed per row.
#[derive(Debug, Clone, Copy, PartialEq)]
enum SchemaMode {
    SingleRow,
    Union,
}

/// Folds per-row probes into a [`ShapeUnion`], then lays it out as a
/// [`Schema`].
///
/// The union recurses into nested structs: a nested field any row carries gets
/// a column inside its parent's block, NA on the rows without it, and a nested
/// sub-field probed as `None` on the first row is typed by a later row (#1370).
///
/// One limitation remains: when every row has `None` for an `Option<UserStruct>`,
/// no probe sees the inner struct's fields. The key lands as `Scalar(Generic)`,
/// which the assembly-time all-None downgrade converts to a single logical-NA
/// column. Structurally unfixable without a type-level hint on stable Rust.
struct SchemaAccumulator {
    shape: ShapeUnion,
    mode: SchemaMode,
}

impl SchemaAccumulator {
    fn new(mode: SchemaMode) -> Self {
        Self {
            shape: ShapeUnion::default(),
            mode,
        }
    }

    /// Probe one row and fold its shape into the union if discovery succeeds.
    fn feed<T: ?Sized + Serialize>(&mut self, row: &T) -> Result<(), RSerdeError> {
        let mut discoverer = SchemaDiscoverer::default();
        row.serialize(&mut discoverer)?;
        self.shape.merge(discoverer.shape);
        Ok(())
    }

    /// Absorb another accumulator's union, as if its rows had been fed after
    /// this one's: first-appearance key order and the lattice both carry over.
    /// Used by the parallel union discovery in [`par_build_columns_growing`].
    #[cfg(feature = "rayon")]
    fn merge(&mut self, other: SchemaAccumulator) {
        self.shape.merge(other.shape);
    }

    /// Lay the union out as a [`Schema`]. Errors with a mode-specific message
    /// when no fields were collected.
    fn finalize(self) -> Result<Schema, RSerdeError> {
        let mut fields = Vec::new();
        let field_map = self.shape.layout(None, &mut fields);
        if fields.is_empty() {
            return Err(RSerdeError::Message(match self.mode {
                SchemaMode::SingleRow => "SerdeRowBuilder: first row has no fields".into(),
                SchemaMode::Union => "vec_to_dataframe: no fields discovered from any row".into(),
            }));
        }
        Ok(Schema { fields, field_map })
    }
}

/// Probes one row (or one nested value) into the [`ShapeUnion`] of its keys.
#[derive(Default)]
struct SchemaDiscoverer {
    shape: ShapeUnion,
}

impl SchemaDiscoverer {
    /// Process a field: a value that serializes as a struct or map with fields
    /// is a nested struct to flatten, anything else a scalar column.
    fn process_field<T: ?Sized + Serialize>(&mut self, key: &str, value: &T) {
        let mut nested = SchemaDiscoverer::default();
        let shape = if value.serialize(&mut nested).is_ok() && !nested.shape.key_order.is_empty() {
            KeyShape::Compound(nested.shape)
        } else {
            let mut type_probe = TypeProbe {
                col_type: ColumnType::Generic,
            };
            let _ = value.serialize(&mut type_probe);
            KeyShape::Scalar(type_probe.col_type)
        };
        self.shape.absorb(key.to_string(), shape);
    }
}

impl<'a> ser::Serializer for &'a mut SchemaDiscoverer {
    type Ok = ();
    type Error = RSerdeError;
    type SerializeSeq = ser::Impossible<(), RSerdeError>;
    type SerializeTuple = ser::Impossible<(), RSerdeError>;
    type SerializeTupleStruct = ser::Impossible<(), RSerdeError>;
    type SerializeTupleVariant = ser::Impossible<(), RSerdeError>;
    type SerializeMap = SchemaMapDiscoverer<'a>;
    type SerializeStruct = SchemaStructDiscoverer<'a>;
    type SerializeStructVariant = ser::Impossible<(), RSerdeError>;

    fn serialize_struct(
        self,
        _name: &'static str,
        _len: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(SchemaStructDiscoverer { parent: self })
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, RSerdeError> {
        Ok(SchemaMapDiscoverer {
            parent: self,
            pending_key: None,
        })
    }

    reject_non_struct!("vec_to_dataframe: expected struct", allow_some_none);
}

struct SchemaStructDiscoverer<'a> {
    parent: &'a mut SchemaDiscoverer,
}

impl ser::SerializeStruct for SchemaStructDiscoverer<'_> {
    type Ok = ();
    type Error = RSerdeError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RSerdeError> {
        self.parent.process_field(key, value);
        Ok(())
    }

    fn end(self) -> Result<(), RSerdeError> {
        Ok(())
    }
}

/// Map-based schema discoverer for structs using `#[serde(flatten)]`.
struct SchemaMapDiscoverer<'a> {
    parent: &'a mut SchemaDiscoverer,
    pending_key: Option<String>,
}

impl ser::SerializeMap for SchemaMapDiscoverer<'_> {
    type Ok = ();
    type Error = RSerdeError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), RSerdeError> {
        self.pending_key = Some(column_key(key)?);
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RSerdeError> {
        let key = self.pending_key.take().unwrap_or_default();
        self.parent.process_field(&key, value);
        Ok(())
    }

    fn end(self) -> Result<(), RSerdeError> {
        Ok(())
    }
}
// endregion

// region: Type probe (discovers column type from a single value)

struct TypeProbe {
    col_type: ColumnType,
}

impl ser::Serializer for &mut TypeProbe {
    type Ok = ();
    type Error = RSerdeError;
    type SerializeSeq = ser::Impossible<(), RSerdeError>;
    type SerializeTuple = ser::Impossible<(), RSerdeError>;
    type SerializeTupleStruct = ser::Impossible<(), RSerdeError>;
    type SerializeTupleVariant = ser::Impossible<(), RSerdeError>;
    type SerializeMap = ser::Impossible<(), RSerdeError>;
    type SerializeStruct = ser::Impossible<(), RSerdeError>;
    type SerializeStructVariant = ser::Impossible<(), RSerdeError>;

    fn serialize_bool(self, _: bool) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Logical;
        Ok(())
    }
    fn serialize_i8(self, _: i8) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Integer;
        Ok(())
    }
    fn serialize_i16(self, _: i16) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Integer;
        Ok(())
    }
    fn serialize_i32(self, _: i32) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Integer;
        Ok(())
    }
    fn serialize_i64(self, _: i64) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Real;
        Ok(())
    }
    fn serialize_u8(self, _: u8) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Integer;
        Ok(())
    }
    fn serialize_u16(self, _: u16) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Integer;
        Ok(())
    }
    fn serialize_u32(self, _: u32) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Real;
        Ok(())
    }
    fn serialize_u64(self, _: u64) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Real;
        Ok(())
    }
    fn serialize_f32(self, _: f32) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Real;
        Ok(())
    }
    fn serialize_f64(self, _: f64) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Real;
        Ok(())
    }
    fn serialize_char(self, _: char) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Character;
        Ok(())
    }
    fn serialize_str(self, _: &str) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Character;
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Generic;
        Ok(())
    }
    fn serialize_none(self) -> Result<(), RSerdeError> {
        // Keep existing type (handles Option<T> where first element is None)
        Ok(())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), RSerdeError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Generic;
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Generic;
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Character;
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<(), RSerdeError> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<(), RSerdeError> {
        self.col_type = ColumnType::Generic;
        Ok(())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, RSerdeError> {
        self.col_type = ColumnType::Generic;
        Err(RSerdeError::Message("probe complete".into()))
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, RSerdeError> {
        self.col_type = ColumnType::Generic;
        Err(RSerdeError::Message("probe complete".into()))
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, RSerdeError> {
        self.col_type = ColumnType::Generic;
        Err(RSerdeError::Message("probe complete".into()))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, RSerdeError> {
        self.col_type = ColumnType::Generic;
        Err(RSerdeError::Message("probe complete".into()))
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, RSerdeError> {
        self.col_type = ColumnType::Generic;
        Err(RSerdeError::Message("probe complete".into()))
    }
    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, RSerdeError> {
        self.col_type = ColumnType::Generic;
        Err(RSerdeError::Message("probe complete".into()))
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, RSerdeError> {
        self.col_type = ColumnType::Generic;
        Err(RSerdeError::Message("probe complete".into()))
    }
}
// endregion

// region: Column buffers

/// Keep R's compact integer storage for ordinary columns. Only a present
/// `i32::MIN` allocates extra storage, recording its row to distinguish it
/// from the identical bits of a missing cell (#1419).
#[derive(Debug, PartialEq)]
struct IntegerColumn {
    values: Vec<i32>,
    minima: Vec<usize>,
}

impl IntegerColumn {
    fn push(&mut self, value: Option<i32>) {
        if value == Some(i32::MIN) {
            self.minima.push(self.values.len());
        }
        self.values.push(value.unwrap_or(i32::MIN));
    }

    fn truncate(&mut self, len: usize) {
        self.values.truncate(len);
        self.minima
            .truncate(self.minima.partition_point(|&row| row < len));
    }

    #[cfg(feature = "rayon")]
    fn append(&mut self, other: Self) {
        let start = self.values.len();
        self.minima
            .extend(other.minima.into_iter().map(|row| start + row));
        self.values.extend(other.values);
    }
}

enum ColumnBuffer {
    Logical(Vec<i32>),
    Integer(IntegerColumn),
    Real(Vec<f64>),
    Character(Vec<Option<String>>),
    Generic(Vec<Option<SEXP>>),
}

impl ColumnBuffer {
    fn new(col_type: ColumnType, capacity: usize) -> Self {
        match col_type {
            ColumnType::Logical => ColumnBuffer::Logical(Vec::with_capacity(capacity)),
            ColumnType::Integer => ColumnBuffer::Integer(IntegerColumn {
                values: Vec::with_capacity(capacity),
                minima: Vec::new(),
            }),
            ColumnType::Real => ColumnBuffer::Real(Vec::with_capacity(capacity)),
            ColumnType::Character => ColumnBuffer::Character(Vec::with_capacity(capacity)),
            ColumnType::Generic => ColumnBuffer::Generic(Vec::with_capacity(capacity)),
        }
    }

    fn truncate(&mut self, len: usize) {
        match self {
            Self::Logical(v) => v.truncate(len),
            Self::Integer(v) => v.truncate(len),
            Self::Real(v) => v.truncate(len),
            Self::Character(v) => v.truncate(len),
            Self::Generic(v) => v.truncate(len),
        }
    }

    fn push_na(&mut self) {
        match self {
            ColumnBuffer::Logical(v) => v.push(i32::MIN),
            ColumnBuffer::Integer(v) => v.push(None),
            ColumnBuffer::Real(v) => v.push(NA_REAL),
            ColumnBuffer::Character(v) => v.push(None),
            ColumnBuffer::Generic(v) => v.push(None),
        }
    }

    fn push_value<T: ?Sized + Serialize>(
        &mut self,
        value: &T,
        roots: &mut Option<crate::ProtectPool>,
        row_roots: Option<&mut Vec<crate::ProtectKey>>,
    ) -> Result<(), RSerdeError> {
        match self {
            ColumnBuffer::Logical(v) => {
                let mut probe = ValueExtractor::default();
                value.serialize(&mut probe)?;
                v.push(match probe.value {
                    ExtractedValue::Bool(b) => i32::from(b),
                    ExtractedValue::None => i32::MIN, // NA_LOGICAL
                    _ => i32::MIN,
                });
            }
            ColumnBuffer::Integer(v) => {
                let mut probe = ValueExtractor::default();
                value.serialize(&mut probe)?;
                v.push(match probe.value {
                    ExtractedValue::Int(i) => Some(i),
                    _ => None,
                });
            }
            ColumnBuffer::Real(v) => {
                let mut probe = ValueExtractor::default();
                value.serialize(&mut probe)?;
                v.push(match probe.value {
                    ExtractedValue::Real(f) => f,
                    ExtractedValue::Int(i) => f64::from(i),
                    ExtractedValue::None => NA_REAL,
                    _ => NA_REAL,
                });
            }
            ColumnBuffer::Character(v) => {
                let mut probe = ValueExtractor::default();
                value.serialize(&mut probe)?;
                v.push(match probe.value {
                    ExtractedValue::Str(s) => Some(s),
                    ExtractedValue::None => None, // NA_character_
                    _ => None,
                });
            }
            ColumnBuffer::Generic(v) => {
                // Fall back to full serde serialization for this element.
                // The returned SEXP is freshly allocated and unrooted; root it
                // in the caller's pool so it survives the GC pressure from
                // subsequent rows' fills and from `assemble_dataframe`'s own
                // allocations. The pool exists before the value does:
                // creating it allocates.
                let roots = roots.get_or_insert_with(|| {
                    crate::ProtectPool::new(crate::ProtectPool::DEFAULT_CAPACITY)
                });
                let sexp = super::ser::RSerializer::to_sexp(value)?;
                let key = roots.insert(sexp);
                if let Some(keys) = row_roots {
                    keys.push(key);
                }
                v.push(Some(sexp));
            }
        }
        Ok(())
    }

    /// Push a value without a `ProtectScope`. Used by the parallel fill path
    /// ([`par_iter_to_dataframe`]), which runs off the R main thread where no
    /// protection scope exists and the R API must not be touched.
    ///
    /// The atomic variants are pure-Rust (they extract primitives via
    /// [`ValueExtractor`] and push into a `Vec`), so they work off-thread. The
    /// `Generic` variant calls into the R API (`RSerializer`) and therefore
    /// returns an error here — the parallel path rejects any schema containing
    /// a `Generic` column before fanning out, so this arm is unreachable in
    /// practice and exists only to make the no-scope contract total.
    #[cfg(feature = "rayon")]
    fn push_value_pure<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RSerdeError> {
        match self {
            ColumnBuffer::Generic(_) => Err(RSerdeError::Message(
                "par_iter_to_dataframe: generic (list) columns require the R main thread; \
                 use the sequential iter_to_dataframe for this schema"
                    .into(),
            )),
            // The non-Generic arms of `push_value` never use its pool, but a
            // `ProtectPool` cannot be constructed off the main thread, so the
            // atomic arms are re-implemented inline here instead.
            ColumnBuffer::Logical(v) => {
                let mut probe = ValueExtractor::default();
                value.serialize(&mut probe)?;
                v.push(match probe.value {
                    ExtractedValue::Bool(b) => i32::from(b),
                    _ => i32::MIN, // NA_LOGICAL
                });
                Ok(())
            }
            ColumnBuffer::Integer(v) => {
                let mut probe = ValueExtractor::default();
                value.serialize(&mut probe)?;
                v.push(match probe.value {
                    ExtractedValue::Int(i) => Some(i),
                    _ => None,
                });
                Ok(())
            }
            ColumnBuffer::Real(v) => {
                let mut probe = ValueExtractor::default();
                value.serialize(&mut probe)?;
                v.push(match probe.value {
                    ExtractedValue::Real(f) => f,
                    ExtractedValue::Int(i) => f64::from(i),
                    _ => NA_REAL,
                });
                Ok(())
            }
            ColumnBuffer::Character(v) => {
                let mut probe = ValueExtractor::default();
                value.serialize(&mut probe)?;
                v.push(match probe.value {
                    ExtractedValue::Str(s) => Some(s),
                    _ => None, // NA_character_
                });
                Ok(())
            }
        }
    }

    /// Append all elements of `other` onto `self`, consuming `other`.
    ///
    /// Both buffers must be the same variant (guaranteed by the parallel merge,
    /// which builds every chunk's columns from the same shared schema). Used to
    /// concat per-thread chunk buffers back into one column in row order.
    #[cfg(feature = "rayon")]
    fn append(&mut self, other: ColumnBuffer) {
        match (self, other) {
            (ColumnBuffer::Logical(a), ColumnBuffer::Logical(mut b)) => a.append(&mut b),
            (ColumnBuffer::Integer(a), ColumnBuffer::Integer(b)) => a.append(b),
            (ColumnBuffer::Real(a), ColumnBuffer::Real(mut b)) => a.append(&mut b),
            (ColumnBuffer::Character(a), ColumnBuffer::Character(mut b)) => a.append(&mut b),
            (ColumnBuffer::Generic(a), ColumnBuffer::Generic(mut b)) => a.append(&mut b),
            _ => unreachable!("ColumnBuffer::append: mismatched variants from shared schema"),
        }
    }
}
// endregion

// region: Value extraction

#[derive(Default)]
struct ValueExtractor {
    value: ExtractedValue,
}

#[derive(Default)]
enum ExtractedValue {
    #[default]
    None,
    Bool(bool),
    Int(i32),
    Real(f64),
    Str(String),
}

/// A row map's key supplies an R column name.
fn column_key<K: ?Sized + Serialize>(key: &K) -> Result<String, RSerdeError> {
    let mut extractor = ValueExtractor::default();
    key.serialize(&mut extractor)?;
    match extractor.value {
        ExtractedValue::Str(name) => Ok(name),
        _ => Err(RSerdeError::NonStringKey),
    }
}

impl ser::Serializer for &mut ValueExtractor {
    type Ok = ();
    type Error = RSerdeError;
    type SerializeSeq = ser::Impossible<(), RSerdeError>;
    type SerializeTuple = ser::Impossible<(), RSerdeError>;
    type SerializeTupleStruct = ser::Impossible<(), RSerdeError>;
    type SerializeTupleVariant = ser::Impossible<(), RSerdeError>;
    type SerializeMap = ser::Impossible<(), RSerdeError>;
    type SerializeStruct = ser::Impossible<(), RSerdeError>;
    type SerializeStructVariant = ser::Impossible<(), RSerdeError>;

    fn serialize_bool(self, v: bool) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Bool(v);
        Ok(())
    }
    fn serialize_i8(self, v: i8) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Int(i32::from(v));
        Ok(())
    }
    fn serialize_i16(self, v: i16) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Int(i32::from(v));
        Ok(())
    }
    fn serialize_i32(self, v: i32) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Int(v);
        Ok(())
    }
    fn serialize_i64(self, v: i64) -> Result<(), RSerdeError> {
        let double = v as f64;
        if double as i128 != i128::from(v) {
            return Err(RSerdeError::Overflow {
                from: "i64",
                to: "f64",
            });
        }
        self.value = ExtractedValue::Real(double);
        Ok(())
    }
    fn serialize_u8(self, v: u8) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Int(i32::from(v));
        Ok(())
    }
    fn serialize_u16(self, v: u16) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Int(i32::from(v));
        Ok(())
    }
    fn serialize_u32(self, v: u32) -> Result<(), RSerdeError> {
        if let Ok(i) = i32::try_from(v) {
            self.value = ExtractedValue::Int(i);
        } else {
            self.value = ExtractedValue::Real(f64::from(v));
        }
        Ok(())
    }
    fn serialize_u64(self, v: u64) -> Result<(), RSerdeError> {
        let double = v as f64;
        if double as u128 != u128::from(v) {
            return Err(RSerdeError::Overflow {
                from: "u64",
                to: "f64",
            });
        }
        self.value = ExtractedValue::Real(double);
        Ok(())
    }
    fn serialize_f32(self, v: f32) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Real(f64::from(v));
        Ok(())
    }
    fn serialize_f64(self, v: f64) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Real(v);
        Ok(())
    }
    fn serialize_char(self, v: char) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Str(v.to_string());
        Ok(())
    }
    fn serialize_str(self, v: &str) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Str(v.to_string());
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_none(self) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::None;
        Ok(())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), RSerdeError> {
        value.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::None;
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::None;
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        v: &'static str,
    ) -> Result<(), RSerdeError> {
        self.value = ExtractedValue::Str(v.to_string());
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<(), RSerdeError> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &T,
    ) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, RSerdeError> {
        Err(RSerdeError::Message(
            "compound type in value extractor".into(),
        ))
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, RSerdeError> {
        Err(RSerdeError::Message(
            "compound type in value extractor".into(),
        ))
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, RSerdeError> {
        Err(RSerdeError::Message(
            "compound type in value extractor".into(),
        ))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, RSerdeError> {
        Err(RSerdeError::Message(
            "compound type in value extractor".into(),
        ))
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, RSerdeError> {
        Err(RSerdeError::Message(
            "compound type in value extractor".into(),
        ))
    }
    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, RSerdeError> {
        Err(RSerdeError::Message(
            "compound type in value extractor".into(),
        ))
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, RSerdeError> {
        Err(RSerdeError::Message(
            "compound type in value extractor".into(),
        ))
    }
}
// endregion

// region: Column filling (name-based, handles skip_serializing_if)

/// Column filler. Dispatches each field by name to the correct column(s).
///
/// When `is_top_level` is true, this is the top-level row filler: `pad_unfilled`
/// resets filled flags for the next row. When false, this is a sub-filler for
/// nested struct fields: `pad_unfilled` marks columns as filled (the top-level
/// filler handles the reset), and `serialize_some`/`serialize_none` support
/// Option-wrapped nested structs with NA-fill logic.
struct ColumnFiller<'a> {
    columns: &'a mut [ColumnBuffer],
    field_map: &'a FieldMap,
    filled: &'a mut Vec<bool>,
    col_start: usize,
    col_count: usize,
    is_top_level: bool,
    pending_key: Option<String>,
    roots: &'a mut Option<crate::ProtectPool>,
    row_roots: Option<&'a mut Vec<crate::ProtectKey>>,
    /// When true, fields not in the schema produce an error instead of being
    /// silently ignored. `SerdeRowBuilder` sets this to enforce first-row
    /// schema; `vec_to_dataframe` leaves it false because its
    /// schema is the union of all rows (so misses can't happen).
    strict: bool,
}

impl ColumnFiller<'_> {
    fn fill_field<T: ?Sized + Serialize>(
        &mut self,
        key: &str,
        value: &T,
    ) -> Result<(), RSerdeError> {
        match self.field_map.map.get(key) {
            Some(FieldMapping::Scalar { col_idx }) => {
                self.columns[*col_idx].push_value(
                    value,
                    self.roots,
                    self.row_roots.as_deref_mut(),
                )?;
                self.filled[*col_idx] = true;
            }
            Some(FieldMapping::Compound {
                sub_fields,
                col_start,
                col_count,
                ..
            }) => {
                let sub = ColumnFiller {
                    columns: self.columns,
                    field_map: sub_fields,
                    filled: self.filled,
                    col_start: *col_start,
                    col_count: *col_count,
                    is_top_level: false,
                    pending_key: None,
                    roots: self.roots,
                    row_roots: self.row_roots.as_deref_mut(),
                    strict: self.strict,
                };
                value.serialize(sub)?;
            }
            None => {
                // Field not in schema. The union-schema path (from_rows) never
                // hits this because the schema absorbed every row's keys; the
                // streaming path (SerdeRowBuilder, strict=true) does, when a
                // later row introduces a new field.
                if self.strict {
                    return Err(RSerdeError::Message(format!(
                        "SerdeRowBuilder: row introduced field {key:?} not in initial schema"
                    )));
                }
            }
        }
        Ok(())
    }

    fn pad_unfilled(&mut self) {
        let start = self.field_map.col_start;
        let end = start + self.field_map.total_cols;
        if self.is_top_level {
            for i in start..end {
                if !self.filled[i] {
                    self.columns[i].push_na();
                }
                self.filled[i] = false; // reset for next row
            }
        } else {
            for i in start..end {
                if !self.filled[i] {
                    self.columns[i].push_na();
                }
                // Don't reset — the top-level filler handles reset
                self.filled[i] = true;
            }
        }
    }
}

impl<'a> ser::Serializer for ColumnFiller<'a> {
    type Ok = ();
    type Error = RSerdeError;
    type SerializeSeq = ser::Impossible<(), RSerdeError>;
    type SerializeTuple = ser::Impossible<(), RSerdeError>;
    type SerializeTupleStruct = ser::Impossible<(), RSerdeError>;
    type SerializeTupleVariant = ser::Impossible<(), RSerdeError>;
    type SerializeMap = Self;
    type SerializeStruct = Self;
    type SerializeStructVariant = ser::Impossible<(), RSerdeError>;

    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(self)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, RSerdeError> {
        Ok(self)
    }

    fn serialize_some<T: ?Sized + Serialize>(self, value: &T) -> Result<(), RSerdeError> {
        if self.is_top_level {
            return Err(RSerdeError::Message("expected struct".into()));
        }
        value.serialize(self)
    }
    fn serialize_none(self) -> Result<(), RSerdeError> {
        if self.is_top_level {
            return Err(RSerdeError::Message("expected struct".into()));
        }
        // Fill all columns owned by this sub-filler with NA
        for i in self.col_start..self.col_start + self.col_count {
            self.columns[i].push_na();
            self.filled[i] = true;
        }
        Ok(())
    }

    reject_non_struct!(@primitives "expected struct");
}

impl ser::SerializeStruct for ColumnFiller<'_> {
    type Ok = ();
    type Error = RSerdeError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RSerdeError> {
        self.fill_field(key, value)
    }

    fn end(mut self) -> Result<(), RSerdeError> {
        self.pad_unfilled();
        Ok(())
    }
}

impl ser::SerializeMap for ColumnFiller<'_> {
    type Ok = ();
    type Error = RSerdeError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), RSerdeError> {
        self.pending_key = Some(column_key(key)?);
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RSerdeError> {
        let key = self.pending_key.take().unwrap_or_default();
        self.fill_field(&key, value)
    }

    fn end(mut self) -> Result<(), RSerdeError> {
        self.pad_unfilled();
        Ok(())
    }
}
// endregion

// region: Data.frame assembly

/// Build an empty R data.frame (0 rows, 0 columns).
fn empty_dataframe() -> SEXP {
    unsafe {
        let scope = crate::ProtectScope::new();
        let list = crate::ListBuilder::new(&scope, 0).into_sexp();

        // Set class = "data.frame"
        list.set_class(crate::cached_class::data_frame_class_sexp());

        // Set compact row.names: c(NA_integer_, 0)
        let (row_names, rn) = crate::into_r::alloc_r_vector::<i32>(2);
        scope.protect_raw(row_names);
        rn[0].write(i32::MIN); // NA_integer_
        rn[1].write(0);
        list.set_row_names(row_names);

        list
    }
}

/// Assemble column buffers into an R data.frame SEXP.
///
/// # Safety
///
/// Must be called from the R main thread. All column buffers must have
/// exactly `nrow` elements.
unsafe fn assemble_dataframe(fields: &[FieldInfo], columns: &[ColumnBuffer], nrow: usize) -> SEXP {
    let ncol: usize = fields.len();

    unsafe {
        let scope = crate::ProtectScope::new();
        let builder = crate::ListBuilder::new(&scope, ncol);
        let list = builder.as_sexp();

        // Build each column and set into list. `set_protected` protects the
        // freshly-built column SEXP across `set_vector_elt`, then drops the
        // guard once the parent VECSXP owns it — balancing automatically.
        for (i, col) in columns.iter().enumerate() {
            let idx: isize = i.try_into().expect("column index exceeds isize::MAX");
            let col_sexp = column_to_sexp(col, nrow);
            builder.set_protected(idx, col_sexp);
        }

        // Set names. `StrVecBuilder` allocates the STRSXP rooted in `scope`.
        let names_builder = crate::StrVecBuilder::new(&scope, ncol);
        for (i, field) in fields.iter().enumerate() {
            let idx: isize = i.try_into().expect("field index exceeds isize::MAX");
            names_builder.set_str(idx, &field.name);
        }
        list.set_names(names_builder.into_sexp());

        // Set class = "data.frame"
        list.set_class(crate::cached_class::data_frame_class_sexp());

        // Set compact row.names: c(NA_integer_, -nrow)
        let (row_names, rn) = crate::into_r::alloc_r_vector::<i32>(2);
        scope.protect_raw(row_names);
        rn[0].write(i32::MIN); // NA_integer_
        rn[1].write(-i32::try_from(nrow).expect("data.frame row count exceeds i32::MAX"));
        list.set_row_names(row_names);

        list
    }
}

/// Convert a single column buffer into an R SEXP vector.
unsafe fn column_to_sexp(col: &ColumnBuffer, nrow: usize) -> SEXP {
    use crate::into_r::alloc_r_vector;

    unsafe {
        match col {
            ColumnBuffer::Logical(v) => {
                let (sexp, dst) = alloc_r_vector::<crate::RLogical>(nrow);
                for (slot, &value) in dst.iter_mut().zip(v) {
                    slot.write(crate::RLogical::from_i32(value));
                }
                sexp
            }
            ColumnBuffer::Integer(v) if v.minima.is_empty() => {
                crate::IntoR::into_sexp(v.values.as_slice())
            }
            ColumnBuffer::Integer(v) => {
                let (sexp, dst) = alloc_r_vector::<f64>(nrow);
                for (slot, &value) in dst.iter_mut().zip(&v.values) {
                    slot.write(if value == i32::MIN {
                        NA_REAL
                    } else {
                        f64::from(value)
                    });
                }
                // Restore just the present minima, leaving missing cells as NA.
                for &row in &v.minima {
                    dst[row].write(f64::from(i32::MIN));
                }
                sexp
            }
            ColumnBuffer::Real(v) => {
                let (sexp, dst) = alloc_r_vector::<f64>(nrow);
                for (slot, &value) in dst.iter_mut().zip(v) {
                    slot.write(value);
                }
                sexp
            }
            ColumnBuffer::Character(v) => {
                let nrow_r: isize = nrow.try_into().expect("nrow exceeds isize::MAX");
                // PROTECT discipline: SEXP::charsxp (Rf_mkCharLenCE) allocates
                // and can trigger GC under gctorture, which would reclaim our
                // unprotected STRSXP. The OwnedProtect guard protects the
                // freshly-allocated STRSXP and drops (UNPROTECT(1)) on return.
                let guard = crate::OwnedProtect::new(SEXP::alloc(SEXPTYPE::STRSXP, nrow_r));
                let sexp = guard.get();
                for (i, val) in v.iter().enumerate() {
                    let idx: isize = i.try_into().expect("index exceeds isize::MAX");
                    match val {
                        // Preserve the R_BlankString short-circuit: skips the
                        // CHARSXP hash-lookup on the interned empty string.
                        Some(s) if s.is_empty() => {
                            sexp.set_string_elt(idx, SEXP::blank_string());
                        }
                        Some(s) => {
                            sexp.set_string_elt(idx, SEXP::charsxp(s));
                        }
                        None => {
                            sexp.set_string_elt(idx, SEXP::na_string());
                        }
                    }
                }
                sexp
            }
            ColumnBuffer::Generic(v) => {
                let nrow_r: isize = nrow.try_into().expect("nrow exceeds isize::MAX");
                // If every entry is None or Some(NULL) — meaning all rows had
                // `Option<T> = None` (which serializes as NULL) or the column
                // was always NA-padded — emit a logical NA vector instead of
                // list(NULL, …).  R coerces logical NA to the surrounding type
                // on first use, so this is invisible downstream:
                //   c(NA, 1L) → integer,  c(NA, "x") → character, etc.
                //
                // `push_na` (pad for missing rows) stores `None`.
                // `push_value(&None::<T>)` stores `Some(SEXP::nil())` via
                // RSerializer::serialize_none.
                // Both are "NA-like" in the generic-list context.
                let all_null = v.iter().all(|e| match e {
                    None => true,
                    Some(s) => s.is_nil(),
                });
                if all_null {
                    let (sexp, dst) = alloc_r_vector::<crate::RLogical>(nrow);
                    for slot in dst.iter_mut() {
                        slot.write(crate::RLogical::NA);
                    }
                    return sexp;
                }
                // No allocation occurs in the loop below — every element is a
                // pre-existing SEXP from the buffer or the R_NilValue singleton
                // — so the freshly-allocated VECSXP needs no protection here.
                let sexp = SEXP::alloc(SEXPTYPE::VECSXP, nrow_r);
                for (i, val) in v.iter().enumerate() {
                    let idx: isize = i.try_into().expect("index exceeds isize::MAX");
                    if let Some(elem) = val {
                        sexp.set_vector_elt(idx, *elem);
                    } else {
                        sexp.set_vector_elt(idx, SEXP::nil());
                    }
                }
                sexp
            }
        }
    }
}
// endregion

// region: Enum split (vec_to_dataframe_split)

struct VariantInfo {
    name: String,
    is_unit: bool,
    tag_field: Option<String>,
}

// region: VariantNameExtractor

#[derive(Default)]
struct VariantNameExtractor {
    name: Option<String>,
    is_unit: bool,
    tag_field: Option<String>,
    /// Set when the value serialized via `serialize_none` (an `Option::None`).
    /// Lets a single extraction pass distinguish `None` (no variant, NA-fill)
    /// from a genuine non-enum value without a second probe serializer.
    is_none: bool,
}

struct NoopStructVariant;
impl ser::SerializeStructVariant for NoopStructVariant {
    type Ok = ();
    type Error = RSerdeError;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        _: &'static str,
        _: &T,
    ) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn end(self) -> Result<(), RSerdeError> {
        Ok(())
    }
}

struct NoopTupleVariant;
impl ser::SerializeTupleVariant for NoopTupleVariant {
    type Ok = ();
    type Error = RSerdeError;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, _: &T) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn end(self) -> Result<(), RSerdeError> {
        Ok(())
    }
}

struct TagStructCapture<'a> {
    parent: &'a mut VariantNameExtractor,
    first_done: bool,
}

impl ser::SerializeStruct for TagStructCapture<'_> {
    type Ok = ();
    type Error = RSerdeError;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), RSerdeError> {
        if !self.first_done {
            self.first_done = true;
            let mut ve = ValueExtractor::default();
            value.serialize(&mut ve)?;
            if let ExtractedValue::Str(s) = ve.value {
                self.parent.name = Some(s);
                self.parent.tag_field = Some(key.to_string());
            }
        }
        Ok(())
    }

    fn end(self) -> Result<(), RSerdeError> {
        Ok(())
    }
}

// Defends against custom `Serialize` impls that emit internally-tagged enums via
// `serialize_map` rather than `serialize_struct`. `#[derive(Serialize)]` always
// uses `serialize_struct` for internally-tagged enums, so this path doesn't fire
// for derive-generated impls — but hand-written serializers may use a map.
struct TagMapCapture<'a> {
    parent: &'a mut VariantNameExtractor,
    pending_key: Option<String>,
    first_done: bool,
}

impl ser::SerializeMap for TagMapCapture<'_> {
    type Ok = ();
    type Error = RSerdeError;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), RSerdeError> {
        if !self.first_done {
            self.pending_key = Some(column_key(key)?);
        }
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), RSerdeError> {
        if !self.first_done {
            self.first_done = true;
            let key = self.pending_key.take().unwrap_or_default();
            let mut ve = ValueExtractor::default();
            value.serialize(&mut ve)?;
            if let ExtractedValue::Str(s) = ve.value {
                self.parent.name = Some(s);
                self.parent.tag_field = Some(key);
            }
        }
        Ok(())
    }

    fn end(self) -> Result<(), RSerdeError> {
        Ok(())
    }
}

impl<'a> ser::Serializer for &'a mut VariantNameExtractor {
    type Ok = ();
    type Error = RSerdeError;
    type SerializeSeq = ser::Impossible<(), RSerdeError>;
    type SerializeTuple = ser::Impossible<(), RSerdeError>;
    type SerializeTupleStruct = ser::Impossible<(), RSerdeError>;
    type SerializeTupleVariant = NoopTupleVariant;
    type SerializeMap = TagMapCapture<'a>;
    type SerializeStruct = TagStructCapture<'a>;
    type SerializeStructVariant = NoopStructVariant;

    fn serialize_bool(self, _: bool) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_i8(self, _: i8) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_i16(self, _: i16) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_i32(self, _: i32) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_i64(self, _: i64) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_u8(self, _: u8) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_u16(self, _: u16) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_u32(self, _: u32) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_u64(self, _: u64) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_f32(self, _: f32) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_f64(self, _: f64) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_char(self, _: char) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_str(self, _: &str) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_none(self) -> Result<(), RSerdeError> {
        self.is_none = true;
        Ok(())
    }
    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<(), RSerdeError> {
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), RSerdeError> {
        Ok(())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<(), RSerdeError> {
        self.name = Some(variant.to_string());
        self.is_unit = true;
        Ok(())
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<(), RSerdeError> {
        v.serialize(self)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: &T,
    ) -> Result<(), RSerdeError> {
        self.name = Some(variant.to_string());
        Ok(())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, RSerdeError> {
        Err(RSerdeError::Message(
            "expected an enum, found a sequence".into(),
        ))
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, RSerdeError> {
        Err(RSerdeError::Message(
            "expected an enum, found a tuple".into(),
        ))
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, RSerdeError> {
        Err(RSerdeError::Message(
            "expected an enum, found a tuple struct".into(),
        ))
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, RSerdeError> {
        self.name = Some(variant.to_string());
        Ok(NoopTupleVariant)
    }
    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, RSerdeError> {
        Ok(TagMapCapture {
            parent: self,
            pending_key: None,
            first_done: false,
        })
    }
    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, RSerdeError> {
        Ok(TagStructCapture {
            parent: self,
            first_done: false,
        })
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, RSerdeError> {
        self.name = Some(variant.to_string());
        Ok(NoopStructVariant)
    }
}
// endregion

// region: VariantStrippingSerializer

struct VariantPayload<T>(T);

impl<T: Serialize> Serialize for VariantPayload<T> {
    fn serialize<S: ser::Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(VariantStrippingSerializer { inner: s })
    }
}

struct VariantStrippingSerializer<S: ser::Serializer> {
    inner: S,
}

struct VariantAsStruct<S: ser::SerializeStruct>(S);

impl<S: ser::SerializeStruct> ser::SerializeStructVariant for VariantAsStruct<S> {
    type Ok = S::Ok;
    type Error = S::Error;
    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), S::Error> {
        self.0.serialize_field(key, value)
    }
    fn end(self) -> Result<S::Ok, S::Error> {
        self.0.end()
    }
}

struct VariantAsTupleStruct<S: ser::SerializeTupleStruct>(S);

impl<S: ser::SerializeTupleStruct> ser::SerializeTupleVariant for VariantAsTupleStruct<S> {
    type Ok = S::Ok;
    type Error = S::Error;
    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), S::Error> {
        self.0.serialize_field(value)
    }
    fn end(self) -> Result<S::Ok, S::Error> {
        self.0.end()
    }
}

impl<S: ser::Serializer> ser::Serializer for VariantStrippingSerializer<S> {
    type Ok = S::Ok;
    type Error = S::Error;
    type SerializeSeq = S::SerializeSeq;
    type SerializeTuple = S::SerializeTuple;
    type SerializeTupleStruct = S::SerializeTupleStruct;
    type SerializeTupleVariant = VariantAsTupleStruct<S::SerializeTupleStruct>;
    type SerializeMap = S::SerializeMap;
    type SerializeStruct = S::SerializeStruct;
    type SerializeStructVariant = VariantAsStruct<S::SerializeStruct>;

    fn serialize_bool(self, v: bool) -> Result<S::Ok, S::Error> {
        self.inner.serialize_bool(v)
    }
    fn serialize_i8(self, v: i8) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i8(v)
    }
    fn serialize_i16(self, v: i16) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i16(v)
    }
    fn serialize_i32(self, v: i32) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i32(v)
    }
    fn serialize_i64(self, v: i64) -> Result<S::Ok, S::Error> {
        self.inner.serialize_i64(v)
    }
    fn serialize_u8(self, v: u8) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u8(v)
    }
    fn serialize_u16(self, v: u16) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u16(v)
    }
    fn serialize_u32(self, v: u32) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u32(v)
    }
    fn serialize_u64(self, v: u64) -> Result<S::Ok, S::Error> {
        self.inner.serialize_u64(v)
    }
    fn serialize_f32(self, v: f32) -> Result<S::Ok, S::Error> {
        self.inner.serialize_f32(v)
    }
    fn serialize_f64(self, v: f64) -> Result<S::Ok, S::Error> {
        self.inner.serialize_f64(v)
    }
    fn serialize_char(self, v: char) -> Result<S::Ok, S::Error> {
        self.inner.serialize_char(v)
    }
    fn serialize_str(self, v: &str) -> Result<S::Ok, S::Error> {
        self.inner.serialize_str(v)
    }
    fn serialize_bytes(self, v: &[u8]) -> Result<S::Ok, S::Error> {
        self.inner.serialize_bytes(v)
    }
    fn serialize_none(self) -> Result<S::Ok, S::Error> {
        self.inner.serialize_none()
    }
    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<S::Ok, S::Error> {
        self.inner.serialize_some(v)
    }
    fn serialize_unit(self) -> Result<S::Ok, S::Error> {
        self.inner.serialize_unit()
    }
    fn serialize_unit_struct(self, name: &'static str) -> Result<S::Ok, S::Error> {
        self.inner.serialize_unit_struct(name)
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
    ) -> Result<S::Ok, S::Error> {
        self.inner.serialize_unit_struct(variant)
    }
    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        name: &'static str,
        v: &T,
    ) -> Result<S::Ok, S::Error> {
        self.inner.serialize_newtype_struct(name, v)
    }
    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        v: &T,
    ) -> Result<S::Ok, S::Error> {
        v.serialize(self.inner)
    }
    fn serialize_seq(self, len: Option<usize>) -> Result<S::SerializeSeq, S::Error> {
        self.inner.serialize_seq(len)
    }
    fn serialize_tuple(self, len: usize) -> Result<S::SerializeTuple, S::Error> {
        self.inner.serialize_tuple(len)
    }
    fn serialize_tuple_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<S::SerializeTupleStruct, S::Error> {
        self.inner.serialize_tuple_struct(name, len)
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeTupleVariant, S::Error> {
        let ts = self.inner.serialize_tuple_struct(variant, len)?;
        Ok(VariantAsTupleStruct(ts))
    }
    fn serialize_map(self, len: Option<usize>) -> Result<S::SerializeMap, S::Error> {
        self.inner.serialize_map(len)
    }
    fn serialize_struct(
        self,
        name: &'static str,
        len: usize,
    ) -> Result<S::SerializeStruct, S::Error> {
        self.inner.serialize_struct(name, len)
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        variant: &'static str,
        len: usize,
    ) -> Result<Self::SerializeStructVariant, S::Error> {
        let s = self.inner.serialize_struct(variant, len)?;
        Ok(VariantAsStruct(s))
    }
}
// endregion

// region: 0-column data.frame for unit variants

fn unit_variant_dataframe(nrow: usize) -> SEXP {
    unsafe {
        let scope = crate::ProtectScope::new();
        let list = crate::ListBuilder::new(&scope, 0).into_sexp();
        list.set_class(crate::cached_class::data_frame_class_sexp());
        let (row_names, rn) = crate::into_r::alloc_r_vector::<i32>(2);
        scope.protect_raw(row_names);
        rn[0].write(i32::MIN);
        rn[1].write(-i32::try_from(nrow).expect("nrow overflow"));
        list.set_row_names(row_names);
        list
    }
}
// endregion

// region: vec_to_dataframe_split

/// Output-shape selector for [`vec_to_dataframe_split`].
///
/// Configures whether per-variant data.frames carry an explicit variant-tag
/// column, and whether the result is one list per variant or a single
/// collated data.frame with the variant name on every row.
///
/// The variant name on the R side is whatever serde emits (PascalCase by
/// default). Override with `#[serde(rename_all = "snake_case")]` (or
/// similar) on the enum definition.
pub enum SplitShape {
    /// `list(VariantA = df, VariantB = df, …)` — historical behaviour.
    ///
    /// Single-variant input short-circuits to a bare data.frame instead of a
    /// one-element list. Per-variant data.frames do not carry the variant
    /// name — it lives on the list-element name.
    PerVariantList,

    /// Same shape as [`PerVariantList`](Self::PerVariantList) but each
    /// per-variant data.frame gets a leading column whose name is
    /// `column` and whose values are the variant name repeated nrow times.
    ///
    /// Use when the per-variant data.frame is going to be passed through
    /// `bind_rows` / `rbind` downstream and the variant tag needs to
    /// survive that pass.
    PerVariantListWithTag { column: String },

    /// Single collated data.frame containing the union of every variant's
    /// fields plus a leading variant-tag column named `column`. Fields
    /// belonging to other variants land as NA per row.
    ///
    /// Returns an error on empty input — the variant set is unknowable
    /// from zero rows so the union schema cannot be inferred.
    Collated { column: String },
}

/// Partition a slice of serializable enum rows into per-variant data.frames.
///
/// The output shape is selected via [`SplitShape`]:
///
/// - [`PerVariantList`](SplitShape::PerVariantList) returns the historical
///   `list(VariantA = df, …)` shape (single-variant short-circuit to a
///   bare data.frame).
/// - [`PerVariantListWithTag`](SplitShape::PerVariantListWithTag) is the
///   same shape but each per-variant data.frame carries a leading
///   variant-tag column. Use when downstream `rbind`/`bind_rows` needs
///   the tag to survive.
/// - [`Collated`](SplitShape::Collated) returns one data.frame with all
///   variants stacked, plus a leading variant-tag column. Other-variant
///   fields are NA-filled per row.
///
/// Each variant's per-variant data.frame contains only that variant's
/// fields. For internally-tagged enums (`#[serde(tag = "...")]`), the
/// implicit tag column is dropped from each partition before any explicit
/// tag column is added back.
///
/// Variant-name casing: whatever serde emits. PascalCase by default;
/// override with `#[serde(rename_all = "snake_case")]` on the enum.
///
/// # Errors
///
/// - Any row serializes without a variant name (i.e. it's not an enum) —
///   use [`vec_to_dataframe`] for plain structs instead.
/// - [`Collated`](SplitShape::Collated) on empty input — the variant set
///   is unknowable.
/// - Underlying column-buffer assembly fails.
pub fn vec_to_dataframe_split<T: Serialize>(
    rows: &[T],
    shape: SplitShape,
) -> Result<DataFrameShape, RSerdeError> {
    if rows.is_empty() {
        return match shape {
            SplitShape::PerVariantList | SplitShape::PerVariantListWithTag { .. } => {
                Ok(DataFrameShape::PerVariantList(Vec::new()))
            }
            SplitShape::Collated { .. } => Err(RSerdeError::Message(
                "vec_to_dataframe_split(Collated): empty input — variant set is unknowable".into(),
            )),
        };
    }

    // Phase 1: extract variant info for each row.
    let mut infos = Vec::with_capacity(rows.len());
    for row in rows {
        let mut ext = VariantNameExtractor::default();
        row.serialize(&mut ext)?;
        let name = ext.name.ok_or_else(|| RSerdeError::Message(
            "vec_to_dataframe_split: row has no variant — use vec_to_dataframe for plain structs".into(),
        ))?;
        infos.push(VariantInfo {
            name,
            is_unit: ext.is_unit,
            tag_field: ext.tag_field,
        });
    }

    // Detect internally-tagged enum style from the first row carrying one.
    let tag_field: Option<&str> = infos.iter().find_map(|i| i.tag_field.as_deref());

    match shape {
        SplitShape::Collated { column } => {
            // One data.frame, union schema across variants, leading tag column.
            // We synthesize TaggedVariantRow wrappers that emit the tag column
            // first and then route the row's payload through the existing
            // variant-stripping serializer so externally-tagged enums work too.
            let wrapped: Vec<TaggedVariantRow<'_, T>> = rows
                .iter()
                .zip(infos.iter())
                .map(|(row, info)| TaggedVariantRow {
                    tag_column: column.as_str(),
                    tag_value: info.name.as_str(),
                    inner: row,
                    tag_field: tag_field.map(str::to_string),
                })
                .collect();
            // `DataFrameShape::Bare` carries the owned, GC-rooted handle
            // (#1265) — the frame stays rooted for as long as the caller
            // holds the shape.
            Ok(DataFrameShape::Bare(vec_to_dataframe(&wrapped)?))
        }
        SplitShape::PerVariantList | SplitShape::PerVariantListWithTag { .. } => {
            // Group indices by variant name (preserve first-seen order).
            let mut groups: Vec<(String, Vec<usize>)> = Vec::new();
            for (i, info) in infos.iter().enumerate() {
                if let Some(grp) = groups.iter_mut().find(|(n, _)| n == &info.name) {
                    grp.1.push(i);
                } else {
                    groups.push((info.name.clone(), vec![i]));
                }
            }

            let tag_column: Option<String> = match &shape {
                SplitShape::PerVariantListWithTag { column } => Some(column.clone()),
                _ => None,
            };

            // Build per-partition data.frames. We don't use NamedListBuilder
            // here because the return shape exposes individual owned frames.
            // Single-variant short-circuit needs to inspect the count below.
            //
            // Each partition rides in an owned, GC-rooted `BuiltDataFrame`
            // (#1265): later iterations allocate (vec_to_dataframe,
            // make_strsxp_repeat, prepend_column), and the handles keep
            // earlier partitions reachable — no ProtectScope re-rooting
            // dance, and the roots travel with the returned shape instead of
            // releasing when this fn returns.
            let mut partitions: Vec<(String, BuiltDataFrame)> = Vec::with_capacity(groups.len());

            for (name, indices) in &groups {
                let is_unit = infos[indices[0]].is_unit;

                let df: BuiltDataFrame = if is_unit {
                    let sexp = unit_variant_dataframe(indices.len());
                    // SAFETY: `unit_variant_dataframe` returns a well-formed,
                    // freshly-built data.frame SEXP; rooting is immediate (no
                    // allocation before `R_PreserveObject`).
                    unsafe { BuiltDataFrame::adopt_sexp(sexp) }
                } else if tag_field.is_some() {
                    let refs: Vec<&T> = indices.iter().map(|&i| &rows[i]).collect();
                    let built = vec_to_dataframe(&refs)?;
                    if let Some(tf) = tag_field {
                        // `drop` (the inherent `BuiltDataFrame` forward, #1247)
                        // consumes `built` and returns a rooted handle for the
                        // edited frame.
                        built.drop(tf)
                    } else {
                        built
                    }
                } else {
                    let wrapped: Vec<VariantPayload<&T>> =
                        indices.iter().map(|&i| VariantPayload(&rows[i])).collect();
                    vec_to_dataframe(&wrapped)?
                };

                let df = if let Some(col_name) = tag_column.as_deref() {
                    // SAFETY: R main thread. `make_strsxp_repeat` returns an
                    // unprotected STRSXP; protect across `prepend_column`'s
                    // internal allocations (drop → alloc_list → alloc_strsxp).
                    let tag_protect = unsafe {
                        crate::OwnedProtect::new(make_strsxp_repeat(name, indices.len()))
                    };
                    // `prepend_column` (the inherent forward, #1247) consumes
                    // `df` — whose root keeps the input frame reachable
                    // throughout the edit — and returns a rooted handle for
                    // the tagged frame. `tag_protect` drops right after.
                    df.prepend_column(col_name, *tag_protect)
                } else {
                    df
                };

                partitions.push((name.clone(), df));
            }

            // Single-variant short-circuit: collapse to a bare data.frame. The
            // variant name lives in the tag column already if requested; for
            // PerVariantList it lives on neither side (historical behaviour).
            if partitions.len() == 1 {
                let (_name, df) = partitions.into_iter().next().expect("len == 1");
                Ok(DataFrameShape::Bare(df))
            } else {
                Ok(DataFrameShape::PerVariantList(partitions))
            }
        }
    }
}

/// Allocate a STRSXP of length `n` filled with `value`.
///
/// # Safety
///
/// Must be called from the R main thread.
unsafe fn make_strsxp_repeat(value: &str, n: usize) -> SEXP {
    unsafe {
        let n_r: isize = n.try_into().expect("nrow exceeds isize::MAX");
        // Protect the freshly-allocated STRSXP across `SEXP::charsxp`
        // (Rf_mkCharLenCE) — which can trigger GC under gctorture. The
        // OwnedProtect guard drops (UNPROTECT(1)) on return.
        let guard = crate::OwnedProtect::new(SEXP::alloc(SEXPTYPE::STRSXP, n_r));
        let sexp = guard.get();
        // Allocate the CHARSXP exactly once, then reuse it for every slot.
        // Preserve the R_BlankString short-circuit for the empty string.
        let charsxp = if value.is_empty() {
            SEXP::blank_string()
        } else {
            SEXP::charsxp(value)
        };
        for i in 0..n_r {
            sexp.set_string_elt(i, charsxp);
        }
        sexp
    }
}
// endregion
// endregion

// region: TaggedVariantRow (collated emit for vec_to_dataframe_split + result_to_dataframe)

/// Wrapper that prepends a `(tag_column, tag_value)` field to a struct row
/// when serialized through the columnar pipeline.
///
/// For externally-tagged enums (the default) the inner row goes through
/// [`VariantStrippingSerializer`] to flatten `Variant { fields… }` into a
/// plain struct so schema discovery sees the fields directly. For
/// internally-tagged enums the implicit tag field is captured but the
/// caller is expected to suppress it by routing through
/// `SuppressFieldSerializer` (we use the existing tag-drop on the
/// resulting data.frame instead).
struct TaggedVariantRow<'a, T> {
    tag_column: &'a str,
    tag_value: &'a str,
    inner: &'a T,
    /// `Some(field_name)` for internally-tagged enums — that field will be
    /// suppressed in the emitted struct so it doesn't collide with the
    /// explicit `tag_column`.
    tag_field: Option<String>,
}

impl<T: Serialize> Serialize for TaggedVariantRow<'_, T> {
    fn serialize<S: ser::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        // We don't know the inner struct's field count up front, but
        // serialize_struct accepts a hint — use a reasonable upper bound
        // (the value is advisory).
        use ser::SerializeMap as _;
        // Use a map under the hood: the columnar discoverer treats both
        // serialize_struct and serialize_map as struct-like input. Maps
        // give us the freedom to forward arbitrary inner field counts.
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry(self.tag_column, self.tag_value)?;
        // Re-emit the inner row's fields. We funnel them through a
        // serializer that strips the variant wrapper (externally-tagged
        // enums) and skips the implicit tag field (internally-tagged).
        let routed = RoutedInner {
            inner: self.inner,
            suppress_field: self.tag_field.as_deref(),
        };
        // RoutedInner emits its serialize_struct via map.serialize_entry,
        // so we don't need to call serialize_entry per field here.
        routed.serialize_into_map(&mut map)?;
        map.end()
    }
}

/// Internal carrier that emits the inner row's fields one-by-one into a
/// parent serde map.
struct RoutedInner<'a, T> {
    inner: &'a T,
    suppress_field: Option<&'a str>,
}

impl<T: Serialize> RoutedInner<'_, T> {
    fn serialize_into_map<M: ser::SerializeMap>(&self, map: &mut M) -> Result<(), M::Error> {
        // Drive the inner Serialize through a forwarder that captures each
        // (key, value) and forwards it to the parent map.
        let forwarder = MapForwarder {
            map,
            suppress: self.suppress_field,
            prefix: None,
        };
        self.inner
            .serialize(VariantStrippingMapForwarder { forwarder })
    }
}

/// Forwarder serializer that re-emits a struct's fields as map entries on
/// a *parent* map serializer, skipping `suppress` if set.
///
/// When `prefix` is `Some(p)`, every emitted key is rewritten to `<p>_<key>`.
/// This is how [`FlattenEnumFieldsRow`] namespaces a nested enum field's
/// payload columns under the parent field name (`action_file`, `action_path`,
/// …) without touching the inner enum's serde representation.
struct MapForwarder<'m, M: ser::SerializeMap> {
    map: &'m mut M,
    suppress: Option<&'m str>,
    prefix: Option<&'m str>,
}

impl<M: ser::SerializeMap> MapForwarder<'_, M> {
    fn emit<V: ?Sized + Serialize>(&mut self, key: &str, value: &V) -> Result<(), M::Error> {
        if Some(key) == self.suppress {
            return Ok(());
        }
        match self.prefix {
            Some(p) => self.map.serialize_entry(&format!("{p}_{key}"), value),
            None => self.map.serialize_entry(key, value),
        }
    }
}

/// Serializer that flattens the inner row (handling enum-variant wrapping)
/// and forwards each (key, value) to a [`MapForwarder`].
struct VariantStrippingMapForwarder<'m, M: ser::SerializeMap> {
    forwarder: MapForwarder<'m, M>,
}

impl<'m, M: ser::SerializeMap> ser::Serializer for VariantStrippingMapForwarder<'m, M> {
    type Ok = ();
    type Error = M::Error;
    type SerializeSeq = ser::Impossible<(), M::Error>;
    type SerializeTuple = ser::Impossible<(), M::Error>;
    type SerializeTupleStruct = ser::Impossible<(), M::Error>;
    type SerializeTupleVariant = ForwardingMapEmitter<'m, M>;
    type SerializeMap = ForwardingMapEmitter<'m, M>;
    type SerializeStruct = ForwardingMapEmitter<'m, M>;
    type SerializeStructVariant = ForwardingMapEmitter<'m, M>;

    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(ForwardingMapEmitter {
            forwarder: self.forwarder,
            tuple_idx: 0,
        })
    }

    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Ok(ForwardingMapEmitter {
            forwarder: self.forwarder,
            tuple_idx: 0,
        })
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Ok(ForwardingMapEmitter {
            forwarder: self.forwarder,
            tuple_idx: 0,
        })
    }

    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Ok(ForwardingMapEmitter {
            forwarder: self.forwarder,
            tuple_idx: 0,
        })
    }

    fn serialize_newtype_struct<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        v: &T,
    ) -> Result<(), Self::Error> {
        v.serialize(self)
    }

    fn serialize_newtype_variant<T: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        v: &T,
    ) -> Result<(), Self::Error> {
        v.serialize(self)
    }

    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), Self::Error> {
        // Unit variants emit no fields — handled by the caller's unit-variant
        // branch when building per-variant DFs. Collated-shape unit variants
        // arrive here and contribute zero columns aside from the tag column.
        Ok(())
    }

    // Primitives + simple values cannot appear at the top of a row (the row
    // is required to be a struct/map). Fail informatively.
    fn serialize_bool(self, _: bool) -> Result<(), Self::Error> {
        Err(serde::ser::Error::custom(
            "TaggedVariantRow: expected struct or map at top level",
        ))
    }
    fn serialize_i8(self, _: i8) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_i16(self, _: i16) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_i32(self, _: i32) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_i64(self, _: i64) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_u8(self, _: u8) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_u16(self, _: u16) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_u32(self, _: u32) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_u64(self, _: u64) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_f32(self, _: f32) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_f64(self, _: f64) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_char(self, _: char) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_str(self, _: &str) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_none(self) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_some<T: ?Sized + Serialize>(self, v: &T) -> Result<(), Self::Error> {
        v.serialize(self)
    }
    fn serialize_unit(self) -> Result<(), Self::Error> {
        self.serialize_bool(false)
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Self::Error> {
        Ok(())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(serde::ser::Error::custom(
            "TaggedVariantRow: expected struct or map at top level",
        ))
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(serde::ser::Error::custom(
            "TaggedVariantRow: expected struct or map at top level",
        ))
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(serde::ser::Error::custom(
            "TaggedVariantRow: expected struct or map at top level",
        ))
    }
}

/// Sink that re-emits struct fields / map entries as map entries on the
/// parent serializer. Tuple-variant indices are mapped to `_0`, `_1`, …
struct ForwardingMapEmitter<'m, M: ser::SerializeMap> {
    forwarder: MapForwarder<'m, M>,
    tuple_idx: u32,
}

impl<M: ser::SerializeMap> ser::SerializeStruct for ForwardingMapEmitter<'_, M> {
    type Ok = ();
    type Error = M::Error;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.forwarder.emit(key, value)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<M: ser::SerializeMap> ser::SerializeStructVariant for ForwardingMapEmitter<'_, M> {
    type Ok = ();
    type Error = M::Error;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.forwarder.emit(key, value)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<M: ser::SerializeMap> ser::SerializeMap for ForwardingMapEmitter<'_, M> {
    type Ok = ();
    type Error = M::Error;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, _key: &T) -> Result<(), Self::Error> {
        // We don't have a way to extract the key string here without a side
        // channel; the TaggedVariantRow's collated path only feeds derive-
        // generated impls (serialize_struct or serialize_struct_variant),
        // so this map-path is dead for them. Hand-written Serialize impls
        // emitting maps with non-string keys aren't supported.
        Err(serde::ser::Error::custom(
            "TaggedVariantRow: hand-written serialize_map not supported in collated shape",
        ))
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, _value: &T) -> Result<(), Self::Error> {
        Err(serde::ser::Error::custom(
            "TaggedVariantRow: hand-written serialize_map not supported in collated shape",
        ))
    }

    fn serialize_entry<K: ?Sized + Serialize, V: ?Sized + Serialize>(
        &mut self,
        key: &K,
        value: &V,
    ) -> Result<(), Self::Error> {
        let key = column_key(key).map_err(ser::Error::custom)?;
        self.forwarder.emit(&key, value)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<M: ser::SerializeMap> ser::SerializeTupleVariant for ForwardingMapEmitter<'_, M> {
    type Ok = ();
    type Error = M::Error;

    fn serialize_field<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        let key = format!("_{}", self.tuple_idx);
        self.tuple_idx += 1;
        self.forwarder.emit(&key, value)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

// endregion

// region: vec_to_dataframe_flatten_enums (#1056)

/// Like [`vec_to_dataframe`], but each field named in `flatten_enum_fields`
/// whose value is an enum is flattened *into columns* instead of landing as a
/// per-row list-column.
///
/// The default [`vec_to_dataframe`] recursively flattens nested *structs* into
/// `parent_child` columns, but a nested *enum* field cannot be flattened the
/// same way (different rows carry different variant shapes), so it falls back
/// to a `ColumnType::Generic` list-column. This helper is the nested-field
/// analogue of [`SplitShape::Collated`](crate::serde::SplitShape): for each
/// targeted field it emits
///
/// - a leading `<field>_variant` **tag** column holding the variant name, and
/// - the union of the variants' payload fields, each prefixed `<field>_`
///   (`<field>_<subfield>`), NA-filled on rows whose variant lacks that field.
///
/// This matches the `#[derive(DataFrameRow)]` nested-enum naming convention
/// (`<outer_field>_variant` tag + prefixed payload). Fields *not* in the set
/// keep their default behaviour (nested structs flatten to `parent_child`;
/// nested enums stay list-columns).
///
/// # Serde-inheritance only
///
/// This is a pure `Serialize` adapter over the existing row type — it requires
/// **no** flattened "view" struct and does **not** change the enum's serde
/// representation (an externally-tagged enum stays externally tagged on the
/// wire). You opt in per-call by naming the fields to flatten.
///
/// # Variant shapes
///
/// - **Struct variant** `V { a, b }` → `<field>_a`, `<field>_b`.
/// - **Newtype variant wrapping a struct** `V(Inner { a, b })` → the inner
///   struct's fields flatten under the prefix (`<field>_a`, `<field>_b`).
/// - **Tuple variant** `V(x, y)` → `<field>__0`, `<field>__1` (the `_N`
///   tuple-index convention, prefixed).
/// - **Unit variant** `V` → only the `<field>_variant` tag (no payload).
/// - **`Option<Enum>` = `None`** → the row contributes nothing for this field;
///   Union discovery + NA-fill leave the tag and all payload columns NA.
///
/// # Casing
///
/// Variant names are whatever serde emits (PascalCase by default; override
/// with `#[serde(rename_all = "snake_case")]` on the enum).
///
/// # Limitations
///
/// - **Externally-tagged / untagged data enums** are the intended target. If a
///   targeted field holds an *internally-tagged* enum (`#[serde(tag = "kind")]`),
///   its implicit tag arrives as an ordinary field and becomes a normal
///   `<field>_kind` column (no dedicated `<field>_variant` is synthesised);
///   this is accepted, not special-cased.
/// - **Reject-non-enum is best-effort.** A scalar or sequence value errors, but
///   a *struct*-shaped value cannot be told apart from an internally-tagged enum
///   under serde, so a plain struct targeted here is flattened in place (its
///   fields land as `<field>_<sub>`, no `<field>_variant`) rather than rejected.
///   Name only true enum fields; a struct field is already flattened to
///   `<field>_<sub>` by plain [`vec_to_dataframe`] anyway.
/// - **Compound-vs-compound payload divergence.** Payload subfields are emitted
///   *flat* into the parent map, so each leaf key goes through scalar Union
///   resolution independently — variants whose payloads differ in shape merge
///   per-leaf-key, sidestepping the first-seen-Compound limitation of nested
///   struct discovery.
///
/// # Errors
///
/// - A targeted field's value serializes as a scalar or sequence (and is not
///   `Option::None`) — there is no struct/enum shape to flatten. (A struct-shaped
///   value is flattened, not rejected — see Limitations.)
/// - The row does not serialize as a struct or map.
/// - Underlying column-buffer assembly fails.
///
/// # Example
///
/// ```ignore
/// #[derive(Serialize)]
/// enum Action { Add { file: f64 }, Init { path: String } }
/// #[derive(Serialize)]
/// struct AuditRow { id: i32, action: Action }
///
/// let df = vec_to_dataframe_flatten_enums(&rows, &["action"])?;
/// // Columns: id, action_variant, action_file, action_path
/// ```
///
/// # Reading back
///
/// The layout round-trips to `Vec<T>` via
/// [`dataframe_to_vec`](crate::serde::dataframe_to_vec) (default tag names) —
/// or [`dataframe_to_vec_with_enum_tags`](crate::serde::dataframe_to_vec_with_enum_tags)
/// when custom tag names were used (#1060).
pub fn vec_to_dataframe_flatten_enums<T: Serialize>(
    rows: &[T],
    flatten_enum_fields: &[&str],
) -> Result<BuiltDataFrame, RSerdeError> {
    vec_to_dataframe_flatten_enums_with_tags(rows, flatten_enum_fields, &[])
}

/// Like [`vec_to_dataframe_flatten_enums`], but lets the caller name each
/// field's variant-tag column (#1061).
///
/// `tags` maps a flattened field to the tag-column name to emit for it
/// (`field → column`); fields in `flatten_enum_fields` but absent from `tags`
/// keep the default `<field>_variant`. This mirrors the top-level
/// [`SplitShape::Collated { column }`](SplitShape), which already lets the
/// caller name its tag column.
///
/// The payload columns are unaffected — they stay `<field>_<subfield>`
/// regardless of the tag name. Read back with
/// [`dataframe_to_vec_with_enum_tags`](crate::serde::dataframe_to_vec_with_enum_tags),
/// passing the same mapping.
///
/// # Example
///
/// ```ignore
/// // `state` gets a `state_tag` column instead of `state_variant`.
/// let df = vec_to_dataframe_flatten_enums_with_tags(&rows, &["state"], &[("state", "state_tag")])?;
/// // Columns: id, state_tag, state_<payload…>
/// ```
pub fn vec_to_dataframe_flatten_enums_with_tags<T: Serialize>(
    rows: &[T],
    flatten_enum_fields: &[&str],
    tags: &[(&str, &str)],
) -> Result<BuiltDataFrame, RSerdeError> {
    let wrapped: Vec<FlattenEnumFieldsRow<'_, T>> = rows
        .iter()
        .map(|row| FlattenEnumFieldsRow {
            inner: row,
            fields: flatten_enum_fields,
            tags,
        })
        .collect();
    vec_to_dataframe(&wrapped)
}

/// Adapter that re-serializes a row as a serde map, flattening each enum field
/// named in `fields` into a `<field>_variant` (or `tags`-overridden) tag plus
/// prefixed payload columns.
struct FlattenEnumFieldsRow<'a, T> {
    inner: &'a T,
    fields: &'a [&'a str],
    tags: &'a [(&'a str, &'a str)],
}

impl<T: Serialize> Serialize for FlattenEnumFieldsRow<'_, T> {
    fn serialize<S: ser::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use ser::SerializeMap as _;
        // A map gives us freedom over the emitted field count + names; the
        // columnar discoverer treats serialize_map like a struct.
        let mut map = serializer.serialize_map(None)?;
        self.inner.serialize(FieldSelectingForwarder {
            map: &mut map,
            fields: self.fields,
            tags: self.tags,
        })?;
        map.end()
    }
}

/// Resolve the tag-column name for `field`: the `tags` override if present,
/// else the default `<field>_variant`.
fn resolve_tag_column(field: &str, tags: &[(&str, &str)]) -> String {
    tags.iter()
        .find(|(f, _)| *f == field)
        .map(|(_, t)| (*t).to_owned())
        .unwrap_or_else(|| format!("{field}_variant"))
}

/// Drives the inner row's `serialize_struct`/`serialize_map` and re-emits each
/// `(key, value)` onto a parent map, routing keys in `fields` through the
/// enum-flattener and passing the rest through unchanged.
struct FieldSelectingForwarder<'m, M: ser::SerializeMap> {
    map: &'m mut M,
    fields: &'m [&'m str],
    tags: &'m [(&'m str, &'m str)],
}

impl<'m, M: ser::SerializeMap> ser::Serializer for FieldSelectingForwarder<'m, M> {
    type Ok = ();
    type Error = M::Error;
    type SerializeSeq = ser::Impossible<(), M::Error>;
    type SerializeTuple = ser::Impossible<(), M::Error>;
    type SerializeTupleStruct = ser::Impossible<(), M::Error>;
    type SerializeTupleVariant = ser::Impossible<(), M::Error>;
    type SerializeMap = SelectingMapEmitter<'m, M>;
    type SerializeStruct = SelectingMapEmitter<'m, M>;
    type SerializeStructVariant = ser::Impossible<(), M::Error>;

    fn serialize_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStruct, Self::Error> {
        Ok(SelectingMapEmitter {
            map: self.map,
            fields: self.fields,
            tags: self.tags,
            pending_key: None,
        })
    }

    fn serialize_map(self, _: Option<usize>) -> Result<Self::SerializeMap, Self::Error> {
        Ok(SelectingMapEmitter {
            map: self.map,
            fields: self.fields,
            tags: self.tags,
            pending_key: None,
        })
    }

    fn serialize_some<V: ?Sized + Serialize>(self, v: &V) -> Result<(), Self::Error> {
        v.serialize(self)
    }
    fn serialize_newtype_struct<V: ?Sized + Serialize>(
        self,
        _: &'static str,
        v: &V,
    ) -> Result<(), Self::Error> {
        v.serialize(self)
    }

    // A flatten-target row must be a struct/map at the top level — everything
    // else is an error (mirrors VariantStrippingMapForwarder's posture).
    fn serialize_none(self) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_bool(self, _: bool) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_i8(self, _: i8) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_i16(self, _: i16) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_i32(self, _: i32) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_i64(self, _: i64) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_u8(self, _: u8) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_u16(self, _: u16) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_u32(self, _: u32) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_u64(self, _: u64) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_f32(self, _: f32) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_f64(self, _: f64) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_char(self, _: char) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_str(self, _: &str) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_bytes(self, _: &[u8]) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_unit(self) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_unit_struct(self, _: &'static str) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_unit_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
    ) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_newtype_variant<V: ?Sized + Serialize>(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: &V,
    ) -> Result<(), Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_seq(self, _: Option<usize>) -> Result<Self::SerializeSeq, Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_tuple(self, _: usize) -> Result<Self::SerializeTuple, Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_tuple_struct(
        self,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleStruct, Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_tuple_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeTupleVariant, Self::Error> {
        Err(top_level_struct_error())
    }
    fn serialize_struct_variant(
        self,
        _: &'static str,
        _: u32,
        _: &'static str,
        _: usize,
    ) -> Result<Self::SerializeStructVariant, Self::Error> {
        Err(top_level_struct_error())
    }
}

fn top_level_struct_error<E: ser::Error>() -> E {
    ser::Error::custom("vec_to_dataframe_flatten_enums: expected struct or map at top level")
}

/// Sink that re-emits the inner row's `(key, value)` pairs onto the parent map,
/// routing keys named in `fields` through [`flatten_enum_field`].
struct SelectingMapEmitter<'m, M: ser::SerializeMap> {
    map: &'m mut M,
    fields: &'m [&'m str],
    tags: &'m [(&'m str, &'m str)],
    /// For the map path: the most recent key awaiting its value.
    pending_key: Option<String>,
}

impl<M: ser::SerializeMap> SelectingMapEmitter<'_, M> {
    fn route<V: ?Sized + Serialize>(&mut self, key: &str, value: &V) -> Result<(), M::Error> {
        if self.fields.contains(&key) {
            let tag_column = resolve_tag_column(key, self.tags);
            flatten_enum_field(self.map, key, value, &tag_column)
        } else {
            self.map.serialize_entry(key, value)
        }
    }
}

impl<M: ser::SerializeMap> ser::SerializeStruct for SelectingMapEmitter<'_, M> {
    type Ok = ();
    type Error = M::Error;

    fn serialize_field<T: ?Sized + Serialize>(
        &mut self,
        key: &'static str,
        value: &T,
    ) -> Result<(), Self::Error> {
        self.route(key, value)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

impl<M: ser::SerializeMap> ser::SerializeMap for SelectingMapEmitter<'_, M> {
    type Ok = ();
    type Error = M::Error;

    fn serialize_key<T: ?Sized + Serialize>(&mut self, key: &T) -> Result<(), Self::Error> {
        self.pending_key = Some(column_key(key).map_err(ser::Error::custom)?);
        Ok(())
    }

    fn serialize_value<T: ?Sized + Serialize>(&mut self, value: &T) -> Result<(), Self::Error> {
        match self.pending_key.take() {
            Some(key) => self.route(&key, value),
            None => Err(ser::Error::custom(
                "vec_to_dataframe_flatten_enums: map key was not a string",
            )),
        }
    }

    fn serialize_entry<K: ?Sized + Serialize, V: ?Sized + Serialize>(
        &mut self,
        key: &K,
        value: &V,
    ) -> Result<(), Self::Error> {
        let key = column_key(key).map_err(ser::Error::custom)?;
        self.route(&key, value)
    }

    fn end(self) -> Result<(), Self::Error> {
        Ok(())
    }
}

/// Route a single targeted field `value` (expected to be an enum or
/// `Option<Enum>`) into the parent `map`: emit the `<field>_variant` tag, then
/// the variant payload prefixed with `<field>_`.
///
/// `None` (a `None` `Option<Enum>`) emits nothing — Union discovery + NA-fill
/// leaves the tag + payload columns NA for that row.
fn flatten_enum_field<M: ser::SerializeMap, V: ?Sized + Serialize>(
    map: &mut M,
    field: &str,
    value: &V,
    tag_column: &str,
) -> Result<(), M::Error> {
    // Classify the value in a single pass. An externally-tagged / untagged enum
    // yields a variant `name` (and no `tag_field`); an internally-tagged enum —
    // or, indistinguishably under serde, a plain struct with a leading string
    // field — yields `name` *and* `tag_field`; `Option::None` yields neither but
    // sets `is_none`; a scalar / sequence yields nothing at all.
    let mut ext = VariantNameExtractor::default();
    value.serialize(&mut ext).map_err(ser::Error::custom)?;

    let name = match ext.name {
        Some(name) => name,
        None => {
            // No variant: `Option::None` emits nothing (Union discovery +
            // NA-fill leaves the row's tag + payload columns NA); any other
            // non-struct value (scalar / sequence) is a usage error.
            return if ext.is_none {
                Ok(())
            } else {
                Err(ser::Error::custom(format!(
                    "vec_to_dataframe_flatten_enums: field '{field}' is not an enum \
                     (only enum / Option<enum> fields can be flattened)"
                )))
            };
        }
    };

    // Synthesize the tag column (`<field>_variant` by default, or a caller
    // override) only for externally-tagged / untagged enums. For an
    // internally-tagged enum (`tag_field` is `Some`) the tag already rides
    // along inside the payload and lands as `<field>_<tagfield>`, so a
    // synthetic tag column would just duplicate it.
    if ext.tag_field.is_none() {
        map.serialize_entry(tag_column, &name)?;
    }

    if ext.is_unit {
        // Unit variant: tag only, no payload.
        return Ok(());
    }

    // Payload: drive the value through the variant-stripping forwarder with a
    // key-prefixing MapForwarder so each subfield lands as `<field>_<sub>`.
    let forwarder = MapForwarder {
        map,
        suppress: None,
        prefix: Some(field),
    };
    value.serialize(VariantStrippingMapForwarder { forwarder })
}

// endregion

// region: map_to_dataframe (closes #700)

/// Serialize a [`BTreeMap`](std::collections::BTreeMap) to an R data.frame
/// with the keys as one column and the value struct's fields as the rest.
///
/// Output column order: `<key_column>` first, then `V`'s flattened serde
/// fields in declaration order. Nested struct flattening, `#[serde(flatten)]`,
/// and `#[serde(skip_serializing_if)]` all work the same way as in
/// [`vec_to_dataframe`].
///
/// `BTreeMap`'s ordered iteration gives a deterministic row order. For
/// [`HashMap`], see [`hashmap_to_dataframe`].
///
/// # Errors
///
/// - `V` does not serialize as a struct or map.
/// - Underlying column-buffer assembly fails.
///
/// # Example
///
/// ```ignore
/// use std::collections::BTreeMap;
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct Summary {
///     cmax: f64,
///     tmax: f64,
/// }
///
/// let summary: BTreeMap<i32, Summary> = /* … */;
/// let df = map_to_dataframe(&summary, "subject")?;
/// // Columns: subject, cmax, tmax
/// ```
pub fn map_to_dataframe<K, V>(
    map: &std::collections::BTreeMap<K, V>,
    key_column: &str,
) -> Result<BuiltDataFrame, RSerdeError>
where
    K: Serialize,
    V: Serialize,
{
    let rows: Vec<MapEntry<'_, K, V>> = map
        .iter()
        .map(|(k, v)| MapEntry {
            key_column,
            key: k,
            value: v,
        })
        .collect();
    vec_to_dataframe(&rows)
}

/// Serialize a [`HashMap`] to an R data.frame.
///
/// Keys are sorted by their `Ord` impl to produce a deterministic row order.
/// For maps with non-`Ord` keys (or callers happy with insertion-order
/// non-determinism), wrap into a `BTreeMap` first or convert manually.
///
/// Output column order matches [`map_to_dataframe`]: `<key_column>` first,
/// then `V`'s flattened serde fields in declaration order.
///
/// # Errors
///
/// Same as [`map_to_dataframe`].
pub fn hashmap_to_dataframe<K, V>(
    map: &std::collections::HashMap<K, V>,
    key_column: &str,
) -> Result<BuiltDataFrame, RSerdeError>
where
    K: Serialize + Ord,
    V: Serialize,
{
    // Collect references and sort by key for deterministic output order.
    let mut entries: Vec<(&K, &V)> = map.iter().collect();
    entries.sort_by(|a, b| a.0.cmp(b.0));
    let rows: Vec<MapEntry<'_, K, V>> = entries
        .into_iter()
        .map(|(k, v)| MapEntry {
            key_column,
            key: k,
            value: v,
        })
        .collect();
    vec_to_dataframe(&rows)
}

/// Wrapper that serializes a single `(K, V)` map entry as a struct/map
/// whose first field is the user's key column and whose remaining fields
/// are flattened from `V`.
struct MapEntry<'a, K, V> {
    key_column: &'a str,
    key: &'a K,
    value: &'a V,
}

impl<K: Serialize, V: Serialize> Serialize for MapEntry<'_, K, V> {
    fn serialize<S: ser::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use ser::SerializeMap as _;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry(self.key_column, self.key)?;
        // Forward V's fields directly into the map. V must serialize as a
        // struct or map; primitives at the top level fail explicitly.
        let routed = RoutedInner {
            inner: self.value,
            suppress_field: None,
        };
        routed.serialize_into_map(&mut map)?;
        map.end()
    }
}

// endregion

// region: result_to_dataframe (closes #697)

/// Shape selector for [`result_to_dataframe`].
///
/// Configures whether the helper returns a bare data.frame, a split
/// `list(results=, error=)`, or a collated single-data.frame with an
/// `is_error` column and the union of Ok and Err fields.
pub enum ResultShape<S> {
    /// All-Ok input → bare data.frame; otherwise → `list(results=, error=)`.
    ///
    /// `empty_ok_sentinel` is unused when at least one `Ok` is present.
    Auto {
        /// Returned in the `results` slot when *every* row was `Err`.
        empty_ok_sentinel: S,
    },
    /// Single collated data.frame: every row, with an `is_error` LGLSXP
    /// column plus the union of Ok and Err fields. Other-variant fields
    /// land as NA per row.
    Collated,
    /// Always `list(results=, error=)`, even when all rows are `Ok` (in
    /// which case `error` is a zero-row data.frame) or all are `Err` (in
    /// which case `results` is `empty_ok_sentinel`).
    Split {
        /// Returned in the `results` slot when *every* row was `Err`.
        empty_ok_sentinel: S,
    },
}

/// Partition a slice of `Result<T, E>` into Ok and Err data.frames.
///
/// The shape of the return is controlled by [`ResultShape`]. The output is
/// always a [`DataFrameShape`]; convert via [`crate::IntoR`] to get the
/// equivalent R-side SEXP at the `#[miniextendr]` function boundary.
///
/// # Sentinel
///
/// For [`Auto`](ResultShape::Auto) and [`Split`](ResultShape::Split), the
/// `empty_ok_sentinel` field is the value placed in the `results` slot
/// when every row is `Err`. Any [`crate::IntoR`] type works — `NULL`,
/// `FALSE`, `NA`, an empty zero-row data.frame, etc. The sentinel is only
/// allocated when needed.
///
/// # GC discipline
///
/// The returned [`DataFrameShape`] is rooted by construction (#1265):
/// every partition rides in an owned, GC-rooted
/// [`BuiltDataFrame`] handle and the
/// empty-`Ok` sentinel carries its own [`Preserved`] root, so the
/// shape is safe to hold across R allocations. The [`crate::IntoR`]
/// conversion consumes the handles.
///
/// # Errors
///
/// - `T` or `E` does not serialize as a struct or map.
/// - Underlying column-buffer assembly fails.
///
/// # Example
///
/// ```ignore
/// # use miniextendr_api::serde::{result_to_dataframe, ResultShape};
/// # use serde::Serialize;
/// # #[derive(Serialize)] struct Obs { id: i32, value: f64 }
/// # #[derive(Serialize)] struct Err { id: i32, reason: String }
/// let rows: Vec<Result<Obs, Err>> = /* … */ vec![];
/// // Default dispatch: bare on all-Ok, list otherwise.
/// let shape = result_to_dataframe(&rows, ResultShape::Auto { empty_ok_sentinel: () })?;
/// ```
pub fn result_to_dataframe<T, E, S>(
    rows: &[Result<T, E>],
    shape: ResultShape<S>,
) -> Result<DataFrameShape, RSerdeError>
where
    T: Serialize,
    E: Serialize,
    S: crate::IntoR,
{
    match shape {
        ResultShape::Collated => {
            // Union-schema across T and E, with is_error column.
            let wrapped: Vec<CollatedResultRow<'_, T, E>> =
                rows.iter().map(CollatedResultRow::from).collect();
            // `DataFrameShape::Bare` carries the owned, GC-rooted handle
            // (#1265) — the frame stays rooted for as long as the caller
            // holds the shape.
            Ok(DataFrameShape::Bare(vec_to_dataframe(&wrapped)?))
        }
        ResultShape::Auto { empty_ok_sentinel } => {
            let (oks, errs) = partition_results(rows);
            if errs.is_empty() {
                Ok(DataFrameShape::Bare(vec_to_dataframe(&oks)?))
            } else {
                build_split(oks, errs, empty_ok_sentinel)
            }
        }
        ResultShape::Split { empty_ok_sentinel } => {
            let (oks, errs) = partition_results(rows);
            build_split(oks, errs, empty_ok_sentinel)
        }
    }
}

fn partition_results<T, E>(rows: &[Result<T, E>]) -> (Vec<&T>, Vec<&E>) {
    let mut oks: Vec<&T> = Vec::new();
    let mut errs: Vec<&E> = Vec::new();
    for row in rows {
        match row {
            Ok(t) => oks.push(t),
            Err(e) => errs.push(e),
        }
    }
    (oks, errs)
}

fn build_split<T, E, S>(
    oks: Vec<&T>,
    errs: Vec<&E>,
    empty_ok_sentinel: S,
) -> Result<DataFrameShape, RSerdeError>
where
    T: Serialize,
    E: Serialize,
    S: crate::IntoR,
{
    // `error_df` is an owned, GC-rooted handle: it stays rooted across the
    // `oks`/sentinel allocation below (pre-#1128 it was a bare view reaped
    // mid-build under gctorture) and rides in the returned shape (#1265), so
    // the root travels with the caller instead of releasing here.
    let error_df = vec_to_dataframe(&errs)?;
    let results = if oks.is_empty() {
        // `Preserved::new` converts and immediately roots the
        // caller-supplied sentinel — every leg of the shape carries its own
        // root (#1265).
        SplitResults::None(Preserved::new(empty_ok_sentinel))
    } else {
        SplitResults::Some(vec_to_dataframe(&oks)?)
    };
    Ok(DataFrameShape::Split {
        results,
        error: error_df,
    })
}

/// Wrapper that serializes one `Result<T, E>` as a flat struct with the
/// fields of the variant plus a leading `is_error` boolean.
struct CollatedResultRow<'a, T, E> {
    is_error: bool,
    payload: CollatedPayload<'a, T, E>,
}

enum CollatedPayload<'a, T, E> {
    Ok(&'a T),
    Err(&'a E),
}

impl<'a, T, E> From<&'a Result<T, E>> for CollatedResultRow<'a, T, E> {
    fn from(r: &'a Result<T, E>) -> Self {
        match r {
            Ok(t) => CollatedResultRow {
                is_error: false,
                payload: CollatedPayload::Ok(t),
            },
            Err(e) => CollatedResultRow {
                is_error: true,
                payload: CollatedPayload::Err(e),
            },
        }
    }
}

impl<T: Serialize, E: Serialize> Serialize for CollatedResultRow<'_, T, E> {
    fn serialize<S: ser::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        use ser::SerializeMap as _;
        let mut map = serializer.serialize_map(None)?;
        map.serialize_entry("is_error", &self.is_error)?;
        match &self.payload {
            CollatedPayload::Ok(t) => {
                let routed = RoutedInner {
                    inner: *t,
                    suppress_field: None,
                };
                routed.serialize_into_map(&mut map)?;
            }
            CollatedPayload::Err(e) => {
                let routed = RoutedInner {
                    inner: *e,
                    suppress_field: None,
                };
                routed.serialize_into_map(&mut map)?;
            }
        }
        map.end()
    }
}

// endregion

// region: Tests

#[cfg(test)]
mod tests;

// endregion
