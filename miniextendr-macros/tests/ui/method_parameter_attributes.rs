//! Incorrect or ambiguous method parameter attributes (#2130).
#![allow(dead_code)]
use miniextendr_api::prelude::*;

struct Probe;

#[miniextendr(env)]
impl Probe {
    #[miniextendr(match_arg(mode))]
    fn duplicate(&self, #[miniextendr(match_arg)] mode: Mode) {}
}

#[miniextendr(env)]
impl Probe {
    #[miniextendr(defaults(n = "1L"))]
    fn mixed(&self, #[miniextendr(no_na)] n: i32) {}
}

#[miniextendr(env)]
impl Probe {
    fn receiver(#[miniextendr(convert)] &self) {}
}

#[miniextendr(env)]
impl Probe {
    fn unknown(&self, #[miniextendr(no_na, typo)] x: i32) {}
}

#[miniextendr(env)]
impl Probe {
    fn conflict(&self, #[miniextendr(no_coerce)] x: Lax<i32>) {}
}

#[miniextendr(env)]
impl Probe {
    fn choices(&self, #[miniextendr(several_ok)] x: Vec<String>) {}
}

#[miniextendr]
trait NoWrapper {
    fn read(&self, #[miniextendr(no_na)] n: i32);
}

#[miniextendr]
trait Duplicate {
    #[miniextendr(convert(values))]
    fn read(&self, #[miniextendr(convert)] values: &[i32]);
}

#[miniextendr]
trait Methods {
    fn read(&self, n: i32);
}

#[miniextendr(env)]
impl Methods for Probe {
    #[miniextendr(strict(n))]
    fn read(&self, #[miniextendr(no_na)] actual: i32) {}
}

#[miniextendr(env)]
impl Methods for Probe {
    fn read(&self, #[miniextendr(formal = "other")] actual: i32) {}
}

#[miniextendr(env)]
impl Methods for Probe {
    fn read(&self, #[miniextendr(match_arg)] actual: i32) {}
}

fn main() {}
