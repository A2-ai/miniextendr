//! Source-selective reads through the prelude (#2793).
use miniextendr_api::prelude::*;

#[miniextendr(noexport)]
pub fn coerced_logical(x: Coerced<i32, bool>) -> i32 {
    x.into_inner()
}

#[miniextendr(noexport)]
pub fn coerced_double(x: Coerced<i32, f64>) -> i32 {
    *x
}

#[miniextendr(noexport)]
pub fn coerced_logicals(x: Vec<Coerced<i32, bool>>) -> Vec<i32> {
    x.into_iter().map(Coerced::into_inner).collect()
}

#[miniextendr(noexport)]
pub fn coerced_doubles(x: Vec<Coerced<i32, f64>>) -> Vec<i32> {
    x.into_iter().map(Coerced::into_inner).collect()
}

#[miniextendr(noexport)]
pub fn coerced_integers(x: Vec<Coerced<u16, i32>>) -> Vec<i32> {
    x.into_iter().map(|v| i32::from(*v)).collect()
}

#[miniextendr(noexport)]
pub fn coerced_bytes(x: Vec<Coerced<i32, u8>>) -> Vec<i32> {
    x.into_iter().map(Coerced::into_inner).collect()
}
