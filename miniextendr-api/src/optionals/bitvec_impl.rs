//! Integration with the `bitvec` crate.
//!
//! Provides conversions between R logical vectors and `BitVec` types.
//!
//! **`LGLSXP` literal is the source of truth (#882).** `BitVec` packs bits, so
//! there is no `RNativeType` element to derive the tag from; the `LGLSXP` literal
//! is the mapping to R logicals, not a redundant copy of a `T::SEXP_TYPE`.
//!
//! # Features
//!
//! Enable this module with the `bitvec` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["bitvec"] }
//! ```
//!
//! # Example
//!
//! [`RBitVec`] is an alias for `BitVec<u8, Lsb0>`. Use it for masks that
//! contain only `TRUE` and `FALSE`.
//!
//! ```
//! use miniextendr_api::prelude::*;
//!
//! #[miniextendr]
//! pub fn count_true(bits: RBitVec) -> usize {
//!     bits.count_ones()
//! }
//!
//! #[miniextendr]
//! pub fn make_mask(len: usize) -> RBitVec {
//!     let mut bits = RBitVec::repeat(false, len);
//!     if len > 0 {
//!         bits.set(0, true);
//!         bits.set(len - 1, true);
//!     }
//!     bits
//! }
//!
//! assert_eq!(count_true(make_mask(0)), 0);
//! assert_eq!(count_true(make_mask(1)), 1);
//! assert_eq!(count_true(make_mask(9)), 2);
//! ```
//!
//! # NA Handling
//!
//! [`RBitVec`] and `BitVec<u8, Msb0>` reject missing values. Use [`RBitVecNA`]
//! to preserve each `NA` as `None`. With `Option<RBitVecNA>`, only R's `NULL`
//! becomes an absent vector. A single `NA` is a vector of length one.

pub use bitvec::order::{Lsb0, Msb0};
pub use bitvec::vec::BitVec;

use crate::from_r::{SexpError, SexpTypeError, TryFromSexp, impl_option_try_from_sexp};
use crate::into_r::{IntoR, alloc_r_vector, into_r_infallible};
use crate::{RLogical, SEXP, SEXPTYPE, SexpExt};

/// Standard bit vector type for R interop.
///
/// Uses `u8` storage with LSB-first ordering for consistent behavior.
pub type RBitVec = BitVec<u8, Lsb0>;

// region: TryFromSexp for RBitVec

impl TryFromSexp for RBitVec {
    const R_EXPECTATION: Option<&'static str> = Some("a logical vector");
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

        let slice: &[crate::RLogical] = unsafe { sexp.as_slice() };
        let mut bits = RBitVec::with_capacity(slice.len());

        let mut errors = crate::from_r::BatchedErrors::default();
        for (i, &val) in slice.iter().enumerate() {
            if val.is_na() {
                errors.push(i, || "NA is not allowed".to_string());
                continue;
            }
            bits.push(val.to_i32() != 0);
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }

        Ok(bits)
    }
}

impl_option_try_from_sexp!(RBitVec);
// endregion

// region: IntoR for RBitVec

impl IntoR for RBitVec {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        use crate::sys::Rf_allocVector;

        let len = self.len();
        let sexp = unsafe { Rf_allocVector(SEXPTYPE::LGLSXP, len as crate::R_xlen_t) };

        for (i, bit) in self.iter().enumerate() {
            let val = if *bit { 1 } else { 0 };
            sexp.set_logical_elt(i as crate::R_xlen_t, val);
        }

        sexp
    }
}

impl IntoR for Option<RBitVec> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        match self {
            Some(bits) => bits.into_sexp(),
            None => crate::SEXP::nil(),
        }
    }
}
// endregion

// region: TryFromSexp / IntoR for BitVec<u8, Msb0>

impl TryFromSexp for BitVec<u8, Msb0> {
    const R_EXPECTATION: Option<&'static str> = Some("a logical vector");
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

        let slice: &[crate::RLogical] = unsafe { sexp.as_slice() };
        let mut bits = BitVec::<u8, Msb0>::with_capacity(slice.len());

        let mut errors = crate::from_r::BatchedErrors::default();
        for (i, &val) in slice.iter().enumerate() {
            if val.is_na() {
                errors.push(i, || "NA is not allowed".to_string());
                continue;
            }
            bits.push(val.to_i32() != 0);
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }

        Ok(bits)
    }
}

impl_option_try_from_sexp!(BitVec<u8, Msb0>);

impl IntoR for BitVec<u8, Msb0> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        use crate::sys::Rf_allocVector;

        let len = self.len();
        let sexp = unsafe { Rf_allocVector(SEXPTYPE::LGLSXP, len as crate::R_xlen_t) };

        for (i, bit) in self.iter().enumerate() {
            let val = if *bit { 1 } else { 0 };
            sexp.set_logical_elt(i as crate::R_xlen_t, val);
        }

        sexp
    }
}

impl IntoR for Option<BitVec<u8, Msb0>> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
    fn into_sexp(self) -> SEXP {
        match self {
            Some(bits) => bits.into_sexp(),
            None => crate::SEXP::nil(),
        }
    }
}
// endregion

// region: NA-preserving logical vectors

/// A packed R logical vector with one value bit and one missingness bit per element.
///
/// Both bit vectors use [`RBitVec`] ordering and always have the same length.
/// Collect `Option<bool>` values to build a vector and use [`iter`](Self::iter)
/// to read them back. Each `None` corresponds to one R `NA`.
///
/// ```
/// use miniextendr_api::prelude::RBitVecNA;
///
/// let mut bits: RBitVecNA = [Some(true), None, Some(false)].into_iter().collect();
/// assert_eq!(bits.na_mask().count_ones(), 1);
/// bits.set(1, Some(true));
/// assert_eq!(bits.values().count_ones(), 2);
/// assert_eq!(bits.iter().collect::<Vec<_>>(), [Some(true), Some(true), Some(false)]);
/// ```
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct RBitVecNA {
    values: RBitVec,
    na_mask: RBitVec,
}

impl RBitVecNA {
    /// Create an empty logical vector.
    pub fn new() -> Self {
        Self::default()
    }

    /// Number of elements, including missing values.
    pub fn len(&self) -> usize {
        self.values.len()
    }

    /// Whether this vector has no elements.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }

    /// Packed values with a set bit for each `TRUE`. Missing values have a clear bit.
    pub fn values(&self) -> &RBitVec {
        &self.values
    }

    /// Packed mask with a set bit for each `NA`.
    pub fn na_mask(&self) -> &RBitVec {
        &self.na_mask
    }

    /// Append a logical value, using `None` for `NA`.
    pub fn push(&mut self, value: Option<bool>) {
        self.values.push(value.unwrap_or(false));
        self.na_mask.push(value.is_none());
    }

    /// Replace the value at a zero-based index, using `None` for `NA`.
    ///
    /// # Panics
    ///
    /// Panics if `index >= self.len()`.
    pub fn set(&mut self, index: usize, value: Option<bool>) {
        self.values.set(index, value.unwrap_or(false));
        self.na_mask.set(index, value.is_none());
    }

    /// Read the logical values in order, yielding `None` for each `NA`.
    pub fn iter(&self) -> impl ExactSizeIterator<Item = Option<bool>> + DoubleEndedIterator {
        self.values
            .iter()
            .by_vals()
            .zip(self.na_mask.iter().by_vals())
            .map(|(value, missing)| (!missing).then_some(value))
    }
}

impl FromIterator<Option<bool>> for RBitVecNA {
    fn from_iter<I: IntoIterator<Item = Option<bool>>>(iter: I) -> Self {
        let iter = iter.into_iter();
        let capacity = iter.size_hint().0;
        let mut bits = Self {
            values: RBitVec::with_capacity(capacity),
            na_mask: RBitVec::with_capacity(capacity),
        };
        for value in iter {
            bits.push(value);
        }
        bits
    }
}

impl TryFromSexp for RBitVecNA {
    type Error = SexpError;
    const R_EXPECTATION: Option<&'static str> = Some("a logical vector");

    fn __mx_has_na(&self) -> bool {
        self.na_mask.any()
    }

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // SAFETY: the conversion copies this slice while the input is live.
        let slice = unsafe { <&[RLogical]>::__mx_read(sexp)? };
        Ok(slice
            .iter()
            .copied()
            .map(RLogical::to_option_bool)
            .collect())
    }
}

impl_option_try_from_sexp!(RBitVecNA);

into_r_infallible!(RBitVecNA, |bits| {
    // Fill every slot from the two equal-length bit vectors without allocating in R.
    let (sexp, dst) = unsafe { alloc_r_vector::<RLogical>(bits.len()) };
    for (slot, value) in dst.iter_mut().zip(bits.iter()) {
        slot.write(value.map_or(RLogical::NA, RLogical::from));
    }
    sexp
});

into_r_infallible!(Option<RBitVecNA>, |bits| bits
    .map_or_else(SEXP::nil, IntoR::into_sexp));
// endregion

// region: Helper functions

/// Create a bit vector from a slice of booleans.
#[inline]
pub fn bitvec_from_bools(bools: &[bool]) -> RBitVec {
    bools.iter().collect()
}

/// Convert a bit vector to a Vec of booleans.
#[inline]
pub fn bitvec_to_bools(bits: &RBitVec) -> Vec<bool> {
    bits.iter().map(|b| *b).collect()
}

/// Count the number of set bits (ones).
#[inline]
pub fn bitvec_count_ones(bits: &RBitVec) -> usize {
    bits.count_ones()
}

/// Count the number of unset bits (zeros).
#[inline]
pub fn bitvec_count_zeros(bits: &RBitVec) -> usize {
    bits.count_zeros()
}
// endregion

// region: Unit tests

#[cfg(test)]
mod tests;
// endregion
