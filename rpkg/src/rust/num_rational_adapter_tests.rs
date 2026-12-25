//! num-rational adapter tests: `"p/q"` text to R; that text or whole numbers
//! back, in every shape, through the generated wrappers.

use miniextendr_api::miniextendr;
use miniextendr_api::num_rational_impl::Ratio;

/// The sum of two fractions, exactly.
#[miniextendr(noexport)]
pub fn fraction_add(a: Ratio<i64>, b: Ratio<i64>) -> Ratio<i64> {
    a + b
}

#[miniextendr(noexport)]
pub fn fraction_i32(x: Ratio<i32>) -> Ratio<i32> {
    x
}

#[miniextendr(noexport)]
pub fn fraction_opt(x: Option<Ratio<i64>>) -> Option<Ratio<i64>> {
    x
}

#[miniextendr(noexport)]
pub fn fraction_vec(x: Vec<Ratio<i64>>) -> Vec<Ratio<i64>> {
    x
}

#[miniextendr(noexport)]
pub fn fraction_vec_opt(x: Vec<Option<Ratio<i64>>>) -> Vec<Option<Ratio<i64>>> {
    x
}

#[miniextendr(noexport)]
pub fn fraction_boxed(x: Box<[Ratio<i32>]>) -> Box<[Ratio<i32>]> {
    x
}

#[miniextendr(noexport)]
pub fn fraction_array(x: [Ratio<i64>; 2]) -> [Ratio<i64>; 2] {
    x
}

/// The sum of fractions of any size; `NA` when there is none.
#[cfg(feature = "num-bigint")]
#[miniextendr(noexport)]
pub fn fraction_big_sum(
    x: Vec<miniextendr_api::BigRational>,
) -> Option<miniextendr_api::BigRational> {
    x.into_iter().reduce(|a, b| a + b)
}
