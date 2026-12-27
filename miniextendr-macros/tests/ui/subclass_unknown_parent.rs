//! Test: `RSubclass::Parent` is a Rust type, so a misspelled parent is a
//! compile error at the name.

use miniextendr_api::{ExternalPtr, RSubclass, miniextendr};

#[derive(ExternalPtr)]
pub struct Shape;

#[miniextendr(s7(abstract))]
impl Shape {
    pub fn area(&self) -> f64 {
        0.0
    }
}

#[derive(ExternalPtr)]
pub struct Circle;

#[miniextendr(s7)]
impl Circle {
    pub fn new() -> Self {
        Circle
    }
}

impl RSubclass for Circle {
    type Parent = Shpae;
}

fn main() {}
