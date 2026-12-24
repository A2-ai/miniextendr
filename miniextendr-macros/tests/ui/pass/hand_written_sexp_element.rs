//! Compile-pass test (#2880): a hand-written `TryFromSexpElement` with
//! `Inner = SEXP` converts as an `Option<T>` and a `Nullable<T>` argument.

use miniextendr_api::from_r::SexpError;
use miniextendr_api::{Nullable, SEXP, SexpExt, TryFromSexp, TryFromSexpElement, miniextendr};

pub struct CustomArg(SEXP);

impl TryFromSexpElement for CustomArg {
    type Inner = SEXP;

    fn from_inner(inner: SEXP) -> Self {
        CustomArg(inner)
    }

    fn check_sexp(sexp: SEXP) -> Result<(), SexpError> {
        if sexp.is_character() {
            return Ok(());
        }
        Err(SexpError::InvalidValue("expected a character vector".into()))
    }
}

impl TryFromSexp for CustomArg {
    type Error = SexpError;
    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, SexpError> {
        Self::check_sexp(sexp)?;
        SEXP::try_from_sexp(sexp).map(Self::from_inner)
    }
}

#[miniextendr]
pub fn optional_custom(x: Option<CustomArg>) -> bool {
    x.is_some_and(|x| x.0.is_character())
}

#[miniextendr]
pub fn nullable_custom(x: Nullable<CustomArg>) -> bool {
    x.0.is_some_and(|x| x.0.is_character())
}

fn main() {}
