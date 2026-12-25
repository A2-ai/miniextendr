//! Tuple conversions: read an R list (VECSXP) positionally into `(A, B, ...)`.
//!
//! Inbound counterpart of the `IntoR` tuple family (`crate::into_r`, tuple to
//! unnamed list region) — same arities (1 through 12), same VECSXP shape.
//!
//! Semantics:
//! - The input must be a list (VECSXP) of exactly N elements; names are
//!   ignored (conversion is positional).
//! - Element `i` converts via `<Ti as TryFromSexp>::try_from_sexp`.
//! - All failing elements are collected into one batched diagnostic
//!   (1-based positions, matching R indexing) instead of bailing on the
//!   first failure.

use crate::from_r::prepared::{Elements, Prepared};
use crate::from_r::{SexpError, SexpLengthError, SexpTypeError, TryFromSexp};
use crate::{SEXP, SEXPTYPE, SexpExt};

fn check_list_shape(
    sexp: SEXP,
    expected_len: usize,
    len: impl FnOnce() -> usize,
) -> Result<(), SexpError> {
    let actual = sexp.type_of();
    if actual != SEXPTYPE::VECSXP {
        return Err(SexpTypeError {
            expected: SEXPTYPE::VECSXP,
            actual,
        }
        .into());
    }
    // A rejected ALTREP of another vector type must not run its Length callback.
    let len = len();
    if len != expected_len {
        return Err(SexpLengthError {
            expected: expected_len,
            actual: len,
        }
        .into());
    }
    Ok(())
}

/// Tuple rows keep their own R object/class, as `Vec<List>` does. Validators
/// therefore run per row; nullable rows skip the validator for NULL.
macro_rules! impl_tuple_vec_try_from_sexp {
    (($($T:ident),+), $row:ty, $nullable:literal) => {
        impl<$($T: TryFromSexp),+> TryFromSexp for Vec<$row>
        where
            $($T::Error: Into<SexpError>,)+
        {
            crate::from_r::forward_access!($row);
            type Error = SexpError;
            const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> =
                crate::from_r::NativeBorrow::in_list(<$row>::NATIVE_BORROW);

            fn __mx_has_na(&self) -> bool {
                self.iter().any(<$row>::__mx_has_na)
            }

            crate::from_r::list_element_conversions!($row, $nullable, "element");
        }
    };
}

/// Keep positional errors identical for ordinary reads, preparation, and
/// late failures from a converter that could not decide while preparing.
macro_rules! collect_tuple {
    ($($idx:tt => $read:expr),+) => {{
        let mut errors = crate::from_r::ElementErrors::default();
        let partial = (
            $(
                match $read {
                    Ok(v) => Some(v),
                    Err(e) => {
                        errors.push($idx, e.into());
                        None
                    }
                },
            )+
        );
        errors.into_result(partial, "element").map(|partial| {
            ($(partial.$idx.expect("a field without an error has a value"),)+)
        })
    }};
}

/// Implement `TryFromSexp` for tuples of various sizes (1-12).
/// Reads an unnamed R list (VECSXP) positionally; mirrors `impl_tuple_into_r!`.
macro_rules! impl_tuple_try_from_sexp {
    ($n:literal, $name:literal; $($T:ident $R:ident $idx:tt),+) => {
        impl<'call, $($T: super::references::BorrowedArgument<'call>),+>
            super::references::BorrowedArgument<'call> for ($($T,)+) {}

        impl<$($T: TryFromSexp),+> TryFromSexp for ($($T,)+)
        where
            $(<$T as TryFromSexp>::Error: Into<SexpError>,)+
        {
            crate::from_r::forward_access!($($T),+);
            type Error = SexpError;
            const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> =
                crate::from_r::NativeBorrow::tuple(&[$($T::NATIVE_BORROW,)+]);

            fn __mx_has_na(&self) -> bool {
                $(self.$idx.__mx_has_na())||+
            }

            unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
                check_list_shape(sexp, $n, || sexp.len())?;

                collect_tuple!($($idx => unsafe { <$T as TryFromSexp>::__mx_read(sexp.vector_elt($idx)) }),+)
            }

            unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
                check_list_shape(sexp, $n, || unsafe { sexp.len_unchecked() })?;
                collect_tuple!($($idx => unsafe {
                    <$T as TryFromSexp>::try_from_sexp_unchecked(sexp.vector_elt_unchecked($idx))
                }),+)
            }

            unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> Prepared<'call, Self>
            where Self: 'call {
                let sexp = root.get();
                if let Err(e) = check_list_shape(sexp, $n, || sexp.len()) {
                    return Prepared::Failed(e);
                }
                let mut elements = Elements::default();
                let fields = ($(elements.read::<$T>(root, sexp.vector_elt($idx)),)+);
                if !elements.undecided && ($(fields.$idx.is_err())||+) {
                    return crate::from_r::prepared::failures([$(fields.$idx.err(),)+], "element");
                }
                elements.build(move || collect_tuple!($($idx =>
                    fields.$idx.and_then(crate::from_r::prepared::Element::finish)
                ),+))
            }
        }

        impl<$($T: TryFromSexp),+> TryFromSexp for Option<($($T,)+)>
        where
            $($T::Error: Into<SexpError>,)+
        {
            crate::from_r::forward_access!(($($T,)+));
            type Error = SexpError;
            const NATIVE_BORROW: Option<crate::from_r::NativeBorrow> =
                <($($T,)+)>::NATIVE_BORROW;

            unsafe fn __mx_prepare<'call>(root: crate::Root<'call>) -> Prepared<'call, Self>
            where Self: 'call {
                crate::from_r::prepared::optional::<($($T,)+)>(root)
            }

            fn __mx_has_na(&self) -> bool {
                self.as_ref().is_some_and(<($($T,)+)>::__mx_has_na)
            }

            unsafe fn __mx_read(sexp: SEXP) -> Result<Self, Self::Error> {
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    Ok(None)
                } else {
                    unsafe { <($($T,)+)>::__mx_read(sexp) }.map(Some)
                }
            }

            unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
                if sexp.type_of() == SEXPTYPE::NILSXP {
                    Ok(None)
                } else {
                    unsafe { <($($T,)+)>::try_from_sexp_unchecked(sexp).map(Some) }
                }
            }
        }

        impl_tuple_vec_try_from_sexp!(($($T),+), ($($T,)+), false);
        impl_tuple_vec_try_from_sexp!(($($T),+), Option<($($T,)+)>, true);
    };
}

crate::tuple_macros::for_each_tuple!(impl_tuple_try_from_sexp);
