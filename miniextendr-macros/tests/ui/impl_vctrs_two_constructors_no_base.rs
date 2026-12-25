//! Test: two impl blocks with a constructor each (`new`, and a marked method),
//! and a third that leaves `base` to "the" constructor. The type can't say which
//! one wins, so the error names both and asks for `base`.

use miniextendr_macros::miniextendr;

struct Money;

#[miniextendr(vctrs)]
impl Money {
    pub fn new(amounts: Vec<f64>) -> Vec<f64> {
        amounts
    }
}

#[miniextendr(vctrs)]
impl Money {
    #[miniextendr(s3(constructor))]
    pub fn cents(amounts: Vec<i32>) -> Vec<i32> {
        amounts
    }
}

#[miniextendr(vctrs)]
impl Money {
    pub fn total(amounts: Vec<f64>) -> f64 {
        amounts.iter().sum()
    }
}

fn main() {}
