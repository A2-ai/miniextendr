//! A lifecycle marker next to something that names another stage.
use miniextendr_api::miniextendr;

#[miniextendr(lifecycle = "superseded")]
pub fn attribute() -> miniextendr_api::Experimental<i32> {
    miniextendr_api::Experimental(1)
}

#[miniextendr]
#[deprecated(since = "1.0.0")]
pub fn rust_deprecated() -> miniextendr_api::Superseded<i32> {
    miniextendr_api::Superseded(1)
}

#[miniextendr]
pub fn two_markers() -> miniextendr_api::Defunct<Result<miniextendr_api::Experimental<i32>, String>>
{
    unimplemented!()
}

fn main() {}
