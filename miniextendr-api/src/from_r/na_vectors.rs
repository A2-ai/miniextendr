//! NA-aware vector conversions (`Vec<Option<T>>`, `Box<[Option<T>]>`).
//!
//! **The `SEXPTYPE` literals here are the source of truth (#882).** The macro
//! that generates the native-type impls is passed the tag as `$sexptype` from the
//! caller (where the concrete element type *is* known); the hand-written logical
//! impls use `LGLSXP` because `bool`/`Rboolean` are not `RNativeType` (R logicals
//! are `i32`), and the string/raw impls use `STRSXP`/`RAWSXP` literals because
//! those element types have no `RNativeType` collapse — leave them.
//!
//! Maps R's NA values to `None` and non-NA values to `Some(v)`.
//! Covers native types (i32, f64, u8), logical (bool, Rboolean, RLogical),
//! string (`Option<String>`), complex (`Option<Rcomplex>`), and coerced
//! numeric types (`Option<i64>`, `Option<u64>`, etc.).
//!
//! # Tradeoff
//!
//! Use the NA-rejecting sibling impls (`Vec<T>`, `Box<[T]>`) when R guarantees
//! no NA — they're cheaper (no per-element `Option` discriminant) and reject
//! NA at conversion time. Failure mode of binding plain `Vec<i32>` when the
//! R caller can pass `NA_integer_`: a single `NA` element silently round-trips
//! as `i32::MIN`, the R NA sentinel, which is a footgun for arithmetic
//! downstream.
//!
//! Outbound counterpart: `Vec<Option<T>>` impls in [`crate::into_r`].

use crate::coerce::TryCoerce;
use crate::from_r::{
    SexpError, SexpNaError, SexpTypeError, TryFromSexp, coerce_value, from_numeric_vec_with,
    map_strsxp_with, r_slice, try_charsxp_to_str,
};
use crate::{IsNA, RLogical, Rboolean, SEXP, SEXPTYPE, SexpExt};

/// Macro for NA-aware `R vector → Vec<Option<T>>` conversions.
macro_rules! impl_vec_option_try_from_sexp {
    ($t:ty, $sexptype:ident, $dataptr:ident) => {
        impl TryFromSexp for Vec<Option<$t>> {
            const R_EXPECTATION: Option<&'static str> = <Vec<$t> as TryFromSexp>::R_EXPECTATION;
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                // Unlike RVector<Option<i32>>, the bare conversion never
                // widens its input domain, even for an ALTREP double.
                crate::from_r::native_slice_type::<$t>(sexp)?;
                if sexp.is_altrep() {
                    let _root = unsafe { crate::OwnedProtect::new(sexp) };
                    let len = unsafe { crate::unwind_protect::call_r_callback(|| sexp.len())? };
                    return crate::rvector::decode_blocks(sexp, 0..len, |v: $t| {
                        Ok((!v.is_na()).then_some(v))
                    });
                }

                let len = sexp.len();
                let ptr = unsafe { crate::sys::$dataptr(sexp) };
                let slice = unsafe { r_slice(ptr, len) };

                Ok(slice
                    .iter()
                    .map(|&v| if v.is_na() { None } else { Some(v) })
                    .collect())
            }
        }
    };
}

impl_vec_option_try_from_sexp!(f64, REALSXP, REAL);
impl_vec_option_try_from_sexp!(i32, INTSXP, INTEGER);

/// Convert R logical vector (LGLSXP) to `Vec<Option<bool>>` with NA support.
impl TryFromSexp for Vec<Option<bool>> {
    const R_EXPECTATION: Option<&'static str> = <Vec<bool> as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::LGLSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::LGLSXP,
                actual,
            }
            .into());
        }

        let slice: &[RLogical] = unsafe { sexp.as_slice() };

        Ok(slice.iter().map(|v| v.to_option_bool()).collect())
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::LGLSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::LGLSXP,
                actual,
            }
            .into());
        }

        let slice: &[RLogical] = unsafe { sexp.as_slice_unchecked() };

        Ok(slice.iter().map(|v| v.to_option_bool()).collect())
    }
}

/// Convert R logical vector (LGLSXP) to `Vec<Rboolean>` (errors on NA).
impl TryFromSexp for Vec<Rboolean> {
    const R_EXPECTATION: Option<&'static str> = Some("logical");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::LGLSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::LGLSXP,
                actual,
            }
            .into());
        }

        let slice: &[RLogical] = unsafe { sexp.as_slice() };

        slice
            .iter()
            .map(|v| match v.to_option_bool() {
                Some(false) => Ok(Rboolean::FALSE),
                Some(true) => Ok(Rboolean::TRUE),
                None => Err(SexpNaError {
                    sexp_type: SEXPTYPE::LGLSXP,
                }
                .into()),
            })
            .collect()
    }
}

/// Convert R logical vector (LGLSXP) to `Vec<Option<Rboolean>>` with NA support.
impl TryFromSexp for Vec<Option<Rboolean>> {
    const R_EXPECTATION: Option<&'static str> = <Vec<Rboolean> as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::LGLSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::LGLSXP,
                actual,
            }
            .into());
        }

        let slice: &[RLogical] = unsafe { sexp.as_slice() };

        Ok(slice
            .iter()
            .map(|v| match v.to_option_bool() {
                Some(false) => Some(Rboolean::FALSE),
                Some(true) => Some(Rboolean::TRUE),
                None => None,
            })
            .collect())
    }
}

/// Convert R logical vector (LGLSXP) to `Vec<Logical>` (ALTREP-compatible).
///
/// This converts R's logical vector to a vector of [`Logical`](crate::altrep_data::Logical) values,
/// which is the native representation used by ALTREP logical vectors.
/// Unlike `Vec<bool>`, this preserves NA values.
impl TryFromSexp for Vec<crate::altrep_data::Logical> {
    const R_EXPECTATION: Option<&'static str> = Some("logical");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::LGLSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::LGLSXP,
                actual,
            }
            .into());
        }

        let slice: &[RLogical] = unsafe { sexp.as_slice() };

        Ok(slice
            .iter()
            .map(|&v| crate::altrep_data::Logical::from(v))
            .collect())
    }
}

/// Convert R logical vector (LGLSXP) to `Vec<Option<RLogical>>` with NA support.
impl TryFromSexp for Vec<Option<RLogical>> {
    const R_EXPECTATION: Option<&'static str> = <Vec<RLogical> as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::LGLSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::LGLSXP,
                actual,
            }
            .into());
        }

        let slice: &[RLogical] = unsafe { sexp.as_slice() };

        Ok(slice
            .iter()
            .map(|v| if v.is_na() { None } else { Some(*v) })
            .collect())
    }
}

/// Convert R character vector (STRSXP) to `Vec<Option<String>>` with NA support.
///
/// `NA_character_` elements are converted to `None`.
impl TryFromSexp for Vec<Option<String>> {
    const R_EXPECTATION: Option<&'static str> = <Vec<String> as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        map_strsxp_with(sexp, |charsxp, _i| {
            if charsxp == SEXP::na_string() {
                Ok(None)
            } else {
                unsafe { try_charsxp_to_str(charsxp) }.map(|s| Some(s.to_owned()))
            }
        })
    }
}

/// Convert R raw vector (RAWSXP) to `Vec<Option<u8>>`.
impl TryFromSexp for Vec<Option<u8>> {
    const R_EXPECTATION: Option<&'static str> = <Vec<u8> as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::RAWSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::RAWSXP,
                actual,
            }
            .into());
        }

        let slice: &[u8] = unsafe { sexp.as_slice() };

        Ok(slice.iter().map(|&v| Some(v)).collect())
    }
}

#[inline]
fn try_from_sexp_numeric_option_vec<T>(sexp: SEXP) -> Result<Vec<Option<T>>, SexpError>
where
    i32: TryCoerce<T>,
    f64: TryCoerce<T>,
    u8: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
    <u8 as TryCoerce<T>>::Error: std::fmt::Display,
{
    from_numeric_vec_with(
        sexp,
        |v: i32| {
            if v.is_na() {
                Ok(None)
            } else {
                coerce_value(v).map(Some)
            }
        },
        |v: f64| {
            if v.is_na() {
                Ok(None)
            } else {
                coerce_value(v).map(Some)
            }
        },
        // RAWSXP has no NA in R: every byte is a value.
        |v: u8| coerce_value(v).map(Some),
        |v: RLogical| {
            if v.is_na() {
                Ok(None)
            } else {
                coerce_value(v.to_i32()).map(Some)
            }
        },
    )
}

macro_rules! impl_vec_option_try_from_sexp_numeric {
    ($t:ty) => {
        impl TryFromSexp for Vec<Option<$t>> {
            const R_EXPECTATION: Option<&'static str> = <Vec<$t> as TryFromSexp>::R_EXPECTATION;
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                try_from_sexp_numeric_option_vec(sexp)
            }

            unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
                try_from_sexp_numeric_option_vec(sexp)
            }
        }
    };
}

impl_vec_option_try_from_sexp_numeric!(i8);
impl_vec_option_try_from_sexp_numeric!(i16);
impl_vec_option_try_from_sexp_numeric!(u16);
impl_vec_option_try_from_sexp_numeric!(u32);
impl_vec_option_try_from_sexp_numeric!(i64);
impl_vec_option_try_from_sexp_numeric!(u64);
impl_vec_option_try_from_sexp_numeric!(isize);
impl_vec_option_try_from_sexp_numeric!(usize);
impl_vec_option_try_from_sexp_numeric!(f32);
// endregion
