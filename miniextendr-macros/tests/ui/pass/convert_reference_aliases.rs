#![allow(dead_code)]
use miniextendr_api::from_r::{NativeBorrow, SexpError};
use miniextendr_api::{ExternalPtr, NonNa, SEXP, TryFromSexp, miniextendr};
type Text = str;
type Values = [i32];

#[miniextendr]
pub fn text(#[miniextendr(coerce)] value: &Text) -> &Text { value }
#[miniextendr]
pub fn values(#[miniextendr(coerce)] value: Option<&Values>) -> i32 {
    value.map_or(0, |v| v.iter().sum())
}
#[miniextendr]
pub fn mutable<'a>(#[miniextendr(coerce)] value: &'a mut Values) { value.fill(0); }

/// A custom `&mut` view declares the native storage it borrows, as `coerce`
/// on a `&mut` parameter requires.
#[repr(transparent)]
pub struct Counts([i32]);
impl<'a> TryFromSexp for &'a mut Counts {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = <&mut [i32] as TryFromSexp>::NATIVE_BORROW;
    type Access = miniextendr_api::from_r::access::Borrowed<'a>;
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { Self::__mx_read(sexp) }
    }
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        let slice = unsafe { <&mut [i32]>::__mx_read(sexp)? };
        // SAFETY: transparent over [i32], keeping the slice's provenance.
        Ok(unsafe { &mut *(std::ptr::from_mut(slice) as *mut Counts) })
    }
}
#[miniextendr]
pub fn counts(#[miniextendr(coerce)] value: &mut Counts) { value.0.fill(0); }
// The marker peels first: `coerce` sees the reference it wraps.
#[miniextendr]
pub fn marked(#[miniextendr(coerce)] value: NonNa<&Text>) -> usize { value.into_inner().len() }
// A function-wide `coerce` leaves the external handle alone.
#[miniextendr(coerce)]
pub fn handle(host: &Host, n: i32) -> i32 { let _ = host; n }

#[derive(ExternalPtr)]
pub struct Host;
#[miniextendr(env)]
impl Host {
    pub fn new() -> Self { Self }
    #[miniextendr(coerce(value))]
    pub fn read(&self, value: &Text) -> String { value.to_owned() }
    #[miniextendr(coerce(value))]
    pub fn marked(&self, value: NonNa<&Text>) -> usize { value.into_inner().len() }
}

#[miniextendr]
pub trait Read {
    #[miniextendr(coerce(value))]
    fn total(&self, value: &Values) -> i32;
}
#[miniextendr(env)]
impl Read for Host {
    #[miniextendr(coerce(value))]
    fn total(&self, value: &Values) -> i32 { value.iter().sum() }
}
fn main() {}
