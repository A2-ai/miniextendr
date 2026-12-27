//! Test: `s3(print)` belongs to a `format` method.

use miniextendr_api::{ExternalPtr, SEXP, miniextendr};

#[miniextendr(s3(generic = "summary", class = "receipt", print))]
pub fn summary_receipt(object: SEXP, _dots: ...) -> SEXP {
    object
}

#[derive(ExternalPtr)]
pub struct Counter;

#[miniextendr(s3)]
impl Counter {
    pub fn new() -> Self {
        Counter
    }

    #[miniextendr(s3(generic = "toString", print))]
    pub fn text(&self) -> String {
        String::new()
    }
}

fn main() {}
