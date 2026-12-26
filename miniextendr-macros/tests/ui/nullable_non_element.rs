//! Test (#2880): `Nullable<T>` of a type that converts from R but does not
//! implement `TryFromSexpElement` fails with the E0277 that `Option<T>`
//! gives, not with E0275 (overflow). It has a file of its own because an
//! `Option<Local>` argument in the same crate hides the overflow.

use miniextendr_api::from_r::SexpError;
use miniextendr_api::{Nullable, SEXP, TryFromSexp, miniextendr};

pub struct Local;

impl TryFromSexp for Local {
    type Error = SexpError;
    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(_: SEXP) -> Result<Self, SexpError> {
        Ok(Local)
    }
}

#[miniextendr]
pub fn nullable_local(_x: Nullable<Local>) {}

fn main() {}
