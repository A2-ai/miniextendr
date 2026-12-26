//! Test: a vctrs class without a constructor in any impl block has no type to
//! read `base` from.

use miniextendr_macros::miniextendr;

struct Amounts;

#[miniextendr(vctrs(abbr = "amt"))]
impl Amounts {
    pub fn total(amounts: Vec<f64>) -> f64 {
        amounts.iter().sum()
    }
}

fn main() {}
