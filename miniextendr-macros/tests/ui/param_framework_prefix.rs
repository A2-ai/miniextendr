//! Test: parameters named like the bindings of the generated Rust code are
//! rejected at the parameter, on functions, methods and trait declarations.
//!
//! The wrapper binds each converted argument under the parameter's own name,
//! next to its own `__mx_*` and `__miniextendr_*` bindings (#1677).

use miniextendr_macros::miniextendr;

// Every bad name of a signature is reported.
#[miniextendr]
pub fn free(__mx_roots: i32, x: i32, __miniextendr_value: i32) -> i32 {
    __mx_roots + x + __miniextendr_value
}

#[miniextendr]
pub fn named_dots(__mx_rest: ...) -> i32 {
    0
}

pub struct Gauge;

#[miniextendr]
impl Gauge {
    pub fn read(&self, __mx_taken: i32) -> i32 {
        __mx_taken
    }
}

// The View method binds `__mx_roots`. A skipped method has no View method.
#[miniextendr]
pub trait Level {
    fn level(&self, __mx_roots: i32) -> i32;
    #[miniextendr(skip)]
    fn helper(&self, __mx_roots: i32) -> i32;
}

fn main() {}
