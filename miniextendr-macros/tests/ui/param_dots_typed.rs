//! Test: a parameter named `dots_typed` next to `dots = typed_list!(...)` is
//! rejected. The macro binds the validated dots under that name at the top of
//! the body, which would hide the parameter.

use miniextendr_macros::miniextendr;

#[miniextendr(dots = typed_list!(alpha => numeric()))]
pub fn free(dots_typed: i32, _: ...) -> i32 {
    0
}

pub struct Gauge;

#[miniextendr]
impl Gauge {
    #[miniextendr(dots = typed_list!(alpha => numeric()))]
    pub fn read(&self, dots_typed: i32, _: ...) -> i32 {
        0
    }
}

fn main() {}
