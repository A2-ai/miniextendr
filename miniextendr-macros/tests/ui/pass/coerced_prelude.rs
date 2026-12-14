//! The prelude and root export the same Coerced, alongside the Coerce trait.
use miniextendr_api::from_r::access::RawReadable;
use miniextendr_api::prelude::*;

#[miniextendr]
pub fn explicit(x: Coerced<i32, bool>, xs: Vec<Coerced<i64, i32>>) -> i64 {
    let source: miniextendr_api::Coerced<i32, bool> = x;
    let first: i64 = source.into_inner().coerce();
    first + xs.into_iter().map(Coerced::into_inner).sum::<i64>()
}

fn main() {
    fn accepts<T: TryFromSexp<Access: RawReadable>>() {}
    accepts::<Coerced<i32, f64>>();
    accepts::<Vec<Coerced<i32, bool>>>();
    accepts::<Vec<Coerced<i32, miniextendr_api::Rboolean>>>();
    accepts::<Vec<Coerced<bool, miniextendr_api::RLogical>>>();
    accepts::<Option<Vec<Coerced<u16, i32>>>>();
}
