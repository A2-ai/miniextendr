//! `RArray3D<T>`: three dimensions in the type, so a vector, a matrix and a
//! four-dimensional array are argument errors.

use miniextendr_api::miniextendr;
use miniextendr_api::rarray::RArray3D;

/// Number of cells of a three-dimensional double array.
/// @param x A double array with three dimensions.
#[miniextendr]
pub fn rarray3d_len(x: RArray3D<f64>) -> usize {
    x.len()
}

/// Return a three-dimensional integer array unchanged.
/// @param x An integer array with three dimensions.
#[miniextendr]
pub fn rarray3d_roundtrip(x: RArray3D<i32>) -> RArray3D<i32> {
    x
}
