//! Test: a parameter whose R argument is an R reserved word is rejected.
//!
//! The R argument drops the leading underscores, so `_if` becomes `if`, and
//! `function(if)` does not parse: the whole wrappers file would fail to load.

use miniextendr_macros::miniextendr;

#[miniextendr]
pub fn pick(_if: bool) -> bool {
    true
}

/// `repeat` is a legal Rust name and an R keyword.
#[miniextendr]
pub fn pad(repeat: i32) -> i32 {
    repeat
}

pub struct Pager;

#[miniextendr(r6)]
impl Pager {
    pub fn new() -> Self {
        Pager
    }

    pub fn turn(&self, next: bool) -> bool {
        next
    }
}

fn main() {}
