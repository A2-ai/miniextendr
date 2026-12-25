//! A fixed representation cannot be redirected, even through Option or Result.
use miniextendr_api::miniextendr;

#[miniextendr(prefer = "list")]
fn no_payload() -> Option<()> {
    None
}

#[miniextendr(prefer = "dataframe")]
fn raw() -> Result<miniextendr_api::SEXP, &'static str> {
    Err("no data")
}

fn main() {}
