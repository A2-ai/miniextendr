//! Test: `/// @export` on a function that is not `pub` is rejected: roxygen2
//! would export to R a function that Rust keeps private.

use miniextendr_macros::miniextendr;

/// Add one.
/// @param x A number.
/// @export
#[miniextendr]
fn add_one(x: i32) -> i32 {
    x + 1
}

/// @export
#[miniextendr]
pub(crate) fn add_two(x: i32) -> i32 {
    x + 2
}

// `doc` replaces the doc comment, so the function's name is underlined.
#[miniextendr(doc = "@title Add three\n@export")]
fn add_three(x: i32) -> i32 {
    x + 3
}

fn main() {}
