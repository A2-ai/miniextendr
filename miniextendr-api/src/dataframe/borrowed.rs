//! Borrowed rows → R `data.frame`: `IntoDataFrame` for `&[Row]` and `&Vec<Row>`.
//!
//! `#[derive(DataFrameRow)]` implements [`DataFrameRowBorrow`] on the row type
//! next to [`DataFrameRowConvert`](super::DataFrameRowConvert). The generated
//! fill walks the rows once and uses the owned conversion's column assembly.
//! String payloads borrow the row's bytes, including expanded elements and
//! map entries. Flattened rows run their own borrowed fill recursively.

use super::{
    BuiltDataFrame, ColumnSource, DataFrame, DataFrameError, DataFrameShape, IntoDataFrame,
    IntoDataFrameSplit,
};
use crate::SexpExt as _;
use crate::list::List;

// region: DataFrameRowBorrow — the derive's borrowed fill

/// Borrowed rows → `data.frame` column list, emitted by `#[derive(DataFrameRow)]`
/// on the **row type**.
///
/// The same orphan-rule bridge as [`DataFrameRowConvert`](super::DataFrameRowConvert):
/// the derive implements this trait on the local row type, and
/// `miniextendr_api` carries the blanket [`IntoDataFrame`] impls for `&[T]` and
/// `&Vec<T>` below. Users call `rows.as_slice().into_dataframe()?` or
/// `(&rows).into_dataframe()?`.
///
/// The derive puts each bound behind a higher-ranked binder so the impl
/// applies only where the borrowed fill can run. Flattened children use
/// their own borrowed fill. A cloned cell lacking `Clone` still allows
/// conversion from an owned `Vec<Row>`. Only the borrowed conversion
/// reports that missing bound. The message below is for a row type that
/// does not derive `DataFrameRow`. Use the derive to supply this trait
/// and keep both fills in sync.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not a `#[derive(DataFrameRow)]` row, so borrowed rows of it \
               have no data.frame conversion",
    label = "`&[{Self}]` / `&Vec<{Self}>` convert only for `DataFrameRow` rows",
    note = "derive `DataFrameRow` on `{Self}`"
)]
pub trait DataFrameRowBorrow: Sized {
    /// Build the `data.frame`-shaped column list of `rows` without consuming them.
    ///
    /// The top-level slice holds rows. Flattened columns hold references to
    /// the original child rows, which need not be contiguous or `Clone`.
    fn rows_ref_into_column_list(rows: &[impl std::borrow::Borrow<Self>]) -> List;

    /// Fill the top-level columns in parallel when the row type permits it.
    #[cfg(feature = "rayon")]
    fn rows_ref_into_column_list_par(rows: &[Self]) -> List {
        Self::rows_ref_into_column_list(rows)
    }
}

// As in FromRowsParProbe, the derive selects this at the concrete row type.
// A generic blanket impl of IntoDataFrame would always pick the fallback.
#[cfg(feature = "rayon")]
#[doc(hidden)]
pub trait ParallelBorrowedRows: DataFrameRowBorrow {
    fn fill_borrowed_parallel(rows: &[Self]) -> List;
}

#[cfg(feature = "rayon")]
#[doc(hidden)]
pub struct BorrowedRowsProbe<'a, T>(pub &'a [T]);

#[cfg(feature = "rayon")]
impl<T: ParallelBorrowedRows> BorrowedRowsProbe<'_, T> {
    pub fn fill(self) -> List {
        T::fill_borrowed_parallel(self.0)
    }
}

/// Autoref fallback for rows that cannot share their inputs or send their
/// column values between threads, or lack a placeholder for a required cell.
#[cfg(feature = "rayon")]
#[doc(hidden)]
pub trait BorrowedRowsSequential {
    fn fill(&self) -> List;
}

#[cfg(feature = "rayon")]
impl<T: DataFrameRowBorrow> BorrowedRowsSequential for BorrowedRowsProbe<'_, T> {
    fn fill(&self) -> List {
        T::rows_ref_into_column_list(self.0)
    }
}

// Let flattened borrowed rows use ColumnSource::into_named_columns. It
// protects the inner list before reading names or scattering optional rows.
impl<T: DataFrameRowBorrow> ColumnSource for Vec<&T> {
    fn into_column_list(self) -> List {
        T::rows_ref_into_column_list(&self)
    }
}

/// Root a freshly assembled column list as a [`BuiltDataFrame`], refusing the
/// unclassed list the column engine returns for unnamed columns.
pub fn adopt_column_list(list: List) -> Result<BuiltDataFrame, DataFrameError> {
    let sexp = list.as_sexp();
    if !sexp.is_data_frame() {
        return Err(DataFrameError::UnnamedColumns);
    }
    // SAFETY: the column engine built `sexp` on the R main thread just now and
    // nothing allocated since; `adopt` roots it before anything else runs.
    Ok(unsafe { BuiltDataFrame::adopt(DataFrame::from_built_sexp(sexp)) })
}

/// Borrowed rows → R `data.frame`, for a `#[derive(DataFrameRow)]` row type.
///
/// Builds the same frame as the owned `rows.to_vec().into_dataframe()` without
/// an intermediate `Vec<Row>`. Expanded strings and map entries use the
/// same `&str` writers as plain strings. Flattened rows use their own borrowed
/// fill. Only values the fill clones need `Clone`, including factors and
/// structs stored as list cells.
///
/// From a `&self` method, borrow the rows explicitly:
/// `self.rows.as_slice().into_dataframe()` or `(&self.rows).into_dataframe()`.
/// A bare `self.rows.into_dataframe()` resolves to the owned `Vec<Row>` impl
/// and cannot move out of `&self`.
///
/// With `rayon`, `into_dataframe_par` shares `Sync` rows between workers
/// when the column cells can be sent and initialized. The fallback is this
/// sequential fill. R allocation and nested frame assembly run on the caller's
/// R thread after the workers finish.
impl<T: DataFrameRowBorrow> IntoDataFrame for &[T] {
    fn into_dataframe(self) -> Result<BuiltDataFrame, DataFrameError> {
        adopt_column_list(T::rows_ref_into_column_list(self))
    }

    #[cfg(feature = "rayon")]
    fn into_dataframe_par(self) -> Result<BuiltDataFrame, DataFrameError> {
        adopt_column_list(T::rows_ref_into_column_list_par(self))
    }
}

/// `&Vec<Row>` converts exactly as the borrowed slice `&[Row]` does.
///
/// This impl is what makes `(&self.rows).into_dataframe()` work: without it,
/// method lookup would dereference to the owned `Vec<Row>` impl. Where this
/// impl does not apply (a missing bound on a cell), lookup still falls
/// through to that owned impl, so the error is "cannot move out of a shared
/// reference" (E0507). `self.rows.as_slice().into_dataframe()` or
/// `IntoDataFrame::into_dataframe(&self.rows)` names the field type instead.
impl<T: DataFrameRowBorrow> IntoDataFrame for &Vec<T> {
    fn into_dataframe(self) -> Result<BuiltDataFrame, DataFrameError> {
        self.as_slice().into_dataframe()
    }

    #[cfg(feature = "rayon")]
    fn into_dataframe_par(self) -> Result<BuiltDataFrame, DataFrameError> {
        self.as_slice().into_dataframe_par()
    }
}
// endregion

// region: Borrowed enum partitions

/// Borrowed counterpart of [`DataFrameRowSplit`](super::DataFrameRowSplit).
/// The enum derive supplies this bridge under the field bounds of the split
/// fill. Call [`IntoDataFrameSplit::into_dataframe_split`] on the rows.
#[doc(hidden)]
pub trait DataFrameRowSplitBorrow: Sized {
    /// Build one rooted frame per variant, leaving the rows in place.
    fn rows_ref_into_dataframe_split(rows: &[Self]) -> DataFrameShape;
}

impl<T: DataFrameRowSplitBorrow> IntoDataFrameSplit for &[T] {
    fn into_dataframe_split(self) -> DataFrameShape {
        T::rows_ref_into_dataframe_split(self)
    }
}

impl<T: DataFrameRowSplitBorrow> IntoDataFrameSplit for &Vec<T> {
    fn into_dataframe_split(self) -> DataFrameShape {
        self.as_slice().into_dataframe_split()
    }
}
// endregion

// region: StringColumn — the by-reference string columns

/// A `String` column the borrowed fill writes from `&str`.
///
/// Implemented only for `std::string::String`. The derive recognises a
/// `String` column by name and bounds the borrowed impl on this trait, so a
/// user type that happens to be called `String` never takes the `&str` path
/// (its borrowed impl does not apply instead).
#[doc(hidden)]
pub trait StringColumn {
    /// The string a column cell is written from.
    fn __mx_column_str(&self) -> &str;
}

impl StringColumn for String {
    #[inline(always)]
    fn __mx_column_str(&self) -> &str {
        self.as_str()
    }
}
// endregion
