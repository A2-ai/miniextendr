//! Integration with the `bytemuck` crate for POD type conversions.
//!
//! Provides explicit, safe conversions between Rust POD (Plain Old Data) types
//! and R raw vectors.
//!
//! # Features
//!
//! Enable this module with the `raw_conversions` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["raw_conversions"] }
//! ```
//!
//! # Overview
//!
//! This module provides wrapper types for converting POD types to/from R raw vectors:
//!
//! - [`Raw<T>`] - Single POD value (headerless, native layout)
//! - [`RawSlice<T>`] - Sequence of POD values (headerless, native layout)
//! - [`RawTagged<T>`] - Single POD value with header metadata
//! - [`RawSliceTagged<T>`] - Sequence of POD values with header metadata
//!
//! # Safety Model
//!
//! - **Alignment checks** are mandatory. Misaligned data is copied to aligned buffers.
//! - **Length checks** are mandatory. Mismatched lengths return errors.
//! - **No endian conversion**: bytes are stored in native layout for speed.
//! - **Not portable**: raw bytes are architecture-specific.
//!
//! # Example
//!
//! ```ignore
//! use bytemuck::{Pod, Zeroable};
//! use miniextendr_api::raw_conversions::{Raw, RawSlice};
//!
//! #[derive(Copy, Clone, Pod, Zeroable)]
//! #[repr(C)]
//! struct Vec3 {
//!     x: f32,
//!     y: f32,
//!     z: f32,
//! }
//!
//! #[miniextendr]
//! fn encode_vec3(x: f64, y: f64, z: f64) -> Raw<Vec3> {
//!     Raw(Vec3 { x: x as f32, y: y as f32, z: z as f32 })
//! }
//!
//! #[miniextendr]
//! fn decode_vec3(raw: Raw<Vec3>) -> Vec<f64> {
//!     vec![raw.0.x as f64, raw.0.y as f64, raw.0.z as f64]
//! }
//! ```

pub use bytemuck::{Pod, Zeroable};

use std::fmt;
use std::mem;

use crate::condition::RError;
use crate::from_r::{SexpError, SexpTypeError, TryFromSexp};
use crate::gc_protect::OwnedProtect;
use crate::into_r::IntoR;
use crate::sys::{RAW, Rf_allocVector};
use crate::{SEXP, SEXPTYPE, SexpExt};

// region: Error type

/// Errors that can occur during raw conversion.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum RawError {
    /// Length mismatch during conversion.
    LengthMismatch { expected: usize, actual: usize },
    /// Alignment mismatch (internal - we handle this by copying).
    AlignmentMismatch { align: usize },
    /// Invalid header in tagged format.
    InvalidHeader(String),
    /// Type name mismatch.
    TypeMismatch {
        expected: String,
        actual: Option<String>,
    },
}

impl fmt::Display for RawError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            RawError::LengthMismatch { expected, actual } => {
                write!(
                    f,
                    "length mismatch: expected {expected} bytes, got {actual}"
                )
            }
            RawError::AlignmentMismatch { align } => {
                write!(f, "alignment mismatch: required {align}-byte alignment")
            }
            RawError::InvalidHeader(msg) => {
                write!(f, "invalid header: {msg}")
            }
            RawError::TypeMismatch { expected, actual } => match actual {
                Some(a) => write!(f, "type mismatch: expected {expected}, got {a}"),
                None => write!(f, "type mismatch: expected {expected}, got untagged data"),
            },
        }
    }
}

impl std::error::Error for RawError {}
// endregion

// region: Header for tagged format

/// Header for tagged raw format.
///
/// Layout: magic (4 bytes) + version (4 bytes) + elem_size (4 bytes) + elem_count (4 bytes)
#[derive(Copy, Clone, Pod, Zeroable)]
#[repr(C)]
pub struct RawHeader {
    /// Magic bytes: "MXRB"
    pub magic: [u8; 4],
    /// Format version (currently 1)
    pub version: u32,
    /// Size of each element in bytes
    pub elem_size: u32,
    /// Number of elements
    pub elem_count: u32,
}

impl RawHeader {
    /// Magic bytes for miniextendr raw format.
    pub const MAGIC: [u8; 4] = *b"MXRB";
    /// Current format version.
    pub const VERSION: u32 = 1;
    /// Header size in bytes.
    pub const SIZE: usize = mem::size_of::<RawHeader>();

    /// Create a new header for a single element.
    pub fn new_single<T: Pod>() -> Self {
        Self {
            magic: Self::MAGIC,
            version: Self::VERSION,
            elem_size: elem_size_u32::<T>(),
            elem_count: 1,
        }
    }

    /// Create a new header for a slice.
    ///
    /// The header holds the element size in 32 bits. An element type of 4 GiB
    /// or more doesn't compile:
    ///
    /// ```compile_fail,E0080
    /// use miniextendr_api::raw_conversions::RawHeader;
    ///
    /// let _ = RawHeader::new_slice::<[[[u8; 1024]; 1024]; 4096]>(0);
    /// ```
    pub fn new_slice<T: Pod>(count: u32) -> Self {
        Self {
            magic: Self::MAGIC,
            version: Self::VERSION,
            elem_size: elem_size_u32::<T>(),
            elem_count: count,
        }
    }

    /// Validate header.
    pub fn validate<T: Pod>(&self, expected_count: Option<usize>) -> Result<(), RawError> {
        if self.magic != Self::MAGIC {
            return Err(RawError::InvalidHeader(format!(
                "invalid magic: expected {:?}, got {:?}",
                Self::MAGIC,
                self.magic
            )));
        }
        if self.version != Self::VERSION {
            return Err(RawError::InvalidHeader(format!(
                "unsupported version: expected {}, got {}",
                Self::VERSION,
                self.version
            )));
        }
        let expected_size = elem_size_u32::<T>();
        if self.elem_size != expected_size {
            return Err(RawError::LengthMismatch {
                expected: expected_size as usize,
                actual: self.elem_size as usize,
            });
        }
        if let Some(count) = expected_count
            && self.elem_count as usize != count
        {
            return Err(RawError::LengthMismatch {
                expected: count,
                actual: self.elem_count as usize,
            });
        }
        Ok(())
    }
}

/// `size_of::<T>()` as the header's `u32` element size. A type too large for it
/// doesn't compile.
fn elem_size_u32<T: Pod>() -> u32 {
    const {
        assert!(
            mem::size_of::<T>() <= u32::MAX as usize,
            "a tagged raw vector stores the element size in 32 bits, and this type is larger"
        );
        mem::size_of::<T>() as u32
    }
}
// endregion

// region: Wrapper types

/// Wrapper for a single POD value (headerless, native layout).
///
/// Use this for fast serialization when portability is not needed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct Raw<T: Pod>(pub T);

impl<T: Pod> Raw<T> {
    /// Unwrap the inner value.
    pub fn into_inner(self) -> T {
        self.0
    }

    /// Get a reference to the inner value.
    pub fn inner(&self) -> &T {
        &self.0
    }
}

/// Wrapper for a slice of POD values (headerless, native layout).
///
/// Use [`RawSliceTagged`] to retain the count of a nonempty slice of zero-sized elements.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSlice<T: Pod>(pub Vec<T>);

impl<T: Pod> RawSlice<T> {
    /// Unwrap the inner vector.
    pub fn into_inner(self) -> Vec<T> {
        self.0
    }

    /// Get a reference to the inner vector.
    pub fn inner(&self) -> &[T] {
        &self.0
    }

    /// Get the number of elements.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// Wrapper for a single POD value with header metadata.
///
/// The tagged format includes a header with magic bytes, version, and size info
/// for safer decoding across sessions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub struct RawTagged<T: Pod>(pub T);

impl<T: Pod> RawTagged<T> {
    /// Unwrap the inner value.
    pub fn into_inner(self) -> T {
        self.0
    }

    /// Get a reference to the inner value.
    pub fn inner(&self) -> &T {
        &self.0
    }
}

/// Wrapper for a slice of POD values with header metadata.
///
/// The tagged format includes a header with magic bytes, version, and size info
/// for safer decoding across sessions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct RawSliceTagged<T: Pod>(pub Vec<T>);

impl<T: Pod> RawSliceTagged<T> {
    /// Unwrap the inner vector.
    pub fn into_inner(self) -> Vec<T> {
        self.0
    }

    /// Get a reference to the inner vector.
    pub fn inner(&self) -> &[T] {
        &self.0
    }

    /// Get the number of elements.
    pub fn len(&self) -> usize {
        self.0.len()
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}
// endregion

// region: Helper: get raw bytes from SEXP

/// Validate the `mx_raw_type` attribute matches the expected type `T`.
fn validate_raw_type_tag<T>(sexp: SEXP) -> Result<(), SexpError> {
    let expected = std::any::type_name::<T>();
    let attr_sym = crate::cached_class::mx_raw_type_symbol();
    let attr = sexp.get_attr(attr_sym);

    if attr.type_of() == SEXPTYPE::NILSXP {
        return Err(SexpError::InvalidValue(format!(
            "{}",
            RawError::TypeMismatch {
                expected: expected.to_string(),
                actual: None,
            }
        )));
    }

    if attr.type_of() != SEXPTYPE::STRSXP || attr.len() != 1 {
        return Err(SexpError::InvalidValue(format!(
            "{}",
            RawError::TypeMismatch {
                expected: expected.to_string(),
                actual: Some("<invalid attribute>".to_string()),
            }
        )));
    }

    let charsxp = attr.string_elt(0);
    let actual = unsafe { crate::from_r::charsxp_to_cow_lossy(charsxp) };

    if actual != expected {
        return Err(SexpError::InvalidValue(format!(
            "{}",
            RawError::TypeMismatch {
                expected: expected.to_string(),
                actual: Some(actual.to_string()),
            }
        )));
    }

    Ok(())
}

/// Get raw bytes from a RAWSXP.
fn get_raw_bytes(sexp: SEXP) -> Result<&'static [u8], SexpError> {
    if sexp.type_of() != SEXPTYPE::RAWSXP {
        return Err(SexpError::Type(SexpTypeError {
            expected: SEXPTYPE::RAWSXP,
            actual: sexp.type_of(),
        }));
    }
    Ok(unsafe { sexp.as_slice::<u8>() })
}

/// Align bytes to type T, copying if necessary.
fn align_bytes<T: Pod>(bytes: &[u8]) -> Result<T, RawError> {
    let expected = mem::size_of::<T>();
    if bytes.len() != expected {
        return Err(RawError::LengthMismatch {
            expected,
            actual: bytes.len(),
        });
    }

    // Try zero-copy first
    if let Ok(val) = bytemuck::try_from_bytes::<T>(bytes) {
        return Ok(*val);
    }

    // Fall back to copy if alignment is wrong
    let mut aligned = T::zeroed();
    let aligned_bytes = bytemuck::bytes_of_mut(&mut aligned);
    aligned_bytes.copy_from_slice(bytes);
    Ok(aligned)
}

/// Align bytes to slice of type T, copying if necessary.
fn align_slice<T: Pod>(bytes: &[u8], zero_sized_count: usize) -> Result<Vec<T>, RawError> {
    let elem_size = mem::size_of::<T>();
    if elem_size == 0 {
        if !bytes.is_empty() {
            return Err(RawError::LengthMismatch {
                expected: 0,
                actual: bytes.len(),
            });
        }
        return Ok(vec![T::zeroed(); zero_sized_count]);
    }
    if !bytes.len().is_multiple_of(elem_size) {
        return Err(RawError::LengthMismatch {
            expected: bytes.len() - (bytes.len() % elem_size) + elem_size,
            actual: bytes.len(),
        });
    }

    let count = bytes.len() / elem_size;

    // Try zero-copy first
    if let Ok(slice) = bytemuck::try_cast_slice::<u8, T>(bytes) {
        return Ok(slice.to_vec());
    }

    // Fall back to element-by-element copy if alignment is wrong
    let mut result = Vec::with_capacity(count);
    for i in 0..count {
        let start = i * elem_size;
        let end = start + elem_size;
        let elem = align_bytes::<T>(&bytes[start..end])?;
        result.push(elem);
    }
    Ok(result)
}
// endregion

// region: IntoR implementations
//
// `RAWSXP` literals throughout this region are the source of truth (#882): the
// generic `T: Pod` is the *value being byte-serialized* (a `u32`, a struct, …),
// not an R element type, and the destination is always a byte buffer. `T` is not
// `RNativeType`, so there is no `T::SEXP_TYPE` to fold these into — leave them.

impl<T: Pod> IntoR for Raw<T> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let bytes = bytemuck::bytes_of(&self.0);
        unsafe {
            let sexp = Rf_allocVector(SEXPTYPE::RAWSXP, raw_len(bytes.len()));
            // keep raw: bulk byte write — no SexpExt helper for arbitrary-stride copy_nonoverlapping
            let ptr = RAW(sexp);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            Ok(sexp)
        }
    }
}

impl<T: Pod> IntoR for RawSlice<T> {
    type Error = RError;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        if mem::size_of::<T>() == 0 && !self.0.is_empty() {
            return Err(RError::new(
                "use RawSliceTagged to encode nonempty slices of zero-sized elements",
            ));
        }
        let bytes = bytemuck::cast_slice::<T, u8>(&self.0);
        unsafe {
            let sexp = Rf_allocVector(SEXPTYPE::RAWSXP, raw_len(bytes.len()));
            // keep raw: bulk byte write — no SexpExt helper for arbitrary-stride copy_nonoverlapping
            let ptr = RAW(sexp);
            std::ptr::copy_nonoverlapping(bytes.as_ptr(), ptr, bytes.len());
            Ok(sexp)
        }
    }
}

/// Convert a byte count to an R vector length.
fn raw_len(len: usize) -> isize {
    crate::into_r_error::r_length(len).unwrap_or_else(|e| e.raise())
}

/// Build a tagged raw vector: `header`, then `value_bytes`, with the
/// `mx_raw_type` attribute naming `T`.
///
/// The raw vector stays protected while the attribute value is built: the
/// type-name CHARSXP, the 1-element character vector and, on first use, the
/// `mx_raw_type` symbol all allocate (#1761).
fn tagged_raw_sexp<T: Pod>(header: RawHeader, value_bytes: &[u8]) -> SEXP {
    let header_bytes = bytemuck::bytes_of(&header);
    let total_len = header_bytes.len() + value_bytes.len();

    unsafe {
        let sexp = OwnedProtect::new(Rf_allocVector(SEXPTYPE::RAWSXP, raw_len(total_len)));
        // keep raw: bulk byte write — no SexpExt helper for arbitrary-stride copy_nonoverlapping
        let ptr = RAW(sexp.get());
        std::ptr::copy_nonoverlapping(header_bytes.as_ptr(), ptr, header_bytes.len());
        std::ptr::copy_nonoverlapping(
            value_bytes.as_ptr(),
            ptr.add(header_bytes.len()),
            value_bytes.len(),
        );

        // Set type attribute
        let type_name = std::any::type_name::<T>();
        let attr_sym = crate::cached_class::mx_raw_type_symbol();
        sexp.get()
            .set_attr(attr_sym, SEXP::scalar_string(SEXP::charsxp(type_name)));

        sexp.get()
    }
}

impl<T: Pod> IntoR for RawTagged<T> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(tagged_raw_sexp::<T>(
            RawHeader::new_single::<T>(),
            bytemuck::bytes_of(&self.0),
        ))
    }
}

impl<T: Pod> IntoR for RawSliceTagged<T> {
    type Error = RError;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let count = u32::try_from(self.0.len())
            .map_err(|_| RError::new("RawSliceTagged element count exceeds u32::MAX"))?;
        Ok(tagged_raw_sexp::<T>(
            RawHeader::new_slice::<T>(count),
            bytemuck::cast_slice::<T, u8>(&self.0),
        ))
    }
}
// endregion

// region: TryFromSexp implementations

impl<T: Pod> TryFromSexp for Raw<T> {
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, SexpError> {
        let bytes = get_raw_bytes(sexp)?;
        let value = align_bytes::<T>(bytes)
            .map_err(|e| SexpError::InvalidValue(format!("Raw<T>: {}", e)))?;
        Ok(Raw(value))
    }
}

impl<T: Pod> TryFromSexp for RawSlice<T> {
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, SexpError> {
        let bytes = get_raw_bytes(sexp)?;
        let values = align_slice::<T>(bytes, 0)
            .map_err(|e| SexpError::InvalidValue(format!("RawSlice<T>: {}", e)))?;
        Ok(RawSlice(values))
    }
}

impl<T: Pod> TryFromSexp for RawTagged<T> {
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, SexpError> {
        // Validate type tag attribute
        validate_raw_type_tag::<T>(sexp)?;

        let bytes = get_raw_bytes(sexp)?;

        // Check minimum length
        if bytes.len() < RawHeader::SIZE {
            return Err(SexpError::InvalidValue(format!(
                "RawTagged<T>: expected at least {} bytes for header, got {}",
                RawHeader::SIZE,
                bytes.len()
            )));
        }

        // Parse header
        let header = align_bytes::<RawHeader>(&bytes[..RawHeader::SIZE])
            .map_err(|e| SexpError::InvalidValue(format!("RawTagged<T> header: {}", e)))?;

        // Validate header
        header
            .validate::<T>(Some(1))
            .map_err(|e| SexpError::InvalidValue(format!("RawTagged<T>: {}", e)))?;

        // Parse value
        let value_bytes = &bytes[RawHeader::SIZE..];
        let value = align_bytes::<T>(value_bytes)
            .map_err(|e| SexpError::InvalidValue(format!("RawTagged<T> value: {}", e)))?;

        Ok(RawTagged(value))
    }
}

impl<T: Pod> TryFromSexp for RawSliceTagged<T> {
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, SexpError> {
        // Validate type tag attribute
        validate_raw_type_tag::<T>(sexp)?;

        let bytes = get_raw_bytes(sexp)?;

        // Check minimum length
        if bytes.len() < RawHeader::SIZE {
            return Err(SexpError::InvalidValue(format!(
                "RawSliceTagged<T>: expected at least {} bytes for header, got {}",
                RawHeader::SIZE,
                bytes.len()
            )));
        }

        // Parse header
        let header = align_bytes::<RawHeader>(&bytes[..RawHeader::SIZE])
            .map_err(|e| SexpError::InvalidValue(format!("RawSliceTagged<T> header: {}", e)))?;

        // Validate the type before decoding the payload.
        header
            .validate::<T>(None)
            .map_err(|e| SexpError::InvalidValue(format!("RawSliceTagged<T>: {}", e)))?;

        // Parse values
        let value_bytes = &bytes[RawHeader::SIZE..];
        let values = align_slice::<T>(value_bytes, header.elem_count as usize)
            .map_err(|e| SexpError::InvalidValue(format!("RawSliceTagged<T> values: {}", e)))?;

        // Verify count matches header
        if values.len() != header.elem_count as usize {
            return Err(SexpError::InvalidValue(format!(
                "RawSliceTagged<T>: element count mismatch: header says {}, got {}",
                header.elem_count,
                values.len()
            )));
        }

        Ok(RawSliceTagged(values))
    }
}
// endregion

// region: Helper functions

/// Encode a POD value to raw bytes.
pub fn raw_to_bytes<T: Pod>(value: &T) -> Vec<u8> {
    bytemuck::bytes_of(value).to_vec()
}

/// Decode a POD value from raw bytes.
pub fn raw_from_bytes<T: Pod>(bytes: &[u8]) -> Result<T, RawError> {
    align_bytes(bytes)
}

/// Encode the native bytes of a POD slice. A zero-sized element contributes no bytes.
pub fn raw_slice_to_bytes<T: Pod>(values: &[T]) -> Vec<u8> {
    bytemuck::cast_slice::<T, u8>(values).to_vec()
}

/// Decode a slice of POD values from raw bytes. For zero-sized elements only empty input is valid, yielding an empty slice.
pub fn raw_slice_from_bytes<T: Pod>(bytes: &[u8]) -> Result<Vec<T>, RawError> {
    align_slice(bytes, 0)
}
// endregion

// region: Unit tests

#[cfg(test)]
mod tests;
// endregion
