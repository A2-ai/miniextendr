//! Test: a `LazyDots` parameter on a `#[miniextendr]` trait method.
//!
//! Trait-method arguments cross the vtable as values: `&Dots` as its list
//! (#2134), but `LazyDots` is the wrapper's frame (#1892).

use miniextendr_api::{LazyDots, miniextendr};

#[miniextendr]
pub trait Reporter {
    fn report(&self, rest: LazyDots) -> i32;
}

fn main() {}
