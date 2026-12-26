//! A type of the user's own with the name of a miniextendr return marker:
//! returned through a type alias, or without a type argument, it converts as
//! any other type. In argument position the name is free.
use miniextendr_api::{IntoR, SEXP, SexpError, TryFromSexp, miniextendr};

pub struct Experimental<T>(pub T);

impl IntoR for Experimental<f64> {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.0.try_into_sexp()
    }
}

impl TryFromSexp for Experimental<f64> {
    type Error = SexpError;
    miniextendr_api::owned_sexp!();

    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        f64::try_from_sexp(sexp).map(Self)
    }
}

pub struct Defunct;

impl IntoR for Defunct {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(SEXP::nil())
    }
}

type Trial = Experimental<f64>;

#[miniextendr]
pub fn through_an_alias(x: Experimental<f64>) -> Trial {
    x
}

#[miniextendr]
pub fn without_an_argument() -> Defunct {
    Defunct
}

fn main() {}
