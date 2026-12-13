//! Reference conversions (borrowed views into R vectors).
//!
//! Provides zero-copy access to R vector data through references.
//! Callers must keep the source SEXP rooted for the entire reference lifetime.
//!
//! Covers: `&T`, `&mut T`, `Option<&T>`, `Vec<&T>`, `Vec<&[T]>`, and
//! mutable variants for all `RNativeType` types.
//!
//! # Tradeoff
//!
//! Prefer borrowed `&[T]` over owned `Vec<T>` when you only need read access —
//! this is the fast path (no allocation, no copy). Reach for `&mut [T]` only
//! when you genuinely need to mutate R-owned data in place; the R caller will
//! observe those writes (ALTREP MAYBE_REFERENCED rules still apply). Failure
//! mode: taking `&mut [T]` from a shared SEXP that R has handed to multiple
//! callers writes through that aliased buffer.
//!
//! For NA-aware reads use [`crate::from_r::na_vectors`] (`Vec<Option<T>>`) —
//! borrowed slices cannot express NA without losing the sentinel encoding.
//! Outbound borrowed slices copy into R-owned storage through [`crate::IntoR`].
//! Mutable list inputs preflight all raw ranges before creating any references;
//! this does not establish the root lifetime or exclude borrows held elsewhere
//! by a direct caller (the remaining lifetime-boundary work is #1427).

use crate::from_r::borrow::BufferRange;
use crate::from_r::prepared::{Prepared, native_leaf};
use crate::from_r::{
    NativeBorrow, SexpError, SexpLengthError, SexpTypeError, TryFromSexp, map_vecsxp_batched,
    map_vecsxp_with, r_slice_mut,
};
use crate::{RLogical, RNativeType, SEXP, SEXPTYPE, SexpExt};

/// Argument whose reference leaves share the lifetime of the call.
/// This constrains the result of conversion. The alias preflight must
/// establish exclusivity before creating any mutable references.
pub trait BorrowedArgument<'call> {}

impl<'call, T: ?Sized> BorrowedArgument<'call> for &'call T {}
impl<'call, T: ?Sized> BorrowedArgument<'call> for &'call mut T {}
impl<'call, T: BorrowedArgument<'call>> BorrowedArgument<'call> for Option<T> {}
impl<'call, T: BorrowedArgument<'call>> BorrowedArgument<'call> for crate::Nullable<T> {}
impl<'call, T: BorrowedArgument<'call>> BorrowedArgument<'call> for crate::Missing<T> {}
impl<'call, T: BorrowedArgument<'call>> BorrowedArgument<'call> for Result<T, ()> {}
impl<'call, T: BorrowedArgument<'call>> BorrowedArgument<'call> for Vec<T> {}
impl<'call, T: BorrowedArgument<'call>> BorrowedArgument<'call> for Box<[T]> {}

/// Select by the converted type, after Rust has resolved any aliases.
/// A reference container takes the by-value impl and must fit the call
/// lifetime. Other conversions use the autoref fallback. Neither path
/// traverses the value or converts it again.
pub trait BindCall<'call, T>: Sized {
    #[inline]
    fn __mx_bind_call(self, _scope: &'call (), value: T) -> T {
        value
    }
}

use crate::trait_abi::signature::Argument;

impl<'call, T: BorrowedArgument<'call>> BindCall<'call, T> for Argument<T> {}
impl<'call, T> BindCall<'call, T> for &Argument<T> {}

/// An unborrowed native buffer. No Rust reference exists during list preflight.
#[derive(Clone, Copy)]
struct MutableRange<T> {
    data: *mut T,
    len: usize,
}

/// Validate every element and every raw buffer before creating any references.
/// Different ALTREP objects can expose identical or partially overlapping
/// storage, so comparing SEXP identities (or just starting pointers) is not
/// enough here. NULL is a missing element only for the optional forms.
fn map_mutable_list<T: RNativeType, U>(
    sexp: SEXP,
    scalar: bool,
    optional: bool,
    map: impl FnMut(Option<MutableRange<T>>) -> U,
) -> Result<Vec<U>, SexpError> {
    let mut ranges: Vec<MutableRange<T>> = Vec::new();
    let raw = map_vecsxp_batched(sexp, |element| {
        let actual = element.type_of();
        if optional && actual == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        if actual != T::SEXP_TYPE {
            return Err(SexpTypeError {
                expected: T::SEXP_TYPE,
                actual,
            }
            .into());
        }
        let len = element.len();
        if scalar && len != 1 {
            return Err(SexpLengthError {
                expected: 1,
                actual: len,
            }
            .into());
        }
        let range = MutableRange {
            data: unsafe { T::dataptr_mut(element) },
            len,
        };
        let bytes = BufferRange::new(range.data, range.len);
        let overlaps = ranges
            .iter()
            .any(|previous| bytes.overlaps(BufferRange::new(previous.data, previous.len)));
        ranges.push(range);
        if overlaps {
            Err(SexpError::InvalidValue(
                "list contains overlapping native buffers; cannot create multiple mutable references"
                    .to_string(),
            ))
        } else {
            Ok(Some(range))
        }
    })?;
    // Only Rust allocations remain; a failed preflight never constructs &mut.
    Ok(raw.into_iter().map(map).collect())
}

/// The checks of a native scalar reference conversion: `sexp` has `T`'s R
/// type and length one. `len` reads the length, only once the type matched
/// (a rejected ALTREP of another type must not run its Length callback).
/// Shared with its preparation, which defers the reference (#1504).
#[inline]
fn native_scalar<T: RNativeType>(sexp: SEXP, len: impl FnOnce() -> usize) -> Result<(), SexpError> {
    let actual = sexp.type_of();
    if actual != T::SEXP_TYPE {
        return Err(SexpTypeError {
            expected: T::SEXP_TYPE,
            actual,
        }
        .into());
    }
    let len = len();
    if len != 1 {
        return Err(SexpLengthError {
            expected: 1,
            actual: len,
        }
        .into());
    }
    Ok(())
}

/// The preparation of `Option<&T>` / `Option<&mut T>`: `NULL` is `None`,
/// anything else is a scalar reference.
fn optional_native_scalar<T: RNativeType, R: TryFromSexp<Error = SexpError>>(
    sexp: SEXP,
    none: impl FnOnce() -> R,
) -> Prepared<R> {
    if sexp.type_of() == SEXPTYPE::NILSXP {
        Prepared::Ready(none())
    } else {
        native_leaf(native_scalar::<T>(sexp, || sexp.len()))
    }
}

macro_rules! impl_ref_conversions_for {
    ($t:ty) => {
        impl<'a> TryFromSexp for &'a $t {
            const NATIVE_BORROW: Option<NativeBorrow> =
                Some(NativeBorrow::scalar(<$t as RNativeType>::SEXP_TYPE, false));

            type Error = SexpError;

            #[inline]
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                native_scalar::<$t>(sexp, || sexp.len())?;
                unsafe { sexp.as_slice::<$t>() }.first().ok_or_else(|| {
                    SexpLengthError {
                        expected: 1,
                        actual: 0,
                    }
                    .into()
                })
            }

            #[inline]
            unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
                native_scalar::<$t>(sexp, || unsafe { sexp.len_unchecked() })?;
                unsafe { sexp.as_slice_unchecked::<$t>() }
                    .first()
                    .ok_or_else(|| {
                        SexpLengthError {
                            expected: 1,
                            actual: 0,
                        }
                        .into()
                    })
            }

            fn __mx_prepare(sexp: SEXP) -> Prepared<Self> {
                native_leaf(native_scalar::<$t>(sexp, || sexp.len()))
            }
        }

        /// # Safety note (aliasing)
        ///
        /// This impl can produce aliased `&mut` references if the same R object
        /// is passed to multiple mutable parameters. The caller (generated wrapper)
        /// rejects overlapping native mutable/shared borrows before conversion.
        /// Direct conversion callers must enforce this borrowing contract themselves.
        impl<'a> TryFromSexp for &'a mut $t {
            const NATIVE_BORROW: Option<NativeBorrow> =
                Some(NativeBorrow::scalar(<$t as RNativeType>::SEXP_TYPE, true));

            type Error = SexpError;

            #[inline]
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                native_scalar::<$t>(sexp, || sexp.len())?;
                let ptr = unsafe { <$t as RNativeType>::dataptr_mut(sexp) };
                Ok(unsafe { &mut *ptr })
            }

            #[inline]
            unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
                native_scalar::<$t>(sexp, || unsafe { sexp.len_unchecked() })?;
                let ptr = unsafe { <$t as RNativeType>::dataptr_mut(sexp) };
                Ok(unsafe { &mut *ptr })
            }

            fn __mx_prepare(sexp: SEXP) -> Prepared<Self> {
                native_leaf(native_scalar::<$t>(sexp, || sexp.len()))
            }
        }

        impl<'a> TryFromSexp for Option<&'a $t> {
            const NATIVE_BORROW: Option<NativeBorrow> = <&'a $t as TryFromSexp>::NATIVE_BORROW;

            type Error = SexpError;

            #[inline]
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    return Ok(None);
                }
                let value: &'a $t = TryFromSexp::try_from_sexp(sexp)?;
                Ok(Some(value))
            }

            #[inline]
            unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    return Ok(None);
                }
                let value: &'a $t = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
                Ok(Some(value))
            }

            fn __mx_prepare(sexp: SEXP) -> Prepared<Self> {
                optional_native_scalar::<$t, Self>(sexp, || None)
            }
        }

        impl<'a> TryFromSexp for Option<&'a mut $t> {
            const NATIVE_BORROW: Option<NativeBorrow> = <&'a mut $t as TryFromSexp>::NATIVE_BORROW;

            type Error = SexpError;

            #[inline]
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    return Ok(None);
                }
                let value: &'a mut $t = TryFromSexp::try_from_sexp(sexp)?;
                Ok(Some(value))
            }

            #[inline]
            unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    return Ok(None);
                }
                let value: &'a mut $t = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
                Ok(Some(value))
            }

            fn __mx_prepare(sexp: SEXP) -> Prepared<Self> {
                optional_native_scalar::<$t, Self>(sexp, || None)
            }
        }

        // Option<&[T]> and Option<&mut [T]> impls removed - now use blanket impls

        impl<'a> TryFromSexp for Vec<&'a $t> {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<&'a $t as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                map_vecsxp_with(sexp, |_i, elem| TryFromSexp::try_from_sexp(elem))
            }
        }

        impl<'a> TryFromSexp for Vec<Option<&'a $t>> {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<Option<&'a $t> as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                map_vecsxp_with(sexp, |_i, elem| {
                    if elem.type_of() == SEXPTYPE::NILSXP {
                        Ok(None)
                    } else {
                        let value: &'a $t = TryFromSexp::try_from_sexp(elem)?;
                        Ok(Some(value))
                    }
                })
            }
        }

        impl<'a> TryFromSexp for Vec<&'a mut $t> {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<&'a mut $t as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                map_mutable_list::<$t, _>(sexp, true, false, |range| {
                    // Non-optional scalar ranges were checked above.
                    unsafe { &mut *range.unwrap().data }
                })
            }
        }

        impl<'a> TryFromSexp for Vec<Option<&'a mut $t>> {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<Option<&'a mut $t> as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                map_mutable_list::<$t, _>(sexp, true, true, |range| {
                    range.map(|range| unsafe { &mut *range.data })
                })
            }
        }

        impl<'a> TryFromSexp for Vec<&'a [$t]> {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<&'a [$t] as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                map_vecsxp_with(sexp, |_i, elem| {
                    TryFromSexp::try_from_sexp(elem).map_err(SexpError::from)
                })
            }
        }

        impl<'a> TryFromSexp for Vec<Option<&'a [$t]>> {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<Option<&'a [$t]> as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                map_vecsxp_with(sexp, |_i, elem| {
                    if elem.type_of() == SEXPTYPE::NILSXP {
                        Ok(None)
                    } else {
                        let slice: &'a [$t] =
                            TryFromSexp::try_from_sexp(elem).map_err(SexpError::from)?;
                        Ok(Some(slice))
                    }
                })
            }
        }

        impl<'a> TryFromSexp for Vec<&'a mut [$t]> {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<&'a mut [$t] as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                map_mutable_list::<$t, _>(sexp, false, false, |range| {
                    let range = range.unwrap();
                    unsafe { r_slice_mut(range.data, range.len) }
                })
            }
        }

        impl<'a> TryFromSexp for Vec<Option<&'a mut [$t]>> {
            const NATIVE_BORROW: Option<NativeBorrow> =
                NativeBorrow::in_list(<Option<&'a mut [$t]> as TryFromSexp>::NATIVE_BORROW);

            type Error = SexpError;

            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                map_mutable_list::<$t, _>(sexp, false, true, |range| {
                    range.map(|range| unsafe { r_slice_mut(range.data, range.len) })
                })
            }
        }
    };
}

impl_ref_conversions_for!(i32);
impl_ref_conversions_for!(f64);
impl_ref_conversions_for!(u8);
impl_ref_conversions_for!(RLogical);
impl_ref_conversions_for!(crate::Rcomplex);
// endregion
