//! Statically sized nalgebra types (`SMatrix`, `SVector`) as arguments and
//! return values: the dimensions are part of the type, so an R matrix of
//! another shape is an argument error.

use miniextendr_api::miniextendr;
use miniextendr_api::nalgebra_impl::{SMatrix, SVector};

/// Return a 3x3 double matrix unchanged.
/// @param m A 3x3 double matrix.
#[miniextendr]
pub fn nalgebra_smatrix3_roundtrip(m: SMatrix<f64, 3, 3>) -> SMatrix<f64, 3, 3> {
    m
}

/// Transpose a 2x3 integer matrix, whose dimensions differ.
/// @param m A 2x3 integer matrix.
#[miniextendr]
pub fn nalgebra_smatrix_transpose(m: SMatrix<i32, 2, 3>) -> SMatrix<i32, 3, 2> {
    m.transpose()
}

/// Cross product of two 3-vectors, returned as a 3x1 matrix.
/// @param a,b A double vector of length 3, or a 3x1 matrix.
#[miniextendr]
pub fn nalgebra_svector_cross(a: SVector<f64, 3>, b: SVector<f64, 3>) -> SVector<f64, 3> {
    a.cross(&b)
}

/// Invert a 2x2 matrix: `NULL` gives `NULL`, and so does a singular matrix.
/// @param m A 2x2 double matrix or `NULL`.
#[miniextendr]
pub fn nalgebra_smatrix2_inverse(m: Option<SMatrix<f64, 2, 2>>) -> Option<SMatrix<f64, 2, 2>> {
    m.and_then(SMatrix::try_inverse)
}
