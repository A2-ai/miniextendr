//! Conversions whose borrowed result cannot outlive an R root.

use super::prepared::Elements;
use super::{
    NativeBorrow, SexpError, TryFromSexp, map_strsxp_with, map_vecsxp_batched, try_charsxp_to_cow,
    try_charsxp_to_str,
};
use crate::{RCow, RNativeType, Root, SEXP, SEXPTYPE, SexpExt, StrVec};
use std::borrow::Cow;

/// Convert an R value while retaining its root's lifetime in the result.
///
/// This conversion carries the root lifetime that raw [`TryFromSexp`]
/// cannot express.
/// Generated wrappers use the rooted `.Call` argument for `StrVec`, `RCow`,
/// and `Cow` inputs (including the character-vector Cow containers). Wrappers
/// and trait shims also use it for explicit shared native references and
/// optional shared references.
/// Nested shared-reference `Vec` inputs retain every list element in the root's
/// protection scope, even when an ALTREP accessor does not cache that element.
/// Reference aliases and custom reference converters select this path with
/// `#[miniextendr(coerce)]` on the parameter, or `#[miniextendr(coerce(param))]`
/// on an inherent or trait impl method. Other aliases can use this trait
/// explicitly in the function body.
///
/// A root proves liveness, not exclusive access: this trait does not provide
/// mutable references to R storage. Shared native borrows still participate
/// in a wrapper's alias checks against its other, mutable arguments.
///
/// ```compile_fail
/// use miniextendr_api::{Root, TryFromRoot};
/// use std::borrow::Cow;
/// fn escape<'a>(root: Root<'a>) -> Cow<'static, [i32]> {
///     Cow::try_from_root(root).unwrap()
/// }
/// ```
/// ```compile_fail
/// use miniextendr_api::{Root, TryFromRoot};
/// use std::borrow::Cow;
/// fn escape<'a>(root: Root<'a>) -> Vec<Option<Cow<'static, str>>> {
///     Vec::try_from_root(root).unwrap()
/// }
/// ```
/// ```compile_fail
/// use miniextendr_api::{Root, TryFromRoot};
/// fn escape<'a>(root: Root<'a>) -> &'static [i32] {
///     <&[i32]>::try_from_root(root).unwrap()
/// }
/// ```
/// ```compile_fail
/// use miniextendr_api::{Root, TryFromRoot};
/// fn escape<'a>(root: Root<'a>) -> Option<&'static str> {
///     <Option<&str>>::try_from_root(root).unwrap()
/// }
/// ```
/// ```compile_fail
/// use miniextendr_api::{Root, TryFromRoot};
/// use std::borrow::Cow;
/// fn escape<'a>(root: Root<'a>) -> Option<Cow<'static, str>> {
///     <Option<Cow<'_, str>>>::try_from_root(root).unwrap()
/// }
/// ```
/// ```compile_fail
/// use miniextendr_api::{Root, TryFromRoot};
/// fn escape<'a>(root: Root<'a>) -> Vec<Vec<&'static [i32]>> {
///     Vec::try_from_root(root).unwrap()
/// }
/// ```
pub trait TryFromRoot<'a>: Sized {
    /// The error reported when the R representation is not accepted.
    type Error;

    /// Native vector storage borrowed by this conversion, if any, as for
    /// [`TryFromSexp::NATIVE_BORROW`]: generated wrappers read it before
    /// converting to reject aliased mutable borrows. It defaults to none; a
    /// conversion that keeps a reference into R's storage forwards its leaf's.
    const NATIVE_BORROW: Option<NativeBorrow> = None;

    /// Convert without allowing an R-backed borrow to outlive `root`.
    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error>;

    /// Delay a shared native borrow until the alias check has inspected
    /// this exact root. A list retains its children, recursively.
    #[doc(hidden)]
    fn __mx_retain(
        root: Root<'a>,
        elements: &mut Elements<'a>,
    ) -> impl FnOnce() -> Result<Self, Self::Error> + 'a + use<'a, Self>
    where
        Self: 'a,
    {
        elements.retain(root, Self::NATIVE_BORROW);
        move || Self::try_from_root(root)
    }
}

/// A shared reference converts as its raw `'static` form does, with the same
/// checks, errors and alias metadata, and so does a custom `TryFromSexp` impl
/// for a reference to the user's own type. Only the lifetime changes: the
/// result borrows from the root, not from `'static`.
impl<'a, T: ?Sized + 'static> TryFromRoot<'a> for &'a T
where
    &'static T: TryFromSexp,
{
    type Error = <&'static T as TryFromSexp>::Error;
    const NATIVE_BORROW: Option<NativeBorrow> = <&'static T as TryFromSexp>::NATIVE_BORROW;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        // Narrow the raw reference to 'a. String converters also retain the
        // CHARSXP, which an ALTREP parent need not keep after Elt returns.
        unsafe { <&'static T as TryFromSexp>::__mx_try_from_rooted(root) }
    }
}

/// `NULL` (and, for strings, `NA_character_` or a plain `NA`, #2305) is
/// `None`, as in the raw conversion. A native element borrow
/// (`Option<&i32>`, ...) reads only `NULL` as `None`: it points at the
/// element, `NA` included.
impl<'a, T: ?Sized + 'static> TryFromRoot<'a> for Option<&'a T>
where
    Option<&'static T>: TryFromSexp,
{
    type Error = <Option<&'static T> as TryFromSexp>::Error;
    const NATIVE_BORROW: Option<NativeBorrow> = <Option<&'static T> as TryFromSexp>::NATIVE_BORROW;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        // The result is narrowed to the lifetime of this root.
        unsafe { <Option<&'static T> as TryFromSexp>::__mx_try_from_rooted(root) }
    }
}

// An owned scalar can share a converter with a borrowed Either arm. Delegate
// only types that own their result: a raw converter can also return references.
macro_rules! rooted_owned_scalars {
    ($($ty:ty),+ $(,)?) => {$(
        impl TryFromRoot<'_> for $ty {
            type Error = <Self as TryFromSexp>::Error;

            fn try_from_root(root: Root<'_>) -> Result<Self, Self::Error> {
                Self::try_from_sexp(root.get())
            }
        }
    )+};
}

rooted_owned_scalars!(
    bool,
    i8,
    u8,
    i16,
    u16,
    i32,
    u32,
    i64,
    u64,
    i128,
    u128,
    isize,
    usize,
    f32,
    f64,
    String,
    crate::RLogical,
    crate::Rcomplex,
);

/// The missing-argument sentinel skips the inner conversion. A supplied
/// value, including NULL, is read with the same root as the outer argument.
impl<'a, T: TryFromRoot<'a>> TryFromRoot<'a> for crate::Missing<T> {
    type Error = T::Error;
    const NATIVE_BORROW: Option<NativeBorrow> = T::NATIVE_BORROW;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        crate::missing::__mx_missing_or(root.get(), |_| T::try_from_root(root))
    }

    fn __mx_retain(
        root: Root<'a>,
        elements: &mut Elements<'a>,
    ) -> impl FnOnce() -> Result<Self, Self::Error> + 'a + use<'a, T>
    where
        Self: 'a,
    {
        let inner =
            (!crate::missing::is_missing_arg(root.get())).then(|| T::__mx_retain(root, elements));
        move || {
            inner.map_or(Ok(crate::Missing::Absent), |finish| {
                finish().map(crate::Missing::Present)
            })
        }
    }
}

/// A unit error represents NULL. Conversion failures on supplied values
/// still propagate as errors of the outer conversion.
impl<'a, T: TryFromRoot<'a>> TryFromRoot<'a> for Result<T, ()> {
    type Error = T::Error;
    const NATIVE_BORROW: Option<NativeBorrow> = T::NATIVE_BORROW;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        if root.get().type_of() == SEXPTYPE::NILSXP {
            Ok(Err(()))
        } else {
            T::try_from_root(root).map(Ok)
        }
    }

    fn __mx_retain(
        root: Root<'a>,
        elements: &mut Elements<'a>,
    ) -> impl FnOnce() -> Result<Self, Self::Error> + 'a + use<'a, T>
    where
        Self: 'a,
    {
        let inner = (!root.get().is_nil()).then(|| T::__mx_retain(root, elements));
        move || inner.map_or(Ok(Err(())), |finish| finish().map(Ok))
    }
}

impl<'a> TryFromRoot<'a> for StrVec<'a> {
    type Error = SexpError;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        StrVec::try_from_root(root)
    }
}

impl<'a, T: RNativeType> TryFromRoot<'a> for RCow<'a, T> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = RCow::<'a, T>::NATIVE_BORROW;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        RCow::try_from_root(root)
    }
}

impl<'a, T: RNativeType> TryFromRoot<'a> for Cow<'a, [T]> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = <&[T] as TryFromRoot<'a>>::NATIVE_BORROW;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        <&[T]>::try_from_root(root).map(Cow::Borrowed)
    }
}

impl<'a> TryFromRoot<'a> for Cow<'a, str> {
    type Error = SexpError;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        <&str>::try_from_root(root).map(Cow::Borrowed)
    }
}

/// `NULL`, `NA_character_` and a plain `NA` are `None`, as for `Option<&str>`.
impl<'a> TryFromRoot<'a> for Option<Cow<'a, str>> {
    type Error = SexpError;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        Option::<&str>::try_from_root(root).map(|value| value.map(Cow::Borrowed))
    }
}

/// An element type of a `Vec` that converts through [`TryFromRoot`]. The
/// element decides what the vector reads: character elements read a `STRSXP`,
/// the others read a list. One `Vec<E>` impl over this trait, rather than one
/// impl per element shape, keeps a nested `Vec<Vec<..>>` from sending type
/// inference into unbounded recursion when the element type is not yet known.
pub(crate) trait RootedVecElement<'a>: Sized {
    /// Native storage the vector borrows, for wrapper alias checks.
    const NATIVE_BORROW: Option<NativeBorrow>;

    /// Convert every element, retaining each one an ALTREP accessor returns.
    fn vec_from_root(root: Root<'a>) -> Result<Vec<Self>, SexpError>;

    /// Only list elements can borrow native storage. Character vectors
    /// convert normally, retaining their strings through the root.
    fn retain_vec(
        root: Root<'a>,
        _elements: &mut Elements<'a>,
    ) -> impl FnOnce() -> Result<Vec<Self>, SexpError> + 'a + use<'a, Self>
    where
        Self: 'a,
    {
        move || Self::vec_from_root(root)
    }
}

impl<'a, E: RootedVecElement<'a>> TryFromRoot<'a> for Vec<E> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = E::NATIVE_BORROW;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        E::vec_from_root(root)
    }

    fn __mx_retain(
        root: Root<'a>,
        elements: &mut Elements<'a>,
    ) -> impl FnOnce() -> Result<Self, Self::Error> + 'a + use<'a, E>
    where
        Self: 'a,
    {
        E::retain_vec(root, elements)
    }
}

/// `NULL` is `None`; anything else converts as the `Vec`.
impl<'a, E: RootedVecElement<'a>> TryFromRoot<'a> for Option<Vec<E>> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = E::NATIVE_BORROW;

    fn try_from_root(root: Root<'a>) -> Result<Self, Self::Error> {
        if root.get().type_of() == SEXPTYPE::NILSXP {
            Ok(None)
        } else {
            E::vec_from_root(root).map(Some)
        }
    }

    fn __mx_retain(
        root: Root<'a>,
        elements: &mut Elements<'a>,
    ) -> impl FnOnce() -> Result<Self, Self::Error> + 'a + use<'a, E>
    where
        Self: 'a,
    {
        let rows = (!root.get().is_nil()).then(|| E::retain_vec(root, elements));
        move || rows.map(|finish| finish()).transpose()
    }
}

/// Character elements keep the raw conversions' NA handling: `NA` reads as
/// `""` for the plain forms and as `None` for the optional ones. `$borrow`
/// reads one non-`NA` element and may refuse it (a string marked as bytes);
/// the walk reports every refused element in one error.
macro_rules! character_elements {
    ($life:lifetime; $($element:ty => |$value:ident| $borrow:expr, $na:expr, $blank:expr;)*) => {$(
        impl<$life> RootedVecElement<$life> for $element {
            const NATIVE_BORROW: Option<NativeBorrow> = None;

            fn vec_from_root(root: Root<$life>) -> Result<Vec<Self>, SexpError> {
                map_strsxp_with(root.get(), |value, _| {
                    if value == SEXP::na_string() {
                        Ok($na)
                    } else if value == SEXP::blank_string() {
                        Ok($blank)
                    } else {
                        // An ALTSTRING accessor need not retain this CHARSXP.
                        let $value = unsafe { root.protect_child(value) }.get();
                        $borrow
                    }
                })
            }
        }
    )*};
}

character_elements! {'a;
    &'a str => |value| unsafe { try_charsxp_to_str(value) }, "", "";
    Option<&'a str> => |value| unsafe { try_charsxp_to_str(value) }.map(Some), None, Some("");
    Cow<'a, str> => |value| unsafe { try_charsxp_to_cow(value) }, Cow::Borrowed(""), Cow::Borrowed("");
    Option<Cow<'a, str>> => |value| unsafe { try_charsxp_to_cow(value) }.map(Some), None, Some(Cow::Borrowed(""));
}

/// Each element gets its own root before conversion or the next Elt callback.
/// Merely rooting an ALTREP list does not retain transient Elt results.
fn rooted_list<'a, T: TryFromRoot<'a>>(root: Root<'a>) -> Result<Vec<T>, SexpError>
where
    T::Error: Into<SexpError>,
{
    map_vecsxp_batched(root.get(), |value| {
        T::try_from_root(unsafe { root.protect_child(value) }).map_err(Into::into)
    })
}

fn retain_list<'a, T: TryFromRoot<'a> + 'a>(
    root: Root<'a>,
    elements: &mut Elements<'a>,
) -> impl FnOnce() -> Result<Vec<T>, SexpError> + 'a + use<'a, T>
where
    T::Error: Into<SexpError>,
{
    let rows = super::map_vecsxp_with(root.get(), |_, child| {
        Ok(T::__mx_retain(
            unsafe { root.protect_child(child) },
            elements,
        ))
    });
    move || {
        let rows = rows?;
        let mut values = Vec::with_capacity(rows.len());
        let mut errors = super::ElementErrors::default();
        for (index, finish) in rows.into_iter().enumerate() {
            match finish() {
                Ok(value) => values.push(value),
                Err(error) => errors.push(index, error.into()),
            }
        }
        errors.into_result(values, "element")
    }
}

/// List elements: native references (for the native types that have a raw
/// reference conversion), and vectors of any element, nested to any depth.
macro_rules! list_elements {
    ($life:lifetime, $param:ident: $bound:path; $($element:ty),* $(,)?) => {$(
        impl<$life, $param: $bound> RootedVecElement<$life> for $element
        where
            $element: TryFromRoot<$life>,
            <$element as TryFromRoot<$life>>::Error: Into<SexpError>,
        {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<$element as TryFromRoot<$life>>::NATIVE_BORROW);

            fn vec_from_root(root: Root<$life>) -> Result<Vec<Self>, SexpError> {
                rooted_list(root)
            }

            fn retain_vec(root: Root<$life>, elements: &mut Elements<$life>) -> impl FnOnce() -> Result<Vec<Self>, SexpError> + $life + use<$life, $param>
            where Self: $life {
                retain_list(root, elements)
            }
        }
    )*};
}

list_elements!('a, T: RNativeType; &'a T, Option<&'a T>, &'a [T], Option<&'a [T]>);
list_elements!('a, E: RootedVecElement<'a>; Vec<E>, Option<Vec<E>>);
