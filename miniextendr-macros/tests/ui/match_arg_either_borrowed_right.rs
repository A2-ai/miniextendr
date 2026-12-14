//! A rejected borrowed right arm should give just the choice diagnostic,
//! whether a type alias hides it or a nested `Either` contains it.
use miniextendr_api::either_impl::Either;
use miniextendr_api::{MatchArg, miniextendr};

#[derive(Copy, Clone, Debug, MatchArg)]
pub enum Route {
    Oral,
    Bolus,
}

type Text = &'static str;

#[miniextendr]
pub fn aliased(#[miniextendr(match_arg)] route: Either<Route, Text>) -> bool {
    route.is_left()
}

#[miniextendr]
pub fn nested(#[miniextendr(match_arg)] route: Either<Route, Either<i32, &str>>) -> bool {
    route.is_left()
}

fn main() {}
