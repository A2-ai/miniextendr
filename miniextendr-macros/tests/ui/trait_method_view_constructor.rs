//! Test: a trait method named like a constructor of the generated View is
//! rejected: `LevelView::from_sexp` and `LevelView::try_from_sexp` make a View
//! from an R object. A skipped method has no View method.

use miniextendr_macros::miniextendr;

#[miniextendr]
pub trait Level {
    fn from_sexp(&self) -> i32;
    fn try_from_sexp(&self) -> i32;
}

#[miniextendr]
pub trait Depth {
    #[miniextendr(skip)]
    fn from_sexp(&self) -> i32;
}

fn main() {}
