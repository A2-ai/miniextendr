//! Test: a base other than "record" is a vector of one field, and a prototype
//! belongs to one too.

use miniextendr_macros::Vctrs;

#[derive(Vctrs)]
#[vctrs(class = "money", base = "double")]
struct Money {
    #[vctrs(data)]
    amounts: Vec<f64>,
    currency: String,
}

#[derive(Vctrs)]
#[vctrs(class = "span", ptype = "integer()")]
struct Span {
    #[vctrs(data)]
    from: Vec<i32>,
    to: Vec<i32>,
}

fn main() {}
