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
    #[miniextendr(env(ignore))]
    pub async fn rust_future<T>(self, value: T, _dots: LazyDots<'_>) -> T { value }
}

fn main() {
    assert_eq!(Store(7).map("ok"), "ok");
    assert_eq!(Store(7).array([3, 5]), [3, 5]);
    assert_eq!(Store(7).consume(), 7);
}
