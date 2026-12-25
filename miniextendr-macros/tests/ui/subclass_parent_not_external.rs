//! Test: `RSubclass` takes types that R holds by an external pointer, as the
//! object of a `#[miniextendr]` class, on both sides.

use miniextendr_api::{ExternalPtr, RSubclass, miniextendr};

pub struct Plain;

#[derive(ExternalPtr)]
pub struct Circle;

#[miniextendr(r6)]
impl Circle {
    pub fn new() -> Self {
        Circle
    }
}

impl RSubclass for Circle {
    type Parent = Plain;
}

impl RSubclass for Plain {
    type Parent = Circle;
}

fn main() {}
