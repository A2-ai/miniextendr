//! Numeric scalars accept integer, double, raw and logical storage. Admission
//! is independent of slot conversion: the vector paths use these same decoders.
//! Unlike a native `i32` argument, a coerced integer accepts whole doubles,
//! but not fractional values. For large integers the source double may already
//! have lost precision outside ±2^53. See `crate::into_r::large_integers`.

use super::{
    SexpError, SexpNaError, SexpTypeError, TryFromSexp, coerced_option, native_scalar_elt,
    refuse_factor,
};
use crate::coerce::TryCoerce;
use crate::{IsNA, RLogical, SEXP, SEXPTYPE, SexpExt};

/// R's integer sentinel is not a number, even for a wider destination.
/// Do not apply this rule to a double holding the exact value -2147483648.
#[inline]
pub(crate) fn coerce_integer_value<T>(value: i32) -> Result<T, SexpError>
where
    i32: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
{
    if value.is_na() {
        return Err(SexpNaError {
            sexp_type: SEXPTYPE::INTSXP,
        }
        .into());
    }
    coerce_value(value)
}

#[inline]
pub(crate) fn coerce_value<R, T>(value: R) -> Result<T, SexpError>
where
    R: TryCoerce<T>,
    <R as TryCoerce<T>>::Error: std::fmt::Display,
{
    value
        .try_coerce()
        .map_err(|e| SexpError::InvalidValue(format!("{e}")))
}

/// [`coerce_value`] for a double, with R's NA kept apart from NaN.
///
/// An integer target refuses `NA_real_` as a NaN; R tells the two apart
/// (`is.nan(NA_real_)` is `FALSE`), so the refusal says `NA is not allowed`,
/// as it does for `NA_integer_` and a logical `NA`. A float target keeps
/// `NA_real_` (as a NaN), so nothing changes for it.
#[inline]
pub(crate) fn coerce_real_value<T>(value: f64) -> Result<T, SexpError>
where
    f64: TryCoerce<T>,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
{
    coerce_value(value).map_err(|e| {
        if value.is_na() {
            SexpNaError {
                sexp_type: SEXPTYPE::REALSXP,
            }
            .into()
        } else {
            e
        }
    })
}

#[inline]
pub(super) fn try_from_sexp_numeric_scalar<T>(sexp: SEXP) -> Result<T, SexpError>
where
    i32: TryCoerce<T>,
    f64: TryCoerce<T>,
    u8: TryCoerce<T>,
    <i32 as TryCoerce<T>>::Error: std::fmt::Display,
    <f64 as TryCoerce<T>>::Error: std::fmt::Display,
    <u8 as TryCoerce<T>>::Error: std::fmt::Display,
{
    // SAFETY: the match admits exactly the native storage read by each arm.
    // native_scalar_elt checks length and protects ALTREP callbacks.
    crate::with_r_thread(|| unsafe {
        match sexp.type_of() {
            SEXPTYPE::INTSXP => {
                refuse_factor(sexp)?;
                coerce_integer_value(native_scalar_elt::<i32>(sexp)?)
            }
            SEXPTYPE::REALSXP => coerce_real_value(native_scalar_elt::<f64>(sexp)?),
            SEXPTYPE::RAWSXP => coerce_value(native_scalar_elt::<u8>(sexp)?),
            SEXPTYPE::LGLSXP => {
                let value = native_scalar_elt::<RLogical>(sexp)?;
                if value.is_na() {
                    return Err(SexpNaError {
                        sexp_type: SEXPTYPE::LGLSXP,
                    }
                    .into());
                }
                coerce_value(value.to_i32())
            }
            actual => Err(SexpTypeError {
                expected: SEXPTYPE::REALSXP,
                actual,
            }
            .into()),
        }
    })
}

macro_rules! numeric_scalars {
    ($($t:ty),+) => {$(
        impl TryFromSexp for $t {
            type Error = SexpError;
            crate::owned_sexp!();

            #[inline]
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                try_from_sexp_numeric_scalar(sexp)
            }
        }

        impl TryFromSexp for Option<$t> {
            type Error = SexpError;
            crate::owned_sexp!();

            #[inline]
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                // Detect NA before converting to f32, where its payload is lost.
                if sexp.type_of() == SEXPTYPE::REALSXP {
                    return Option::<f64>::try_from_sexp(sexp)?.map(coerce_value).transpose();
                }
                coerced_option(sexp, try_from_sexp_numeric_scalar)
            }
        }
    )+};
}

numeric_scalars!(i8, i16, u16, u32, f32, i64, u64, usize, isize);
