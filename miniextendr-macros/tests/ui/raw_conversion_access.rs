//! A bare SEXP has no root for a reference, including through a wrapper.
use miniextendr_api::{SEXP, TryFromSexp};
use miniextendr_api::from_r::access::RawReadable;
use miniextendr_api::either_impl::Either;
use std::collections::BTreeMap;

#[derive(TryFromSexp)]
struct Wrapper<T>(T);

fn raw<T: TryFromSexp<Access: RawReadable>>() {}

fn needs_a_bound<T: TryFromSexp>(input: SEXP) {
    let _ = T::try_from_sexp(input);
}

fn main() {
    raw::<&[i32]>();
    raw::<&mut i32>();
    raw::<Vec<Option<&str>>>();
    raw::<Wrapper<&[f64]>>();
    raw::<Option<Wrapper<&mut i32>>>();
    raw::<Box<[(i32, &mut i32)]>>();
    raw::<BTreeMap<String, &i32>>();
    raw::<Either<String, &[f64]>>();
}

#[miniextendr_api::miniextendr]
pub trait OptionalReference {
    fn reference(&self, present: bool) -> Option<&'static i32>;
}
