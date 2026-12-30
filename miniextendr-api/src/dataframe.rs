//! One rooted R `data.frame` for input, construction, editing and return.
//!
//! ```ignore
//! let df = rows.into_dataframe()?;
//! let rows: Vec<Row> = Vec::<Row>::from_dataframe(&df)?;
//! let subset = df.select(&["id", "value"]);
//! ```
//!
//! # One error contract
//!
//! Every conversion failure surfaces as [`DataFrameError`]. The serde column assembler's
//! internal `RSerdeError` is bridged via `From<RSerdeError>`; the parallel R→Rust reader
//! reports through `DataFrameError` rather than a bare `String`.

use crate::from_r::{SexpClassError, SexpError, TryFromSexp};
use crate::into_r::IntoR;
use crate::list::{List, NamedList};
use crate::rvector::{IndexRange, MapElement, Rows};
use crate::typed_list::{TypedList, TypedListError, TypedListSpec, validate_list};
use crate::{IsNA, SEXP, SEXPTYPE, SexpExt};

pub mod group;
pub use group::{GroupDeclaration, GroupKey, GroupedDataFrame, RealKey, group_rows};

mod reader;
#[doc(hidden)]
pub use reader::{ColumnProjection, ColumnReader, check_variant_tags, gather_rows};

mod shape;
pub use shape::{DataFrameShape, SplitResults};

mod borrowed;
#[cfg(feature = "rayon")]
#[doc(hidden)]
pub use borrowed::ParallelBorrowedRows;
pub use borrowed::{DataFrameRowBorrow, DataFrameRowSplitBorrow};
#[doc(hidden)]
pub use borrowed::{StringColumn, adopt_column_list};

/// The generated struct tag is constant. The string writer interns it on
/// the first row and reuses the character in the protected output vector.
#[doc(hidden)]
pub fn repeated_tag(tag: &'static str, len: usize) -> SEXP {
    crate::into_r::str_iter_to_strsxp(std::iter::repeat_n(tag, len))
}

// region: Error type

/// Error returned by any [`DataFrame`] construction, read, or conversion path.
///
/// This is the single data-frame error contract: the row-buffer build path, the serde
/// columnar path, the parallel R→Rust reader, and validation all surface a `DataFrameError`.
#[derive(Debug, Clone)]
pub enum DataFrameError {
    /// The SEXP is not a VECSXP; carries the SEXPTYPE it was.
    NotList(SEXPTYPE),
    /// The object does not inherit from `data.frame`.
    NotDataFrame,
    /// The list has no `names` attribute (columns must be named).
    NoNames,
    /// Could not extract `nrow` from `row.names` attribute.
    BadRowNames(String),
    /// Columns in a named list or row companion have unequal row counts.
    UnequalLengths {
        /// First column row count.
        expected: usize,
        /// Every mismatched column, in order, with its actual row count.
        columns: Vec<(String, usize)>,
    },
    /// A row could not be turned into named columns (e.g. unnamed list elements
    /// in a `IntoList`-derived row). Replaces the old `panic!` on this path.
    UnnamedColumns,
    /// [`DataFrame::group_by`] referenced a column name that does not exist.
    NoSuchColumn(String),
    /// [`DataFrame::group_by_multi`] was called with an empty column slice.
    EmptyGroupColumns,
    /// [`DataFrame::group_by`] on a column type with no grouping semantics
    /// (list-columns, complex, raw, bit64 `integer64`, …).
    UnsupportedGroupColumn {
        /// The offending column name.
        column: String,
        /// Its SEXPTYPE (or `"integer64"`), rendered for the message.
        type_of: String,
    },
    /// [`DataFrame::group_by_metadata`] was called on a frame that does not
    /// inherit from `grouped_df` or `rowwise_df`.
    NotGroupedDataFrame,
    /// A frame inherits from `grouped_df` or `rowwise_df`, but its `groups`
    /// attribute is missing or is not a data frame with at least one column.
    /// dplyr treats such a frame as corrupt, not as ungrouped ("The `groups`
    /// attribute must be a data frame.").
    GroupsNotDataFrame,
    /// The last column of a grouped frame's `groups` attribute is not called
    /// `.rows` (dplyr: "The last column of the `groups` attribute must be
    /// called `.rows`.").
    MissingGroupRows,
    /// The `.rows` column of a grouped frame's `groups` attribute is not a
    /// list of integer vectors (dplyr: "The `.rows` column must be list of
    /// one-based integer vectors."). Doubles are rejected, as in dplyr.
    BadGroupRows {
        /// The 0-based group (row of the `groups` frame) whose element is not
        /// an integer vector, or `None` when the `.rows` column itself is not
        /// a list. The message numbers groups from 1, as R does.
        group: Option<usize>,
        /// R's `typeof()` of the offending element (or of the `.rows`
        /// column), rendered for the message.
        type_of: String,
    },
    /// A `.rows` index was `< 1` or `> nrow` of the source frame: the
    /// grouping metadata is stale. The message names the usual cause (the
    /// frame was subset without dplyr loaded) and the fix.
    GroupIndexOutOfRange {
        /// The 0-based group whose `.rows` carried the bad index; the message
        /// numbers it from 1, as R does.
        group: usize,
        /// The offending 1-based index value.
        value: i64,
        /// The source frame's row count (valid indices are `1..=nrow`).
        nrow: usize,
    },
    /// No group's `.rows` holds this row of the source frame: the grouping
    /// metadata is stale (the message names the cause and the fix).
    GroupRowUncovered {
        /// The first uncovered 0-based row; the message numbers it from 1.
        row: usize,
        /// The source frame's row count.
        nrow: usize,
    },
    /// Two `.rows` entries hold the same row of the source frame (in two
    /// groups, or twice in one): the grouping metadata is stale (the message
    /// names the cause and the fix).
    GroupRowDuplicated {
        /// The 0-based row; the message numbers it from 1.
        row: usize,
        /// The 0-based group that held the row first.
        first_group: usize,
        /// The 0-based group that held it again (equal to `first_group` for a
        /// row listed twice in one group).
        second_group: usize,
    },
    /// A cached group contains a row whose current key differs from that group's key.
    GroupRowKeyMismatch {
        /// The 0-based row in the source frame.
        row: usize,
        /// The 0-based group that claims the row.
        group: usize,
        /// The grouping column whose key differs.
        column: String,
    },
    /// A serde-driven schema/serialize/deserialize failure (the bridged
    /// `RSerdeError` text) or another conversion failure carried as a message.
    Conversion(String),
}

impl std::fmt::Display for DataFrameError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DataFrameError::NotList(actual) => write!(
                f,
                "expected a data frame, got {}",
                crate::typed_list::sexptype_name(*actual)
            ),
            DataFrameError::NotDataFrame => write!(f, "object does not inherit from data.frame"),
            DataFrameError::NoNames => write!(f, "data.frame has no column names"),
            DataFrameError::BadRowNames(msg) => {
                write!(f, "could not extract nrow from row.names: {}", msg)
            }
            DataFrameError::UnequalLengths { expected, columns } => {
                for (i, (column, actual)) in columns.iter().enumerate() {
                    if i > 0 {
                        write!(f, "; ")?;
                    }
                    write!(
                        f,
                        "column {column:?} has length {actual} (expected {expected})"
                    )?;
                }
                Ok(())
            }
            DataFrameError::UnnamedColumns => {
                write!(f, "cannot create data frame from unnamed list elements")
            }
            DataFrameError::NoSuchColumn(name) => {
                write!(f, "no such column: {:?}", name)
            }
            DataFrameError::EmptyGroupColumns => {
                write!(f, "group_by_multi requires at least one column")
            }
            DataFrameError::UnsupportedGroupColumn { column, type_of } => write!(
                f,
                "cannot group by column {:?} ({}): supported key types are factor, \
                 character, integer, logical, and double (including Date and POSIXct)",
                column, type_of
            ),
            DataFrameError::NotGroupedDataFrame => write!(
                f,
                "not a grouped_df: the frame does not inherit from grouped_df or rowwise_df; \
                 use group_by/group_by_multi to compute grouping instead"
            ),
            DataFrameError::GroupsNotDataFrame => write!(
                f,
                "not a valid grouped_df or rowwise_df: the `groups` attribute must be a data \
                 frame. {}",
                CORRUPT_GROUPS_HINT
            ),
            DataFrameError::MissingGroupRows => write!(
                f,
                "not a valid grouped_df or rowwise_df: the last column of the `groups` \
                 attribute must be called `.rows`. {}",
                CORRUPT_GROUPS_HINT
            ),
            DataFrameError::BadGroupRows {
                group: None,
                type_of,
            } => write!(
                f,
                "not a valid grouped_df or rowwise_df: the `.rows` column must be a list of \
                 one-based integer vectors, not {}. {}",
                type_of, CORRUPT_GROUPS_HINT
            ),
            DataFrameError::BadGroupRows {
                group: Some(group),
                type_of,
            } => write!(
                f,
                "not a valid grouped_df or rowwise_df: the `.rows` column must be a list of \
                 one-based integer vectors, but the element for group {} is {}. {}",
                group + 1,
                type_of,
                CORRUPT_GROUPS_HINT
            ),
            DataFrameError::GroupIndexOutOfRange { group, value, nrow } => write!(
                f,
                "grouped_df `.rows` index {} for group {} is out of range (the frame has \
                 {} rows; valid indices are 1..={}). {}",
                value,
                group + 1,
                nrow,
                nrow,
                STALE_GROUPS_HINT
            ),
            DataFrameError::GroupRowUncovered { row, nrow } => write!(
                f,
                "grouped_df `.rows` do not cover row {} (the frame has {} rows; each row \
                 belongs to exactly one group). {}",
                row + 1,
                nrow,
                STALE_GROUPS_HINT
            ),
            DataFrameError::GroupRowDuplicated {
                row,
                first_group,
                second_group,
            } if first_group == second_group => write!(
                f,
                "grouped_df `.rows` list row {} twice in group {} (each row belongs to \
                 exactly one group). {}",
                row + 1,
                first_group + 1,
                STALE_GROUPS_HINT
            ),
            DataFrameError::GroupRowDuplicated {
                row,
                first_group,
                second_group,
            } => write!(
                f,
                "grouped_df `.rows` put row {} in both group {} and group {} (each row \
                 belongs to exactly one group). {}",
                row + 1,
                first_group + 1,
                second_group + 1,
                STALE_GROUPS_HINT
            ),
            DataFrameError::GroupRowKeyMismatch { row, group, column } => write!(
                f,
                "grouped_df row {} does not match group {} in column '{}'. {}",
                row + 1,
                group + 1,
                column,
                STALE_GROUPS_HINT
            ),
            DataFrameError::Conversion(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for DataFrameError {}

/// The condition a `DataFrameError` raises in R: its message, no class or
/// fields. It is [`AsDataFrame`](crate::convert::AsDataFrame)'s
/// `IntoR::Error`.
impl crate::condition::RConditionData for DataFrameError {
    fn message(&self) -> String {
        self.to_string()
    }
}

/// The cause and the fix that the stale-`.rows` errors
/// ([`DataFrameError::GroupIndexOutOfRange`],
/// [`DataFrameError::GroupRowUncovered`],
/// [`DataFrameError::GroupRowDuplicated`], [`DataFrameError::GroupRowKeyMismatch`])
/// append to their message.
const STALE_GROUPS_HINT: &str = "The `groups` metadata is stale: the grouped frame was \
     likely subset or reordered without dplyr loaded, which keeps the old `groups` attribute. \
     Regroup it with dplyr::group_by() (with dplyr loaded, `[` regroups by itself), or read just \
     the grouping declaration (DataFrame::group_declaration) and group the current rows.";

/// The fix that the corrupt-`groups` errors ([`DataFrameError::GroupsNotDataFrame`],
/// [`DataFrameError::MissingGroupRows`], [`DataFrameError::BadGroupRows`])
/// append to their message.
const CORRUPT_GROUPS_HINT: &str = "dplyr's validators reject such a frame too. Strip the \
     grouping with dplyr::ungroup(), then regroup it with dplyr::group_by().";

#[cfg(feature = "serde")]
impl From<crate::serde::RSerdeError> for DataFrameError {
    fn from(e: crate::serde::RSerdeError) -> Self {
        DataFrameError::Conversion(e.to_string())
    }
}
// endregion

// region: DataFrame

/// A validated, rooted R `data.frame`. Cloning shares one [`crate::RObject`]
/// root, not the columns' contents. Reading and editing borrow the frame;
/// edits return independent handles. Returning it through [`IntoR`] hands R
/// the same object without materializing its columns.
///
/// ```compile_fail,E0277
/// fn requires_copy<T: Copy>() {}
/// requires_copy::<miniextendr_api::DataFrame>();
/// ```
/// ```compile_fail,E0277
/// fn requires_send<T: Send>() {}
/// requires_send::<miniextendr_api::DataFrame>();
/// ```
#[derive(Clone)]
pub struct DataFrame(crate::RObject);

impl crate::RObject {
    /// Validate frame metadata and share this object's existing root.
    pub fn dataframe(&self) -> Result<DataFrame, DataFrameError> {
        let sexp = self.as_sexp();
        let stype = sexp.type_of();
        if stype != SEXPTYPE::VECSXP {
            return Err(DataFrameError::NotList(stype));
        }
        if !sexp.is_data_frame() {
            return Err(DataFrameError::NotDataFrame);
        }
        if sexp.get_names().is_nil() {
            return Err(DataFrameError::NoNames);
        }
        extract_nrow(sexp)?;
        Ok(DataFrame(self.clone()))
    }
}

impl From<DataFrame> for crate::RObject {
    fn from(frame: DataFrame) -> Self {
        frame.0
    }
}

impl DataFrame {
    /// Take a root immediately, without revalidating a freshly assembled frame.
    ///
    /// # Safety
    /// Run on R's thread. `sexp` must be a live, well-formed `data.frame`.
    #[doc(hidden)]
    pub unsafe fn from_built_sexp(sexp: SEXP) -> Self {
        Self(crate::RObject::root(sexp))
    }

    /// Wrap an existing R `data.frame` SEXP, validating it.
    ///
    /// Validates that the object:
    /// 1. Is a VECSXP (list)
    /// 2. Inherits from `"data.frame"`
    /// 3. Has a `names` attribute
    /// 4. Has extractable `row.names` for nrow
    ///
    /// # Errors
    ///
    /// Returns [`DataFrameError`] if validation fails.
    pub fn from_sexp(sexp: SEXP) -> Result<Self, DataFrameError> {
        crate::RObject::root(sexp).dataframe()
    }

    // region: Read API (R → Rust column / row access)

    /// Read the first column with this nonempty name. Stop at the first match;
    /// no index is built and later names are not requested.
    ///
    /// `Ok(None)` means absent. A present column keeps the converter's error.
    /// Choose [`RVector<T>`](crate::RVector) to keep the column independently
    /// rooted without decoding its elements, or `Vec<T>` for an owned copy.
    pub fn column<T>(&self, name: &str) -> Result<Option<T>, T::Error>
    where
        T: TryFromSexp<Access: crate::from_r::access::RawReadable>,
    {
        if !name.is_empty()
            && let Some((i, _)) = self.as_list().text_names().find(|&(_, s)| s == name)
        {
            return self.column_index(usize::try_from(i).expect("nonnegative list position"));
        }
        Ok(None)
    }

    /// Read a column by zero-based index without visiting its name. Out of
    /// bounds is `Ok(None)`; an incompatible column is `Err`.
    pub fn column_index<T>(&self, idx: usize) -> Result<Option<T>, T::Error>
    where
        T: TryFromSexp<Access: crate::from_r::access::RawReadable>,
    {
        if idx >= self.ncol() {
            return Ok(None);
        }
        // An ALTLIST can return a fresh child. Keep it alive while the
        // converter allocates, including when it acquires its own root.
        let i = isize::try_from(idx).expect("index below XLENGTH");
        let child = unsafe { crate::OwnedProtect::new(self.as_sexp().vector_elt(i)) };
        T::try_from_sexp(child.get()).map(Some)
    }

    /// Get the raw SEXP of the first matching column, without rooting it.
    #[inline]
    pub fn column_raw(&self, name: &str) -> Option<SEXP> {
        if name.is_empty() {
            return None;
        }
        self.as_list().get_named_sexp(name)
    }

    /// Number of rows.
    #[inline]
    pub fn nrow(&self) -> usize {
        extract_nrow(self.as_sexp()).unwrap_or(0)
    }

    /// Number of columns.
    #[inline]
    pub fn ncol(&self) -> usize {
        self.as_sexp().len()
    }

    /// Collect column names in column order, each read with its own encoding
    /// (a Latin-1 name is translated). An `NA` name reads as `""`, and a frame
    /// without names gives an empty vector.
    ///
    /// # Errors
    ///
    /// A name marked as bytes, or one that is not valid UTF-8, is not text:
    /// the error names every such column, 1-based (`marked as bytes, not text
    /// (elements 2, 4)`). Refuse the frame with it rather than defaulting it
    /// away: `unwrap_or_default()` would read a frame with one such name as a
    /// frame with no names, and shift every other name off its column.
    pub fn names(&self) -> Result<Vec<String>, SexpError> {
        let names_sexp = self.as_sexp().get_names();
        if names_sexp.is_nil() {
            return Ok(Vec::new());
        }
        let names = <Vec<Option<String>> as TryFromSexp>::try_from_sexp(names_sexp)?;
        Ok(names.into_iter().map(Option::unwrap_or_default).collect())
    }

    /// Project the child of a derived frame. Bare and optional children use
    /// their schema to exclude siblings that happen to share the prefix.
    #[doc(hidden)]
    pub fn nested_frame(
        &self,
        prefix: &str,
        schema: Option<&[crate::markers::FrameColumn<'_>]>,
    ) -> Result<Self, String> {
        let names = self.as_sexp().get_names();
        let lazy = names.is_altrep();
        let mut count = 0;
        // Validate even unselected names, reporting all bad positions as
        // `names()` does. Keep the decoded suffix only for selected columns.
        let labels = crate::from_r::map_strsxp_with(names, |label, _| {
            if label == SEXP::na_string() {
                return Ok(None);
            }
            // SAFETY: the name walk roots the current CHARSXP. Ordinary names
            // stay rooted by this frame. Copy any transient ALTREP text.
            let name = unsafe { crate::from_r::try_charsxp_to_str(label) }?;
            let Some(inner) = name.strip_prefix(prefix) else {
                return Ok(None);
            };
            if schema.is_some_and(|fields| !crate::markers::is_frame_column(fields, inner)) {
                return Ok(None);
            }
            count += 1;
            Ok(Some(if lazy {
                std::borrow::Cow::Owned(inner.to_owned())
            } else {
                std::borrow::Cow::Borrowed(inner)
            }))
        })
        .map_err(|e| format!("the data.frame's column names: {e}"))?;

        // `select` repeats the first match for duplicate names.
        let mut first = std::collections::HashMap::with_capacity(count);
        let mut indices = Vec::with_capacity(count);
        for (i, label) in labels.iter().enumerate() {
            if let Some(name) = label.as_deref() {
                let index = isize::try_from(i).expect("index below XLENGTH");
                indices.push(*first.entry(name).or_insert(index));
            }
        }
        if prefix.is_empty() {
            return Ok(self.project_columns(indices.into_iter(), |_| None));
        }
        // A rename must not restore a grouping key lost by the selection,
        // even if both names refer to the same column object.
        if is_grouped_frame(self.as_sexp()) {
            return Ok(self
                .project_columns(indices.into_iter(), |_| None)
                .strip_prefix(prefix));
        }
        Ok(self.project_columns(indices.into_iter(), |from| {
            labels[from.unsigned_abs()].as_deref()
        }))
    }

    /// Check whether a column name exists.
    #[inline]
    pub fn contains_column(&self, name: &str) -> bool {
        !name.is_empty() && self.as_list().text_names().any(|(_, s)| s == name)
    }

    /// Validate the data frame's column types against a [`TypedListSpec`].
    pub fn validate<'spec>(
        &self,
        spec: &'spec TypedListSpec<'_>,
    ) -> Result<TypedList<'spec>, TypedListError> {
        validate_list(self.as_list(), spec)
    }
    // endregion

    // region: Conversions

    /// Borrow the underlying [`List`] view. Keep the frame alive while using it.
    #[inline]
    pub fn as_list(&self) -> List {
        unsafe { List::from_raw(self.as_sexp()) }
    }

    /// Get the underlying SEXP. Keep the frame alive while using it.
    #[inline]
    pub fn as_sexp(&self) -> SEXP {
        self.0.as_sexp()
    }

    // endregion

    // region: Post-assembly editing (absorbed from the old serde columnar assembler)

    /// Rename the first column named `from`. Returns a rooted frame and leaves
    /// the input untouched. See [`drop`](Self::drop) for the grouping rule.
    #[must_use]
    pub fn rename(&self, from: &str, to: &str) -> DataFrame {
        let mut found = false;
        self.edit_names(|name| {
            if !found && name == from {
                found = true;
                Some(to.to_owned())
            } else {
                None
            }
        })
    }

    /// Strip a prefix from matching column names, with the same rooting and
    /// grouping behavior as [`rename`](Self::rename).
    #[must_use]
    pub fn strip_prefix(&self, prefix: &str) -> DataFrame {
        self.edit_names(|name| name.strip_prefix(prefix).map(str::to_owned))
    }

    fn edit_names(&self, mut edit: impl FnMut(&str) -> Option<String>) -> DataFrame {
        unsafe {
            let names = self.as_sexp().get_names();
            if names == SEXP::nil() {
                return self.clone();
            }
            let n = names.xlength();
            let new_names = crate::OwnedProtect::new(SEXP::alloc_strsxp(n));
            let mut changed = false;
            for i in 0..n {
                // An ALTREP names vector can hand back a transient CHARSXP.
                let old = crate::OwnedProtect::new(names.string_elt(i));
                let name = crate::list::text_name(*old);
                let replacement = name.and_then(&mut edit);
                if let Some(new) = replacement.filter(|new| Some(new.as_str()) != name) {
                    new_names.set_string_elt(i, SEXP::charsxp(&new));
                    changed = true;
                } else {
                    new_names.set_string_elt(i, *old);
                }
            }
            if !changed {
                return self.clone();
            }
            let frame = crate::OwnedProtect::new(SEXP::alloc_list(n));
            for i in 0..n {
                frame.set_vector_elt(i, self.as_sexp().vector_elt(i));
            }
            frame.set_names(*new_names);
            copy_frame_attrs(self.as_sexp(), *frame, true);
            DataFrame::from_built_sexp(*frame)
        }
    }

    /// Remove a column by name. No-op if the column doesn't exist.
    ///
    /// # Frame attributes
    ///
    /// The new frame keeps every attribute of the input except `names`: its
    /// `class`, `row.names`, and anything else on the frame (a `units` map, a
    /// package's metadata), as `dplyr::select()` and tibble's `[` do. This
    /// holds for every column producer ([`select`](Self::select),
    /// [`prepend_column`](Self::prepend_column),
    /// [`with_column`](Self::with_column)).
    ///
    /// A dplyr `grouped_df` / `rowwise_df` keeps its grouping while every
    /// grouping column is still there, unchanged. Removing or replacing one
    /// returns the ungrouped frame instead (no `groups` attribute, no
    /// `grouped_df` / `rowwise_df` class), where dplyr's `[` would regroup by
    /// the grouping columns that remain.
    ///
    /// # Rooting
    ///
    /// A no-op shares the input root. Otherwise the result acquires its own
    /// root before temporary protection is released.
    #[must_use]
    pub fn drop(&self, col: &str) -> DataFrame {
        let Some((skip, _)) = self.as_list().text_names().find(|&(_, name)| name == col) else {
            return self.clone();
        };
        let n = self.as_sexp().xlength() - 1;
        self.project_columns((0..n).map(|i| if i < skip { i } else { i + 1 }), |_| None)
    }

    /// Keep only the named columns, in the order given. Unknown names are skipped.
    /// A repeated request repeats the first matching column, even if the frame
    /// itself has duplicate names.
    ///
    /// Keeps the frame's attributes and, while every grouping column is
    /// selected, its dplyr grouping; see [`drop`](Self::drop)'s frame-attribute
    /// note.
    ///
    /// # Rooting
    ///
    /// Returns an owned, GC-rooted [`DataFrame`] — see
    /// [`drop`](Self::drop)'s rooting note (#1247).
    #[must_use]
    pub fn select(&self, cols: &[&str]) -> DataFrame {
        if self.as_sexp().get_names().is_nil() {
            return self.clone();
        }
        let mut names = self.as_list().text_names();
        if cols.len() <= 1 {
            let index = cols.first().and_then(|want| names.find(|(_, s)| s == want));
            return self.project_columns(index.map(|(i, _)| i).into_iter(), |_| None);
        }

        // Group equal requests without holding any R strings across ALTREP
        // callbacks. Each group is filled by its first match in the frame.
        let mut order: Vec<_> = (0..cols.len()).collect();
        order.sort_unstable_by_key(|&j| cols[j]);
        let mut indices = vec![-1; cols.len()];
        let mut remaining = cols.len();
        for (i, name) in names {
            let start = order.partition_point(|&j| cols[j] < name);
            for &j in &order[start..] {
                if cols[j] != name || indices[j] >= 0 {
                    break;
                }
                indices[j] = i;
                remaining -= 1;
            }
            if remaining == 0 {
                break;
            }
        }
        indices.retain(|&i| i >= 0);
        self.project_columns(indices.into_iter(), |_| None)
    }

    // Only nested readers strip a prefix. Preserve the original CHARSXPs
    // (including their encodings) for all other projections.
    fn project_columns<'a>(
        &self,
        indices: impl ExactSizeIterator<Item = isize>,
        rename: impl Fn(isize) -> Option<&'a str>,
    ) -> Self {
        let n = isize::try_from(indices.len()).expect("ncol overflow");
        // SAFETY: the source frame is rooted, the positions are in bounds,
        // and both output vectors stay protected until the frame is rooted.
        unsafe {
            let names = self.as_sexp().get_names();
            let out = crate::OwnedProtect::new(SEXP::alloc_list(n));
            let labels = crate::OwnedProtect::new(SEXP::alloc_strsxp(n));
            for (to, from) in (0..n).zip(indices) {
                out.set_vector_elt(to, self.as_sexp().vector_elt(from));
                let label = match rename(from) {
                    Some(name) => SEXP::charsxp(name),
                    None => names.string_elt(from),
                };
                labels.set_string_elt(to, label);
            }
            out.set_names(*labels);
            copy_frame_attrs(self.as_sexp(), *out, true);
            Self::from_built_sexp(*out)
        }
    }

    /// Keep only the rows at the given 0-based indices, in order.
    ///
    /// Subsets every column and any character row names to the specified rows.
    /// Used by the enum reader to densify a flattened sub-frame
    /// before recursing into the inner type's reader, and by group iteration.
    ///
    /// A row is a row of every column, as in `df[idx, , drop = FALSE]`:
    ///
    /// - A vector or list column is gathered by element, and its element
    ///   `names`, if any, are subset with the values.
    /// - A column with a `dim` (an `I(matrix)` column, or an array) is gathered
    ///   along its first dimension: `dim` becomes `c(length(idx), dim[-1])` and
    ///   the first `dimnames` component (the row names) is subset, the rest kept.
    ///   Arrays of three or more dimensions follow `vctrs::vec_slice()` here;
    ///   base `[.data.frame` subsets those by element.
    /// - A data.frame column (a packed column) is subset the same way,
    ///   recursively.
    ///
    /// Each column keeps all of its other attributes ([`SexpExt::copy_most_attrib`], the
    /// `vctrs::vec_slice()` rule), so a `POSIXct` column keeps its `tzone`, a
    /// `difftime` its `units` and an `I()` column its `AsIs` class.
    ///
    /// # Frame attributes
    ///
    /// The new frame keeps every attribute of the input frame except `names`
    /// (the columns' names, as before) and `row.names`. Character row names follow
    /// the selection, with duplicates repaired by base R's `make.unique()`.
    /// Integer row names are rebuilt as a compact sequence. The frame keeps
    /// its `class` and anything else on the frame, such as a `units` map
    /// describing some columns or a package's metadata. This is what
    /// `dplyr::slice()` (`dplyr_row_slice()` / `dplyr_reconstruct()`),
    /// `vctrs::vec_slice()`, tibble's `[` and base `[.data.frame` keep on a row
    /// subset. A packed data.frame column keeps its own the same way.
    ///
    /// dplyr's grouping does not survive. A `grouped_df` or `rowwise_df` caches
    /// each group's row indices in its `groups` attribute, which no longer
    /// matches the selected rows, so the result has no `groups` attribute and
    /// no `grouped_df` / `rowwise_df` class: it is the ungrouped frame (a
    /// tibble, for a dplyr input). `dplyr::slice()` recomputes the groups
    /// instead. To keep the grouping, read it from the input with
    /// [`group_declaration`](Self::group_declaration) and regroup the result,
    /// in Rust with [`group_by_multi`](Self::group_by_multi) over its
    /// [`vars`](crate::dataframe::GroupDeclaration::vars), or in R with
    /// `dplyr::grouped_df(out, dplyr::group_vars(df))`.
    ///
    /// Any other attribute indexed by row is copied as it is. A package that
    /// keeps one must rebuild it after a row subset, as dplyr's extension guide
    /// (`?dplyr_row_slice`) asks of `dplyr_row_slice()` methods.
    ///
    /// # PROTECT discipline
    ///
    /// Nonempty columns are ALTREP views sharing one immutable selection.
    /// Each view retains its own source, not the frame. Contiguous selections
    /// project names lazily; arbitrary row lists gather names and repair repeats.
    /// Use `RVector::try_copy_to_r` to detach a
    /// native result that should not retain the source.
    ///
    /// # Rooting
    ///
    /// Returns an owned, GC-rooted [`DataFrame`] — see
    /// [`drop`](Self::drop)'s rooting note (#1247).
    ///
    /// # Panics
    ///
    /// Panics if a row index is outside the frame.
    #[must_use]
    pub fn select_rows(&self, idx: &[usize]) -> DataFrame {
        let rows = Rows::checked(idx, self.nrow()).unwrap_or_else(|e| panic!("{e}"));
        self.select_validated_rows(&rows)
    }

    // All callers construct positions from this frame's row count.
    fn select_validated_rows(&self, rows: &Rows) -> Self {
        // SAFETY: the frame is rooted and the positions fit its first axis.
        unsafe {
            let out = select_frame_rows(self.as_sexp(), rows);
            Self::from_built_sexp(*out)
        }
    }

    /// Select regularly spaced rows with `rev`, `skip`, `take` and `step_by`.
    /// The closure runs once on `0..self.nrow()`. All columns use the same
    /// positions, including the first dimension of matrix and array columns.
    /// Regular projections of valid frames keep character row names lazy: a
    /// stride cannot repeat a row. Other attributes follow [`Self::select_rows`].
    ///
    /// ```no_run
    /// # use miniextendr_api::{DataFrame, SexpError};
    /// fn newest(frame: &DataFrame) -> Result<DataFrame, SexpError> {
    ///     frame.project_rows(|rows| rows.rev().step_by(2).take(100))
    /// }
    /// ```
    pub fn project_rows<I: IndexRange>(
        &self,
        positions: impl FnOnce(std::ops::Range<usize>) -> I,
    ) -> Result<Self, SexpError> {
        let rows = Rows::project(self.nrow(), positions)?;
        Ok(self.select_validated_rows(&rows))
    }

    /// Scan one native or nullable column once, keeping the rows for which
    /// `keep` returns true. The predicate need not be `'static`. Selected
    /// columns share their positions and read values on demand, as in
    /// [`Self::select_rows`]. A missing column or a non-rowwise key is an error.
    ///
    /// ```no_run
    /// # use miniextendr_api::{DataFrame, SexpError};
    /// fn positive(frame: &DataFrame) -> Result<DataFrame, SexpError> {
    ///     frame.filter_rows("score", |v: &Option<f64>| v.is_some_and(|x| x > 0.0))
    /// }
    /// ```
    pub fn filter_rows<T: MapElement>(
        &self,
        name: &str,
        keep: impl FnMut(&T) -> bool,
    ) -> Result<Self, SexpError> {
        let key = self
            .column::<crate::RVector<T>>(name)?
            .ok_or_else(|| format!("no column named {name:?}"))?;
        if key.len() != self.nrow() {
            return Err(format!("column {name:?} must contain one value per row").into());
        }
        let rows = Rows::matching(&key, keep)?;
        Ok(self.select_validated_rows(&rows))
    }

    /// Place `column` first, replacing the first occurrence of `name` if present.
    /// Existing R vectors keep their storage, attributes and laziness. The
    /// incoming value is protected immediately, including a fresh raw SEXP.
    /// See [`drop`](Self::drop) for the grouping rule.
    ///
    /// # Panics
    /// Panics unless the column is a vector with `self.nrow()` rows (R's `NROW`).
    #[must_use]
    pub fn prepend_column(&self, name: &str, column: impl IntoR) -> Self {
        self.insert_column(name, column.into_sexp(), true)
    }

    /// Replace the first column named `name`, or append it. The original frame
    /// is unchanged. See [`prepend_column`](Self::prepend_column) for storage
    /// and [`drop`](Self::drop) for the grouping rule.
    ///
    /// # Panics
    /// Panics unless the column is a vector with `self.nrow()` rows (R's `NROW`).
    #[must_use]
    pub fn with_column(&self, name: &str, column: impl IntoR) -> Self {
        self.insert_column(name, column.into_sexp(), false)
    }

    fn insert_column(&self, name: &str, column: SEXP, first: bool) -> Self {
        // NROW can call R before the new list is allocated.
        let column = unsafe { crate::OwnedProtect::new(column) };
        assert!(column.is_vector(), "column {name:?} must be a vector");
        let rows = column_rows(&column)
            .unwrap_or_else(|e| panic!("cannot determine the row count of column {name:?}: {e}"));
        let expected = self.nrow();
        assert!(
            rows == expected,
            "column {name:?} has {rows} rows, expected {expected}"
        );
        let source = self.as_sexp();
        let names = source.get_names();
        let n = source.xlength();
        let old = self
            .as_list()
            .text_names()
            .find_map(|(i, s)| (s == name).then_some(i));
        let len = n + isize::from(old.is_none());
        let target = if first { 0 } else { old.unwrap_or(n) };
        // SAFETY: both inputs are rooted. Skip the replaced column entirely,
        // including when it is a lazy list element. Only the result is built.
        unsafe {
            let out = crate::OwnedProtect::new(SEXP::alloc_list(len));
            let labels = crate::OwnedProtect::new(SEXP::alloc_strsxp(len));
            out.set_vector_elt(target, *column);
            labels.set_string_elt(
                target,
                match old {
                    Some(i) => names.string_elt(i),
                    None => SEXP::charsxp(name),
                },
            );
            let retained = (0..n).filter(|&i| Some(i) != old);
            for (i, j) in retained.zip((0..len).filter(|&j| j != target)) {
                out.set_vector_elt(j, source.vector_elt(i));
                labels.set_string_elt(j, names.string_elt(i));
            }
            out.set_names(*labels);
            copy_frame_attrs(source, *out, true);
            Self::from_built_sexp(*out)
        }
    }

    /// The same frame with every column in ordinary R storage.
    ///
    /// The columns of [`select_rows`](Self::select_rows),
    /// [`filter_rows`](Self::filter_rows) and [`project_rows`](Self::project_rows)
    /// are views, which keep the whole source column alive. Detach a small table
    /// cut from a large one before storing it, so that R can free the large one:
    ///
    /// ```no_run
    /// # use miniextendr_api::{DataFrame, SexpError};
    /// fn first_of_each(frame: &DataFrame, rows: &[usize]) -> Result<DataFrame, SexpError> {
    ///     frame.select_rows(rows).detach()
    /// }
    /// ```
    ///
    /// Copies every lazy column with its attributes, character, factor, list and
    /// nested data-frame columns included, and lazy row names. An ordinary column
    /// is shared, not copied. An element that cannot be computed is an error.
    pub fn detach(&self) -> Result<Self, crate::SexpError> {
        // SAFETY: the handle roots the frame; the copy has the same shape.
        unsafe {
            let out = crate::rvector::detached(self.as_sexp())?;
            Ok(Self::from_built_sexp(out.as_sexp()))
        }
    }
    // endregion

    // region: builder (ex-RDataFrameBuilder, #768)

    /// Start a closure-per-column builder yielding a rooted [`DataFrame`].
    ///
    /// The heterogeneous-column analogue of `with_r_matrix`: each column buffer is R memory
    /// filled by a per-column closure. Available regardless of the `rayon` feature (#1055);
    /// the columns are filled **in parallel** when `rayon` is enabled and **serially**
    /// otherwise — the resulting `data.frame` is identical either way.
    ///
    /// ```ignore
    /// let df = DataFrame::builder(1000)
    ///     .column::<f64>("x", |chunk, off| for (i, v) in chunk.iter_mut().enumerate() { *v = (off + i) as f64 })
    ///     .column_str("label", |i| Some(format!("row{i}")))
    ///     .build();
    /// ```
    #[inline]
    pub fn builder(nrow: usize) -> crate::dataframe_builder::RDataFrameBuilder {
        crate::dataframe_builder::RDataFrameBuilder::new(nrow)
    }
    // endregion
}
// endregion

// region: row selection and frame attributes

/// The body of [`DataFrame::select_rows`]: row-subset the data.frame VECSXP
/// `frame` at the 0-based rows `idx`. Shared with packed data.frame columns.
///
/// Returns the new frame still protected; the caller roots it before the guard
/// drops.
///
/// # Safety
///
/// R main thread; `frame` is a data.frame list whose columns all have at least
/// `max(idx) + 1` rows.
unsafe fn select_frame_rows(frame: SEXP, idx: &Rows) -> crate::OwnedProtect {
    use crate::SexpExt as _;

    unsafe {
        let names_sexp = frame.get_names();
        let ncol = frame.xlength();

        let new_list = crate::OwnedProtect::new(SEXP::alloc_list(ncol));
        {
            let new_names = crate::OwnedProtect::new(SEXP::alloc_strsxp(ncol));

            for col_j in 0..ncol {
                // An ALTREP frame can produce a fresh column on each read.
                let src_col = crate::OwnedProtect::new(frame.vector_elt(col_j));
                // Protected on return; rooted in the protected `new_list` before
                // its guard (the top of the protect stack) drops.
                let new_col = select_column_rows(*src_col, idx);
                new_list.set_vector_elt(col_j, *new_col);
                drop(new_col);
                if names_sexp != SEXP::nil() {
                    new_names.set_string_elt(col_j, names_sexp.string_elt(col_j));
                }
            }

            if names_sexp != SEXP::nil() {
                new_list.set_names(*new_names);
            }
        }

        // Every frame attribute of the source (`class` included), with dplyr's
        // row-indexed `groups` removed. This copies the source's `row.names`
        // too, so it runs before the fresh ones are set below.
        copy_frame_attrs(frame, *new_list, false);

        let row_names = frame.get_row_names();
        if row_names.type_of() == SEXPTYPE::STRSXP {
            let row_names = crate::OwnedProtect::new(row_names);
            let selected = idx.values(*row_names, 0, 1);
            // A filter visits distinct rows, even when sparse enough to store
            // as an index list. Don't force labels just to prove that again.
            let may_repeat =
                matches!(idx, Rows::Indexed(pos) if pos.windows(2).any(|p| p[0] >= p[1]));
            if !may_repeat || crate::sys::Rf_any_duplicated(*selected, crate::Rboolean::FALSE) == 0
            {
                new_list.set_row_names(*selected);
            } else {
                let call = crate::RCall::from_cstr(c"make.unique").arg(*selected);
                let repaired = crate::OwnedProtect::new(
                    call.eval_base()
                        .unwrap_or_else(|e| panic!("make.unique failed for row names: {e}")),
                );
                new_list.set_row_names(*repaired);
            }
        } else {
            List::from_raw(*new_list).set_row_names_int(idx.len());
        }

        new_list
    }
}

/// Row-subset one data.frame column at the 0-based rows `idx` (see
/// [`DataFrame::select_rows`] for the per-kind rules). Returns it protected.
///
/// # Safety
///
/// R main thread; `col` is a valid column with at least `max(idx) + 1` rows.
unsafe fn select_column_rows(col: SEXP, idx: &Rows) -> crate::OwnedProtect {
    use crate::SexpExt as _;

    unsafe {
        if col.type_of() == SEXPTYPE::VECSXP && col.is_data_frame() {
            return select_frame_rows(col, idx);
        }

        let dim = col.get_dim();
        if dim.type_of() != SEXPTYPE::INTSXP || dim.xlength() == 0 {
            return idx.column(col);
        }

        // A matrix or array column: a row is one index of the first dimension,
        // taken at every position of the trailing dimensions (column-major).
        let dims = dim.as_slice::<i32>();
        let rows = i32::try_from(idx.len())
            .unwrap_or_else(|_| crate::error!("row count {} exceeds i32::MAX", idx.len()));
        // A zero extent permits arbitrarily large trailing dimensions. Their
        // product can overflow even though there are no elements to copy.
        let nrow = usize::try_from(dims[0])
            .unwrap_or_else(|_| crate::error!("negative first array dimension"));
        let trailing = if idx.len() == 0 {
            0
        } else {
            col.len()
                .checked_div(nrow)
                .unwrap_or_else(|| crate::error!("cannot select rows from an array with no rows"))
        };
        let out = idx.gather(col, nrow, trailing);

        {
            let (new_dim, dim_vals) = crate::into_r::alloc_r_vector::<i32>(dims.len());
            let _dim_guard = crate::OwnedProtect::new(new_dim);
            dim_vals[0].write(rows);
            for (slot, &extent) in dim_vals[1..].iter_mut().zip(&dims[1..]) {
                slot.write(extent);
            }
            out.set_dim(new_dim);
        }

        let dimnames = col.get_dimnames();
        if dimnames != SEXP::nil() {
            let n = dimnames.xlength();
            let new_dimnames = crate::OwnedProtect::new(SEXP::alloc_list(n));
            let row_names = crate::OwnedProtect::new(dimnames.vector_elt(0));
            if *row_names != SEXP::nil() {
                new_dimnames.set_vector_elt(0, idx.values(*row_names, 0, 1).get());
            }
            for i in 1..n {
                new_dimnames.set_vector_elt(i, dimnames.vector_elt(i));
            }
            let dimnames_names = dimnames.get_names();
            if dimnames_names != SEXP::nil() {
                new_dimnames.set_names(dimnames_names);
            }
            out.set_dimnames(*new_dimnames);
        }

        out
    }
}

fn is_grouped_frame(frame: SEXP) -> bool {
    frame.inherits_class(c"grouped_df") || frame.inherits_class(c"rowwise_df")
}

/// Copy the frame attributes of `from` onto the new frame `to`.
///
/// Every attribute except `names` is copied ([`SexpExt::copy_most_attrib`]), the rule
/// `vctrs::vec_slice()`, tibble's `[` and `dplyr_reconstruct()` follow:
/// `class`, `row.names` (verbatim; a producer that changes the rows sets its
/// own afterwards) and anything else a package keeps on the frame, such as a
/// `units` map or its metadata.
///
/// dplyr's grouping is the exception. A `grouped_df` / `rowwise_df` caches
/// its groups in a `groups` attribute that names the key columns and holds
/// each group's row indices, so it is copied only while it still describes
/// `to`: `same_rows`, and every grouping variable is the very column it was
/// in `from` (moved, not rebuilt or replaced). Otherwise `to` loses `groups`
/// and the `grouped_df` / `rowwise_df` class and is the ungrouped frame (a
/// tibble, for a dplyr input), never a grouped frame whose groups are stale.
///
/// # Safety
///
/// R main thread; `from` is a data.frame list and `to` a list whose `names`
/// are set, protected by the caller.
unsafe fn copy_frame_attrs(from: SEXP, to: SEXP, same_rows: bool) {
    unsafe {
        to.copy_most_attrib(from);
        if is_grouped_frame(from) && !(same_rows && grouping_columns_kept(from, to)) {
            ungroup_frame(to);
        }
    }
}

/// Whether every grouping variable of the grouped frame `from` (the columns
/// its `groups` attribute names, `.rows` aside) is a column of `to` that is
/// the same SEXP as in `from`. `false` when `groups` is not a data frame.
///
/// # Safety
///
/// R main thread; `from` and `to` are data.frame lists.
unsafe fn grouping_columns_kept(from: SEXP, to: SEXP) -> bool {
    unsafe {
        let groups = from.get_attr(crate::sys::Rf_install(c"groups".as_ptr()));
        if groups.type_of() != SEXPTYPE::VECSXP || !groups.is_data_frame() {
            return false;
        }
        let vars = groups.get_names();
        if vars == SEXP::nil() {
            return false;
        }
        (0..vars.xlength())
            .map(|i| crate::list::text_name(vars.string_elt(i)))
            .filter(|&var| var != Some(".rows"))
            .all(|var| {
                let Some(var) = var else { return false };
                match (
                    List::from_raw(from).get_named_sexp(var),
                    List::from_raw(to).get_named_sexp(var),
                ) {
                    (Some(before), Some(after)) => before == after,
                    _ => false,
                }
            })
    }
}

/// Remove dplyr's grouping from the frame `to`: its `groups` attribute and
/// the `grouped_df` / `rowwise_df` entries of its class.
///
/// # Safety
///
/// R main thread; `to` is a data.frame list protected by the caller.
unsafe fn ungroup_frame(to: SEXP) {
    unsafe {
        to.set_attr(crate::sys::Rf_install(c"groups".as_ptr()), SEXP::nil());
        // Still attached to (and so rooted by) `to` until `set_class` below.
        let class = to.get_class();
        let kept: Vec<isize> = (0..class.xlength())
            .filter(|&i| {
                !matches!(
                    crate::list::text_name(class.string_elt(i)),
                    Some("grouped_df" | "rowwise_df")
                )
            })
            .collect();
        let new_class = crate::OwnedProtect::new(SEXP::alloc_strsxp(
            isize::try_from(kept.len()).expect("class length fits isize"),
        ));
        for (j, &i) in kept.iter().enumerate() {
            new_class.set_string_elt(
                isize::try_from(j).expect("class length fits isize"),
                class.string_elt(i),
            );
        }
        to.set_class(*new_class);
    }
}
// endregion

// region: IntoR / TryFromSexp for DataFrame

impl TryFromSexp for DataFrame {
    type Error = SexpError;
    const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> =
        <crate::RObject as TryFromSexp>::NATIVE_BORROW;

    // As an `Either` arm, a data frame refuses nothing under `no_na`: its
    // cells may be missing, and reading them is the function's own business.
    // (A `DataFrame` parameter keeps the R guard, which refuses any NA cell.)
    #[inline]
    fn __mx_input_has_na(&self, _input: SEXP) -> bool {
        false
    }

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // Not a data frame at all (a non-list, or a list without the class) is
        // a class error, worded `got integer` / `got list` by the argument
        // error; a data frame that fails later keeps its own message.
        let not_a_data_frame = |actual| {
            SexpClassError {
                expected: "a data frame",
                actual,
            }
            .into()
        };
        DataFrame::from_sexp(sexp).map_err(|e| match e {
            DataFrameError::NotList(actual) => not_a_data_frame(actual),
            DataFrameError::NotDataFrame => not_a_data_frame(SEXPTYPE::VECSXP),
            other => SexpError::InvalidValue(other.to_string()),
        })
    }
}

/// `NULL` → `None`; any other value converts as a [`DataFrame`] (same object,
/// attributes and `NA` cells, same error) and becomes `Some`.
///
/// Concrete rather than left to the newtype blanket `Option<T>` impl
/// (`newtype.rs`), which `DataFrame` does not match: without this impl,
/// `Option<DataFrame>: TryFromSexp` fails with E0275 (overflow) instead of
/// converting.
impl TryFromSexp for Option<DataFrame> {
    type Error = <DataFrame as TryFromSexp>::Error;
    const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> =
        <DataFrame as TryFromSexp>::NATIVE_BORROW;
    const CHARACTER_ONLY: bool = <DataFrame as TryFromSexp>::CHARACTER_ONLY;
    // `R_EXPECTATION` keeps its `None`: the inner text without `NULL or`
    // would be wrong, and `#[miniextendr]` words an `Option<_>` parameter or
    // arm itself (`NULL or <T>`).

    // `NULL` (`None`) is "not given" and passes `no_na`.
    #[inline]
    fn __mx_has_na(&self) -> bool {
        self.as_ref()
            .is_some_and(<DataFrame as TryFromSexp>::__mx_has_na)
    }

    // As an `Either` arm, a given frame is read by `DataFrame` (it keeps its
    // `NA` cells); `NULL` holds no `NA`.
    #[inline]
    fn __mx_input_has_na(&self, input: SEXP) -> bool {
        match self {
            Some(df) => <DataFrame as TryFromSexp>::__mx_input_has_na(df, input),
            None => false,
        }
    }

    crate::owned_sexp!();
    #[inline]
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            Ok(None)
        } else {
            <DataFrame as TryFromSexp>::try_from_sexp(sexp).map(Some)
        }
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.type_of() == SEXPTYPE::NILSXP {
            Ok(None)
        } else {
            unsafe { <DataFrame as TryFromSexp>::try_from_sexp_unchecked(sexp) }.map(Some)
        }
    }
}

impl IntoR for DataFrame {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.0.try_into_sexp()
    }
}
// endregion

// region: The conversion trait family (mirrors IntoR / TryFromSexp)

/// Rust data → R `data.frame`. The data-frame analogue of [`IntoR`].
///
/// Implemented for `Vec<Row>` and its columnar companion when `Row` derives
/// `DataFrameRow`, and by the serde column path. Use `rows.into_dataframe()?`
/// or collect an iterator into the companion and call `columns.into_dataframe()?`.
///
/// Borrowed rows convert too: `rows.as_slice().into_dataframe()?` or
/// `(&rows).into_dataframe()?` (`&[Row]` / `&Vec<Row>`) build the same frame without
/// consuming the rows, which is what a `&self` method holding a `Vec<Row>` needs.
/// Plain strings, expanded strings and string map entries are written from
/// `&str`. Flattened children use their own borrowed conversion, so only
/// the values the fill clones need `Clone`, including factors and list cells.
///
/// # Parallel fast path
///
/// `into_dataframe_par` (present only with
/// `feature = "rayon"`) produces the **same** [`DataFrame`] as
/// [`into_dataframe`](IntoDataFrame::into_dataframe). It defaults to the sequential path, so
/// every implementor gets a correct `_par` for free; `#[derive(DataFrameRow)]` row types
/// override it for owned and borrowed rows. Workers receive each owned row
/// by value or share each borrowed row by reference. Column assembly and
/// R allocation stay on R's main thread.
pub trait IntoDataFrame: Sized {
    /// Convert this value into an owned, GC-rooted [`DataFrame`].
    fn into_dataframe(self) -> Result<DataFrame, DataFrameError>;

    /// Parallel column fill (`feature = "rayon"`). Same result as `into_dataframe()`.
    ///
    /// Defaults to the sequential path; overridden by the derive for a real parallel fill.
    #[cfg(feature = "rayon")]
    fn into_dataframe_par(self) -> Result<DataFrame, DataFrameError> {
        self.into_dataframe()
    }
}

/// R `data.frame` → Rust data. The data-frame analogue of
/// [`TryFromSexp`].
///
/// A projection implementing `TryFrom<&DataFrame, Error = DataFrameError>`
/// automatically gets this trait. `Vec<Row>` and `SerdeRows`
/// use their own row readers.
///
/// # Parallel fast path
///
/// `from_dataframe_par` (`feature = "rayon"`) reads the
/// same rows as [`from_dataframe`](FromDataFrame::from_dataframe), defaulting to the
/// sequential reader; the derive overrides it with the #765 off-main-thread row assembly.
pub trait FromDataFrame: Sized {
    /// Read rows back out of a [`DataFrame`].
    fn from_dataframe(df: &DataFrame) -> Result<Self, DataFrameError>;

    /// Parallel row read (`feature = "rayon"`). Same result as `from_dataframe()`.
    #[cfg(feature = "rayon")]
    fn from_dataframe_par(df: &DataFrame) -> Result<Self, DataFrameError> {
        Self::from_dataframe(df)
    }
}

impl<T> FromDataFrame for T
where
    T: for<'a> TryFrom<&'a DataFrame, Error = DataFrameError>,
{
    fn from_dataframe(df: &DataFrame) -> Result<Self, DataFrameError> {
        Self::try_from(df)
    }
}

/// Enum rows → variant-partitioned R `data.frame`s. The split-representation
/// sibling of [`IntoDataFrame`].
///
/// Where [`IntoDataFrame`] produces one **aligned** `data.frame` (field-name
/// union, `NA` fill for columns a variant doesn't carry), this verb partitions
/// the rows by variant: each partition is a `data.frame` with only that
/// variant's own columns (non-optional types — no `NA` fill from sibling
/// variants), keyed by the snake_case variant name.
///
/// Implemented for `Vec<Row>`, `&[Row]` and `&Vec<Row>` when the enum derives
/// `DataFrameRow`. Struct rows have no variants to partition. Borrowed rows
/// lend plain strings to the fill and clone the other values into columns.
/// The enum itself need not implement `Clone`. Partitions own their contents
/// and can outlive the input slice.
///
/// # Return shape
///
/// The returned [`DataFrameShape`] says which R value the split produced:
///
/// - [`DataFrameShape::Bare`] — a single-variant enum: one `data.frame`.
/// - [`DataFrameShape::PerVariantList`] — a multi-variant enum: one
///   `(snake_case_name, data.frame)` entry per declared variant, in
///   declaration order, which converts to a named R list of `data.frame`s.
///
/// The derive never produces [`DataFrameShape::Split`] (that variant belongs to
/// the serde `result_to_dataframe` helper). Variants absent from the input
/// still appear as 0-row `data.frame`s with that variant's column shape; unit
/// variants produce a 0-column `data.frame` with the correct row count.
/// `DataFrameShape` is [`IntoR`], so a `#[miniextendr]` function returns it
/// directly.
///
/// # GC discipline (rooted by construction, #1750)
///
/// Every partition is an owned, GC-rooted [`DataFrame`], so the result can
/// be held across R allocations (building another frame, calling back into R)
/// before it is returned or converted; there is no convert-immediately
/// contract. The [`IntoR`] conversion assembles the named list and releases
/// the per-partition roots.
pub trait IntoDataFrameSplit: Sized {
    /// Partition the rows by variant into one `data.frame` per variant.
    fn into_dataframe_split(self) -> DataFrameShape;
}

/// Parallel fill of the pure-Rust columnar companion generated by `#[derive(DataFrameRow)]`
/// (`feature = "rayon"`).
///
/// The derive builds a companion struct (`<Row>DataFrame`) whose fields are `Vec`-columns, the
/// column-oriented form of `Vec<Row>`. The sequential conversions are the standard traits:
///
/// - rows to companion: `From<Vec<Row>>`, so `PointDataFrame::from(rows)`;
/// - companion to rows: [`IntoIterator`], so `columns.into_iter().collect::<Vec<_>>()`. Only
///   named-field structs without column expansion have it. Read the other shapes back from an R
///   `data.frame` with [`FromDataFrame`].
///
/// This trait adds the parallel form of the first. [`IntoDataFrame::into_dataframe_par`] fills
/// the columns in parallel too, but returns an R-backed [`DataFrame`], not the companion.
///
/// `Row` is a type parameter, as in `From<Vec<Row>>`, so a `pub` companion can implement the
/// trait for a private row type.
#[cfg(feature = "rayon")]
pub trait ColumnarFrame<Row>: From<Vec<Row>> {
    /// Transpose the rows in parallel. Same result as `Self::from(rows)`.
    ///
    /// Defaults to the sequential conversion; `#[derive(DataFrameRow)]` overrides it with a
    /// parallel column fill wherever the row shape allows one: the rows and column values are
    /// `Send`, placeholder-filled columns are `Default`, and struct-flattened / `as_list`
    /// values are `Clone`. A row shape without these still compiles and gets the sequential
    /// conversion.
    fn from_rows_par(rows: Vec<Row>) -> Self {
        Self::from(rows)
    }
}

/// The parallel column fill `#[derive(DataFrameRow)]` writes for a companion.
///
/// The derive implements it only where the row shape allows a parallel fill:
/// the rows and every column value can move to another thread (`Send`), and
/// what the fill needs of its columns holds (`Default` for a placeholder,
/// `Clone` for a value copied out before the rows move). Each of those bounds
/// sits behind a higher-ranked binder, so the impl simply does not apply when
/// one fails. [`ColumnarFrame::from_rows_par`] then falls back to `From<Vec<Row>>`
/// through [`FillColumns`] instead of failing to compile, so turning on
/// `rayon` anywhere in a crate graph never breaks a row type.
#[cfg(feature = "rayon")]
#[doc(hidden)]
pub trait ParallelColumns<Row>: Sized {
    /// Fill the companion's columns from the rows in parallel.
    fn from_rows_parallel(rows: Vec<Row>) -> Self;
}

/// Select the fill at the concrete row type in the derive. Lookup first
/// tries the parallel impl on the marker itself, then borrows the marker
/// for the sequential fallback. The rows are a separate argument so an
/// owned vector can move into either fill without cloning.
///
/// `(Df, Row)` identifies an owned transposition; `[Row]` a borrowed one.
#[cfg(feature = "rayon")]
#[doc(hidden)]
pub trait FillColumns<Rows, Output> {
    fn fill_columns(self, rows: Rows) -> Output;
}

#[cfg(feature = "rayon")]
impl<Df: ParallelColumns<Row>, Row> FillColumns<Vec<Row>, Df>
    for std::marker::PhantomData<(Df, Row)>
{
    fn fill_columns(self, rows: Vec<Row>) -> Df {
        Df::from_rows_parallel(rows)
    }
}

#[cfg(feature = "rayon")]
impl<Df: From<Vec<Row>>, Row> FillColumns<Vec<Row>, Df> for &std::marker::PhantomData<(Df, Row)> {
    fn fill_columns(self, rows: Vec<Row>) -> Df {
        Df::from(rows)
    }
}
// endregion

// region: SameColumn — an enum variant's field in its column (#2141)

/// The column a `#[derive(DataFrameRow)]` enum variant's field joins.
///
/// The variants share one column per field name, typed as the first variant
/// writes it. A later variant that writes the type differently (an alias, a
/// renamed import, another path) moves its values into and out of that column
/// through this identity, so the derive needs no name resolution: a spelling
/// of the column's type passes, and any other type is refused at the field.
///
/// Its one impl is the identity, `impl<T> SameColumn<T> for T`; the derive
/// names it, and an error naming it means two variants give the same-named
/// field different types.
#[diagnostic::on_unimplemented(
    message = "a `{Self}` field can't share a column of `{T}`",
    label = "the same-named fields of every variant share one column, typed as the first variant writes it",
    note = "to keep fields of different types in one column as text, put `#[dataframe(conflicts = \"string\")]` on the enum"
)]
pub trait SameColumn<T>: Sized {
    /// The field's value as a column value.
    fn into_column(self) -> T;
    /// A column value as the field's value.
    fn from_column(value: T) -> Self;
    /// A reference to the field's value as a column value.
    fn column_ref(&self) -> &T;
}

impl<T> SameColumn<T> for T {
    #[inline(always)]
    fn into_column(self) -> T {
        self
    }

    #[inline(always)]
    fn from_column(value: T) -> Self {
        value
    }

    #[inline(always)]
    fn column_ref(&self) -> &T {
        self
    }
}
// endregion

// region: ColumnSource — internal column-assembly engine (ex-public convert::IntoDataFrame)

/// Assemble a checked column list for a frame or for flattening into its parent.
#[doc(hidden)]
pub trait ColumnSource {
    /// Check the Rust column shape without touching R or limiting its row count.
    fn checked_nrow(&self) -> Result<usize, DataFrameError>;

    fn into_column_list(self) -> Result<List, DataFrameError>;
}

/// Validate paired map columns after checking their outer lengths. Both
/// readers and editable companions report all bad cells in field order.
#[doc(hidden)]
#[derive(Default)]
pub struct MapChecks(crate::from_r::BatchedErrors);

impl MapChecks {
    pub fn check<K: PartialEq, V>(
        &mut self,
        name: &str,
        keys: &[Vec<K>],
        values: &[Vec<V>],
        unique: impl Fn(&[K]) -> bool,
    ) {
        for (row, (keys, values)) in keys.iter().zip(values).enumerate() {
            self.cell(name, row, keys, values.len(), &unique);
        }
    }

    /// In aligned enums NULL denotes absence, not an empty map. A variant
    /// without this field contributes nothing, even on a populated input.
    pub fn optional<K: PartialEq, V>(
        &mut self,
        name: &str,
        keys: &[Option<Vec<K>>],
        values: &[Option<Vec<V>>],
        active: impl Fn(usize) -> bool,
        unique: impl Fn(&[K]) -> bool,
    ) {
        for (row, (keys, values)) in keys.iter().zip(values).enumerate() {
            if !active(row) {
                continue;
            }
            if let (Some(keys), Some(values)) = (keys, values) {
                self.cell(name, row, keys, values.len(), &unique);
            } else {
                self.0.push(row, || {
                    format!("map column `{name}` is NA but field is required")
                });
            }
        }
    }

    fn cell<K: PartialEq>(
        &mut self,
        name: &str,
        row: usize,
        keys: &[K],
        values: usize,
        unique: &impl Fn(&[K]) -> bool,
    ) {
        if keys.len() != values {
            self.0.push(row, || {
                format!(
                    "map column `{name}`: key count {}, value count {values}",
                    keys.len()
                )
            });
        }
        // Avoid a second collection for small cells. For larger cells the
        // derive supplies the set corresponding to the destination map.
        let distinct = if keys.len() <= 8 {
            keys.iter().enumerate().all(|(i, k)| !keys[..i].contains(k))
        } else {
            unique(keys)
        };
        if !distinct {
            self.0
                .push(row, || format!("map column `{name}`: duplicate keys"));
        }
    }

    pub fn finish(self) -> Result<(), String> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(self.0.position_message("row"))
        }
    }
}

/// Check the editable Rust columns before expanding them or allocating in R.
/// An expansion may contribute no R columns, but still carries a row count.
#[doc(hidden)]
pub fn companion_rows(expected: usize, lengths: &[(&str, usize)]) -> Result<usize, DataFrameError> {
    let mut columns = Vec::new();
    for &(name, len) in lengths {
        if len != expected {
            columns.push((name.to_owned(), len));
        }
    }
    if !columns.is_empty() {
        return Err(DataFrameError::UnequalLengths { expected, columns });
    }
    Ok(expected)
}

/// R's compact row names encode the count in an integer. Pure Rust iteration
/// does not use this representation, so only check the limit on the way to R.
#[doc(hidden)]
pub fn frame_row_count(rows: usize) -> Result<usize, DataFrameError> {
    i32::try_from(rows)
        .map_err(|_| DataFrameError::BadRowNames("row count exceeds i32::MAX".into()))?;
    Ok(rows)
}

/// Append a nested row's columns directly to the parent. A bare flatten uses
/// an empty prefix. Optional children carry the positions of their present
/// rows and the total parent row count, including when no child is present.
///
/// # Safety
///
/// Run on R's main thread with a live column list. For a scatter, each column
/// must contain one value per index, and each index must be below the parent
/// row count, which must fit in an R vector length.
#[doc(hidden)]
pub unsafe fn append_frame_columns(
    parent: &mut crate::ListAccumulator,
    columns: List,
    prefix: &str,
    scatter: Option<(&[usize], usize)>,
) {
    use std::fmt::Write as _;

    // SAFETY: root the freshly assembled list before any R allocation (#1748).
    let columns = unsafe { crate::OwnedProtect::new(columns.as_sexp()) };
    let names = columns.get_names();
    let mut name = prefix.to_owned();
    for i in 0..columns.xlength() {
        name.truncate(prefix.len());
        if names.is_nil() {
            write!(name, "{i}").unwrap();
        } else {
            name.push_str(names.string_elt_str(i).unwrap_or_default());
        }
        let column = columns.vector_elt(i);
        let value = match scatter {
            // SAFETY: the caller supplies the scatter bounds. A lazy list can
            // produce a fresh column, so keep it rooted through the allocation.
            Some((indices, n)) => unsafe {
                let source = crate::OwnedProtect::new(column);
                crate::convert::scatter_column(*source, indices, n)
            },
            None => column,
        };
        // push_named roots the pending value before growth or name allocation.
        parent.push_named(&name, value);
    }
}
// endregion

// region: rayon-gating shim for #[derive(DataFrameRow)] parallel methods

/// Emit the wrapped items only when `miniextendr-api` itself was built with the
/// `rayon` feature.
///
/// `#[derive(DataFrameRow)]` uses this to gate its parallel `*_par` methods on
/// **this** crate's `rayon` feature instead of stamping a raw
/// `#[cfg(feature = "rayon")]` into the *consumer* crate. A `cfg` inside a
/// derive is evaluated against the destination crate, where `rayon` is usually
/// not a declared feature — so every downstream package that derives
/// `DataFrameRow` without a `rayon` feature of its own trips the
/// `unexpected_cfgs` lint (#1117). Routing through this macro moves the `#[cfg]`
/// decision into `miniextendr-api`, whose feature set always declares `rayon`,
/// so the consumer crate never sees the attribute. The parallel path now
/// activates purely on the API crate's `rayon` feature, independent of what the
/// consumer names its own.
#[doc(hidden)]
#[macro_export]
#[cfg(feature = "rayon")]
macro_rules! __dataframe_row_when_rayon {
    (@choose { $parallel:expr } else { $sequential:expr }) => { $parallel };
    ($($item:tt)*) => { $($item)* };
}

/// Without Rayon, omit both parallel writer methods and parallel reader branches.
#[doc(hidden)]
#[macro_export]
#[cfg(not(feature = "rayon"))]
macro_rules! __dataframe_row_when_rayon {
    (@choose { $parallel:expr } else { $sequential:expr }) => {
        $sequential
    };
    ($($item:tt)*) => {};
}

// endregion

// region: DataFrameRow — orphan-rule bridge for `Vec<Row>` conversions

/// How to assemble rows after decoding their columns on the R thread.
/// Nested and factor readers always assemble sequentially.
#[derive(Clone, Copy, Debug)]
pub enum RowRead {
    Sequential,
    #[cfg(feature = "rayon")]
    Parallel,
}

/// The schema, columnar companion and readers generated by `#[derive(DataFrameRow)]`.
///
/// The derive implements this trait on the local row type because it cannot
/// implement a foreign trait on `Vec<Row>`. The blanket implementations here
/// provide [`IntoDataFrame`] and [`FromDataFrame`] for those vectors. Nested
/// rows use the same schema to check column names and select their columns.
/// Derive this trait rather than implementing it manually.
#[diagnostic::on_unimplemented(
    message = "the trait `DataFrameRow` is not implemented for `{Self}`",
    label = "add `#[derive(DataFrameRow)]` to `{Self}`, annotate the field \
             with `#[dataframe(as_list)]` to keep it as an opaque list-column \
             if `{Self}` implements `IntoList`, or annotate with \
             `#[dataframe(as_factor)]` for unit-only enums",
    note = "struct- and enum-typed variant fields are flattened by default into prefixed \
            columns; the inner type must implement `DataFrameRow` for this to work",
    note = "a `jiff` or `time` datetime field is one column when its type is spelled by \
            its crate path (`jiff::Timestamp`, `time::Date`, …); a bare imported name is \
            flattened like a struct"
)]
pub trait DataFrameRow: Sized {
    /// Resolved column names contributed by this type (post-rename, pre-prefix).
    const FIELDS: &'static [&'static str];
    /// Value of `#[dataframe(tag = "...")]` on this type, or `""` if absent.
    const TAG: &'static str;
    /// All written columns, including nested rows and expanded families.
    const COLUMNS: &'static [crate::markers::FrameColumn<'static>];
    /// A raw column anywhere in the row cannot be filled with NA.
    const HAS_RAW: bool;

    /// The companion struct that holds the rows as columns: `<Row>DataFrame`,
    /// unless `#[dataframe(name = "...")]` renames it. A row that nests this
    /// one builds the companion through this type, whatever its name.
    #[cfg(not(feature = "rayon"))]
    type Companion: ColumnSource + IntoDataFrame + From<Vec<Self>>;

    /// The same columnar companion with the parallel fill or its sequential fallback.
    #[cfg(feature = "rayon")]
    type Companion: ColumnSource + IntoDataFrame + ColumnarFrame<Self>;

    /// Decode an already validated frame on the R thread. The mode controls only
    /// row assembly. Write-only shapes keep this default, even when nested.
    fn rows_from_dataframe(_df: &DataFrame, _mode: RowRead) -> Result<Vec<Self>, String> {
        Err(
            "this DataFrameRow shape has no R→Rust reader (struct shapes with scalar/expansion/\
             struct-flatten fields do; tagged enum shapes with reader-capable fields do; \
             tagless/map-column/coerced/skip/as_list enum shapes and opaque-map shapes do not)"
                .into(),
        )
    }
}

/// Read an optional nested row from its own selected columns. Only a row with
/// at least one nonmissing cell reaches the inner reader. R NA is distinct
/// from ordinary NaN, and a list cell is missing only when it is NULL.
#[doc(hidden)]
pub fn read_optional_rows<T: DataFrameRow>(
    df: &DataFrame,
) -> Result<Vec<Option<T>>, DataFrameError> {
    let n = df.nrow();
    let mut present = vec![false; n];
    let mut ragged = Vec::new();
    for j in 0..df.as_sexp().xlength() {
        // A list ALTREP may return a fresh column on every access. Keep it
        // rooted across the length and element callbacks, one column at a time.
        let col = unsafe { crate::OwnedProtect::new(df.as_sexp().vector_elt(j)) };
        // Check before probing or gathering. A data.frame can be malformed
        // even if its row.names are valid.
        let len = col.len();
        if len != n {
            let name = df
                .as_sexp()
                .get_names()
                .string_elt_str(j)
                .unwrap_or_default()
                .to_owned();
            ragged.push((name, len));
            continue;
        }
        let ty = col.type_of();
        for (i, flag) in (0..col.xlength()).zip(&mut present) {
            *flag = *flag
                || match ty {
                    SEXPTYPE::LGLSXP => !col.logical_elt(i).is_na(),
                    SEXPTYPE::INTSXP => !col.integer_elt(i).is_na(),
                    SEXPTYPE::REALSXP => !col.real_elt(i).is_na(),
                    SEXPTYPE::CPLXSXP => !col.complex_elt(i).is_na(),
                    SEXPTYPE::STRSXP => col.string_elt(i) != SEXP::na_string(),
                    SEXPTYPE::VECSXP => !col.vector_elt(i).is_nil(),
                    _ => true,
                };
        }
    }
    if !ragged.is_empty() {
        return Err(DataFrameError::UnequalLengths {
            expected: n,
            columns: ragged,
        });
    }
    // Even an all-None input must check the inner schema.
    read_selected_rows(df, Rows::from_mask(present), T::rows_from_dataframe)
        .map_err(DataFrameError::Conversion)
}

/// A tagged field, unlike an optional struct, needs no columns when none
/// of the variants that carry it occur in the input.
#[doc(hidden)]
pub fn read_variant_rows<T>(
    tags: &[String],
    variants: &[&str],
    project: impl FnOnce() -> Result<DataFrame, String>,
    // Use the derive's UFCS call rather than imposing another DataFrameRow
    // bound here: a missing derive should produce one error on the field.
    read: fn(&DataFrame, RowRead) -> Result<Vec<T>, String>,
) -> Result<Vec<Option<T>>, String> {
    let rows = Rows::from_mask(tags.iter().map(|tag| variants.contains(&tag.as_str())));
    if rows.len() == 0 {
        return Ok(tags.iter().map(|_| None).collect());
    }
    let df = project()?;
    if df.nrow() != tags.len() {
        return Err(format!("{} tags for {} rows", tags.len(), df.nrow()));
    }
    read_selected_rows(&df, rows, read)
}

// A mask selects distinct positions in order, so equal lengths mean identity.
fn read_selected_rows<T>(
    df: &DataFrame,
    selection: Rows,
    read: fn(&DataFrame, RowRead) -> Result<Vec<T>, String>,
) -> Result<Vec<Option<T>>, String> {
    let n = df.nrow();
    let selected = (selection.len() != n).then(|| df.select_validated_rows(&selection));
    let rows = read(selected.as_ref().unwrap_or(df), RowRead::Sequential)?;
    if rows.len() != selection.len() {
        return Err(format!(
            "nested reader returned {} rows for {} present values",
            rows.len(),
            selection.len()
        ));
    }
    if selected.is_none() {
        return Ok(rows.into_iter().map(Some).collect());
    }
    let mut out: Vec<_> = (0..n).map(|_| None).collect();
    for (i, row) in selection.positions(0).zip(rows) {
        out[i] = Some(row);
    }
    Ok(out)
}

impl<T: DataFrameRow> IntoDataFrame for Vec<T> {
    fn into_dataframe(self) -> Result<DataFrame, DataFrameError> {
        T::Companion::from(self).into_dataframe()
    }

    #[cfg(feature = "rayon")]
    fn into_dataframe_par(self) -> Result<DataFrame, DataFrameError> {
        T::Companion::from_rows_par(self).into_dataframe()
    }
}

impl<T: DataFrameRow> FromDataFrame for Vec<T> {
    fn from_dataframe(df: &DataFrame) -> Result<Self, DataFrameError> {
        T::rows_from_dataframe(df, RowRead::Sequential).map_err(DataFrameError::Conversion)
    }

    #[cfg(feature = "rayon")]
    fn from_dataframe_par(df: &DataFrame) -> Result<Self, DataFrameError> {
        T::rows_from_dataframe(df, RowRead::Parallel).map_err(DataFrameError::Conversion)
    }
}

/// Row → split-representation glue emitted by `#[derive(DataFrameRow)]` on **enum** row types.
///
/// Same orphan-rule bridge as [`DataFrameRow`]: the derive cannot write
/// `impl IntoDataFrameSplit for Vec<Row>` in the user crate (`Row` is covered by `Vec<_>`), so
/// it implements this trait on the local enum type and `miniextendr_api`
/// carries the blanket [`IntoDataFrameSplit`] impl for `Vec<T: DataFrameRowSplit>` below.
///
/// Deliberately a **separate** bridge from [`DataFrameRow`]: the split representation
/// only exists for enums, and a method here (even defaulted) would grow the verb onto every
/// struct row type. Users call the public `rows.into_dataframe_split()` verb.
///
/// `#[derive(DataFrameRow)]` implements it for an enum; it is not implemented by hand.
pub trait DataFrameRowSplit: Sized {
    /// Partition a row vector by variant into one `data.frame` per variant.
    fn rows_into_dataframe_split(rows: Vec<Self>) -> DataFrameShape;
}

impl<T: DataFrameRowSplit> IntoDataFrameSplit for Vec<T> {
    fn into_dataframe_split(self) -> DataFrameShape {
        T::rows_into_dataframe_split(self)
    }
}
// endregion

// region: nrow extraction from row.names

/// Extract `nrow` from R's `row.names` attribute.
pub(crate) fn extract_nrow(sexp: SEXP) -> Result<usize, DataFrameError> {
    let row_names = sexp.get_row_names();

    if row_names.is_nil() {
        return if sexp.xlength() == 0 {
            Ok(0)
        } else {
            column_rows(&unsafe { crate::OwnedProtect::new(sexp.vector_elt(0)) })
        };
    }

    let rn_type = row_names.type_of();
    let rn_len = row_names.xlength();

    if rn_type == SEXPTYPE::INTSXP && rn_len == 2 {
        let rn: &[i32] = unsafe { row_names.as_slice() };
        if rn[0].is_na() && rn[1] < 0 {
            return Ok((-rn[1]) as usize);
        }
    }

    if let Ok(n) = usize::try_from(rn_len) {
        Ok(n)
    } else {
        Err(DataFrameError::BadRowNames(format!(
            "row.names has negative length: {}",
            rn_len
        )))
    }
}

/// R's NROW counts the first axis, not all cells. Ordinary vectors and
/// arrays need only metadata; classed columns can override dim or length.
/// R's own vector classes have no such methods, so a factor or a date does
/// not pay for a call.
fn column_rows(column: &crate::OwnedProtect) -> Result<usize, DataFrameError> {
    if !column.is_object() || has_only_base_vector_classes(column.get()) {
        let dim = column.get_dim();
        return if dim.is_nil() {
            Ok(column.len())
        } else {
            usize::try_from(dim.integer_elt(0))
                .map_err(|_| DataFrameError::Conversion("invalid first dimension".into()))
        };
    }
    crate::expression::RCall::from_cstr(c"NROW")
        .quoted_arg(column.get())
        .eval_base_as::<usize>()
        .map_err(|e| DataFrameError::Conversion(e.to_string()))
}

fn has_only_base_vector_classes(column: SEXP) -> bool {
    const PLAIN: [&str; 6] = ["factor", "ordered", "Date", "POSIXct", "POSIXt", "difftime"];
    let class = column.get_class();
    class.is_character()
        && (0..class.xlength()).all(|i| {
            class
                .string_elt_str(i)
                .is_some_and(|name| PLAIN.contains(&name))
        })
}
// endregion

// region: NamedList / List → DataFrame promotion

impl NamedList {
    /// Promote this named list to a [`DataFrame`].
    ///
    /// Validates equal row counts (R’s `NROW`), sets the `data.frame` class, and adds compact integer
    /// `row.names`.
    ///
    /// # Errors
    ///
    /// Returns [`DataFrameError::UnequalLengths`] if columns differ in row count.
    pub fn as_data_frame(&self) -> Result<DataFrame, DataFrameError> {
        self.as_list().as_data_frame()
    }
}

impl List {
    /// Promote this named list to a [`DataFrame`].
    ///
    /// # Errors
    ///
    /// Returns [`DataFrameError`] if the list has no names or columns differ in row count.
    pub fn as_data_frame(self) -> Result<DataFrame, DataFrameError> {
        let object = crate::RObject::root(self.as_sexp());
        let names = self.names().ok_or(DataFrameError::NoNames)?;
        let n = self.len();
        // An ALTREP list can return a fresh child. Keep only the current
        // column protected, including across class dispatch in NROW.
        let rows = |i| {
            let column = unsafe { crate::OwnedProtect::new(self.as_sexp().vector_elt(i)) };
            column_rows(&column)
        };
        let expected = if n == 0 { 0 } else { rows(0)? };
        let mut columns = Vec::new();
        for i in 1..n {
            let len = rows(i)?;
            if len != expected {
                // SAFETY: the list's names are rooted with the object.
                let name = unsafe { crate::from_r::charsxp_to_string_lossy(names.string_elt(i)) }
                    .unwrap_or_else(|| format!("column {i}"));
                columns.push((name, len));
            }
        }
        if !columns.is_empty() {
            return Err(DataFrameError::UnequalLengths { expected, columns });
        }
        frame_row_count(expected)?;
        self.set_data_frame_class();
        if expected == 0 {
            self.as_sexp()
                .set_row_names(unsafe { SEXP::alloc(SEXPTYPE::INTSXP, 0) });
        } else {
            self.set_row_names_int(expected);
        }
        Ok(DataFrame(object))
    }
}
// endregion

// region: Debug impl

impl std::fmt::Debug for DataFrame {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("DataFrame")
            .field("nrow", &self.nrow())
            .field("ncol", &self.ncol())
            .finish()
    }
}

#[cfg(test)]
mod tests;
// endregion
