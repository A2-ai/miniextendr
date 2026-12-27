//! Rust-only methods retain their Rust signatures in annotated traits and impls.

#![allow(async_fn_in_trait, dead_code)]

use miniextendr_api::{ExternalPtr, LazyDots, miniextendr};

#[derive(ExternalPtr)]
pub struct Store(i32);

#[miniextendr]
pub trait ReadStore {
    fn value(&self) -> i32;

    #[miniextendr(skip)]
    fn consume(self) -> i32;
    #[miniextendr(skip)]
    fn map<U>(&self, input: U) -> U { input }
    #[miniextendr(skip)]
    async fn future(&self) -> i32 { self.value() }
    #[miniextendr(skip)]
    fn local_dots(&self, dots: LazyDots);
}

#[miniextendr(env, noexport)]
impl ReadStore for Store {
    fn value(&self) -> i32 { self.0 }
    fn consume(self) -> i32 { self.0 }
    fn local_dots(&self, _dots: LazyDots) {}
}

#[miniextendr]
pub trait Generic<T> {
    fn exposed(&self) -> T;
    #[miniextendr(skip)]
    fn array<const N: usize>(&self, input: [T; N]) -> [T; N] { input }
}

#[miniextendr(env, noexport)]
impl Generic<i32> for Store {
    fn exposed(&self) -> i32 { self.0 }
}

#[miniextendr(env, noexport)]
impl Store {
    #[miniextendr(skip)]
    pub async fn rust_future<T>(self, value: T, _dots: LazyDots<'_>) -> T { value }
    #[miniextendr(skip)]
    pub fn unboxed(self: Box<Self>) -> i32 { self.0 }
}

pub struct Payload(f64);

// A vctrs class has no Rust object behind it, but a Rust-only method may
// still take or return one.
#[miniextendr(vctrs(kind = "vctr", base = "double"), class = "mx_payload", noexport)]
impl Payload {
    pub fn new(x: Vec<f64>) -> Vec<f64> { x }
    #[miniextendr(skip)]
    pub fn from_value(x: f64) -> Self { Payload(x) }
    #[miniextendr(skip)]
    pub fn value(&self) -> f64 { self.0 }
}

fn main() {
    assert_eq!(Store(7).map("ok"), "ok");
    assert_eq!(Store(7).array([3, 5]), [3, 5]);
    assert_eq!(Store(7).consume(), 7);
    assert_eq!(Box::new(Store(7)).unboxed(), 7);
    assert_eq!(Payload::from_value(2.0).value(), 2.0);
}
