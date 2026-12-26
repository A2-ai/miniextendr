//! [`Nullable<T>`]: an optional value whose `None` is `NULL` in R.
//!
//! An `Option<T>` return converts through `Option<T>`'s own [`IntoR`]: `None`
//! is `NULL` for a vector, list or class, but `NA` for a scalar
//! (`Option<i32>` gives `NA_integer_`), because R stores a missing scalar as
//! `NA`. Where `None` means that there is no value at all, whatever `T` is,
//! return `Nullable<T>`: `Some(v)` converts as `v` does, and `None` is `NULL`.
//! The [`RIterator` adapter](trait@crate::RIterator) uses it for the end of
//! iteration, which an `NA` item would be indistinguishable from.
//!
//! ```ignore
//! use miniextendr_api::{miniextendr, Nullable};
//!
//! #[miniextendr]
//! pub fn first_even(xs: Vec<i32>) -> Nullable<i32> {
//!     Nullable(xs.into_iter().find(|x| x % 2 == 0))
//! }
//! // R: first_even(c(1L, 4L)) → 4L
//! //    first_even(c(1L, 3L)) → NULL  (an `Option<i32>` return gives NA_integer_)
//! ```
//!
//! It reads from R as `Option<T>` does ([`TryFromSexp`]): `NULL` and `NA`
//! are `None`. That makes it an `#[r_data]` field type of an
//! `#[derive(ExternalPtr)]` struct, whose getter reads `NULL` for `None` and
//! whose setter stores `None` for `NULL` (#2270); an `Option<T>` field reads
//! `NA` for a scalar `None`, unless it is marked `#[r_data(null_if_none)]`.
//! As a `#[miniextendr]` argument it behaves exactly as `Option<T>` (#2294):
//! the same R-side checks and conversion message (`'x' must be NULL or ...`),
//! and `coerce`, `no_na` and `match_arg` look through it. An optional
//! argument is usually spelled `Option<T>`.
//!
//! With the `serde` feature, `Nullable<T>` serializes and deserializes as
//! `Option<T>` does, so a serde struct can hold one.

use crate::SEXP;
use crate::from_r::prepared::{Arms, Prepared};
use crate::from_r::{NativeBorrow, TryFromSexp};
use crate::into_r::IntoR;

/// An optional value that R receives as `NULL` when `None`, whatever `T` is,
/// and that reads `NULL` or `NA` from R as `None`. See the
/// [module docs](self).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Nullable<T>(pub Option<T>);

impl<T> From<Option<T>> for Nullable<T> {
    #[inline]
    fn from(value: Option<T>) -> Self {
        Self(value)
    }
}

// region: IntoR

impl<T: IntoR> IntoR for Nullable<T> {
    type Error = T::Error;
    const OUTLIVES_CALL: bool = T::OUTLIVES_CALL;
    #[inline]
    fn __mx_return(self, min_bytes: usize) -> Result<SEXP, Self::Error> {
        match self.0 {
            Some(v) => v.__mx_return(min_bytes),
            None => Ok(SEXP::nil()),
        }
    }
    #[inline]
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        match self.0 {
            Some(v) => v.try_into_sexp(),
            None => Ok(SEXP::nil()),
        }
    }
    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        match self.0 {
            Some(v) => unsafe { v.try_into_sexp_unchecked() },
            None => Ok(SEXP::nil()),
        }
    }
    #[inline]
    fn into_sexp(self) -> SEXP {
        match self.0 {
            Some(v) => v.into_sexp(),
            None => SEXP::nil(),
        }
    }
    #[inline]
    unsafe fn into_sexp_unchecked(self) -> SEXP {
        match self.0 {
            Some(v) => unsafe { v.into_sexp_unchecked() },
            None => SEXP::nil(),
        }
    }
}
// endregion

// region: TryFromSexp

/// `Option<Self>: TryFromSexp`, with `Self` as the bound's self type.
///
/// Implemented for every `T` whose `Option<T>` converts from R; there is
/// nothing to implement by hand. It bounds the `TryFromSexp` impl of
/// [`Nullable<T>`]. With `Option<T>: TryFromSexp` as that bound, a `T` that
/// has no optional conversion failed with a recursion overflow (E0275)
/// instead of an error that names `T` (#2880).
pub trait NullableInner: Sized {
    /// `Option<Self>`, which [`Nullable<Self>`](Nullable) reads as.
    type Read: TryFromSexp + Into<Option<Self>>;
    /// The optional value as [`Read`](Self::Read).
    fn as_read(value: &Nullable<Self>) -> &Self::Read;
}

impl<I> NullableInner for I
where
    Option<I>: TryFromSexp,
{
    type Read = Option<I>;
    #[inline]
    fn as_read(value: &Nullable<Self>) -> &Self::Read {
        &value.0
    }
}

/// Reads as `Option<T>` does: `NULL` and `NA` are `None` (#2270).
impl<T> TryFromSexp for Nullable<T>
where
    T: NullableInner,
{
    crate::from_r::forward_access!(T::Read);
    const NATIVE_BORROW: Option<NativeBorrow> = <T::Read as TryFromSexp>::NATIVE_BORROW;
    const CHARACTER_ONLY: bool = <T::Read as TryFromSexp>::CHARACTER_ONLY;
    const R_EXPECTATION: Option<&'static str> = <T::Read as TryFromSexp>::R_EXPECTATION;

    type Error = <T::Read as TryFromSexp>::Error;

    #[inline]
    unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { <T::Read as TryFromSexp>::__mx_read(sexp) }.map(|v| Self(v.into()))
    }

    #[inline]
    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        unsafe { <T::Read as TryFromSexp>::try_from_sexp_unchecked(sexp) }.map(|v| Self(v.into()))
    }

    #[inline]
    unsafe fn __mx_try_from_rooted(root: crate::Root<'_>) -> Result<Self, Self::Error> {
        unsafe { <T::Read as TryFromSexp>::__mx_try_from_rooted(root) }.map(|v| Self(v.into()))
    }

    unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> Prepared<'call, Self>
    where
        Self: 'call,
    {
        unsafe { <T::Read as TryFromSexp>::__mx_prepare(root) }.map(|v| Self(v.into()), |e| e)
    }

    unsafe fn __mx_materialize(sexp: SEXP, arms: Arms) -> Result<Self, Self::Error> {
        unsafe { <T::Read as TryFromSexp>::__mx_materialize(sexp, arms) }.map(|v| Self(v.into()))
    }

    #[inline]
    fn __mx_has_na(&self) -> bool {
        T::as_read(self).__mx_has_na()
    }

    #[inline]
    fn __mx_input_has_na(&self, input: SEXP) -> bool {
        T::as_read(self).__mx_input_has_na(input)
    }
}
// endregion

/// Borrow through the same root and preserve the same alias metadata as an optional input.
impl<'a, T> crate::TryFromRoot<'a> for Nullable<T>
where
    Option<T>: crate::TryFromRoot<'a>,
{
    type Error = <Option<T> as crate::TryFromRoot<'a>>::Error;
    const NATIVE_BORROW: Option<NativeBorrow> =
        <Option<T> as crate::TryFromRoot<'a>>::NATIVE_BORROW;

    fn try_from_root(root: crate::Root<'a>) -> Result<Self, Self::Error> {
        <Option<T> as crate::TryFromRoot<'a>>::try_from_root(root).map(Self)
    }

    fn __mx_retain(
        root: crate::Root<'a>,
        elements: &mut crate::from_r::prepared::Elements<'a>,
    ) -> impl FnOnce() -> Result<Self, Self::Error> + 'a + use<'a, T>
    where
        Self: 'a,
    {
        let finish = <Option<T> as crate::TryFromRoot<'a>>::__mx_retain(root, elements);
        move || finish().map(Self)
    }
}

// region: serde

/// Serializes as `Option<T>` does.
#[cfg(feature = "serde")]
impl<T: ::serde::Serialize> ::serde::Serialize for Nullable<T> {
    #[inline]
    fn serialize<S: ::serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        self.0.serialize(serializer)
    }
}

/// Deserializes as `Option<T>` does.
#[cfg(feature = "serde")]
impl<'de, T: ::serde::Deserialize<'de>> ::serde::Deserialize<'de> for Nullable<T> {
    #[inline]
    fn deserialize<D: ::serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        Option::<T>::deserialize(deserializer).map(Self)
    }
}
// endregion
