//! Test: rejected forms of `range(...)` and `finite(...)` with a `message`, on
//! a parameter and on a method.

use miniextendr_macros::miniextendr;

#[miniextendr]
pub fn message_only(#[miniextendr(range(message = "m"))] x: f64) {}

#[miniextendr]
pub fn empty(#[miniextendr(range())] x: f64) {}

#[miniextendr]
pub fn empty_message(#[miniextendr(range(0.0.., message = ""))] x: f64) {}

#[miniextendr]
pub fn two_ranges(#[miniextendr(range(0.0..1.0, 2.0..3.0))] x: f64) {}

#[miniextendr]
pub fn unknown_range_key(#[miniextendr(range(x = 0.0..1.0))] x: f64) {}

#[miniextendr]
pub fn unknown_finite_key(#[miniextendr(finite(msg = "m"))] x: f64) {}

#[miniextendr]
pub fn two_messages(
    #[miniextendr(finite(message = "one"), finite(message = "two"))] x: f64,
) {
}

struct Holder;

#[miniextendr]
impl Holder {
    #[miniextendr(range(x(message = "m")))]
    fn check(&self, x: f64) -> i32 {
        0
    }
}

struct Other;

#[miniextendr]
impl Other {
    #[miniextendr(finite(y(msg = "m")))]
    fn check(&self, y: f64) -> i32 {
        0
    }
}

fn main() {}
