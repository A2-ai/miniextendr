//! Deserializer for converting an R `data.frame` SEXP into `Vec<T>`.
//!
//! Public entry points:
//!
//! - [`dataframe_to_vec`] — owned; `T: DeserializeOwned`; always materialises
//!   `String` for character cells.
//! - [`with_dataframe_rows`] — scoped callback; the rows own their data, as
//!   they do everywhere here (`T: for<'a> Deserialize<'a>`).
//! - [`dataframe_to_vec_borrowed`] — RAII handle keeping the source SEXP
//!   rooted while the caller holds the rows.
//! - [`dataframe_to_vec_collated`] — top-level enum rows (Collated shape).
//! - [`dataframe_to_vec_split`] and [`dataframe_to_results_split`] — grouped frames.
//! - [`dataframe_to_vec_with_enum_tags`] — caller-chosen variant-tag column
//!   names for nested enum fields.
//! - [`dataframe_to_vec_with_struct_fields`] — per-field opt-out from the
//!   `Option<Enum>` tag-column heuristic (#1320).
//!
//! # Design (unified row/cell deserializer)
//!
//! A single `RowDeserializer<'sexp>` + `RowMapAccess<'sexp>` + `CellDeserializer<'sexp, 'n>`
//! covers all three entry points. Each entry point hands rows back to the
//! caller in its own way (owned `Vec`, scoped callback, RAII handle), but the
//! per-row deserialisation pipeline is shared via `deserialize_rows`.
//!
//! Character cells and factor labels go through `visit_borrowed_str`:
//! visitors that want `String` (i.e. `DeserializeOwned`) fall back to
//! `visit_str` via serde's default `Visitor::visit_borrowed_str` impl, which
//! copies into a `String`. A visitor that wants `&'sexp str` gets the borrow,
//! and may hold it while it reads the other cells of the row, as serde does
//! for an internally tagged enum.
//!
//! # What a conversion keeps alive
//!
//! Rooting the data frame is not enough for that borrow. Reading a cell of an
//! ALTREP column runs its callback, which can replace a column or the levels
//! of a factor and collect the old ones, and an ALTREP vector need not keep an
//! element it has returned. So `Frame` reads the names, the columns and the
//! levels once and roots them until the conversion ends, and `Row` roots the
//! strings an ALTREP vector returned until the row has been read. Every row is
//! read from the columns and levels the frame had when the conversion began.
//!
//! # Factor columns
//!
//! R factor columns are `INTSXP` with a `levels` STRSXP attribute. Serde's
//! type-driven visitor dispatch lets the cell deserialiser pick the right
//! representation per field:
//!
//! - `String` / `Option<String>` / `char` — receives the level **label**
//!   (e.g. `"active"`).
//! - `i32` / `Option<i32>` / any other integer type — receives the 1-based
//!   level **code**.
//! - `serde_json::Value` / other `deserialize_any` consumers — receives the
//!   label.
//!
//! Out-of-range factor codes (corruption via `attr<-`) raise an error;
//! `NA_INTEGER` is translated to `visit_none` for `Option<…>` fields and
//! [`RSerdeError::UnexpectedNa`] for non-optional fields. See [issue #689].
//!
//! # Limitations
//!
//! 1. **Nested struct un-flattening uses single-underscore prefix matching.**
//!    A field named `address` whose value is a struct `Address { city, zip }`
//!    serializes to columns `address_city` / `address_zip`, and the inverse
//!    is now supported. The deserialiser splits each column name at the
//!    *first* `_` after the current prefix to derive nested keys, then lets
//!    the visitor's type drive whether to read a scalar cell or recurse into
//!    a nested struct. This means **flat field names containing `_`**
//!    (e.g., `last_name`) are interpreted as nested-struct paths: a struct
//!    with a `last_name` field whose column is literally named `last_name`
//!    will fail unless the column is renamed on the R side. `#[serde(flatten)]`
//!    is not supported. See [issue #688] for the original ambiguity
//!    discussion and [issue #689] for follow-up tracking.
//!
//! [issue #688]: https://github.com/A2-ai/miniextendr/issues/688
//! [issue #689]: https://github.com/A2-ai/miniextendr/issues/689

use super::de::{i32_from_real, integer_from_real};
use super::error::RSerdeError;
use crate::dataframe::DataFrame;
use crate::from_r::{charsxp_to_cow_lossy, try_charsxp_to_str};
use crate::gc_protect::ChildRoots;
use crate::{IsNA, OwnedProtect, ProtectScope, SEXP, SEXPTYPE, SexpExt};
use serde::de::{
    self, DeserializeSeed, Deserializer, EnumAccess, MapAccess, SeqAccess, VariantAccess, Visitor,
};
use std::collections::HashMap;

mod split;
pub use split::{dataframe_to_results_split, dataframe_to_vec_split};

// region: public API

/// Convert an R `data.frame` SEXP into a `Vec<T>`.
///
/// Each row of the data.frame is deserialized as one `T`. `T` must be a flat
/// struct (no nested `#[derive(Deserialize)]` structs as fields — see
/// "Limitations" below).
///
/// # Type mapping
///
/// | R column type | Rust field type |
/// |---|---|
/// | `logical` | `bool` / `Option<bool>` |
/// | `integer` | `i32` / `Option<i32>` (also `i8`, `i16`, `i64`, `u*` via overflow check) |
/// | `numeric` | `f64` / `Option<f64>` |
/// | `character` | `String` / `Option<String>` |
/// | `factor` | `String` / `Option<String>` (label) or `i32` / `Option<i32>` (1-based code) |
/// | NA cell | `Option<T>` → `None`; non-optional → error |
///
/// # Errors
///
/// - `sexp` does not inherit from `"data.frame"`.
/// - A column required by `T`'s schema is missing.
/// - A cell's R type does not match the Rust field type.
/// - A non-`Option<…>` field encounters an NA cell.
///
/// # Limitations
///
/// 1. **Nested struct un-flattening uses single-underscore prefix matching**
///    ([#688](https://github.com/A2-ai/miniextendr/issues/688)). Flat fields
///    whose name contains `_` are interpreted as nested-struct paths; rename
///    the R column if you need a flat string-typed field with an underscore.
///    `#[serde(flatten)]` is not supported.
/// 2. **`Option<nested struct>` vs the enum tag-column heuristic**
///    ([#1320](https://github.com/A2-ai/miniextendr/issues/1320)). To read
///    `Option<Enum>` `None` rows back (NA tag column), the reader treats a
///    missing bare column plus an NA character/factor cell in the would-be
///    tag column (`<field>_variant` by default) as `None`. If an
///    `Option<NestedStruct>` field's flattened columns include one matching
///    that name — i.e. the struct has a sub-field literally named `variant` —
///    an NA in that cell makes the *whole struct* read back as `None`,
///    silently dropping the other sub-fields. Fixes, in order of preference:
///    list the field in [`dataframe_to_vec_with_struct_fields`] (the
///    heuristic never fires for it), rename the sub-field with
///    `#[serde(rename = "...")]`, or point the tag lookup at an unused column
///    name via [`dataframe_to_vec_with_enum_tags`].
pub fn dataframe_to_vec<T>(sexp: SEXP) -> Result<Vec<T>, RSerdeError>
where
    T: for<'de> serde::Deserialize<'de>,
{
    if is_empty_dataframe(sexp) {
        return Ok(Vec::new());
    }
    // Root the input across deserialisation. A real `.Call` caller gets this from
    // R's argument frame, but a Rust caller may hand in a freshly-built,
    // unprotected data.frame; `deserialize_rows` allocates (→ GC under
    // `gctorture(TRUE)`), which would otherwise reclaim the input and its `names`
    // STRSXP and recycle the slot. See reviews/2026-05-29-serde-deserialize-fixture-gctorture-input-protect.md.
    let _input = unsafe { OwnedProtect::new(sexp) };
    let view = DataFrame::from_sexp(sexp).map_err(|e| RSerdeError::Message(e.to_string()))?;
    deserialize_rows(view, EnumReadConfig::default())
}

/// Pass a slice of deserialized rows to a scoped callback.
///
/// The `T: for<'a> Deserialize<'a>` bound is equivalent to `DeserializeOwned`,
/// so character fields materialise as `String` (same as [`dataframe_to_vec`]).
/// The advantage of this surface over `dataframe_to_vec` is ergonomic: the
/// callback receives `&[T]`, the borrow is scoped to `f`, and no intermediate
/// row-list SEXPs are allocated on the R heap.
///
/// For a zero-copy variant where `T` can hold `&'a str` borrowing from the SEXP's
/// CHARSXP cache, use the `BorrowedRows<'a, T>` RAII type from #671b (ships
/// separately on top of [`Protected`](crate::Protected)).
///
/// The input SEXP is rooted with an `OwnedProtect` for the duration of the call,
/// so a Rust caller passing a freshly-built data.frame is safe under GC (a
/// `.Call` caller's argument frame would also protect it).
///
/// # Errors
///
/// Same as [`dataframe_to_vec`].
///
/// # Limitations
///
/// Same as [`dataframe_to_vec`] — single-underscore nested-struct path
/// matching.
pub fn with_dataframe_rows<T, F, R>(sexp: SEXP, f: F) -> Result<R, RSerdeError>
where
    T: for<'a> serde::Deserialize<'a>,
    F: FnOnce(&[T]) -> R,
{
    if is_empty_dataframe(sexp) {
        let rows: Vec<T> = Vec::new();
        return Ok(f(&rows));
    }
    // Root the input across deserialisation — see [`dataframe_to_vec`].
    let _input = unsafe { OwnedProtect::new(sexp) };
    let view = DataFrame::from_sexp(sexp).map_err(|e| RSerdeError::Message(e.to_string()))?;
    let rows: Vec<T> = deserialize_rows(view, EnumReadConfig::default())?;
    Ok(f(&rows))
}

/// Convert a *collated* enum data.frame (one row per enum value) into `Vec<T>`
/// where `T` is an enum.
///
/// The inverse of
/// [`vec_to_dataframe_split(rows, SplitShape::Collated { column })`](crate::serde::vec_to_dataframe_split):
/// `tag_column` names the character column holding the variant name, and each
/// variant's payload is read from the row's bare (un-prefixed) columns — the
/// union schema, with other-variant fields NA on rows that don't use them.
///
/// # Errors
///
/// - `sexp` does not inherit from `"data.frame"`.
/// - The `tag_column` is missing, NA for a required variant, or not a
///   character/factor column.
/// - The tag cell holds a string that is not one of `T`'s variants (serde's
///   standard `unknown variant` error).
/// - A payload cell's R type does not match the Rust field type.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::serde::{dataframe_to_vec_collated, vec_to_dataframe_split, SplitShape};
///
/// let df = vec_to_dataframe_split(&events, SplitShape::Collated { column: "kind".into() })?;
/// let round: Vec<Event> = dataframe_to_vec_collated(df.as_sexp(), "kind")?;
/// ```
pub fn dataframe_to_vec_collated<T>(sexp: SEXP, tag_column: &str) -> Result<Vec<T>, RSerdeError>
where
    T: for<'de> serde::Deserialize<'de>,
{
    if is_empty_dataframe(sexp) {
        return Ok(Vec::new());
    }
    // Root the input across deserialisation — see [`dataframe_to_vec`].
    let _input = unsafe { OwnedProtect::new(sexp) };
    let view = DataFrame::from_sexp(sexp).map_err(|e| RSerdeError::Message(e.to_string()))?;
    deserialize_rows(view, EnumReadConfig::from_top_level_tag(tag_column))
}

/// Convert a data.frame with *flattened enum fields* into `Vec<T>`, honouring
/// caller-chosen tag-column names.
///
/// The inverse of
/// [`vec_to_dataframe_flatten_enums_with_tags`](crate::serde::vec_to_dataframe_flatten_enums_with_tags):
/// `tags` maps each flattened field to the tag column the writer used; fields
/// not listed fall back to the default `<field>_variant`. For the all-default
/// case, plain [`dataframe_to_vec`] already reads flattened enum fields — this
/// entry point is only needed when the writer used custom tag names (#1061).
///
/// # Errors
///
/// Same as [`dataframe_to_vec`], plus the enum-tag errors described on
/// [`dataframe_to_vec_collated`].
///
/// # Limitations
///
/// Same as [`dataframe_to_vec`] — including the `Option<nested struct>`
/// tag-column collision
/// ([#1320](https://github.com/A2-ai/miniextendr/issues/1320)). The `tags`
/// mapping can paper over it (point the affected field's tag at an unused
/// column name so the `None` heuristic never fires for it), but the
/// dedicated opt-out is [`dataframe_to_vec_with_struct_fields`].
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::serde::{
///     dataframe_to_vec_with_enum_tags, vec_to_dataframe_flatten_enums_with_tags,
/// };
///
/// let df = vec_to_dataframe_flatten_enums_with_tags(&rows, &["state"], &[("state", "state_tag")])?;
/// let round: Vec<Row> = dataframe_to_vec_with_enum_tags(df.as_sexp(), &[("state", "state_tag")])?;
/// ```
pub fn dataframe_to_vec_with_enum_tags<T>(
    sexp: SEXP,
    tags: &[(&str, &str)],
) -> Result<Vec<T>, RSerdeError>
where
    T: for<'de> serde::Deserialize<'de>,
{
    if is_empty_dataframe(sexp) {
        return Ok(Vec::new());
    }
    // Root the input across deserialisation — see [`dataframe_to_vec`].
    let _input = unsafe { OwnedProtect::new(sexp) };
    let view = DataFrame::from_sexp(sexp).map_err(|e| RSerdeError::Message(e.to_string()))?;
    deserialize_rows(view, EnumReadConfig::from_field_tags(tags))
}

/// Convert a data.frame into `Vec<T>`, declaring `fields` that must always be
/// read as **nested structs** — the `Option<Enum>` tag-column heuristic never
/// fires for them.
///
/// # Why this exists (the `_variant` collision, #1320)
///
/// An `Option<T>` field with no bare column is either an `Option<NestedStruct>`
/// or an `Option<Enum>`, and serde gives the reader no type information to tell
/// them apart at that point. To read `Option<Enum>` `None` rows back, the
/// reader probes the would-be variant-tag column (`<field>_variant` by
/// default, or the [`dataframe_to_vec_with_enum_tags`] override): a
/// character/factor column that is NA at the row means `None`. If a nested
/// *struct* has a sub-field literally named `variant`, its flattened column
/// collides with that name — an NA cell there silently reads the **whole
/// struct** as `None`, dropping the other sub-fields
/// ([#1320](https://github.com/A2-ai/miniextendr/issues/1320)).
///
/// Listing the field here disables the probe: the field is always read as a
/// nested struct from its prefixed columns. Fields *not* listed keep the
/// heuristic, so `Option<Enum>` fields in the same row type continue to
/// round-trip their `None` rows.
///
/// # Field naming
///
/// Entries use the **flattened field path** — the same key space as
/// [`dataframe_to_vec_with_enum_tags`]: `"meta"` for a top-level field `meta`,
/// `"outer_meta"` for a field `meta` inside a nested struct field `outer`.
///
/// # `None` structs stay unreadable
///
/// The writer emits no per-row presence signal for `Option<NestedStruct>`: a
/// `None` struct and a `Some` struct whose fields are all `None` produce
/// identical (all-NA) columns. Opting a field out therefore commits to reading
/// it as `Some(...)` on every row — a row written from `None` yields an
/// `UnexpectedNa` error if the struct has any non-`Option` field, or
/// `Some(struct with all-`None` fields)` if every field is `Option`.
///
/// # Errors
///
/// Same as [`dataframe_to_vec`].
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::serde::{dataframe_to_vec_with_struct_fields, vec_to_dataframe};
///
/// #[derive(Serialize, Deserialize)]
/// struct Meta {
///     variant: Option<String>, // collides with the `meta_variant` tag name
///     size: f64,
/// }
/// #[derive(Serialize, Deserialize)]
/// struct Row {
///     id: i32,
///     meta: Option<Meta>,
/// }
///
/// let df = vec_to_dataframe(&rows)?; // columns: id, meta_variant, meta_size
/// let round: Vec<Row> = dataframe_to_vec_with_struct_fields(df.as_sexp(), &["meta"])?;
/// // `Meta { variant: None, size: 4.0 }` rows survive — no tag-column probe.
/// ```
pub fn dataframe_to_vec_with_struct_fields<T>(
    sexp: SEXP,
    fields: &[&str],
) -> Result<Vec<T>, RSerdeError>
where
    T: for<'de> serde::Deserialize<'de>,
{
    if is_empty_dataframe(sexp) {
        return Ok(Vec::new());
    }
    // Root the input across deserialisation — see [`dataframe_to_vec`].
    let _input = unsafe { OwnedProtect::new(sexp) };
    let view = DataFrame::from_sexp(sexp).map_err(|e| RSerdeError::Message(e.to_string()))?;
    deserialize_rows(view, EnumReadConfig::from_struct_fields(fields))
}

// endregion

// region: BorrowedRows<'a, T> RAII (#671 Follow-up B on top of #681)

/// RAII handle around a `Vec<T>` deserialised from a data.frame, with the
/// source SEXP kept GC-rooted for the bundle's lifetime.
///
/// Type alias for [`Protected<'a, Vec<T>>`](crate::Protected) — see #681 for
/// the underlying primitive. Use [`dataframe_to_vec_borrowed`] to construct.
///
/// Access rows via `Deref<Target = Vec<T>>`:
///
/// ```ignore
/// let rows: BorrowedRows<'_, Row> = dataframe_to_vec_borrowed(sexp)?;
/// for r in &*rows {
///     // …
/// }
/// ```
pub type BorrowedRows<'a, T> = crate::Protected<'a, Vec<T>>;

/// Deserialise a data.frame into a `BorrowedRows<'a, T>` that holds the
/// source SEXP rooted for `'a`.
///
/// Sister function to [`dataframe_to_vec`]: same per-row deserialisation,
/// same flat-struct limitations ([#688]), but the returned handle
/// keeps the input SEXP protected on the R protect stack while the caller
/// holds it. Use this when [`with_dataframe_rows`]'s closure shape is too
/// restrictive — e.g., a parser that threads rows through multiple helper
/// functions before producing a summary.
///
/// # Cost vs alternatives
///
/// One extra `Rf_protect` entry vs. [`with_dataframe_rows`], plus the
/// [`Protected`](crate::Protected) wrapper itself. Prefer the closure form
/// when it fits.
///
/// # Note on the lifetime parameter
///
/// `T: for<'b> serde::Deserialize<'b>` is equivalent to `DeserializeOwned`
/// today, so character fields materialise as `String` (no zero-copy yet).
/// The `'a` lifetime ties the protect entry to the returned handle; future
/// work threading `'a` through [`DataFrame`]
/// would enable true zero-copy `T = Borrowed<'a> { name: &'a str }` — see
/// the issue thread on #671 for the design discussion.
///
/// [#688]: https://github.com/A2-ai/miniextendr/issues/688
pub fn dataframe_to_vec_borrowed<'a, T>(sexp: SEXP) -> Result<BorrowedRows<'a, T>, RSerdeError>
where
    T: for<'b> serde::Deserialize<'b>,
{
    let rows: Vec<T> = if is_empty_dataframe(sexp) {
        Vec::new()
    } else {
        // Root the input across deserialisation (see [`dataframe_to_vec`]); this
        // guard drops at the end of the block, before `Protected::new` re-protects
        // `sexp` for the returned handle (keeps the `UNPROTECT(1)` order correct).
        let _input = unsafe { OwnedProtect::new(sexp) };
        let view = DataFrame::from_sexp(sexp).map_err(|e| RSerdeError::Message(e.to_string()))?;
        deserialize_rows(view, EnumReadConfig::default())?
    };
    // SAFETY:
    // - Caller is on the R main thread (entry via #[miniextendr] wrapper).
    // - `sexp` is a valid SEXP — DataFrame::from_sexp validated it for
    //   the non-empty path; the empty short-circuit checked is_data_frame +
    //   xlength == 0.
    // - `rows` carries no SEXP-internal borrows under the `for<'b>` bound
    //   (DeserializeOwned-equivalent), so `'a` is satisfied trivially.
    Ok(unsafe { crate::Protected::new(sexp, rows) })
}

// endregion

// region: Public IntoDataFrame / FromDataFrame on serde rows

/// Wrapper that converts `Vec<T: Serialize>` into a [`DataFrame`]
/// through the two-phase columnar serializer (schema discovery + column fill), the richer
/// serde build path than the per-row `IntoList` transposition.
///
/// ```ignore
/// use miniextendr_api::dataframe::IntoDataFrame;
/// use miniextendr_api::serde::SerdeRows;
///
/// let df = SerdeRows(people).into_dataframe()?;
/// ```
pub struct SerdeRows<T>(pub Vec<T>);

impl<T: serde::Serialize> crate::dataframe::IntoDataFrame for SerdeRows<T> {
    fn into_dataframe(
        self,
    ) -> Result<crate::dataframe::BuiltDataFrame, crate::dataframe::DataFrameError> {
        crate::serde::vec_to_dataframe(&self.0).map_err(Into::into)
    }
}

/// Read a `data.frame` into `SerdeRows<T>` via serde (the [`dataframe_to_vec`] path),
/// surfacing a [`DataFrameError`](crate::dataframe::DataFrameError).
///
/// Reading targets the [`SerdeRows`] wrapper (rather than a blanket `Vec<T>`) so the serde
/// read path never collides with the concrete `FromDataFrame for Vec<Row>` impls that
/// `#[derive(DataFrameRow)]` emits when a row also derives `Deserialize`. Unwrap via
/// `SerdeRows.0` or [`SerdeRows::into_inner`].
impl<T> crate::dataframe::FromDataFrame for SerdeRows<T>
where
    T: for<'de> serde::Deserialize<'de>,
{
    fn from_dataframe(
        df: crate::dataframe::DataFrame,
    ) -> Result<Self, crate::dataframe::DataFrameError> {
        Ok(SerdeRows(dataframe_to_vec(df.as_sexp())?))
    }
}

impl<T> SerdeRows<T> {
    /// Unwrap the inner `Vec<T>`.
    #[inline]
    pub fn into_inner(self) -> Vec<T> {
        self.0
    }
}

// endregion

// region: empty-df short-circuit

/// Detect a 0-row 0-column data.frame for which `DataFrame::from_sexp`
/// would error on the missing names attribute.
///
/// `vec_to_dataframe(&[])` returns such a value (a VECSXP of length 0 with
/// `class = "data.frame"` and `row.names = c(NA, 0)` but no names attribute).
/// Round-tripping that through `dataframe_to_vec` should yield `Ok(vec![])`,
/// not an error.
fn is_empty_dataframe(sexp: SEXP) -> bool {
    sexp.type_of() == SEXPTYPE::VECSXP && sexp.xlength() == 0 && sexp.is_data_frame()
}

// endregion

// region: enum-read configuration (#1060 + #1061)

/// Configuration for reading split/flattened enum data.frames back to `Vec<T>`.
///
/// Shared by the whole row/cell deserializer tree (through its `Frame`) so
/// both the top-level (`Collated`) and nested-field enum readers can honour
/// caller-chosen tag-column names.
///
/// - `top_level_tag` — set by [`dataframe_to_vec_collated`] for a Collated
///   frame whose *whole row* is an enum; the tag column is named by the caller
///   (symmetric with [`SplitShape::Collated { column }`](crate::serde::SplitShape)).
/// - `field_tags` — per-field tag-column overrides for nested enum fields
///   (`field → column`), set by [`dataframe_to_vec_with_enum_tags`]. Fields not
///   listed use the default `<field>_variant` (symmetric with the writer's
///   [`vec_to_dataframe_flatten_enums_with_tags`](crate::serde::vec_to_dataframe_flatten_enums_with_tags)).
/// - `struct_fields` — per-field opt-out from the `Option<Enum>` tag-column
///   heuristic (#1320), set by [`dataframe_to_vec_with_struct_fields`]. Listed
///   fields are always read as nested structs in `deserialize_option`.
#[derive(Default)]
struct EnumReadConfig {
    top_level_tag: Option<String>,
    field_tags: Vec<(String, String)>,
    struct_fields: Vec<String>,
}

impl EnumReadConfig {
    /// Tag-column override for a nested enum `field`, if the caller supplied one.
    fn field_tag(&self, field: &str) -> Option<&str> {
        self.field_tags
            .iter()
            .find(|(f, _)| f == field)
            .map(|(_, t)| t.as_str())
    }

    /// Did the caller declare `field` (flattened path) a nested struct, opting
    /// it out of the `Option<Enum>` tag-column heuristic (#1320)?
    fn is_struct_field(&self, field: &str) -> bool {
        self.struct_fields.iter().any(|f| f == field)
    }

    fn from_field_tags(tags: &[(&str, &str)]) -> Self {
        Self {
            field_tags: tags
                .iter()
                .map(|(f, t)| ((*f).to_owned(), (*t).to_owned()))
                .collect(),
            ..Self::default()
        }
    }

    fn from_top_level_tag(column: &str) -> Self {
        Self {
            top_level_tag: Some(column.to_owned()),
            ..Self::default()
        }
    }

    fn from_struct_fields(fields: &[&str]) -> Self {
        Self {
            struct_fields: fields.iter().map(|f| (*f).to_owned()).collect(),
            ..Self::default()
        }
    }
}

// endregion

// region: what a conversion reads, and keeps alive

/// A column of a [`Frame`]; the frame's scope roots both objects.
#[derive(Clone, Copy)]
struct Column {
    data: SEXP,
    /// The levels of a factor column (INTSXP + `class = "factor"`).
    levels: Option<SEXP>,
}

impl Column {
    /// A character column or a factor, whose cells are strings.
    fn is_text(self) -> bool {
        self.levels.is_some() || self.data.type_of() == SEXPTYPE::STRSXP
    }
}

/// The names, columns and factor levels of a data frame, read once.
///
/// `scope` roots them, so they stay as they are here when a callback of an
/// ALTREP column changes the data frame.
struct Frame<'scope> {
    /// The column names in *file* (i.e., R-side) order, `""` for `NA`. Nested
    /// prefix matching needs this order, which `vec_to_dataframe`'s columnar
    /// serializer emits.
    names: Vec<String>,
    columns: Vec<Column>,
    /// The first column of each name that is text and not empty.
    index: HashMap<String, usize>,
    nrow: usize,
    cfg: EnumReadConfig,
    _scope: &'scope ProtectScope,
}

impl<'scope> Frame<'scope> {
    fn new(view: DataFrame, cfg: EnumReadConfig, scope: &'scope ProtectScope) -> Self {
        let sexp = view.as_sexp();
        // SAFETY: the caller of the conversion roots the data frame, which
        // holds its names and an ordinary column. A computed column is fresh
        // and rooted before anything else runs, its levels right after it.
        let names_sexp = unsafe { scope.protect_raw(sexp.get_names()) };
        let columns: Vec<Column> = (0..sexp.xlength())
            .map(|i| unsafe {
                let data = scope.protect_raw(sexp.vector_elt(i));
                let levels = data
                    .is_factor()
                    .then(|| scope.protect_raw(data.get_levels()));
                Column { data, levels }
            })
            .collect();
        let mut names = Vec::with_capacity(columns.len());
        let mut index = HashMap::with_capacity(columns.len());
        for (i, position) in (0..names_sexp.xlength()).zip(0..) {
            // SAFETY: as above; a name an ALTREP vector returned is copied
            // while it is rooted.
            let charsxp = unsafe { OwnedProtect::new(names_sexp.string_elt(i)) };
            names.push(match crate::list::text_name(*charsxp) {
                Some(name) => {
                    if !name.is_empty() && position < columns.len() {
                        index.entry(name.to_owned()).or_insert(position);
                    }
                    name.to_owned()
                }
                None if charsxp.is_na_string() => String::new(),
                // A name that is not text (marked as bytes) reads lossily: it
                // is only matched against field names and shown in messages.
                None => unsafe { charsxp_to_cow_lossy(*charsxp) }.into_owned(),
            });
        }
        Self {
            names,
            columns,
            index,
            nrow: view.nrow(),
            cfg,
            _scope: scope,
        }
    }

    fn column(&self, name: &str) -> Option<Column> {
        self.index.get(name).map(|&i| self.columns[i])
    }
}

/// One row of a [`Frame`], and the strings its cells have lent out.
///
/// `'de` borrows a row, so a `&'de str` ends before the strings are released
/// and the next row is read.
struct Row<'sexp> {
    frame: &'sexp Frame<'sexp>,
    index: usize,
    /// Roots the elements that ALTREP columns and levels returned. An ordinary
    /// vector holds its elements, and the frame's scope roots that vector.
    strings: ChildRoots,
}

impl<'sexp> Row<'sexp> {
    fn new(frame: &'sexp Frame<'sexp>, index: usize) -> Self {
        Self {
            frame,
            index,
            strings: ChildRoots::default(),
        }
    }

    fn index_isize(&self) -> isize {
        self.index as isize
    }

    /// Whether the cell of `col` is `NA`: for a factor, the code.
    fn is_na(&self, col: Column) -> bool {
        let i = self.index_isize();
        match col.data.type_of() {
            SEXPTYPE::LGLSXP => col.data.logical_elt(i).is_na(),
            SEXPTYPE::INTSXP => col.data.integer_elt(i).is_na(),
            SEXPTYPE::REALSXP => col.data.real_elt(i).is_na(),
            SEXPTYPE::STRSXP => col.data.string_elt(i) == SEXP::na_string(),
            _ => false,
        }
    }

    /// The string of the character or factor column `col` in this row, valid
    /// for as long as the row is borrowed; `None` for an `NA` string or code.
    /// A code that is not a level is an error naming the column.
    fn string(&self, col: Column, col_name: &str) -> Result<Option<&str>, RSerdeError> {
        let (parent, charsxp) = if let Some(levels) = col.levels {
            let code = col.data.integer_elt(self.index_isize());
            if code.is_na() {
                return Ok(None);
            }
            let n_levels = levels.xlength();
            // R factor codes are 1-based; 0 and negatives are corruption.
            // `code` is i32 (R's stored level index); `n_levels` is R_xlen_t (isize).
            if code < 1 || (code as isize) > n_levels {
                return Err(RSerdeError::Message(format!(
                    "column {:?}: factor code {} out of range (n_levels = {})",
                    col_name, code, n_levels,
                )));
            }
            (levels, levels.string_elt((code - 1) as isize))
        } else {
            let charsxp = col.data.string_elt(self.index_isize());
            if charsxp == SEXP::na_string() {
                return Ok(None);
            }
            (col.data, charsxp)
        };
        // SAFETY: `charsxp` was just read from `parent`, which the frame's
        // scope roots. A translated string lives on R's memory stack, which
        // R unwinds when the enclosing `.Call` returns.
        unsafe { try_charsxp_to_str(self.strings.protect(parent, charsxp)) }
            .map(Some)
            .map_err(RSerdeError::not_text)
    }
}

// endregion

// region: row + cell deserializer

/// Row deserializer.
///
/// The `impl<'de> Deserializer<'de> for RowDeserializer<'de>` constrains `'de`
/// to the borrow of the row, so visitors that want `&'de str` see a borrow the
/// row keeps valid; `String`-wanting visitors fall back through serde's
/// default `visit_borrowed_str → visit_str`.
struct RowDeserializer<'sexp> {
    row: &'sexp Row<'sexp>,
}

impl<'de> Deserializer<'de> for RowDeserializer<'de> {
    type Error = RSerdeError;

    fn deserialize_any<V: Visitor<'de>>(self, _visitor: V) -> Result<V::Value, Self::Error> {
        Err(RSerdeError::Message(
            "dataframe row deserialiser only supports struct/map deserialisation".into(),
        ))
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_map(RowMapAccess::new(self.row, ""))
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_map(RowMapAccess::new(self.row, ""))
    }

    /// Top-level enum row (Collated shape, #1060).
    ///
    /// Only valid when [`dataframe_to_vec_collated`] configured a top-level tag
    /// column. The variant name is read from that column; the variant payload
    /// comes from the row's bare (un-prefixed) columns.
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        let Some(tag_col) = &self.row.frame.cfg.top_level_tag else {
            return Err(RSerdeError::Message(
                "dataframe row deserialiser: top-level enum requires a tag column — \
                 use dataframe_to_vec_collated(sexp, column)"
                    .into(),
            ));
        };
        let variant = read_tag_variant(self.row, tag_col)?;
        visitor.visit_enum(DfEnumAccess {
            row: self.row,
            variant,
            payload_prefix: String::new(),
        })
    }

    serde::forward_to_deserialize_any! {
        bool i8 i16 i32 i64 u8 u16 u32 u64 f32 f64 char str string bytes
        byte_buf option unit unit_struct newtype_struct seq tuple
        tuple_struct identifier ignored_any
    }
}

/// `MapAccess` that yields struct fields, optionally under a `prefix`.
///
/// At the top level `prefix == ""` and emitted keys are the heads of every
/// column name. For a nested struct accessed via field `address`, the
/// recursive `RowMapAccess` carries `prefix = "address_"` and emits heads
/// derived from columns starting with that prefix.
///
/// Each emitted key is the **first underscore-delimited segment** of a
/// column name after stripping the prefix. The visitor's choice of
/// `deserialize_*` decides whether to read a scalar cell or recurse via
/// [`MaybeNestedDeserializer`].
struct RowMapAccess<'sexp> {
    row: &'sexp Row<'sexp>,
    prefix: String,
    /// Distinct heads at this nesting level, in first-occurrence order.
    keys: Vec<String>,
    /// Cursor over `keys`.
    idx: usize,
}

impl<'sexp> RowMapAccess<'sexp> {
    fn new(row: &'sexp Row<'sexp>, prefix: &str) -> Self {
        Self {
            row,
            prefix: prefix.to_owned(),
            keys: derive_keys_at_prefix(&row.frame.names, prefix),
            idx: 0,
        }
    }
}

/// Derive the distinct keys visible at a given prefix.
///
/// Algorithm: for every column name starting with `prefix`, take the part
/// up to the first `_` after the prefix (or the whole remainder if no `_`).
/// Deduplicate while preserving the first-occurrence order in
/// `column_names`.
fn derive_keys_at_prefix(column_names: &[String], prefix: &str) -> Vec<String> {
    let mut out: Vec<String> = Vec::new();
    let mut seen: std::collections::HashSet<&str> = std::collections::HashSet::new();
    for name in column_names {
        let Some(rest) = name.strip_prefix(prefix) else {
            continue;
        };
        let head = match rest.find('_') {
            Some(i) => &rest[..i],
            None => rest,
        };
        if seen.insert(head) {
            out.push(head.to_owned());
        }
    }
    out
}

impl<'de> MapAccess<'de> for RowMapAccess<'de> {
    type Error = RSerdeError;

    fn next_key_seed<K: DeserializeSeed<'de>>(
        &mut self,
        seed: K,
    ) -> Result<Option<K::Value>, Self::Error> {
        if self.idx >= self.keys.len() {
            return Ok(None);
        }
        let name = self.keys[self.idx].as_str();
        seed.deserialize(de::value::StrDeserializer::new(name))
            .map(Some)
    }

    fn next_value_seed<V: DeserializeSeed<'de>>(
        &mut self,
        seed: V,
    ) -> Result<V::Value, Self::Error> {
        let head = self.keys[self.idx].clone();
        self.idx += 1;

        // The bare column at `prefix + head` (if any), or the nested columns
        // below it.
        seed.deserialize(MaybeNestedDeserializer::new(
            self.row,
            format!("{}{}", self.prefix, head),
        ))
    }
}

/// Deserialiser handed to the visitor for each map value.
///
/// Carries both possible interpretations of a key: a bare column (for
/// scalar fields) and a nested prefix (for nested struct fields). The
/// visitor's `deserialize_*` call picks which one.
struct MaybeNestedDeserializer<'sexp> {
    row: &'sexp Row<'sexp>,
    /// Full column name (`prefix + head`) for the scalar interpretation.
    bare_name: String,
    /// The bare column, or `None` if no such column exists.
    bare_col: Option<Column>,
    /// Prefix for the nested-struct interpretation (e.g., `"address_"`).
    nested_prefix: String,
}

impl<'sexp> MaybeNestedDeserializer<'sexp> {
    /// The column `name`, or a nested struct in the columns `<name>_*`.
    fn new(row: &'sexp Row<'sexp>, name: String) -> Self {
        Self {
            row,
            bare_col: row.frame.column(&name),
            nested_prefix: format!("{name}_"),
            bare_name: name,
        }
    }

    /// Build a `CellDeserializer` for the bare-column path, erroring if the
    /// bare column does not exist.
    fn cell_de<'a>(&'a self) -> Result<CellDeserializer<'sexp, 'a>, RSerdeError> {
        let col = self
            .bare_col
            .ok_or_else(|| RSerdeError::MissingField(self.bare_name.clone()))?;
        Ok(CellDeserializer {
            row: self.row,
            col,
            col_name: &self.bare_name,
        })
    }

    /// Tag-column name for this field when read as a flattened enum.
    ///
    /// Uses the caller-supplied override (`field → column`, #1061) if present;
    /// otherwise the default `<field>_variant` (`nested_prefix` already carries
    /// the trailing `_`).
    fn tag_column_name(&self) -> String {
        match self.row.frame.cfg.field_tag(&self.bare_name) {
            Some(name) => name.to_owned(),
            None => format!("{}variant", self.nested_prefix),
        }
    }
}

impl<'de> Deserializer<'de> for MaybeNestedDeserializer<'de> {
    type Error = RSerdeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        // If a bare column exists, dispatch like a scalar; otherwise recurse
        // into the nested-prefix map. This is a best-effort fallback for
        // visitors that don't pick a concrete `deserialize_*` path; user
        // code via `#[derive(Deserialize)]` always picks one.
        if self.bare_col.is_some() {
            self.cell_de()?.deserialize_any(visitor)
        } else {
            visitor.visit_map(RowMapAccess::new(self.row, &self.nested_prefix))
        }
    }

    fn deserialize_struct<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_map(RowMapAccess::new(self.row, &self.nested_prefix))
    }

    fn deserialize_map<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_map(RowMapAccess::new(self.row, &self.nested_prefix))
    }

    /// Nested enum field (#1060): flatten a `<field>_variant` tag column plus
    /// prefixed `<field>_<sub>` payload columns back into an enum.
    ///
    /// Symmetric with the writer's
    /// [`vec_to_dataframe_flatten_enums`](crate::serde::vec_to_dataframe_flatten_enums):
    /// the tag column supplies the variant name and the payload columns (read
    /// under `nested_prefix`) supply the fields.
    fn deserialize_enum<V: Visitor<'de>>(
        self,
        _name: &'static str,
        _variants: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        let tag_col_name = self.tag_column_name();
        let variant = read_tag_variant(self.row, &tag_col_name)?;
        visitor.visit_enum(DfEnumAccess {
            row: self.row,
            variant,
            payload_prefix: self.nested_prefix,
        })
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        // Bare scalar column present → delegate to the cell deserialiser's
        // NA-aware path.
        if self.bare_col.is_some() {
            return self.cell_de()?.deserialize_option(visitor);
        }
        // No bare column. This is either an `Option<NestedStruct>` or an
        // `Option<Enum>` field. Only the enum case has a row-wise NA signal:
        // its `<field>_variant` (or configured) tag column is a character
        // column that is NA on `None` rows (writer emits nothing for those,
        // Union-fill leaves the tag NA). If such a tag column exists and its
        // cell is NA, the value is `None`.
        //
        // For `Option<NestedStruct>` there is no such signal — the writer
        // never emits a per-row presence flag — so it stays `Some(...)`
        // (documented limitation; see the type-level docs). Corollary (#1320):
        // a nested struct with a sub-field literally named `variant` collides
        // with the tag-column name and an NA cell there reads the whole struct
        // as `None` — serde exposes no inner-type info here to disambiguate.
        // The per-field opt-out below is the caller-side fix.
        //
        // Per-field opt-out (#1320): the caller declared this field a nested
        // struct via [`dataframe_to_vec_with_struct_fields`] — never consult
        // the tag-column heuristic, always read the payload.
        if self.row.frame.cfg.is_struct_field(&self.bare_name) {
            return visitor.visit_some(self);
        }
        if let Some(tag_col) = self.row.frame.column(&self.tag_column_name())
            && tag_col.is_text()
            && self.row.is_na(tag_col)
        {
            return visitor.visit_none();
        }
        visitor.visit_some(self)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        // serde calls this when a field is unknown to the visitor; just
        // consume and discard. Doesn't matter whether bare or nested.
        let _ = self;
        visitor.visit_unit()
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_bool(visitor)
    }
    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_i8(visitor)
    }
    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_i16(visitor)
    }
    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_i32(visitor)
    }
    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_i64(visitor)
    }
    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_u8(visitor)
    }
    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_u16(visitor)
    }
    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_u32(visitor)
    }
    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_u64(visitor)
    }
    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_f32(visitor)
    }
    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_f64(visitor)
    }
    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_char(visitor)
    }
    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_str(visitor)
    }
    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_string(visitor)
    }
    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.cell_de()?.deserialize_identifier(visitor)
    }

    serde::forward_to_deserialize_any! {
        bytes byte_buf unit unit_struct newtype_struct seq tuple
        tuple_struct
    }
}

/// Deserializer for a single cell.
///
/// `'sexp` is the borrow of the [`Row`], which keeps the strings of its cells
/// valid. `'n` is the borrow of the column name from the parent
/// [`RowMapAccess`]. Character cells and factor labels go through
/// `visit_borrowed_str` so visitors that want `&'sexp str` see the borrow;
/// `DeserializeOwned` visitors fall back via serde's default
/// `visit_borrowed_str → visit_str`, which copies into a `String`.
struct CellDeserializer<'sexp, 'n> {
    row: &'sexp Row<'sexp>,
    col: Column,
    col_name: &'n str,
}

impl<'sexp> CellDeserializer<'sexp, '_> {
    fn sexp_type(&self) -> SEXPTYPE {
        self.col.data.type_of()
    }

    fn col_type_name(&self) -> String {
        self.sexp_type().type_name().to_string()
    }

    fn type_mismatch(&self, expected: &'static str) -> RSerdeError {
        RSerdeError::Message(format!(
            "column {:?}: type mismatch: expected {}, got {}",
            self.col_name,
            expected,
            self.col_type_name()
        ))
    }

    fn row_isize(&self) -> isize {
        self.row.index_isize()
    }

    /// The string of a character or factor cell that must not be `NA`.
    fn required_string(&self) -> Result<&'sexp str, RSerdeError> {
        if !self.col.is_text() {
            return Err(self.type_mismatch("character"));
        }
        self.row
            .string(self.col, self.col_name)?
            .ok_or(RSerdeError::UnexpectedNa)
    }
}

impl<'de> Deserializer<'de> for CellDeserializer<'de, '_> {
    type Error = RSerdeError;

    fn deserialize_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let i = self.row_isize();
        // Factors (INTSXP + class = "factor") surface as their level labels in
        // `deserialize_any`: that's the most natural representation for
        // self-describing consumers like `serde_json::Value`. Code-typed
        // fields go through `deserialize_i32` instead and stay on the integer
        // path.
        if self.col.is_text() {
            return match self.row.string(self.col, self.col_name)? {
                Some(s) => visitor.visit_borrowed_str(s),
                None => visitor.visit_none(),
            };
        }
        match self.sexp_type() {
            SEXPTYPE::LGLSXP => {
                let v = self.col.data.logical_elt(i);
                if v.is_na() {
                    visitor.visit_none()
                } else {
                    visitor.visit_bool(v != 0)
                }
            }
            SEXPTYPE::INTSXP => {
                let v = self.col.data.integer_elt(i);
                if v.is_na() {
                    visitor.visit_none()
                } else {
                    visitor.visit_i32(v)
                }
            }
            SEXPTYPE::REALSXP => {
                let v = self.col.data.real_elt(i);
                if v.is_na() {
                    visitor.visit_none()
                } else {
                    visitor.visit_f64(v)
                }
            }
            _ => Err(RSerdeError::UnsupportedType {
                sexptype: self.sexp_type() as i32,
            }),
        }
    }

    fn deserialize_bool<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.sexp_type() != SEXPTYPE::LGLSXP {
            return Err(self.type_mismatch("logical"));
        }
        let v = self.col.data.logical_elt(self.row_isize());
        if v.is_na() {
            return Err(RSerdeError::UnexpectedNa);
        }
        visitor.visit_bool(v != 0)
    }

    fn deserialize_i8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = deserialize_integer_cell(&self)?;
        if v < i8::MIN as i32 || v > i8::MAX as i32 {
            return Err(RSerdeError::Overflow {
                from: "i32",
                to: "i8",
            });
        }
        visitor.visit_i8(v as i8)
    }

    fn deserialize_i16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = deserialize_integer_cell(&self)?;
        if v < i16::MIN as i32 || v > i16::MAX as i32 {
            return Err(RSerdeError::Overflow {
                from: "i32",
                to: "i16",
            });
        }
        visitor.visit_i16(v as i16)
    }

    fn deserialize_i32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.sexp_type() == SEXPTYPE::REALSXP {
            return visitor.visit_i32(i32_from_real(self.col.data.real_elt(self.row_isize()))?);
        }
        visitor.visit_i32(deserialize_integer_cell(&self)?)
    }

    fn deserialize_i64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.sexp_type() {
            SEXPTYPE::INTSXP => {
                let v = self.col.data.integer_elt(self.row_isize());
                if v.is_na() {
                    return Err(RSerdeError::UnexpectedNa);
                }
                visitor.visit_i64(v as i64)
            }
            SEXPTYPE::REALSXP => {
                visitor.visit_i64(integer_from_real(self.col.data.real_elt(self.row_isize()))?)
            }
            _ => Err(self.type_mismatch("integer or numeric")),
        }
    }

    fn deserialize_u8<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = deserialize_integer_cell(&self)?;
        if v < 0 || v > u8::MAX as i32 {
            return Err(RSerdeError::Overflow {
                from: "i32",
                to: "u8",
            });
        }
        visitor.visit_u8(v as u8)
    }

    fn deserialize_u16<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = deserialize_integer_cell(&self)?;
        if v < 0 || v > u16::MAX as i32 {
            return Err(RSerdeError::Overflow {
                from: "i32",
                to: "u16",
            });
        }
        visitor.visit_u16(v as u16)
    }

    fn deserialize_u32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.sexp_type() {
            SEXPTYPE::INTSXP => {
                let v = self.col.data.integer_elt(self.row_isize());
                if v.is_na() {
                    return Err(RSerdeError::UnexpectedNa);
                }
                if v < 0 {
                    return Err(RSerdeError::Overflow {
                        from: "i32",
                        to: "u32",
                    });
                }
                visitor.visit_u32(v as u32)
            }
            SEXPTYPE::REALSXP => {
                visitor.visit_u32(integer_from_real(self.col.data.real_elt(self.row_isize()))?)
            }
            _ => Err(self.type_mismatch("integer or numeric")),
        }
    }

    fn deserialize_u64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        match self.sexp_type() {
            SEXPTYPE::INTSXP => {
                let v = self.col.data.integer_elt(self.row_isize());
                if v.is_na() {
                    return Err(RSerdeError::UnexpectedNa);
                }
                if v < 0 {
                    return Err(RSerdeError::Overflow {
                        from: "i32",
                        to: "u64",
                    });
                }
                visitor.visit_u64(v as u64)
            }
            SEXPTYPE::REALSXP => {
                visitor.visit_u64(integer_from_real(self.col.data.real_elt(self.row_isize()))?)
            }
            _ => Err(self.type_mismatch("integer or numeric")),
        }
    }

    fn deserialize_f32<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = deserialize_real_cell(&self)?;
        visitor.visit_f32(v as f32)
    }

    fn deserialize_f64<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let v = deserialize_real_cell(&self)?;
        visitor.visit_f64(v)
    }

    fn deserialize_char<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        let s = self.required_string()?;
        let mut chars = s.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => visitor.visit_char(c),
            _ => Err(RSerdeError::TypeMismatch {
                expected: "single character",
                actual: format!("string of length {}", s.len()),
            }),
        }
    }

    fn deserialize_str<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        // Factor (INTSXP + class = "factor") → emit the label string.
        // STRSXP → emit the CHARSXP borrow. Everything else → type mismatch.
        // `DeserializeOwned` visitors handle the borrowed path via serde's
        // default `visit_borrowed_str → visit_str` fallback, which copies into
        // a `String`.
        visitor.visit_borrowed_str(self.required_string()?)
    }

    fn deserialize_string<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.deserialize_str(visitor)
    }

    fn deserialize_option<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        if self.row.is_na(self.col) {
            visitor.visit_none()
        } else {
            visitor.visit_some(self)
        }
    }

    fn deserialize_identifier<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        self.deserialize_str(visitor)
    }

    fn deserialize_ignored_any<V: Visitor<'de>>(self, visitor: V) -> Result<V::Value, Self::Error> {
        visitor.visit_unit()
    }

    serde::forward_to_deserialize_any! {
        bytes byte_buf unit unit_struct newtype_struct seq tuple tuple_struct
        map struct enum
    }
}

// endregion

// region: enum access (split/flattened enum reader, #1060 + #1061)

/// Read the variant name from a tag column at `row`.
///
/// The tag column is emitted by the writer as a character column holding the
/// serde variant name (PascalCase by default). Errors if the column is absent
/// (naming the expected column), NA (a required enum with no variant), or not
/// a character/factor column.
fn read_tag_variant<'a>(row: &'a Row<'_>, tag_col: &str) -> Result<&'a str, RSerdeError> {
    let col = row.frame.column(tag_col).ok_or_else(|| {
        RSerdeError::Message(format!(
            "enum reader: expected variant-tag column {:?} not found in data.frame (columns: {:?})",
            tag_col, row.frame.names,
        ))
    })?;
    if !col.is_text() {
        return Err(RSerdeError::Message(format!(
            "enum reader: variant-tag column {:?} must be character (or factor), got {}",
            tag_col,
            col.data.type_of().type_name(),
        )));
    }
    row.string(col, tag_col)?.ok_or_else(|| {
        RSerdeError::Message(format!(
            "enum reader: variant-tag column {tag_col:?} is NA at row {} \
             (use Option<Enum> for absent variants)",
            row.index
        ))
    })
}

/// `EnumAccess` over a row's variant: the variant name has already been read
/// from the tag column; the payload lives in the (optionally prefixed) columns.
struct DfEnumAccess<'sexp> {
    row: &'sexp Row<'sexp>,
    /// Variant name read from the tag column.
    variant: &'sexp str,
    /// `""` for a top-level Collated row (payload = bare columns); `"<field>_"`
    /// for a nested enum field (payload = prefixed columns).
    payload_prefix: String,
}

impl<'de> EnumAccess<'de> for DfEnumAccess<'de> {
    type Error = RSerdeError;
    type Variant = DfVariantAccess<'de>;

    fn variant_seed<V: DeserializeSeed<'de>>(
        self,
        seed: V,
    ) -> Result<(V::Value, Self::Variant), Self::Error> {
        // Unknown variant strings surface serde's standard `unknown variant`
        // error via the `__Field` seed.
        let variant = seed.deserialize(de::value::StrDeserializer::new(self.variant))?;
        Ok((
            variant,
            DfVariantAccess {
                row: self.row,
                payload_prefix: self.payload_prefix,
            },
        ))
    }
}

/// `VariantAccess` mirroring the writer's per-variant column layout: unit
/// variants carry no payload; struct/newtype-struct variants flatten their
/// fields under the prefix; tuple variants land as `<prefix>_0`, `<prefix>_1`.
struct DfVariantAccess<'sexp> {
    row: &'sexp Row<'sexp>,
    payload_prefix: String,
}

impl<'de> VariantAccess<'de> for DfVariantAccess<'de> {
    type Error = RSerdeError;

    fn unit_variant(self) -> Result<(), Self::Error> {
        Ok(())
    }

    fn newtype_variant_seed<T: DeserializeSeed<'de>>(
        self,
        seed: T,
    ) -> Result<T::Value, Self::Error> {
        // The writer only produces newtype variants wrapping a struct, whose
        // fields flatten under the prefix. Drive the inner value through a
        // deserializer that recurses into the prefixed columns as a struct/map;
        // a scalar newtype (which the writer rejects) would surface a missing
        // bare column here.
        let de = MaybeNestedDeserializer {
            row: self.row,
            // `bare_name` (no trailing `_`) is only used for error messages.
            bare_name: self
                .payload_prefix
                .strip_suffix('_')
                .unwrap_or(&self.payload_prefix)
                .to_owned(),
            bare_col: None,
            nested_prefix: self.payload_prefix,
        };
        seed.deserialize(de)
    }

    fn tuple_variant<V: Visitor<'de>>(
        self,
        len: usize,
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        visitor.visit_seq(EnumTupleSeqAccess {
            access: self,
            idx: 0,
            len,
        })
    }

    fn struct_variant<V: Visitor<'de>>(
        self,
        _fields: &'static [&'static str],
        visitor: V,
    ) -> Result<V::Value, Self::Error> {
        // Payload fields are the columns under `payload_prefix`. The tag column
        // (also under the prefix) shows up as an extra key and is skipped by
        // serde's default unknown-field handling (→ `visit_unit`).
        visitor.visit_map(RowMapAccess::new(self.row, &self.payload_prefix))
    }
}

/// `SeqAccess` for a tuple variant: element `i` reads column
/// `<payload_prefix>_<i>` (matching the writer's `<field>__0`, `<field>__1`).
struct EnumTupleSeqAccess<'sexp> {
    access: DfVariantAccess<'sexp>,
    idx: usize,
    len: usize,
}

impl<'de> SeqAccess<'de> for EnumTupleSeqAccess<'de> {
    type Error = RSerdeError;

    fn next_element_seed<T: DeserializeSeed<'de>>(
        &mut self,
        seed: T,
    ) -> Result<Option<T::Value>, Self::Error> {
        if self.idx >= self.len {
            return Ok(None);
        }
        let col_name = format!("{}_{}", self.access.payload_prefix, self.idx);
        self.idx += 1;
        let de = MaybeNestedDeserializer::new(self.access.row, col_name);
        seed.deserialize(de).map(Some)
    }

    fn size_hint(&self) -> Option<usize> {
        Some(self.len - self.idx)
    }
}

// endregion

// region: per-row dispatch

/// Per-row deserialisation loop shared by all three public entry points.
///
/// Lends a [`Row`] to each row's deserializer; the HRTB constraint
/// (`T: for<'de> Deserialize<'de>`) lets each row pick `'de` as that borrow,
/// so visitors that want `&str` see a borrow of the SEXP's data and
/// `DeserializeOwned` visitors copy via serde's default fallback. The caller
/// roots the data frame.
fn deserialize_rows<T>(view: DataFrame, cfg: EnumReadConfig) -> Result<Vec<T>, RSerdeError>
where
    T: for<'de> serde::Deserialize<'de>,
{
    // SAFETY: a conversion runs on R's main thread, and the scope drops before
    // the root the caller holds.
    let scope = unsafe { ProtectScope::new() };
    let frame = Frame::new(view, cfg, &scope);
    let mut rows: Vec<T> = Vec::with_capacity(frame.nrow);
    for i in 0..frame.nrow {
        let row = Row::new(&frame, i);
        rows.push(T::deserialize(RowDeserializer { row: &row })?);
    }
    Ok(rows)
}

// endregion

// region: shared cell helpers

/// Read an integer cell, failing on NA and type mismatch.
fn deserialize_integer_cell(de: &CellDeserializer<'_, '_>) -> Result<i32, RSerdeError> {
    if de.sexp_type() != SEXPTYPE::INTSXP {
        return Err(de.type_mismatch("integer"));
    }
    let v = de.col.data.integer_elt(de.row_isize());
    if v.is_na() {
        return Err(RSerdeError::UnexpectedNa);
    }
    Ok(v)
}

/// Read a real cell, accepting integer columns via widening.
fn deserialize_real_cell(de: &CellDeserializer<'_, '_>) -> Result<f64, RSerdeError> {
    match de.sexp_type() {
        SEXPTYPE::REALSXP => {
            let v = de.col.data.real_elt(de.row_isize());
            if v.is_na() {
                return Err(RSerdeError::UnexpectedNa);
            }
            Ok(v)
        }
        SEXPTYPE::INTSXP => {
            let v = de.col.data.integer_elt(de.row_isize());
            if v.is_na() {
                return Err(RSerdeError::UnexpectedNa);
            }
            Ok(v as f64)
        }
        _ => Err(de.type_mismatch("numeric or integer")),
    }
}

// endregion
