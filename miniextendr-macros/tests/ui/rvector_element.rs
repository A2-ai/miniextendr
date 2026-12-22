//! `RVector` reads R's own element types. A wider integer has none: read it as
//! `Option<i32>` or `f64`, or take a `Vec<i64>`.
use miniextendr_api::{RObject, RVector, SexpError};
use miniextendr_macros::miniextendr;

#[miniextendr]
pub fn wide(x: RVector<i64>) -> bool {
    drop(x);
    true
}

pub fn wide_child(x: &RObject) -> Result<(), SexpError> {
    x.vector::<i64>()?;
    Ok(())
}

fn main() {}
