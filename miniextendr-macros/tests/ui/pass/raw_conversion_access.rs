//! A safe downstream implementation needs no unsafe source.
#![forbid(unsafe_code)]
use miniextendr_api::{SEXP, TryFromRoot, TryFromSexp, Root};
use miniextendr_api::from_r::{SexpError, access::RawReadable};
use miniextendr_api::either_impl::Either;
use std::collections::BTreeMap;

struct Count(i32);
impl TryFromSexp for Count {
    miniextendr_api::owned_sexp!();
    type Error = SexpError;

    fn try_from_sexp(input: SEXP) -> Result<Self, Self::Error> {
        i32::try_from_sexp(input).map(Self)
    }
}

#[derive(TryFromSexp)]
struct Wrapper<T>(T);

fn raw<T: TryFromSexp<Access: RawReadable>>(input: SEXP) -> Result<T, T::Error> {
    T::try_from_sexp(input)
}

fn rooted(input: Root<'_>) -> Result<&[i32], SexpError> {
    <&[i32]>::try_from_root(input)
}

fn main() {
    let _ = |x| raw::<Count>(x).map(|count| count.0);
    let _ = raw::<Option<Wrapper<i32>>>;
    let _ = raw::<Box<[(String, Count)]>>;
    let _ = raw::<BTreeMap<String, Count>>;
    let _ = raw::<Either<String, Count>>;
    let _ = rooted;
}
