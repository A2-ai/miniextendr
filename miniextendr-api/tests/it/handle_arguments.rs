//! A handle is a parameter by value, whatever clippy's `needless_pass_by_value`
//! says: `just clippy-ci` compiles this file with the lint on.
#![deny(clippy::needless_pass_by_value)]

use miniextendr_api::lazy_dots::LazyDots;
use miniextendr_api::{DataFrame, Missing, RObject, RVector, SEXP, miniextendr};

#[miniextendr(noexport)]
pub fn handle_frame(x: DataFrame) -> SEXP {
    x.as_sexp()
}

#[miniextendr(noexport)]
pub fn handle_optional(x: Option<RVector<f64>>, y: Missing<RObject>) -> bool {
    x.is_none() && matches!(y, Missing::Absent)
}

#[miniextendr(noexport)]
pub fn handle_dots(rest: LazyDots) -> usize {
    rest.len()
}

/// The author's own attribute wins over the generated one.
#[miniextendr(noexport)]
#[expect(clippy::needless_pass_by_value, reason = "the lint still fires here")]
pub fn handle_expected(x: DataFrame) -> usize {
    x.nrow()
}
