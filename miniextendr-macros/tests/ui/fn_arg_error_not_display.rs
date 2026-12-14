//! Test: an argument type whose `TryFromSexp::Error` is neither
//! `RConditionData` nor `Display` is rejected.
//!
//! A failed conversion becomes an R condition built from the error: its
//! `RConditionData` class, message and data when it has the impl, its
//! `Display` text otherwise. With neither, the diagnostic should name the
//! two ways to provide a message and omit internal probe traits.

use miniextendr_api::{SEXP, TryFromSexp};
use miniextendr_macros::miniextendr;

pub struct Opaque;

pub struct OpaqueError;

impl TryFromSexp for Opaque {
    type Error = OpaqueError;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(_sexp: SEXP) -> Result<Self, Self::Error> {
        Err(OpaqueError)
    }
}

#[miniextendr]
fn takes_opaque(_x: Opaque) -> i32 {
    0
}

fn main() {}
