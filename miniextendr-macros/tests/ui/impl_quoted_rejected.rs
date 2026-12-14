//! Methods reject options that would force unevaluated arguments (#1839).

use miniextendr_api::{ExternalPtr, Missing, Quosure, miniextendr};

#[derive(ExternalPtr)]
pub struct Table;

#[miniextendr(env)]
impl Table {
    #[miniextendr(defaults(cond = "TRUE"))]
    fn filter(&self, cond: miniextendr_api::Quoted) {
        let _ = cond;
    }
}

#[miniextendr]
pub trait Select {
    fn select(&self, cols: Missing<Quosure>);
}

#[miniextendr(env)]
impl Select for Table {
    #[miniextendr(no_na(cols))]
    fn select(&self, cols: Missing<Quosure>) {
        let _ = cols;
    }
}

#[miniextendr(s7)]
impl Table {
    #[miniextendr(s7(dispatch = "x, cond"))]
    fn subset(&self, cond: miniextendr_api::Quoted) {
        let _ = cond;
    }
}

#[miniextendr(env)]
impl Table {
    fn subset_optional(&self, cond: Option<miniextendr_api::Quoted>) {
        let _ = cond;
    }
}

fn main() {}
