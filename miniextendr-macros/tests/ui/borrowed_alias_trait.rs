//! An alias is resolved in the trait shim as well as the wrapper.
use miniextendr_api::{ExternalPtr, miniextendr};

type Alias = &'static mut [i32];

#[miniextendr]
pub trait Change {
    // A Self argument keeps this method off the erased View, which cannot
    // send a mutable slice back through IntoR. Both input shims still run.
    fn change(&self, _other: &Self, x: Alias);
}

#[derive(ExternalPtr)]
pub struct Changer;

#[miniextendr(env)]
impl Changer {
    pub fn new() -> Self {
        Changer
    }
}

#[miniextendr(env)]
impl Change for Changer {
    fn change(&self, _other: &Self, x: Alias) {
        x.fill(0);
    }
}

fn main() {}
