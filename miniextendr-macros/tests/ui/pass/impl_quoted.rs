//! Capture unforced arguments in a class and an implemented trait (#1839).

use miniextendr_api::{ExternalPtr, Quoted, miniextendr};

#[derive(ExternalPtr)]
pub struct Table {
    rows: i32,
}

#[miniextendr(env)]
impl Table {
    fn new(rows: i32) -> Self {
        Self { rows }
    }

    fn filter(&self, cond: Quoted) -> i32 {
        let _ = cond;
        self.rows
    }
}

#[miniextendr]
pub trait Select {
    fn select(&self, cond: miniextendr_api::Missing<Quoted>, cols: miniextendr_api::Quosure) -> i32;
}

#[miniextendr(env)]
impl Select for Table {
    fn select(&self, cond: miniextendr_api::Missing<Quoted>, cols: miniextendr_api::Quosure) -> i32 {
        let _ = (cond, cols);
        self.rows
    }
}

fn main() {}
