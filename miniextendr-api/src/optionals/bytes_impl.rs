//! Adapter traits for the `bytes` crate.
//!
//! This module provides [`RBuf`] and [`RBufMut`] adapter traits that expose
//! byte buffer operations from the [`bytes`] crate to R.
//!
//! # Usage
//!
//! Enable the `bytes` feature in your `Cargo.toml`:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "...", features = ["bytes"] }
//! ```
//!
//! Implement [`RBuf`] or [`RBufMut`] on your buffer and call its methods
//! from the functions you export to R. Both traits use `&self`. A buffer
//! that advances a cursor or writes bytes can use a [`std::cell::RefCell`].
//!
//! # Re-exports
//!
//! This module re-exports the core types from the `bytes` crate for convenience:
//! - [`Bytes`] - An immutable, reference-counted byte slice
//! - [`BytesMut`] - A mutable byte buffer with efficient append operations
//! - [`Buf`] - The trait for reading bytes from a buffer
//! - [`BufMut`] - The trait for writing bytes to a buffer

pub use bytes::{Buf, BufMut, Bytes, BytesMut};

/// Adapter trait for exposing byte buffer read operations to R.
///
/// This trait wraps the [`bytes::Buf`] trait functionality, providing methods
/// to read various types from a byte buffer. Implementations must handle
/// interior mutability since `Buf::get_*` methods consume bytes from the buffer.
///
/// # Example
///
/// ```
/// use miniextendr_api::RBuf;
/// use bytes::{Buf, Bytes};
/// use std::cell::RefCell;
///
/// struct ReadableBuffer {
///     data: RefCell<Bytes>,
/// }
///
/// impl RBuf for ReadableBuffer {
///     fn remaining(&self) -> i32 {
///         i32::try_from(self.data.borrow().remaining()).unwrap_or(i32::MAX)
///     }
///
///     fn get_u8(&self) -> Option<i32> {
///         let mut buf = self.data.borrow_mut();
///         if buf.has_remaining() {
///             Some(i32::from(buf.get_u8()))
///         } else {
///             None
///         }
///     }
///
///     fn chunk(&self) -> Vec<u8> {
///         self.data.borrow().chunk().to_vec()
///     }
///
///     fn copy_to_vec(&self, len: i32) -> Vec<u8> {
///         let mut buf = self.data.borrow_mut();
///         let len = usize::try_from(len).unwrap_or(0).min(buf.remaining());
///         let mut dst = vec![0u8; len];
///         buf.copy_to_slice(&mut dst);
///         dst
///     }
///
///     fn advance(&self, count: i32) {
///         let mut buf = self.data.borrow_mut();
///         let count = usize::try_from(count).unwrap_or(0).min(buf.remaining());
///         buf.advance(count);
///     }
/// }
///
/// let buffer = ReadableBuffer { data: RefCell::new(Bytes::from_static(b"ab")) };
/// assert_eq!(buffer.get_u8(), Some(97));
/// assert_eq!(buffer.to_vec(), b"b");
/// ```
pub trait RBuf {
    /// Returns the number of bytes remaining in the buffer.
    fn remaining(&self) -> i32;

    /// Returns `true` if there are any bytes remaining.
    fn has_remaining(&self) -> bool {
        self.remaining() > 0
    }

    /// Gets a single byte from the buffer, advancing the position.
    /// Returns `None` if no bytes remain.
    fn get_u8(&self) -> Option<i32>;

    /// Gets a signed byte from the buffer.
    /// Returns `None` if no bytes remain.
    fn get_i8(&self) -> Option<i32> {
        // `v as i8` deliberately reinterprets the unsigned byte as signed
        // (e.g. 0xFF → -1); `i32::from` then widens losslessly.
        #[allow(clippy::cast_possible_truncation)]
        self.get_u8().map(|v| i32::from(v as i8))
    }

    /// Gets a big-endian u16 from the buffer.
    /// Returns `None` if fewer than 2 bytes remain.
    fn get_u16(&self) -> Option<i32> {
        None
    }

    /// Gets a little-endian u16 from the buffer.
    fn get_u16_le(&self) -> Option<i32> {
        None
    }

    /// Gets a big-endian i16 from the buffer.
    fn get_i16(&self) -> Option<i32> {
        None
    }

    /// Gets a little-endian i16 from the buffer.
    fn get_i16_le(&self) -> Option<i32> {
        None
    }

    /// Gets a big-endian u32 from the buffer.
    /// Returns as f64 since u32 may overflow i32.
    fn get_u32(&self) -> Option<f64> {
        None
    }

    /// Gets a little-endian u32 from the buffer.
    fn get_u32_le(&self) -> Option<f64> {
        None
    }

    /// Gets a big-endian i32 from the buffer.
    fn get_i32(&self) -> Option<i32> {
        None
    }

    /// Gets a little-endian i32 from the buffer.
    fn get_i32_le(&self) -> Option<i32> {
        None
    }

    /// Gets a big-endian u64 from the buffer.
    /// Returns as f64 (may lose precision for large values).
    fn get_u64(&self) -> Option<f64> {
        None
    }

    /// Gets a little-endian u64 from the buffer.
    fn get_u64_le(&self) -> Option<f64> {
        None
    }

    /// Gets a big-endian i64 from the buffer.
    /// Returns as f64 (may lose precision for large values).
    fn get_i64(&self) -> Option<f64> {
        None
    }

    /// Gets a little-endian i64 from the buffer.
    fn get_i64_le(&self) -> Option<f64> {
        None
    }

    /// Gets a big-endian f32 from the buffer.
    fn get_f32(&self) -> Option<f64> {
        None
    }

    /// Gets a little-endian f32 from the buffer.
    fn get_f32_le(&self) -> Option<f64> {
        None
    }

    /// Gets a big-endian f64 from the buffer.
    fn get_f64(&self) -> Option<f64> {
        None
    }

    /// Gets a little-endian f64 from the buffer.
    fn get_f64_le(&self) -> Option<f64> {
        None
    }

    /// Returns the current chunk of bytes available for reading without advancing.
    fn chunk(&self) -> Vec<u8>;

    /// Copies `len` bytes from the buffer into a new Vec, advancing the position.
    fn copy_to_vec(&self, len: i32) -> Vec<u8>;

    /// Advances the buffer position by `cnt` bytes.
    fn advance(&self, cnt: i32);

    /// Reads all remaining bytes into a Vec.
    fn to_vec(&self) -> Vec<u8> {
        let len = self.remaining();
        self.copy_to_vec(len)
    }
}

/// Adapter trait for exposing byte buffer write operations to R.
///
/// This trait wraps the [`bytes::BufMut`] trait functionality, providing methods
/// to write various types to a byte buffer. Like [`RBuf`], implementations must
/// handle interior mutability.
///
/// # Example
///
/// ```
/// use miniextendr_api::RBufMut;
/// use bytes::{BufMut, BytesMut};
/// use std::cell::RefCell;
///
/// struct WritableBuffer {
///     data: RefCell<BytesMut>,
/// }
///
/// impl RBufMut for WritableBuffer {
///     fn remaining_mut(&self) -> i32 {
///         i32::try_from(self.data.borrow().remaining_mut()).unwrap_or(i32::MAX)
///     }
///
///     fn put_u8(&self, val: i32) {
///         self.data.borrow_mut().put_u8(u8::try_from(val).expect("byte in 0..=255"));
///     }
///
///     fn put_slice(&self, src: Vec<u8>) {
///         self.data.borrow_mut().put_slice(&src);
///     }
/// }
///
/// let buffer = WritableBuffer { data: RefCell::new(BytesMut::new()) };
/// buffer.put_slice(vec![1, 2]);
/// assert_eq!(&buffer.data.borrow()[..], &[1, 2]);
/// ```
pub trait RBufMut {
    /// Returns the number of bytes that can be written without reallocation.
    fn remaining_mut(&self) -> i32;

    /// Returns `true` if there is space to write more bytes.
    fn has_remaining_mut(&self) -> bool {
        self.remaining_mut() > 0
    }

    /// Writes a single byte to the buffer.
    fn put_u8(&self, val: i32);

    /// Writes a signed byte to the buffer.
    fn put_i8(&self, val: i32) {
        self.put_u8(val);
    }

    /// Writes a big-endian u16 to the buffer.
    fn put_u16(&self, _val: i32) {}

    /// Writes a little-endian u16 to the buffer.
    fn put_u16_le(&self, _val: i32) {}

    /// Writes a big-endian i16 to the buffer.
    fn put_i16(&self, _val: i32) {}

    /// Writes a little-endian i16 to the buffer.
    fn put_i16_le(&self, _val: i32) {}

    /// Writes a big-endian u32 to the buffer.
    fn put_u32(&self, _val: f64) {}

    /// Writes a little-endian u32 to the buffer.
    fn put_u32_le(&self, _val: f64) {}

    /// Writes a big-endian i32 to the buffer.
    fn put_i32(&self, _val: i32) {}

    /// Writes a little-endian i32 to the buffer.
    fn put_i32_le(&self, _val: i32) {}

    /// Writes a big-endian u64 to the buffer.
    fn put_u64(&self, _val: f64) {}

    /// Writes a little-endian u64 to the buffer.
    fn put_u64_le(&self, _val: f64) {}

    /// Writes a big-endian i64 to the buffer.
    fn put_i64(&self, _val: f64) {}

    /// Writes a little-endian i64 to the buffer.
    fn put_i64_le(&self, _val: f64) {}

    /// Writes a big-endian f32 to the buffer.
    fn put_f32(&self, _val: f64) {}

    /// Writes a little-endian f32 to the buffer.
    fn put_f32_le(&self, _val: f64) {}

    /// Writes a big-endian f64 to the buffer.
    fn put_f64(&self, _val: f64) {}

    /// Writes a little-endian f64 to the buffer.
    fn put_f64_le(&self, _val: f64) {}

    /// Writes a slice of bytes to the buffer.
    fn put_slice(&self, src: Vec<u8>);

    /// Writes `n` copies of byte `val` to the buffer.
    fn put_bytes(&self, val: i32, n: i32) {
        for _ in 0..n {
            self.put_u8(val);
        }
    }

    /// Reserves capacity for at least `additional` more bytes.
    fn reserve(&self, _additional: i32) {}

    /// Returns the current length of written data.
    fn len(&self) -> i32 {
        0
    }

    /// Returns `true` if the buffer is empty.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Clears the buffer, removing all written data.
    fn clear(&self) {}
}

// region: IntoR and TryFromSexp conversions for Bytes and BytesMut

use crate::from_r::TryFromSexp;
use crate::into_r::IntoR;

/// Convert `Bytes` to R raw vector (RAWSXP).
impl IntoR for Bytes {
    type Error = std::convert::Infallible;
    // No `OUTLIVES_CALL`: `Bytes::from_static` can borrow an argument.
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.into_sexp_unchecked() })
    }
    fn into_sexp(self) -> crate::SEXP {
        // Convert to Vec<u8> for efficient bulk copy
        Vec::from(self.as_ref()).into_sexp()
    }

    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        unsafe { Vec::from(self.as_ref()).into_sexp_unchecked() }
    }
}

/// Convert R raw vector (RAWSXP) to `Bytes`.
impl TryFromSexp for Bytes {
    const R_EXPECTATION: Option<&'static str> = Some("raw");
    type Error = crate::from_r::SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        let vec: Vec<u8> = TryFromSexp::try_from_sexp(sexp)?;
        Ok(Bytes::from(vec))
    }

    unsafe fn try_from_sexp_unchecked(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        let vec: Vec<u8> = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(Bytes::from(vec))
    }
}

/// Convert `BytesMut` to R raw vector (RAWSXP).
impl IntoR for BytesMut {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.into_sexp_unchecked() })
    }
    fn into_sexp(self) -> crate::SEXP {
        // Convert to Vec<u8> for efficient bulk copy
        self.to_vec().into_sexp()
    }

    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        unsafe { self.to_vec().into_sexp_unchecked() }
    }
}

/// Convert R raw vector (RAWSXP) to `BytesMut`.
impl TryFromSexp for BytesMut {
    const R_EXPECTATION: Option<&'static str> = Some("raw");
    type Error = crate::from_r::SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        let vec: Vec<u8> = TryFromSexp::try_from_sexp(sexp)?;
        Ok(BytesMut::from(vec.as_slice()))
    }

    unsafe fn try_from_sexp_unchecked(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        let vec: Vec<u8> = unsafe { TryFromSexp::try_from_sexp_unchecked(sexp)? };
        Ok(BytesMut::from(vec.as_slice()))
    }
}

/// Convert R to `Option<Bytes>`: NULL → None, raw vector → Some.
impl TryFromSexp for Option<Bytes> {
    const R_EXPECTATION: Option<&'static str> = Some("NULL or raw");
    type Error = crate::from_r::SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        use crate::{SEXPTYPE, SexpExt};
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        Bytes::try_from_sexp(sexp).map(Some)
    }

    unsafe fn try_from_sexp_unchecked(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        use crate::{SEXPTYPE, SexpExt};
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        unsafe { Bytes::try_from_sexp_unchecked(sexp).map(Some) }
    }
}

/// Convert R to `Option<BytesMut>`: NULL → None, raw vector → Some.
impl TryFromSexp for Option<BytesMut> {
    const R_EXPECTATION: Option<&'static str> = Some("NULL or raw");
    type Error = crate::from_r::SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        use crate::{SEXPTYPE, SexpExt};
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        BytesMut::try_from_sexp(sexp).map(Some)
    }

    unsafe fn try_from_sexp_unchecked(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        use crate::{SEXPTYPE, SexpExt};
        if sexp.type_of() == SEXPTYPE::NILSXP {
            return Ok(None);
        }
        unsafe { BytesMut::try_from_sexp_unchecked(sexp).map(Some) }
    }
}

/// Convert `Option<Bytes>` to R: Some → raw vector, None → NULL.
impl IntoR for Option<Bytes> {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.into_sexp_unchecked() })
    }
    fn into_sexp(self) -> crate::SEXP {
        match self {
            Some(b) => b.into_sexp(),
            None => crate::SEXP::nil(),
        }
    }

    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        match self {
            Some(b) => unsafe { b.into_sexp_unchecked() },
            None => crate::SEXP::nil(),
        }
    }
}

/// Convert `Option<BytesMut>` to R: Some → raw vector, None → NULL.
impl IntoR for Option<BytesMut> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.into_sexp_unchecked() })
    }
    fn into_sexp(self) -> crate::SEXP {
        match self {
            Some(b) => b.into_sexp(),
            None => crate::SEXP::nil(),
        }
    }

    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        match self {
            Some(b) => unsafe { b.into_sexp_unchecked() },
            None => crate::SEXP::nil(),
        }
    }
}

#[cfg(test)]
mod tests;
// endregion
