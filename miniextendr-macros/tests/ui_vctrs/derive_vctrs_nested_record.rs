//! Test: a field that is itself a record, without `base`; and a struct whose
//! fields are all skipped.

use miniextendr_api::{IntoList, PreferList};
use miniextendr_macros::Vctrs;

#[derive(IntoList, PreferList)]
struct Fraction {
    n: Vec<i32>,
    d: Vec<i32>,
}

#[derive(Vctrs)]
#[vctrs(class = "rational")]
struct Rational {
    #[vctrs(data)]
    fraction: Fraction,
}

#[derive(Vctrs)]
#[vctrs(class = "nothing")]
struct Nothing {
    #[vctrs(skip)]
    values: Vec<i32>,
}

fn main() {}
