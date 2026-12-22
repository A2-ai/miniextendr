//! Test fixtures for RArray/RMatrix/RArray1D.

use std::cell::Cell;

use miniextendr_api::SexpError;
use miniextendr_api::expression::RCall;
use miniextendr_api::list::List;
use miniextendr_api::prelude::SEXP;
use miniextendr_api::prelude::*;
use miniextendr_api::{RNativeType, SEXPTYPE};

/// Get dimensions of a matrix as integer vector.
/// @param x A double matrix.
#[miniextendr]
pub fn rarray_matrix_dims(x: RMatrix<f64>) -> [i32; 2] {
    // R stores each dimension in an integer vector.
    x.dims().map(|n| i32::try_from(n).unwrap())
}

/// Get total length of a matrix.
/// @param x A double matrix.
#[miniextendr]
pub fn rarray_matrix_len(x: RMatrix<f64>) -> usize {
    x.len()
}

/// Sum all elements of a numeric vector via RArray1D.
/// @param x A double vector or one-dimensional array.
#[miniextendr]
pub fn rarray_vector_sum(x: RArray1D<f64>) -> Result<f64, SexpError> {
    let mut total = 0.0;
    x.values().try_for_each_region(|block| {
        total += block.iter().sum::<f64>();
        Ok(())
    })?;
    Ok(total)
}

/// Copy one column of a double matrix to an ordinary, unnamed double vector.
/// @param x A double matrix.
/// @param col 1-based column index. Errors if `col` is not in `1..=ncol`.
#[miniextendr]
pub fn rarray_matrix_column(x: RMatrix<f64>, col: i32) -> Result<RVector<f64>, SexpError> {
    if col < 1 {
        let ncol = x.ncol();
        return Err(SexpError::InvalidValue(format!(
            "column {col} is out of bounds (must be a positive 1-based index, matrix has {ncol} columns)"
        )));
    }
    x.column(usize::try_from(col - 1).unwrap())?.try_copy_to_r()
}

/// Read one double matrix cell.
/// @param x A double matrix.
/// @param row,col 1-based row and column indices.
#[miniextendr(noexport)]
pub fn rarray_matrix_cell(x: RMatrix<f64>, row: usize, col: usize) -> Result<f64, SexpError> {
    let row = row
        .checked_sub(1)
        .expect("row must be a positive 1-based index");
    let col = col
        .checked_sub(1)
        .expect("column must be a positive 1-based index");
    x.get([row, col])
}

#[miniextendr(noexport)]
pub fn rarray_map_negate(x: RMatrix<f64>) -> RMatrix<f64> {
    x.map(|v| -v)
}

#[miniextendr(noexport)]
pub fn rarray_zip_sub(x: RMatrix<f64>, y: RMatrix<f64>) -> Result<RMatrix<f64>, SexpError> {
    x.zip_map(&y, |a, b| a - b)
}

/// Does this matrix provider currently expose a contiguous double buffer?
/// @param x A double matrix.
#[miniextendr(noexport)]
pub fn rarray_matrix_has_buffer(x: RMatrix<f64>) -> bool {
    !unsafe { miniextendr_api::sys::REAL_OR_NULL(x.as_sexp()) }.is_null()
}

/// Copy one column of a matrix of any native type; the result keeps the type.
/// @param x An integer, double, logical, raw or complex matrix.
/// @param col 1-based column index.
#[miniextendr(noexport)]
pub fn rarray_native_matrix_column(x: RObject, col: usize) -> Result<SEXP, SexpError> {
    let index = col
        .checked_sub(1)
        .ok_or_else(|| SexpError::InvalidValue("column indices start at 1".into()))?;
    macro_rules! copy {
        ($t:ty) => {
            x.vector::<$t>()?
                .array::<2>()?
                .column(index)?
                .try_copy_to_r()?
                .into_sexp()
        };
    }
    use miniextendr_api::{RLogical, Rcomplex};
    Ok(match x.sexptype() {
        SEXPTYPE::INTSXP => copy!(i32),
        SEXPTYPE::REALSXP => copy!(f64),
        SEXPTYPE::LGLSXP => copy!(RLogical),
        SEXPTYPE::RAWSXP => copy!(u8),
        SEXPTYPE::CPLXSXP => copy!(Rcomplex),
        other => {
            return Err(SexpError::InvalidValue(format!(
                "expected a native vector, got {other:?}"
            )));
        }
    })
}

/// Copy one column of an integer matrix. An `RMatrix` argument is not
/// materialized (a bare `SEXP` one is), so a compact matrix is read through
/// its regions.
/// @param x An integer matrix.
/// @param col 1-based column index.
#[miniextendr(noexport)]
pub fn rarray_int_matrix_column(x: RMatrix<i32>, col: usize) -> Result<RVector<i32>, SexpError> {
    let index = col
        .checked_sub(1)
        .ok_or_else(|| SexpError::InvalidValue("column indices start at 1".into()))?;
    x.column(index)?.try_copy_to_r()
}

/// Does this integer matrix currently expose a buffer? Asking doesn't
/// materialize it.
/// @param x An integer matrix.
#[miniextendr(noexport)]
pub fn rarray_int_matrix_has_buffer(x: RMatrix<i32>) -> bool {
    !unsafe { i32::dataptr_or_null(x.as_sexp()) }.is_null()
}

/// R's compact sequence `seq_len(nrow * ncol)` as an `nrow`-by-`ncol` matrix,
/// its `dim` and `dimnames` set in place. `structure()` and `dim<-` return a
/// wrapper around the shared compact data instead, and from R 4.6.2 a
/// wrapper's `Dataptr_or_null` duplicates shared data, which expands it: the
/// buffer probe would expand the input it checks. Wrapped input is #2391's.
/// @param nrow,ncol The shape.
/// @param double A double sequence, `as.double(seq_len(n))`, instead of an integer one.
/// @param dimnames `NULL` or the matrix's dimnames.
#[miniextendr(noexport)]
pub fn rarray_compact_matrix(
    nrow: i32,
    ncol: i32,
    double: bool,
    #[miniextendr(default = "NULL")] dimnames: SEXP,
) -> Preserved {
    let n = nrow.checked_mul(ncol).expect("nrow * ncol fits an integer");
    let mut x = Preserved::new(unsafe { RCall::new("seq_len").arg_value(n).eval_base() }.unwrap());
    if double {
        x = Preserved::new(
            unsafe { RCall::new("as.double").arg(x.as_sexp()).eval_base() }.unwrap(),
        );
    }
    let dims = unsafe { OwnedProtect::new([nrow, ncol].into_sexp()) };
    x.as_sexp().set_dim(dims.get());
    if !dimnames.is_nil() {
        x.as_sexp().set_dimnames(dimnames);
    }
    x
}

/// A matrix provider that fills at most two values per region call.
#[derive(miniextendr_api::AltrepReal)]
#[altrep(manual, class = "MatrixColumnRegions")]
pub struct MatrixColumnRegions {
    stall: bool,
    signal_once: Cell<bool>,
}

impl AltrepLen for MatrixColumnRegions {
    fn altrep_len(&self) -> usize {
        10
    }
}

impl AltRealData for MatrixColumnRegions {
    fn elt(&self, i: usize) -> f64 {
        if i == 7 && self.signal_once.replace(false) {
            // The default ALTREP guard and eval_with_handlers propagate R's
            // original condition to the enclosing Elt or Get_region caller.
            unsafe {
                let base = miniextendr_api::sys::R_BaseEnv;
                let condition = OwnedProtect::new(
                    RCall::new("errorCondition")
                        .arg_value("matrix provider read failed")
                        .named_value("class", "matrix_provider_error")
                        .named_value("offset", i32::try_from(i).unwrap())
                        .eval_with_handlers(base),
                );
                RCall::new("stop")
                    .arg(condition.get())
                    .eval_with_handlers(base);
            }
        }
        f64::from(u8::try_from(i).unwrap())
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [f64]) -> usize {
        if self.stall && start >= 7 {
            return 0;
        }
        // Force an R allocation while the caller holds its unfinished column.
        let count = len.min(2).min(self.altrep_len().saturating_sub(start));
        if count > 0 {
            // Same size and R allocation class as the unfinished output.
            let _churn = [-999.0_f64; 5].into_sexp();
            for (i, slot) in buf[..count].iter_mut().enumerate() {
                *slot = self.elt(start + i);
            }
        }
        count
    }
}

/// Create a 5-by-2 double ALTREP matrix with short region reads.
/// @param stall Whether the second column stops after its first two values.
/// @param signal Whether R signals its own error once at zero-based offset 7.
#[miniextendr(noexport)]
pub fn rarray_region_matrix(
    stall: bool,
    #[miniextendr(default = "FALSE")] signal: bool,
) -> Preserved {
    let matrix = Preserved::new(MatrixColumnRegions {
        stall,
        signal_once: Cell::new(signal),
    });
    let dims = unsafe { OwnedProtect::new([5_i32, 2].into_sexp()) };
    matrix.as_sexp().set_dim(dims.get());
    matrix
}

/// Hold a Rust drop sentinel across a read that may signal an R condition.
/// @param x A matrix from `rarray_region_matrix()`.
/// @param column Read its second column or, if false, the third cell of that column.
#[miniextendr(noexport)]
pub fn rarray_guarded_read(x: RMatrix<f64>, column: bool) -> Result<Preserved, SexpError> {
    let _sentinel = crate::quoted_tests::DropSentinel;
    if column {
        Ok(Preserved::new(x.column(1)?.try_copy_to_r()?))
    } else {
        Ok(Preserved::new(x.get([2, 1])?))
    }
}

/// Return row names through `RMatrix::get_rownames`.
/// @param x A double matrix.
#[miniextendr(noexport)]
pub fn rarray_matrix_rownames(x: RMatrix<f64>) -> Vec<String> {
    let names = unsafe { x.get_rownames().expect("expected row names") };
    Vec::<String>::try_from_sexp(names).expect("expected character names")
}

/// Return column names through `RMatrix::get_colnames`.
/// @param x A double matrix.
#[miniextendr(noexport)]
pub fn rarray_matrix_colnames(x: RMatrix<f64>) -> Vec<String> {
    let names = unsafe { x.get_colnames().expect("expected column names") };
    Vec::<String>::try_from_sexp(names).expect("expected character names")
}

/// Return row names through `List::get_rownames` for a VECSXP matrix.
/// @param x An R vector or matrix accepted by the selected helper.
#[miniextendr(noexport)]
pub fn list_matrix_rownames(x: SEXP) -> Vec<String> {
    let list = List::try_from_sexp(x).expect("expected list matrix");
    Vec::<String>::try_from_sexp(list.get_rownames().expect("expected row names")).unwrap()
}

/// Return column names through `List::get_colnames` for a VECSXP matrix.
/// @param x An R vector or matrix accepted by the selected helper.
#[miniextendr(noexport)]
pub fn list_matrix_colnames(x: SEXP) -> Vec<String> {
    let list = List::try_from_sexp(x).expect("expected list matrix");
    Vec::<String>::try_from_sexp(list.get_colnames().expect("expected column names")).unwrap()
}

/// Copy one zero-based row independently of its source.
#[miniextendr(noexport)]
pub fn rarray_row(x: RMatrix<f64>, i: usize) -> Result<RVector<f64>, SexpError> {
    x.row(i)?.try_copy_to_r()
}

/// Sum a column by bounded regions, not a slice of the whole matrix.
#[miniextendr(noexport)]
pub fn rarray_column_sum(x: RMatrix<f64>, i: usize) -> Result<f64, SexpError> {
    let mut total = 0.0;
    x.column(i)?.try_for_each_region(|block| {
        total += block.iter().sum::<f64>();
        Ok(())
    })?;
    Ok(total)
}

/// Check lazy matrix reads against mutable arguments.
#[miniextendr(noexport)]
pub fn rarray_beside_slice(x: RMatrix<f64>, y: &mut [f64]) -> Result<f64, SexpError> {
    if let Some(first) = y.first_mut() {
        *first += 1.0;
    }
    x.get([0, 0])
}

/// Return a compact integer matrix in column-major order, with column labels.
#[miniextendr(noexport)]
pub fn rarray_lazy_grid() -> Result<RMatrix<i32>, SexpError> {
    Altrep(1..7).with_dimnames([2, 3], [None, Some(&["a", "b", "c"])])
}

/// Generate an ordinary transpose without asking the input for a data pointer.
#[miniextendr(noexport)]
pub fn rarray_transpose(x: RMatrix<f64>) -> Result<RMatrix<f64>, SexpError> {
    RMatrix::try_from_fn([x.ncol(), x.nrow()], |[row, col]| x.get([col, row]))
}
