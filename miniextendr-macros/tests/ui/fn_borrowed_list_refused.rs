//! Test: a `Vec` of borrows takes external values for the call (#2104). An
//! element type that isn't `TypedExternal`, a `'static` borrow and a `Vec` of
//! optional or nested borrows are refused.

use miniextendr_api::{ExternalPtr, miniextendr};

pub struct Plain {
    value: i32,
}

#[derive(ExternalPtr)]
pub struct Counter {
    value: i32,
}

#[miniextendr]
pub fn read_plain(x: Vec<&Plain>) -> i32 {
    x.iter().map(|x| x.value).sum()
}

#[miniextendr]
pub fn keep(x: Vec<&'static Counter>) -> i32 {
    x.iter().map(|x| x.value).sum()
}

#[miniextendr]
pub fn optional_elements(x: Vec<Option<&Counter>>) -> i32 {
    x.iter().flatten().map(|x| x.value).sum()
}

#[miniextendr]
pub fn nested(x: Vec<Vec<&Counter>>) -> i32 {
    x.iter().flatten().map(|x| x.value).sum()
}

fn main() {}
