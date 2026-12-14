//! A mutable native argument borrows storage only for this call (#1427).
use miniextendr_api::miniextendr;

#[miniextendr]
pub fn scalar(_x: &'static mut i32) {}

#[miniextendr]
pub fn slice(_x: &'static mut [f64]) {}

#[miniextendr]
pub fn optional(_x: Option<&'static mut [u8]>) {}

#[miniextendr]
pub fn elements(_xs: Vec<Option<&'static mut [i32]>>) {}

fn main() {}
