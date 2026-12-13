//! An opaque `Result` error should name the supported ways to render it.

use miniextendr_macros::miniextendr;

pub struct OpaqueError;

#[miniextendr]
fn returns_opaque() -> Result<i32, OpaqueError> {
    Err(OpaqueError)
}

fn main() {}
