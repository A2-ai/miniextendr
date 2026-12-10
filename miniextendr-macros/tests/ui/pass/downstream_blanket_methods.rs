//! A downstream extension trait is in scope at every proc-macro expansion.
#![allow(dead_code)]

trait DownstreamMethods {
    fn clone(&self) {}
    fn len(&self) {}
    fn push(&mut self, _: ()) {}
    fn to_string(&self) {}
    fn into(self) where Self: Sized {}
    fn into_iter(self) where Self: Sized {}
    fn collect(self) where Self: Sized {}
    fn into_sexp(self) where Self: Sized {}
    fn try_into_sexp(self) where Self: Sized {}
    fn into_sexp_unchecked(self) where Self: Sized {}
    fn try_into_sexp_unchecked(self) where Self: Sized {}
}
impl<T: ?Sized> DownstreamMethods for T {}

include!("common/every_macro.rs");
miniextendr_api::miniextendr_init!(blanket_methods);

fn main() {}
