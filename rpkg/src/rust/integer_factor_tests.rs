//! Integer arguments refuse a factor in Rust (#1660): the frame entry before
//! the next argument is read, and the conversion in a direct `.Call()`, which
//! skips the frame entry.

use miniextendr_api::prelude::*;

/// Length of an integer slice.
/// @param x An integer vector.
#[miniextendr(noexport)]
pub fn factor_refusal_slice(x: &[i32]) -> i32 {
    i32::try_from(x.len()).unwrap()
}

/// An integer vector, returned as read.
/// @param x An integer vector.
#[miniextendr(noexport)]
pub fn factor_refusal_vec(x: Vec<i32>) -> Vec<i32> {
    x
}

/// An integer vector that may hold NA, returned as read.
/// @param x An integer vector.
#[miniextendr(noexport)]
pub fn factor_refusal_option_vec(x: Vec<Option<i32>>) -> Vec<Option<i32>> {
    x
}

/// An integer vector widened to `i64`.
/// @param x An integer or double vector.
#[miniextendr(noexport)]
pub fn factor_refusal_i64_vec(x: Vec<i64>) -> Vec<i64> {
    x
}
