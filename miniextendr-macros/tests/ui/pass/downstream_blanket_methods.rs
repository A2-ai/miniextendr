//! A downstream extension trait is in scope at every proc-macro expansion.
#![allow(dead_code)]

trait DownstreamMethods {
    fn clone(&self) {}
    fn len(&self) {}
    // A shared receiver can win even over Vec's inherent mutable method.
    fn push(&self, _: ()) {}
    fn push_named(&self) {}
    fn push_static(&self) {}
    fn resize_with(&self, _: usize, _: ()) {}
    fn slot(self, _: usize) where Self: Sized {}
    fn to_string(&self) {}
    fn as_ref(&self) {}
    fn as_ptr(&self) {}
    fn elt(&self, _: usize) {}
    fn is_data_frame(&self) {}
    fn type_of(&self) {}
    fn join(&self, _: &str) {}
    fn unzip(self) where Self: Sized {}
    fn iter(&self) {}
    fn iter_mut(&self) {}
    fn starts_with(&self, _: &str) {}
    fn field(&self, _: &str, _: &dyn ::core::fmt::Debug) {}
    fn finish(&self) {}
    fn take_for_consuming(&self) {}
    fn restore_after_consuming(&self) {}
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
    fn next_back(&mut self) {}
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

// A method on the owner wins over a method found by dereferencing to List.
trait LocalListMethods {
    fn as_sexp(&self) {}
}
impl LocalListMethods for miniextendr_api::BuiltList {}

include!("common/every_macro.rs");
miniextendr_api::miniextendr_init!(blanket_methods);

fn main() {}
