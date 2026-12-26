//! Test: an env, S3, S4 or vctrs impl block refuses an `RSubclass` impl of its
//! type, and `parent_args` needs a parent.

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

#[miniextendr(s3)]
impl Circle {
    pub fn radius(&self) -> f64 {
        1.0
    }
}

impl RSubclass for Circle {
    type Parent = Shape;
}

#[derive(ExternalPtr)]
pub struct Square;

#[miniextendr(env)]
impl Square {
    pub fn side(&self) -> f64 {
        1.0
    }
}

impl RSubclass for Square {
    type Parent = Shape;
}

#[derive(ExternalPtr)]
pub struct Orphan;

#[miniextendr(s7(parent_args = "label = 'child'"))]
impl Orphan {
    pub fn new() -> Self {
        Orphan
    }
}

fn main() {}
