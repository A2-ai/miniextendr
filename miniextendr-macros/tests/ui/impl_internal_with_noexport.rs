//! Test: `internal` and `noexport` exclude each other on impl blocks too,
//! inherent and trait.

use miniextendr_macros::miniextendr;

pub struct Counter;

#[miniextendr(r6, noexport, internal)]
impl Counter {
    pub fn new() -> Self {
        Counter
    }
}

pub trait Named {
    fn name(&self) -> String;
}

#[miniextendr(s3, internal, noexport)]
impl Named for Counter {
    fn name(&self) -> String {
        "counter".to_string()
    }
}

fn main() {}
