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
    fn map<F>(self, _: F) where Self: Sized {}
    fn filter<F>(self, _: F) where Self: Sized {}
    fn filter_map<F>(self, _: F) where Self: Sized {}
    fn enumerate(self) where Self: Sized {}
    fn flatten(self) where Self: Sized {}
    fn max(self) where Self: Sized {}
    fn next(&mut self) {}
    fn zip<I>(self, _: I) where Self: Sized {}
    fn chain<I>(self, _: I) where Self: Sized {}
    fn copied(self) where Self: Sized {}
    fn position<F>(&mut self, _: F) {}
    fn into_par_iter(self) where Self: Sized {}
    fn for_each<F>(self, _: F) where Self: Sized {}
    fn into_sexp(self) where Self: Sized {}
    fn try_into_sexp(self) where Self: Sized {}
    fn into_sexp_unchecked(self) where Self: Sized {}
    fn try_into_sexp_unchecked(self) where Self: Sized {}
}
impl<T: ?Sized> DownstreamMethods for T {}

include!("common/every_macro.rs");
miniextendr_api::miniextendr_init!(blanket_methods);

fn main() {}
