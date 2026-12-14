//! Custom owned values and mixed call-scoped references work together.
#![allow(dead_code)]
use miniextendr_api::{Missing, SEXP, TryFromSexp, miniextendr};
use miniextendr_api::either_impl::Either;
use miniextendr_api::from_r::SexpError;
use std::collections::BTreeMap;

// This owned value deliberately does not implement UnwindSafe.
pub struct Custom(std::rc::Rc<std::cell::Cell<i32>>);

impl TryFromSexp for Custom {
    type Error = SexpError;
    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(_: SEXP) -> Result<Self, Self::Error> { Ok(Custom(Default::default())) }
}

#[derive(TryFromSexp)]
pub struct Wrapped<T>(T);

type Mixed<'a> = (Custom, &'a mut i32);
type Rows<'a> = BTreeMap<String, Wrapped<Mixed<'a>>>;

#[miniextendr]
pub fn custom_sibling(input: Mixed<'_>, owned: Wrapped<Custom>) {
    fn keep<T: 'static>(_: T) {}
    *input.1 = input.0.0.get();
    keep(owned);
}

#[miniextendr]
pub fn selected(_input: Missing<Result<Either<Custom, Rows<'_>>, ()>>) {}

#[miniextendr]
pub fn choice(#[miniextendr(choices("a", "b"))] _input: Option<Either<String, Mixed<'_>>>) {}

#[miniextendr]
pub fn string(
    _input: (Custom, String),
    _cow: (Custom, std::borrow::Cow<'_, str>),
    _strings: Vec<Option<&str>>,
    _rooted: &str,
) {}

#[derive(TryFromSexp)]
pub struct Slot<'a>(&'a mut i32);

#[miniextendr]
pub fn forwarded(_input: Box<[Option<Slot<'_>>]>) {}

pub struct Manual<'a>(&'a mut i32);

impl<'a> TryFromSexp for Manual<'a> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<miniextendr_api::from_r::NativeBorrow> =
        <&mut i32>::NATIVE_BORROW;


    type Access = <&'a mut i32 as TryFromSexp>::Access;
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { Self::__mx_read(sexp) }
    }

    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { <&mut i32>::__mx_read(sexp) }.map(Self)
    }
}

impl<'a> miniextendr_api::Coerce<Manual<'a>> for &'a mut i32 {
    fn coerce(self) -> Manual<'a> {
        Manual(self)
    }
}

#[miniextendr]
pub fn manual(_input: (Custom, Manual<'_>)) {}

#[miniextendr]
pub fn named(_input: Option<miniextendr_api::NamedVec<&mut i32>>) {}

#[miniextendr]
pub fn coerced(_input: miniextendr_api::Coerced<Manual<'_>, &mut i32>) {}

#[derive(miniextendr_api::ExternalPtr)]
pub struct Sink;

#[miniextendr]
pub trait Consumer<T> {
    fn call(&self, other: &Self, input: T);
}

#[miniextendr(env)]
impl Consumer<Mixed<'_>> for Sink {
    fn call(&self, _other: &Self, _input: Mixed<'_>) {}
}

#[allow(non_camel_case_types)]
type u16<'a> = (String, &'a mut i32);

#[miniextendr]
pub fn numeric_alias(#[miniextendr(coerce)] _value: u16<'_>) {}

fn main() {}
