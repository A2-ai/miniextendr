//! Test: several fields that aren't skipped are a record, so without `base`
//! each has to be a vector.

use miniextendr_macros::Vctrs;

#[derive(Vctrs)]
#[vctrs(class = "money")]
struct Money {
    #[vctrs(data)]
    amounts: Vec<f64>,
    currency: String,
}

fn main() {}
