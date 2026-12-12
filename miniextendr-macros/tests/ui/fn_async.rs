//! Test: a raw C entry point must be synchronous even when Tokio is enabled.

use miniextendr_macros::miniextendr;

#[miniextendr]
async extern "C-unwind" fn raw() {}

fn main() {}
