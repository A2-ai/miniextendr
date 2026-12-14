//! Trait shims also confine a mutable argument to the call.
use miniextendr_api::{ExternalPtr, miniextendr};

#[miniextendr]
pub trait Change {
    // A Self argument keeps this method off the erased View, which cannot
    // send a mutable slice back through IntoR. Both input shims still run.
    fn change(&self, _other: &Self, x: &'static mut [i32]);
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
    fn change(&self, _other: &Self, x: &'static mut [i32]) {
        x.fill(0);
    }
}

fn main() {}
