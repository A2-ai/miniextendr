//! Test: `base` and `ptype` are checked against the type of the field. Each
//! contradiction is reported at its literal.

use miniextendr_macros::Vctrs;

type Counts = Vec<i32>;

#[derive(Vctrs)]
#[vctrs(class = "base", base = "double")]
struct Base {
    #[vctrs(data)]
    values: Counts,
}

#[derive(Vctrs)]
#[vctrs(class = "lists", base = "list", ptype = "integer()")]
struct Lists {
    #[vctrs(data)]
    values: Vec<i32>,
}

#[derive(Vctrs)]
#[vctrs(class = "prototype", base = "list", ptype = "double()")]
struct Prototype {
    #[vctrs(data)]
    values: Vec<Vec<i32>>,
}

#[derive(Vctrs)]
#[vctrs(class = "flat", ptype = "integer()")]
struct Flat {
    #[vctrs(data)]
    values: Vec<i32>,
}

fn main() {}
