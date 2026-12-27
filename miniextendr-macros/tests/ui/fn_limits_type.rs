//! Test: the limits are of the parameter's number type, and a parameter
//! without numbers takes none.

use miniextendr_api::miniextendr;

#[miniextendr]
pub fn text(#[miniextendr(finite)] x: String) -> String {
    x
}

#[miniextendr]
pub fn whole_limits(#[miniextendr(range = 0..=1)] x: f64) -> f64 {
    x
}

fn main() {}
