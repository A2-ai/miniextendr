//! Test: without `kind` and `base`, the constructor has to return a type that
//! always becomes the same R vector.

use miniextendr_api::{List, miniextendr};

struct ByValue;

#[miniextendr(vctrs)]
impl ByValue {
    pub fn new(values: Vec<f64>) -> Vec<i64> {
        values.into_iter().map(|v| v as i64).collect()
    }
}

struct AnyList;

#[miniextendr(vctrs(kind = "list_of"))]
impl AnyList {
    pub fn new(values: List) -> List {
        values
    }
}

struct Opaque;

#[miniextendr(vctrs(abbr = "opq"))]
impl Opaque {
    pub fn new(values: Vec<f64>) -> impl miniextendr_api::IntoR {
        values
    }
}

fn main() {}
