//! A wrapped borrow still ends at its root. Only generated trait Views
//! read a result back from a temporary, so their result must own its data.
use miniextendr_api::{Missing, RCow, StrVec, miniextendr};

#[miniextendr]
pub fn keep(_strings: Missing<Result<StrVec<'static>, ()>>) {}

#[miniextendr]
pub trait Strings {
    fn strings(&self) -> StrVec<'_>;
}

#[miniextendr]
pub trait Values {
    fn values(&self) -> RCow<'_, i32>;
}

#[miniextendr]
pub fn keep_either(_values: miniextendr_api::Either<String, RCow<'static, i32>>) {}

fn main() {}
