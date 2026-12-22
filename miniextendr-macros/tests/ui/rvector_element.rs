//! A typed R vector needs a supported element reader. `i128` has none.

use miniextendr_api::{RObject, RVector, SexpError};
use miniextendr_macros::miniextendr;

#[miniextendr]
pub fn wide(x: RVector<i128>) -> bool {
    drop(x);
    true
}

pub fn wide_child(x: &RObject) -> Result<(), SexpError> {
    x.vector::<i128>()?;
    Ok(())
}

fn main() {}
