//! Borrow preflight must query the selected conversion, preserving custom paths.
#![allow(dead_code, private_interfaces, non_camel_case_types)]
use miniextendr_api::dots::Dots;
use miniextendr_api::{miniextendr, SEXP, TryFromSexp, TryFromSexpElement};

#[miniextendr]
pub fn named_lifetimes<'a>(x: &'a i32, y: &'a str) -> i32 { *x + i32::try_from(y.len()).unwrap() }

#[miniextendr]
pub fn ignored_args(x: &mut [i32], _ignored: (), dots: &Dots) -> i32 { let _ = (_ignored, dots); i32::try_from(x.len()).unwrap() }

#[miniextendr(match_arg)]
#[derive(Copy, Clone)]
pub enum Mode { Fast, Slow }

#[miniextendr]
pub fn special_conversions(x: &mut [i32],
    #[miniextendr(match_arg)] optional: Option<Mode>,
    #[miniextendr(match_arg, several_ok)] vec: Vec<Mode>,
    #[miniextendr(match_arg, several_ok)] boxed: Box<[Mode]>,
    #[miniextendr(match_arg, several_ok)] array: [Mode; 2],
    #[miniextendr(match_arg, several_ok)] slice: &[Mode],
) -> i32 { let _ = (optional, vec, boxed, array, slice); i32::try_from(x.len()).unwrap() }

struct RLogical;
impl TryFromSexp for &RLogical {
    type Error = std::convert::Infallible;
    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(_: SEXP) -> Result<Self, Self::Error> { Ok(&RLogical) }
}
#[miniextendr]
pub fn custom_reference(x: &RLogical, y: &mut [i32]) -> i32 { let _ = x; i32::try_from(y.len()).unwrap() }

struct User;
impl TryFromSexpElement for &User {
    type Inner = i32;
    fn from_inner(_: i32) -> Self { &User }
}
// Box<[&User]> converts via Vec<i32>; &User itself has no TryFromSexp impl.
// (A Vec<&User> parameter borrows a list of external objects, #2104.)
#[miniextendr]
pub fn custom_container(x: Box<[&User]>, y: &mut [i32]) -> i32 { i32::try_from(x.len() + y.len()).unwrap() }

type Integers = [i32];
#[miniextendr]
pub fn alias_container(x: Box<[&Integers]>, y: &mut [i32]) -> i32 { i32::try_from(x.len() + y.len()).unwrap() }

// Numeric coercion uses the primitive type's multi-source TryFromSexp impl.
#[miniextendr]
pub fn coerce_only(#[miniextendr(coerce)] x: u16, y: &mut [i32]) -> i32 { let _ = x; i32::try_from(y.len()).unwrap() }

#[derive(TryFromSexp)]
struct Borrowed<'a>(&'a mut i32);
#[miniextendr]
pub fn newtype_borrow(x: Box<[Option<Borrowed<'_>>]>, y: &i32) -> i32 { i32::try_from(x.len()).unwrap() + *y }
// The element blankets forward the inner container's borrow metadata.
const _: () = assert!(<Box<[Option<Borrowed<'_>>]> as TryFromSexp>::NATIVE_BORROW.is_some());
const _: () = assert!(<Option<Borrowed<'_>> as TryFromSexp>::NATIVE_BORROW.is_some());
fn main() {}
