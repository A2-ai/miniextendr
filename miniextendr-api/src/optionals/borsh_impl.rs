//! Integration with the `borsh` crate for binary serialization.
//!
//! Provides the [`Borsh`] newtype wrapper for converting between Rust types
//! and R raw vectors (RAWSXP) via borsh binary format.
//!
//! # Features
//!
//! Enable this module with the `borsh` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["borsh"] }
//! ```
//!
//! # Standalone helpers
//!
//! | Function | Input | Output |
//! |----------|-------|--------|
//! | `borsh_to_raw` | `&T` | `Result<SEXP, RError>` (R raw vector) |
//! | `borsh_from_raw` | R raw vector (SEXP) | `Result<T, SexpError>` |

use std::io;

use crate::SEXP;
use crate::condition::RError;
use crate::from_r::{SexpError, TryFromSexp};
use crate::into_r::IntoR;

// region: Borsh<T> wrapper type

/// Wrapper for borsh-serializable types.
///
/// Converts between R raw vectors (RAWSXP) and borsh binary format.
/// Use `Borsh(value)` to wrap a value for conversion.
pub struct Borsh<T>(pub T);

/// Encode an owned or borrowed value as Borsh bytes. The serializer rejects
/// NaNs, including R's `NA_real_`, even inside a collection.
impl<T: borsh::BorshSerialize> TryFrom<Borsh<T>> for Vec<u8> {
    type Error = io::Error;

    fn try_from(value: Borsh<T>) -> Result<Self, Self::Error> {
        borsh::to_vec(&value.0)
    }
}
// endregion

// region: IntoR: Borsh<T> -> RAWSXP

/// Serialize to an R raw vector (RAWSXP). A rejected value, such as a NaN,
/// returns the serializer's error through the fallible conversion.
impl<T: borsh::BorshSerialize> IntoR for Borsh<T> {
    type Error = RError;
    // No `OUTLIVES_CALL`: `T` can hold a `&'static str` borrowed from an argument.

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let bytes = Vec::<u8>::try_from(self)?;
        Ok(bytes.into_sexp())
    }

    unsafe fn try_into_sexp_unchecked(self) -> Result<SEXP, Self::Error> {
        let bytes = Vec::<u8>::try_from(self)?;
        Ok(unsafe { bytes.into_sexp_unchecked() })
    }
}
// endregion

// region: TryFromSexp: RAWSXP -> Borsh<T>

/// Convert R raw vector (RAWSXP) to `Borsh<T>` via borsh deserialization.
impl<T: borsh::BorshDeserialize> TryFromSexp for Borsh<T> {
    const R_EXPECTATION: Option<&'static str> = Some("raw");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let bytes: Vec<u8> = TryFromSexp::try_from_sexp(sexp)?;
        let value = borsh::from_slice(&bytes)
            .map_err(|e| SexpError::InvalidValue(format!("borsh deserialization failed: {e}")))?;
        Ok(Borsh(value))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        let bytes: Vec<u8> = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        let value = borsh::from_slice(&bytes)
            .map_err(|e| SexpError::InvalidValue(format!("borsh deserialization failed: {e}")))?;
        Ok(Borsh(value))
    }
}
// endregion

// region: RBorshOps adapter trait

/// Adapter trait for borsh serialization from R.
///
/// Provides method-style access to borsh serialization operations.
/// This trait has a blanket implementation for all types that implement
/// both `BorshSerialize` and `BorshDeserialize`.
pub trait RBorshOps: borsh::BorshSerialize + borsh::BorshDeserialize + Sized {
    /// Serialize to raw bytes, returning the original Borsh error on failure.
    fn borsh_serialize(&self) -> io::Result<Vec<u8>>;
    /// Deserialize from raw bytes.
    fn borsh_deserialize(bytes: &[u8]) -> Result<Self, String>;
    /// Count serialized bytes without allocating a byte vector. This runs
    /// the serializer and propagates the same errors as `borsh_serialize`.
    fn borsh_size(&self) -> io::Result<usize>;
}

impl<T: borsh::BorshSerialize + borsh::BorshDeserialize> RBorshOps for T {
    #[inline]
    fn borsh_serialize(&self) -> io::Result<Vec<u8>> {
        Borsh(self).try_into()
    }

    #[inline]
    fn borsh_deserialize(bytes: &[u8]) -> Result<Self, String> {
        borsh::from_slice(bytes).map_err(|e| format!("borsh deserialization failed: {e}"))
    }

    #[inline]
    fn borsh_size(&self) -> io::Result<usize> {
        borsh::object_length(self)
    }
}
// endregion

// region: Standalone helper functions

/// Serialize a Borsh value to an R raw vector, reporting the same errors as
/// [`Borsh`]'s [`IntoR::try_into_sexp`].
#[inline]
pub fn borsh_to_raw<T: borsh::BorshSerialize>(value: &T) -> Result<SEXP, RError> {
    Borsh(value).try_into_sexp()
}

/// Deserialize from R raw vector.
#[inline]
pub fn borsh_from_raw<T: borsh::BorshDeserialize>(sexp: SEXP) -> Result<T, SexpError> {
    Borsh::try_from_sexp(sexp).map(|Borsh(value)| value)
}
// endregion

// region: Unit tests

#[cfg(test)]
mod tests;
// endregion
