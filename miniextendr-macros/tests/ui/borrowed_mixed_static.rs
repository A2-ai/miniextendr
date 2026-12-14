//! A custom converter cannot hide its sibling's borrow in a generated wrapper.
#![allow(dead_code)]
use miniextendr_api::{Missing, SEXP, TryFromSexp, miniextendr};
use miniextendr_api::either_impl::Either;
use miniextendr_api::from_r::SexpError;
use std::collections::BTreeMap;

pub struct Custom;

impl TryFromSexp for Custom {
    type Error = SexpError;
    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(_: SEXP) -> Result<Self, Self::Error> { Ok(Custom) }
}

#[derive(TryFromSexp)]
pub struct Wrapped<T>(T);

type Mixed<'a> = (Custom, &'a mut i32);
type Rows<'a> = BTreeMap<String, Wrapped<Mixed<'a>>>;

#[miniextendr]
pub fn custom_sibling(_input: Mixed<'static>) {}

#[miniextendr]
pub fn selected(_input: Missing<Result<Either<Custom, Rows<'static>>, ()>>) {}

#[miniextendr]
pub fn choice(#[miniextendr(choices("a", "b"))] _input: Option<Either<String, Mixed<'static>>>) {}

#[miniextendr]
pub fn string(_input: (Custom, &str)) {}

type Words<'a> = Vec<&'a str>;

#[miniextendr]
pub fn strings(_input: Words<'_>) {}

#[derive(TryFromSexp)]
pub struct Fixed(&'static mut i32);

#[miniextendr]
pub fn forwarded(_input: Box<[Option<Fixed>]>) {}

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
pub fn manual(_input: (Custom, Manual<'static>)) {}

#[miniextendr]
pub fn named(_input: Option<miniextendr_api::NamedVec<&'static mut i32>>) {}

#[miniextendr]
pub fn coerced(_input: miniextendr_api::Coerced<Manual<'static>, &'static mut i32>) {}

#[derive(miniextendr_api::ExternalPtr)]
pub struct Sink;

#[miniextendr]
pub trait Consumer<T> {
    fn call(&self, other: &Self, input: T);
}

#[miniextendr(env)]
impl Consumer<Mixed<'static>> for Sink {
    fn call(&self, _other: &Self, _input: Mixed<'static>) {}
}

#[allow(non_camel_case_types)]
type u16 = (String, &'static mut i32);

#[miniextendr]
pub fn numeric_alias(#[miniextendr(coerce)] _value: u16) {}

fn main() {}
