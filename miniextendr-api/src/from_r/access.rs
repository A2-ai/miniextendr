//! Evidence required to convert a bare SEXP.
//!
//! Only the library defines modes. A container carries its children's
//! modes so that an alias or a wrapper cannot erase a borrow.

mod sealed {
    pub trait Mode {}
}

/// The input contract of a [`TryFromSexp`](super::TryFromSexp) implementation.
pub trait Mode: sealed::Mode {}
impl<A: sealed::Mode> Mode for A {}

/// The result has no Rust references into the input. Raw handles such as
/// `SEXP` still have their ordinary R protection requirements.
pub enum Owned {}

/// The conversion requires rooted storage and a checked call scope.
pub struct Borrowed<'a>(core::marker::PhantomData<&'a ()>);

/// A string element needs its own root, even inside a checked call.
pub enum NeedsRoot {}

impl sealed::Mode for Owned {}
impl sealed::Mode for Borrowed<'_> {}
impl sealed::Mode for NeedsRoot {}

/// Each borrowed leaf must fit inside the generated call.
#[diagnostic::on_unimplemented(
    message = "the conversion contains a borrow with no call-scoped root",
    note = "use String or Cow<'_, str> in mixed containers, or use an explicit `&str` or TryFromRoot to retain an ALTREP string"
)]
pub trait CallReadable<'scope>: Mode {}
impl CallReadable<'_> for Owned {}
impl<'scope: 'borrow, 'borrow> CallReadable<'scope> for Borrowed<'borrow> {}

/// A safe caller may convert a bare SEXP only with this evidence.
#[diagnostic::on_unimplemented(
    message = "this conversion requires rooted R storage",
    note = "use TryFromRoot for borrowed input, or convert to an owned value"
)]
pub trait RawReadable: Mode {}
impl RawReadable for Owned {}

macro_rules! tuple_modes {
    ($n:literal, $name:literal; $($T:ident $R:ident $idx:tt),+) => {
        impl<$($T: Mode),+> sealed::Mode for ($($T,)+) {}
        impl<'scope, $($T: CallReadable<'scope>),+> CallReadable<'scope> for ($($T,)+) {}
        impl<$($T: RawReadable),+> RawReadable for ($($T,)+) {}
    };
}
crate::tuple_macros::for_each_tuple!(tuple_modes);

/// Declare an owned [`TryFromSexp`](crate::TryFromSexp) implementation.
/// Implement the safe `try_from_sexp` method alongside this declaration.
/// Generated wrappers use the same conversion inside their checked call.
#[macro_export]
macro_rules! owned_sexp {
    () => {
        type Access = $crate::from_r::access::Owned;

        #[inline]
        unsafe fn __mx_read(
            raw: $crate::SEXP,
        ) -> ::core::result::Result<Self, <Self as $crate::TryFromSexp>::Error> {
            <Self as $crate::TryFromSexp>::try_from_sexp(raw)
        }
    };
}

// Keep private. The trait's RawReadable bound is what makes forwarding safe.
macro_rules! scoped {
    ($mode:ty) => {
        type Access = $mode;

        #[inline]
        fn try_from_sexp(
            raw: $crate::SEXP,
        ) -> ::core::result::Result<Self, <Self as $crate::TryFromSexp>::Error> {
            // SAFETY: the trait requires RawReadable for every leaf.
            unsafe { <Self as $crate::TryFromSexp>::__mx_read(raw) }
        }
    };
}
pub(crate) use scoped;
