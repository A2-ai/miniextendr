//! Test: an S4 instance method whose R name already starts with `s4_` is
//! rejected. The default generic puts `s4_` in front of the R name, so it
//! would be `s4_s4_*`.

use miniextendr_macros::miniextendr;

pub struct Gauge;

#[miniextendr(s4)]
impl Gauge {
    pub fn new() -> Self {
        Gauge
    }

    pub fn s4_level(&self) -> i32 {
        0
    }
}

pub struct Renamed;

#[miniextendr(s4)]
impl Renamed {
    pub fn new() -> Self {
        Renamed
    }

    #[miniextendr(r_name = "s4_level")]
    pub fn level(&self) -> i32 {
        0
    }
}

fn main() {}
