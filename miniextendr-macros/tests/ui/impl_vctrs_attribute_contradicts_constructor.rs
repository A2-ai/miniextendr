//! Test: `kind`, `base` and `ptype` are checked against what the constructor
//! returns. Each contradiction is reported at its literal.

use miniextendr_macros::miniextendr;

type Counts = Vec<i32>;

struct Base;

#[miniextendr(vctrs(kind = "vctr", base = "double"))]
impl Base {
    pub fn new(values: Vec<i32>) -> Counts {
        values
    }
}

struct Typo;

#[miniextendr(vctrs(base = "interger"))]
impl Typo {
    pub fn new(values: Vec<i32>) -> Vec<i32> {
        values
    }
}

struct Lists;

#[miniextendr(vctrs(kind = "list_of"))]
impl Lists {
    pub fn new(values: Vec<f64>) -> Result<Vec<f64>, String> {
        Ok(values)
    }
}

struct Record;

#[miniextendr(vctrs(kind = "rcrd"))]
impl Record {
    pub fn new(values: Vec<f64>) -> Vec<f64> {
        values
    }
}

struct Prototype;

#[miniextendr(vctrs(ptype = "double(0)"))]
impl Prototype {
    pub fn new(values: Vec<i32>) -> Vec<Vec<i32>> {
        vec![values]
    }
}

struct Flat;

#[miniextendr(vctrs(ptype = "integer()"))]
impl Flat {
    pub fn new(values: Vec<i32>) -> Vec<i32> {
        values
    }
}

fn main() {}
