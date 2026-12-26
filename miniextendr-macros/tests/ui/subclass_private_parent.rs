//! Test: Rust refuses a parent less visible than the child in `RSubclass`.
//! `s7(parent = "Shape")` names such a parent.

use miniextendr_api::{ExternalPtr, RSubclass, miniextendr};

#[derive(ExternalPtr)]
struct Shape;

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
    type Parent = Shape;
}

fn main() {}
