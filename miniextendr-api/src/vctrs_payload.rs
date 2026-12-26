//! The R vector a vctrs class holds, read from its Rust type.
//!
//! `#[derive(Vctrs)]` and `#[miniextendr(vctrs)]` generate R code that names
//! the class's base vector: `double()` for a class of doubles, `integer()` for
//! one of integers. The Rust type says which it is, through [`VctrsPayload`],
//! so the attribute can leave it out:
//!
//! ```ignore
//! #[derive(Vctrs)]
//! #[vctrs(class = "count")]           // the field says `base = "integer"`
//! struct Count {
//!     #[vctrs(data)]
//!     values: Vec<i32>,
//! }
//!
//! #[miniextendr(vctrs)]               // `new` says `kind = "vctr", base = "integer"`
//! impl Tally {
//!     pub fn new(values: Vec<i32>) -> Vec<i32> {
//!         values
//!     }
//! }
//! ```
//!
//! Both forms generate the same R code. An attribute that contradicts the type
//! doesn't compile.
//!
//! This module needs no Cargo feature, like `#[miniextendr(vctrs)]` itself.

use std::borrow::Cow;
use std::collections::VecDeque;
use std::ffi::OsString;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::Arc;

use crate::newtype::IntoRNewtype;
use crate::{RLogical, Rboolean, Rcomplex, SEXPTYPE};

// region: VctrsBase

/// The base of a vctrs class: the R vector its objects are.
///
/// Each variant is one `base = "..."` of `#[derive(Vctrs)]`, given there with
/// its name in lower case; [`ListOf`](Self::ListOf) is `base = "list"`. On an
/// impl block, [`ListOf`](Self::ListOf) is `kind = "list_of"`,
/// [`Record`](Self::Record) is `kind = "rcrd"`, and the others are
/// `kind = "vctr"` with that `base`.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum VctrsBase {
    /// A logical vector.
    Logical,
    /// An integer vector.
    Integer,
    /// A double vector.
    Double,
    /// A complex vector.
    Complex,
    /// A character vector.
    Character,
    /// A raw vector.
    Raw,
    /// A list whose elements are all vectors of the given base, which is the
    /// `ptype` of the `list_of`.
    ListOf(&'static VctrsBase),
    /// A record: a named list of fields of equal length.
    Record,
}

impl VctrsBase {
    /// The R type of the vector: a list for a [`ListOf`](Self::ListOf) and a
    /// [`Record`](Self::Record).
    pub const fn sexptype(self) -> SEXPTYPE {
        match self {
            Self::Logical => SEXPTYPE::LGLSXP,
            Self::Integer => SEXPTYPE::INTSXP,
            Self::Double => SEXPTYPE::REALSXP,
            Self::Complex => SEXPTYPE::CPLXSXP,
            Self::Character => SEXPTYPE::STRSXP,
            Self::Raw => SEXPTYPE::RAWSXP,
            Self::ListOf(_) | Self::Record => SEXPTYPE::VECSXP,
        }
    }

    /// The R expression of a [`ListOf`](Self::ListOf)'s element prototype, such
    /// as `integer()`. `None` for the other bases and for a list of records,
    /// whose prototype has fields no base names.
    pub const fn ptype(self) -> Option<&'static str> {
        let Self::ListOf(element) = self else {
            return None;
        };
        match *element {
            Self::Logical => Some("logical()"),
            Self::Integer => Some("integer()"),
            Self::Double => Some("double()"),
            Self::Complex => Some("complex()"),
            Self::Character => Some("character()"),
            Self::Raw => Some("raw()"),
            Self::ListOf(_) => Some("list()"),
            Self::Record => None,
        }
    }
}
// endregion

// region: VctrsPayload and VctrsElement

/// A Rust type that always becomes the same kind of R vector, which a vctrs
/// class can hold.
///
/// It decides what the attribute leaves out: `base` and `ptype` of
/// `#[derive(Vctrs)]`, from the field, and `kind`, `base` and `ptype` of
/// `#[miniextendr(vctrs)]`, from what the constructor returns.
///
/// Implemented for `Vec<T>`, `VecDeque<T>`, `Box<[T]>`, `[T; N]`, `&[T]` and
/// `Cow<[T]>` of a [`VctrsElement`], for a `Result` or `Option` of a payload,
/// for a newtype of a payload with `#[derive(IntoR)]`, and, as a
/// [`Record`](VctrsBase::Record), for a struct of two or more named fields with
/// `#[derive(IntoList)]`. Implement it for a type of your own whose `IntoR`
/// always gives the same R type:
///
/// ```
/// use miniextendr_api::{VctrsBase, VctrsPayload};
///
/// /// Seconds, written to R as doubles.
/// struct Seconds(Vec<u32>);
///
/// impl VctrsPayload for Seconds {
///     const BASE: VctrsBase = VctrsBase::Double;
/// }
/// ```
///
/// A type whose R type depends on its values has no impl: `Vec<i64>` and
/// `Vec<usize>` give an integer vector when every value fits and a double
/// vector otherwise. Neither has one that carries an R class of its own (a
/// date, a factor) or that can be any R value (`SEXP`, `List`). Name the base
/// in the attribute for those.
#[diagnostic::on_unimplemented(
    message = "`{Self}` doesn't say which R vector the vctrs class holds",
    label = "the R type of this isn't fixed by its Rust type",
    note = "write it in the attribute: `base = \"double\"` in `#[vctrs(...)]`, `kind = \"vctr\", \
            base = \"double\"` in `#[miniextendr(vctrs(...))]`; a list_of also takes `ptype = \
            \"integer()\"`",
    note = "a struct field that is not part of the vector takes `#[vctrs(skip)]`",
    note = "for a type of your own, implement `VctrsPayload`, or `VctrsElement` for the element of \
            a vector"
)]
pub trait VctrsPayload {
    /// The R vector this type becomes.
    const BASE: VctrsBase;
}

/// An element type whose vectors always become the same kind of R vector.
///
/// `Vec<T>` of an element is a [`VctrsPayload`] with the element's
/// [`BASE`](Self::BASE). A `Vec<T>` is an element too: a vector of them is a
/// [`ListOf`](VctrsBase::ListOf), with `T`'s vector as the prototype.
///
/// Implemented for the numbers, strings and logicals with one R type, for an
/// `Option` of them, and for a newtype of an element with `#[derive(IntoR)]`.
#[diagnostic::on_unimplemented(
    message = "a vector of `{Self}` has no R type fixed by its Rust type",
    label = "the R type of a vector of this isn't fixed by its Rust type"
)]
pub trait VctrsElement {
    /// The R vector a vector of `Self` becomes.
    const BASE: VctrsBase;
}

macro_rules! elements {
    ($($base:ident: $($ty:ty),+;)+) => {$($(
        impl VctrsElement for $ty {
            const BASE: VctrsBase = VctrsBase::$base;
        }
        impl VctrsElement for Option<$ty> {
            const BASE: VctrsBase = VctrsBase::$base;
        }
    )+)+};
}
elements! {
    Logical: bool, RLogical, Rboolean;
    Integer: i32, i16, i8, u16;
    Double: f64, f32;
    Character: String, &str, Cow<'_, str>, Box<str>, Rc<str>, Arc<str>, PathBuf, OsString;
}
#[cfg(feature = "num-complex")]
elements! {
    Complex: num_complex::Complex<f64>;
}

// These have no `Option`: a raw vector has no missing value, and the missing
// complex number is a value of `Rcomplex`.
impl VctrsElement for u8 {
    const BASE: VctrsBase = VctrsBase::Raw;
}
impl VctrsElement for Rcomplex {
    const BASE: VctrsBase = VctrsBase::Complex;
}

macro_rules! vectors {
    ($([$($generics:tt)*] $ty:ty),+ $(,)?) => {$(
        impl<$($generics)*> VctrsPayload for $ty {
            const BASE: VctrsBase = T::BASE;
        }
        impl<$($generics)*> VctrsElement for $ty {
            const BASE: VctrsBase = VctrsBase::ListOf(&T::BASE);
        }
        // A missing element is a `NULL`, which a list_of may hold.
        impl<$($generics)*> VctrsElement for Option<$ty> {
            const BASE: VctrsBase = VctrsBase::ListOf(&T::BASE);
        }
    )+};
}
vectors! {
    [T: VctrsElement] Vec<T>,
    [T: VctrsElement] VecDeque<T>,
    [T: VctrsElement] Box<[T]>,
    [T: VctrsElement] &[T],
    [T: VctrsElement + Clone] Cow<'_, [T]>,
    [T: VctrsElement, const N: usize] [T; N],
}

impl<T: VctrsPayload, E> VctrsPayload for Result<T, E> {
    const BASE: VctrsBase = T::BASE;
}

impl<T: VctrsPayload> VctrsPayload for Option<T> {
    const BASE: VctrsBase = T::BASE;
}

impl<T: VctrsPayload + crate::list::IntoList> VctrsPayload for crate::convert::AsList<T> {
    const BASE: VctrsBase = T::BASE;
}

#[diagnostic::do_not_recommend]
impl<T: IntoRNewtype> VctrsPayload for T
where
    T::Inner: VctrsPayload,
{
    const BASE: VctrsBase = <T::Inner as VctrsPayload>::BASE;
}

#[diagnostic::do_not_recommend]
impl<T: IntoRNewtype> VctrsElement for T
where
    T::Inner: VctrsElement,
{
    const BASE: VctrsBase = <T::Inner as VctrsElement>::BASE;
}

#[diagnostic::do_not_recommend]
impl<T: IntoRNewtype> VctrsElement for Option<T>
where
    Option<T::Inner>: VctrsElement,
{
    const BASE: VctrsBase = <Option<T::Inner> as VctrsElement>::BASE;
}
// endregion

// region: What the macros read

/// Reads the base of a type that may have none:
/// `<PayloadOf<T>>::__MX_BASE` is the constant below when `T` is a
/// [`VctrsPayload`], else, with [`NoPayload`] in scope, that trait's `None`.
/// The macros check a written attribute with it, which a type without a base
/// needs.
#[doc(hidden)]
pub struct PayloadOf<T: ?Sized>(core::marker::PhantomData<T>);

impl<T: ?Sized + VctrsPayload> PayloadOf<T> {
    /// `T`'s [`VctrsPayload::BASE`].
    pub const __MX_BASE: Option<VctrsBase> = Some(T::BASE);
}

/// The answer of [`PayloadOf`] for a type that is no [`VctrsPayload`].
#[doc(hidden)]
pub trait NoPayload {
    /// Always `None`.
    const __MX_BASE: Option<VctrsBase> = None;
}

impl<T: ?Sized> NoPayload for PayloadOf<T> {}

/// Implemented by `#[miniextendr(vctrs)]` for the class's type, on the impl
/// block with the constructor. `Block` is a type private to that block.
///
/// Another impl block of the type, which has no constructor to read, takes the
/// base from here. Two blocks with a constructor each are refused when the
/// wrappers are written; until then `Block` keeps their impls apart.
#[doc(hidden)]
#[diagnostic::on_unimplemented(
    message = "the vctrs class `{Self}` has no constructor to read `base` from",
    label = "no `#[miniextendr(vctrs)]` impl block of this type has a constructor",
    note = "write `base`: `#[miniextendr(vctrs(kind = \"vctr\", base = \"double\"))]`, or add \
            `pub fn new(...)` returning the vector"
)]
pub trait ConstructorPayload<Block> {
    /// The base of what the constructor returns, if its type fixes one.
    const BASE: Option<VctrsBase>;
}

/// The base a vctrs impl block without a constructor takes from the block that
/// has one. The compiler names this function when the type has several.
#[doc(hidden)]
#[track_caller]
pub const fn one_constructor_or_write_base<T, Block>() -> VctrsBase
where
    T: ?Sized + ConstructorPayload<Block>,
{
    match T::BASE {
        Some(base) => base,
        None => panic!(
            "the type the constructor returns doesn't fix the R vector: write the same `kind` and \
             `base` here as on the constructor's impl block"
        ),
    }
}
// endregion

#[cfg(test)]
mod tests;
