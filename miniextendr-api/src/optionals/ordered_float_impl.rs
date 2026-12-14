//! Integration with the `ordered-float` crate.
//!
//! [`OrderedFloat`] and [`NotNan`] read and write R doubles as scalars,
//! vectors, optional scalars, and vectors of optional values. Both accept
//! positive and negative infinity.
//!
//! `OrderedFloat` accepts NaN and rounds R doubles to the requested precision.
//! `NotNan` rejects NaN, and `NotNan<f32>` requires an exact conversion.
//! `NA_real_` becomes `None` in optional values and is an error for a
//! required `NotNan`. An optional scalar also accepts `NULL` and plain `NA`.
//!
//! ```
//! use miniextendr_api::prelude::*;
//!
//! #[miniextendr]
//! pub fn smallest(x: Vec<Option<NotNan<f64>>>) -> Option<NotNan<f64>> {
//!     x.into_iter().flatten().min()
//! }
//!
//! let value = NotNan::new(1.25).unwrap();
//! assert_eq!(smallest(vec![None, Some(value)]), Some(value));
//! assert_eq!(smallest(vec![None]), None);
//! ```
//!
//! # Features
//!
//! Enable this module with the `ordered-float` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["ordered-float"] }
//! ```

pub use ordered_float::{NotNan, OrderedFloat};

use crate::coerce::{Coerce, CoerceError, TryCoerce};
use crate::from_r::{SexpError, SexpTypeError, TryFromSexp, coerce_real_value, collect_coerced};
use crate::into_r::into_r_infallible;
use crate::{IsNA, SEXP, SEXPTYPE, SexpExt};

// region: Coerce/TryCoerce impls for OrderedFloat

/// `f64` → `OrderedFloat<f64>`: infallible wrapping
impl Coerce<OrderedFloat<f64>> for f64 {
    #[inline(always)]
    fn coerce(self) -> OrderedFloat<f64> {
        OrderedFloat(self)
    }
}

/// `f32` → `OrderedFloat<f32>`: infallible wrapping
impl Coerce<OrderedFloat<f32>> for f32 {
    #[inline(always)]
    fn coerce(self) -> OrderedFloat<f32> {
        OrderedFloat(self)
    }
}

/// `f64` → `OrderedFloat<f32>`: narrowing, may lose precision
impl TryCoerce<OrderedFloat<f32>> for f64 {
    type Error = CoerceError;

    #[inline]
    fn try_coerce(self) -> Result<OrderedFloat<f32>, CoerceError> {
        // Check if value fits in f32 range
        if self.is_nan() {
            return Ok(OrderedFloat(f32::NAN));
        }
        if self.is_infinite() {
            return Ok(OrderedFloat(if self > 0.0 {
                f32::INFINITY
            } else {
                f32::NEG_INFINITY
            }));
        }
        // Check for overflow beyond f32 range
        if self.abs() > f64::from(f32::MAX) {
            return Err(CoerceError::Overflow);
        }
        // Deliberate narrowing; the round-trip check below rejects any value
        // that loses precision in the f64 → f32 conversion.
        #[allow(clippy::cast_possible_truncation)]
        let f32_val = self as f32;
        // Check for precision loss by round-tripping
        if (f64::from(f32_val) - self).abs() > f64::EPSILON * self.abs().max(1.0) {
            return Err(CoerceError::PrecisionLoss);
        }
        Ok(OrderedFloat(f32_val))
    }
}

/// `i32` → `OrderedFloat<f64>`: widening
impl Coerce<OrderedFloat<f64>> for i32 {
    #[inline(always)]
    fn coerce(self) -> OrderedFloat<f64> {
        OrderedFloat(f64::from(self))
    }
}

/// `i32` → `OrderedFloat<f32>`: may lose precision for large integers
impl TryCoerce<OrderedFloat<f32>> for i32 {
    type Error = CoerceError;

    // Both casts are deliberate round-trip precision probes: `self as f32`
    // may lose precision for large i32, and `f32_val as i32` reverses it; if
    // the round trip disagrees we return `PrecisionLoss`.
    #[inline]
    #[allow(clippy::cast_possible_truncation)]
    fn try_coerce(self) -> Result<OrderedFloat<f32>, CoerceError> {
        let f32_val = self as f32;
        // Check for precision loss by round-tripping
        if f32_val as i32 != self {
            return Err(CoerceError::PrecisionLoss);
        }
        Ok(OrderedFloat(f32_val))
    }
}

/// `OrderedFloat<f64>` → `f64`: unwrapping
impl Coerce<f64> for OrderedFloat<f64> {
    #[inline(always)]
    fn coerce(self) -> f64 {
        self.0
    }
}

/// `OrderedFloat<f32>` → `f64`: widening unwrap
impl Coerce<f64> for OrderedFloat<f32> {
    #[inline(always)]
    fn coerce(self) -> f64 {
        f64::from(self.0)
    }
}

fn parse_f64(sexp: SEXP) -> Result<f64, SexpError> {
    let value: f64 = TryFromSexp::try_from_sexp(sexp)?;
    Ok(value)
}

fn parse_f32(sexp: SEXP) -> Result<f32, SexpError> {
    let value: f64 = TryFromSexp::try_from_sexp(sexp)?;
    // R stores doubles; narrowing to the requested f32 storage is intentional
    // and lossy by design (use `OrderedFloat<f64>` to preserve full precision).
    #[allow(clippy::cast_possible_truncation)]
    Ok(value as f32)
}

impl TryFromSexp for OrderedFloat<f64> {
    const R_EXPECTATION: Option<&'static str> = Some("a single double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        parse_f64(sexp).map(OrderedFloat)
    }
}

impl TryFromSexp for OrderedFloat<f32> {
    const R_EXPECTATION: Option<&'static str> = Some("a single double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        parse_f32(sexp).map(OrderedFloat)
    }
}

impl TryFromSexp for Option<OrderedFloat<f64>> {
    const R_EXPECTATION: Option<&'static str> = Some("NULL or a single double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let value: Option<f64> = TryFromSexp::try_from_sexp(sexp)?;
        Ok(value.map(OrderedFloat))
    }
}

impl TryFromSexp for Option<OrderedFloat<f32>> {
    const R_EXPECTATION: Option<&'static str> = Some("NULL or a single double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let value: Option<f64> = TryFromSexp::try_from_sexp(sexp)?;
        // Intentional, by-design narrowing into f32 storage (see `parse_f32`).
        #[allow(clippy::cast_possible_truncation)]
        Ok(value.map(|v| OrderedFloat(v as f32)))
    }
}

impl TryFromSexp for Vec<OrderedFloat<f64>> {
    const R_EXPECTATION: Option<&'static str> = Some("double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::REALSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::REALSXP,
                actual,
            }
            .into());
        }

        let slice: &[f64] = unsafe { sexp.as_slice::<f64>() };
        Ok(slice.iter().copied().map(OrderedFloat).collect())
    }
}

impl TryFromSexp for Vec<OrderedFloat<f32>> {
    const R_EXPECTATION: Option<&'static str> = Some("double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::REALSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::REALSXP,
                actual,
            }
            .into());
        }

        let slice: &[f64] = unsafe { sexp.as_slice::<f64>() };
        // Intentional, by-design narrowing into f32 storage (see `parse_f32`).
        #[allow(clippy::cast_possible_truncation)]
        let out = slice.iter().map(|v| OrderedFloat(*v as f32)).collect();
        Ok(out)
    }
}

impl TryFromSexp for Vec<Option<OrderedFloat<f64>>> {
    const R_EXPECTATION: Option<&'static str> = Some("double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let values: Vec<Option<f64>> = TryFromSexp::try_from_sexp(sexp)?;
        Ok(values.into_iter().map(|v| v.map(OrderedFloat)).collect())
    }
}

impl TryFromSexp for Vec<Option<OrderedFloat<f32>>> {
    const R_EXPECTATION: Option<&'static str> = Some("double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let values: Vec<Option<f64>> = TryFromSexp::try_from_sexp(sexp)?;
        // Intentional, by-design narrowing into f32 storage (see `parse_f32`).
        #[allow(clippy::cast_possible_truncation)]
        let out = values
            .into_iter()
            .map(|v| v.map(|val| OrderedFloat(val as f32)))
            .collect();
        Ok(out)
    }
}

into_r_infallible!(OrderedFloat<f64>, |this| this.0.into_sexp());
into_r_infallible!(OrderedFloat<f32>, |this| f64::from(this.0).into_sexp());
into_r_infallible!(Option<OrderedFloat<f64>>, |this| this
    .map(|v| v.0)
    .into_sexp());
into_r_infallible!(Option<OrderedFloat<f32>>, |this| this
    .map(|v| f64::from(v.0))
    .into_sexp());
into_r_infallible!(Vec<OrderedFloat<f64>>, |this| this
    .into_iter()
    .map(|v| v.0)
    .collect::<Vec<_>>()
    .into_sexp());
into_r_infallible!(Vec<OrderedFloat<f32>>, |this| this
    .into_iter()
    .map(|v| f64::from(v.0))
    .collect::<Vec<_>>()
    .into_sexp());
into_r_infallible!(Vec<Option<OrderedFloat<f64>>>, |this| this
    .into_iter()
    .map(|v| v.map(|val| val.0))
    .collect::<Vec<_>>()
    .into_sexp());
into_r_infallible!(Vec<Option<OrderedFloat<f32>>>, |this| this
    .into_iter()
    .map(|v| v.map(|val| f64::from(val.0)))
    .collect::<Vec<_>>()
    .into_sexp());
// endregion

// region: NotNan conversions

impl TryCoerce<NotNan<f64>> for f64 {
    type Error = CoerceError;

    fn try_coerce(self) -> Result<NotNan<f64>, CoerceError> {
        NotNan::new(self).map_err(|_| CoerceError::NaN)
    }
}

impl TryCoerce<NotNan<f32>> for f64 {
    type Error = CoerceError;

    fn try_coerce(self) -> Result<NotNan<f32>, CoerceError> {
        let value: NotNan<f64> = self.try_coerce()?;
        if self.is_finite() && self.abs() > f64::from(f32::MAX) {
            return Err(CoerceError::Overflow);
        }
        let narrowed = value.as_f32();
        // An exact round trip catches underflow to zero as well as rounding.
        if f64::from(narrowed.into_inner()) != self {
            return Err(CoerceError::PrecisionLoss);
        }
        Ok(narrowed)
    }
}

macro_rules! impl_not_nan {
    ($float:ty) => {
        impl Coerce<f64> for NotNan<$float> {
            fn coerce(self) -> f64 {
                self.into_inner().coerce()
            }
        }

        impl TryFromSexp for NotNan<$float> {
            const R_EXPECTATION: Option<&'static str> = Some("a single double");
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                coerce_real_value(f64::try_from_sexp(sexp)?)
            }
        }

        impl TryFromSexp for Option<NotNan<$float>> {
            const R_EXPECTATION: Option<&'static str> = Some("NULL or a single double");
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                Option::<f64>::try_from_sexp(sexp)?
                    .map(coerce_real_value)
                    .transpose()
            }
        }

        impl TryFromSexp for Vec<NotNan<$float>> {
            const R_EXPECTATION: Option<&'static str> = Some("double");
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                // SAFETY: the conversion copies this slice while the input is live.
                let values = unsafe { <&[f64]>::__mx_read(sexp)? };
                collect_coerced(values.len(), values.iter().copied().map(coerce_real_value))
            }
        }

        impl TryFromSexp for Vec<Option<NotNan<$float>>> {
            const R_EXPECTATION: Option<&'static str> = Some("double");
            type Error = SexpError;

            crate::owned_sexp!();
            fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
                // SAFETY: the conversion copies this slice while the input is live.
                let values = unsafe { <&[f64]>::__mx_read(sexp)? };
                collect_coerced(
                    values.len(),
                    values.iter().map(|&value| {
                        if value.is_na() {
                            Ok(None)
                        } else {
                            coerce_real_value(value).map(Some)
                        }
                    }),
                )
            }
        }

        into_r_infallible!(NotNan<$float>, |this| this.coerce().into_sexp());
        into_r_infallible!(Option<NotNan<$float>>, |this| this
            .map(Coerce::<f64>::coerce)
            .into_sexp());
        into_r_infallible!(Vec<NotNan<$float>>, |this| Coerce::<Vec<f64>>::coerce(this)
            .into_sexp());
        into_r_infallible!(Vec<Option<NotNan<$float>>>, |this| this
            .into_iter()
            .map(|value| value.map(Coerce::<f64>::coerce))
            .collect::<Vec<_>>()
            .into_sexp());
    };
}

impl_not_nan!(f64);
impl_not_nan!(f32);

// endregion

// region: ROrderedFloatOps adapter trait

use ordered_float::FloatCore;

/// Adapter trait for [`OrderedFloat`] operations.
///
/// Provides NaN-safe numeric operations returning R-compatible `f64` values.
/// Automatically implemented for `OrderedFloat<T>` where `T: FloatCore + Into<f64>`.
/// Methods use `r_` names so importing the trait preserves calls to the inner
/// float's methods, including the `f32` result of `OrderedFloat<f32>::round()`.
/// Call the trait methods from Rust functions or inherent methods exported to R.
///
/// # Why OrderedFloat?
///
/// Standard floats in Rust don't implement `Ord` because NaN breaks ordering.
/// `OrderedFloat` provides total ordering where NaN is greater than all other values.
/// This is useful for sorting and using floats as map keys.
///
/// # Example
///
/// ```
/// use miniextendr_api::{OrderedFloat, ROrderedFloatOps};
///
/// let x = OrderedFloat(3.5f32);
/// let rounded: f32 = x.round();
/// let for_r: f64 = x.r_round();
/// assert_eq!(rounded, 4.0f32);
/// assert_eq!(for_r, 4.0f64);
/// ```
pub trait ROrderedFloatOps {
    /// Get the inner float value.
    fn r_inner(&self) -> f64;

    /// Check if the value is NaN.
    fn r_is_nan(&self) -> bool;

    /// Check if the value is infinite (positive or negative).
    fn r_is_infinite(&self) -> bool;

    /// Check if the value is finite (not NaN or infinite).
    fn r_is_finite(&self) -> bool;

    /// Check if the value is positive.
    fn r_is_positive(&self) -> bool;

    /// Check if the value is negative.
    fn r_is_negative(&self) -> bool;

    /// Get the floor (largest integer <= self).
    fn r_floor(&self) -> f64;

    /// Get the ceiling (smallest integer >= self).
    fn r_ceil(&self) -> f64;

    /// Round to nearest integer.
    fn r_round(&self) -> f64;

    /// Truncate toward zero.
    fn r_trunc(&self) -> f64;

    /// Get the fractional part.
    fn r_fract(&self) -> f64;

    /// Get the absolute value.
    fn r_abs(&self) -> f64;

    /// Get the sign: -1.0, 0.0, or 1.0.
    fn r_signum(&self) -> f64;

    /// Return the minimum of self and other (NaN-safe).
    fn r_min_with(&self, other: f64) -> f64;

    /// Return the maximum of self and other (NaN-safe).
    fn r_max_with(&self, other: f64) -> f64;

    /// Clamp the value to a range.
    fn r_clamp_to(&self, min: f64, max: f64) -> f64;
}

impl<T: FloatCore + Into<f64> + Copy> ROrderedFloatOps for OrderedFloat<T>
where
    f64: From<T>,
{
    fn r_inner(&self) -> f64 {
        f64::from(self.0)
    }

    fn r_is_nan(&self) -> bool {
        self.0.is_nan()
    }

    fn r_is_infinite(&self) -> bool {
        self.0.is_infinite()
    }

    fn r_is_finite(&self) -> bool {
        self.0.is_finite()
    }

    fn r_is_positive(&self) -> bool {
        self.0.is_sign_positive() && !self.0.is_nan()
    }

    fn r_is_negative(&self) -> bool {
        self.0.is_sign_negative() && !self.0.is_nan()
    }

    fn r_floor(&self) -> f64 {
        f64::from(self.0).floor()
    }

    fn r_ceil(&self) -> f64 {
        f64::from(self.0).ceil()
    }

    fn r_round(&self) -> f64 {
        f64::from(self.0).round()
    }

    fn r_trunc(&self) -> f64 {
        f64::from(self.0).trunc()
    }

    fn r_fract(&self) -> f64 {
        f64::from(self.0).fract()
    }

    fn r_abs(&self) -> f64 {
        f64::from(self.0).abs()
    }

    fn r_signum(&self) -> f64 {
        f64::from(self.0).signum()
    }

    fn r_min_with(&self, other: f64) -> f64 {
        let s = f64::from(self.0);
        Ord::min(OrderedFloat(s), OrderedFloat(other)).0
    }

    fn r_max_with(&self, other: f64) -> f64 {
        let s = f64::from(self.0);
        Ord::max(OrderedFloat(s), OrderedFloat(other)).0
    }

    fn r_clamp_to(&self, min: f64, max: f64) -> f64 {
        let s = f64::from(self.0);
        Ord::clamp(OrderedFloat(s), OrderedFloat(min), OrderedFloat(max)).0
    }
}

#[cfg(test)]
mod tests;
// endregion
