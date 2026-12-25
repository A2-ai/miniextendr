//! Copying one selected matrix column into ordinary R storage.

use crate::from_r::SexpError;
use crate::{Preserved, R_xlen_t, RNativeType, SEXP, SexpExt, sys};

use super::RMatrix;

impl<T: RNativeType> RMatrix<T> {
    /// Copy one zero-based column into a rooted, ordinary R vector of the
    /// matrix's type (integer, double, logical, raw or complex).
    ///
    /// The result contains the column's values without matrix attributes. An
    /// ordinary matrix or ALTREP with an exposed buffer takes one bulk copy.
    /// An ALTREP without a buffer is read in bounded regions
    /// ([`RNativeType::get_region`]). A provider can allocate or materialize
    /// its own backing during a callback.
    ///
    /// # Errors
    ///
    /// Returns an error for an out-of-range column, inconsistent dimensions,
    /// or an ALTREP reader that returns an invalid count. R errors propagate
    /// to the enclosing R handler. Standalone Rust callers receive an error.
    ///
    /// # Safety
    ///
    /// Keep this matrix valid and rooted on R's main thread throughout the
    /// call. Its type and shape must remain valid across reentrant R code.
    pub unsafe fn copy_column_to_r(self, col: usize) -> Result<Preserved, SexpError> {
        // The result allocation and the provider can both signal. The bridge
        // lets Rust owners unwind before R resumes the original condition.
        let dim = self.as_sexp().get_dim();
        let _dim = unsafe { crate::OwnedProtect::new(dim) };
        unsafe { crate::unwind_protect::call_r_callback(|| copy_column(self, dim, col)) }?
    }
}

// Keep only plain stack data across R calls in the bridge. Its R context
// restores the protect stack automatically if a provider longjmps.
unsafe fn copy_column<T: RNativeType>(
    matrix: RMatrix<T>,
    dim: SEXP,
    col: usize,
) -> Result<Preserved, SexpError> {
    let src = matrix.as_sexp();
    // This whole operation is already inside the callback bridge.
    let [rows, cols] = unsafe { super::get_dims(src, dim) };
    if col >= cols {
        return Err(SexpError::InvalidValue(format!(
            "column index {col} out of bounds for a matrix with {cols} columns"
        )));
    }
    let shape_len = rows
        .checked_mul(cols)
        .and_then(|n| R_xlen_t::try_from(n).ok());
    if shape_len != Some(src.xlength()) {
        return Err(SexpError::InvalidValue(
            "matrix dimensions do not match its length".into(),
        ));
    }
    // The shape check and col < cols bound both conversions by XLENGTH.
    let count = R_xlen_t::try_from(rows).expect("validated column length");
    let start = R_xlen_t::try_from(col * rows).expect("validated column offset");
    let out = unsafe { sys::Rf_protect(sys::Rf_allocVector(T::SEXP_TYPE, count)) };
    let result = if rows == 0 {
        Ok(())
    } else {
        // A non-empty vector: the pointer is R's real storage.
        let dst = unsafe { T::dataptr_mut(out) };
        unsafe { crate::rvector::copy_native(src, start, dst, count) }
    };
    let result = result.map(|()| Preserved::new(out));
    unsafe { sys::Rf_unprotect(1) };
    result
}
