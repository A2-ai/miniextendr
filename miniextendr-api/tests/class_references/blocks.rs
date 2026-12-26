//! More impl blocks of the types in `class_references.rs`.
use miniextendr_api::miniextendr;

use super::{Mixed, Split};

#[miniextendr(r6)]
impl Split {
    pub fn speak(&self, times: f64) -> f64 {
        self.0 * times
    }
}

#[miniextendr(s7)]
impl Mixed {
    pub fn new(side: f64) -> Self {
        Self(side)
    }
}
