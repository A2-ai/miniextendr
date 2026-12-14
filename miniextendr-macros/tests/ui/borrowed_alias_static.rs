//! Type aliases cannot hide references that outlive the wrapper.
use miniextendr_api::miniextendr;

type Shared = &'static [i32];
type Mutable = Option<Vec<Vec<&'static mut i32>>>;
type Pair = (&'static mut i32, &'static i32);

#[miniextendr]
pub fn shared(_input: Shared) {}

#[miniextendr]
pub fn nested(_input: Mutable) {}

#[miniextendr]
pub fn boxed(_input: Box<[Option<&'static [i32]>]>) {}

#[miniextendr]
pub fn pair(_input: Pair) {}

fn main() {}
