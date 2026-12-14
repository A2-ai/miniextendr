//! A lifetime parameter cannot extend a mutable borrow beyond the call.
use miniextendr_api::miniextendr;

#[miniextendr]
pub fn bounded<'a: 'static>(_values: &'a mut [i32]) {}

fn main() {}
