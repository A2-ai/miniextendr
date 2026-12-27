//! Test: `range` and `finite` need numbers, and are given once.

use miniextendr_api::{Finite, InRange, miniextendr};

#[miniextendr]
pub fn no_limits(#[miniextendr(range)] x: f64) -> f64 {
    x
}

#[miniextendr]
pub fn twice(#[miniextendr(range = 1..2, range = 1..3)] x: i32) -> i32 {
    x
}

#[miniextendr]
pub fn type_and_option(#[miniextendr(finite)] x: InRange<f64, 0, 1>) -> f64 {
    *x
}

#[miniextendr]
pub fn two_types(x: Finite<InRange<f64, 0, 1>>) -> f64 {
    **x
}

#[miniextendr]
pub fn inside(x: Option<InRange<f64, 0, 1>>) -> bool {
    x.is_some()
}

#[miniextendr]
pub fn dots(#[miniextendr(finite)] rest: &miniextendr_api::Dots) -> bool {
    let _ = rest;
    true
}

fn main() {}
