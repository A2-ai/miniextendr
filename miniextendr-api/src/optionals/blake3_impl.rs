//! Integration with the `blake3` crate for fast cryptographic hashing.
//!
//! Provides BLAKE3 hashing helpers for R. BLAKE3 produces 32-byte digests and
//! is SIMD-accelerated on modern hardware. Besides plain hashing there are
//! helpers for its two other modes: keyed hashing (a message authentication
//! code) and key derivation.
//!
//! # Features
//!
//! Enable this module with the `blake3` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["blake3"] }
//! ```
//!
//! # Example
//!
//! ```ignore
//! use miniextendr_api::blake3_impl::blake3_str;
//!
//! #[miniextendr]
//! fn content_key(s: &str) -> String {
//!     blake3_str(s)
//! }
//! ```
//!
//! # Functions
//!
//! | Function | Input | Output |
//! |----------|-------|--------|
//! | `blake3_str` | `&str` | 64-char lowercase hex string |
//! | `blake3_bytes` | `&[u8]` | 32-byte raw digest (`Vec<u8>`) |
//! | `blake3_hex` | `&[u8]` | 64-char lowercase hex string |
//! | `blake3_keyed_str` | 32-byte key, `&str` | 64-char lowercase hex string |
//! | `blake3_keyed_bytes` | 32-byte key, `&[u8]` | 32-byte raw digest (`Vec<u8>`) |
//! | `blake3_keyed_hex` | 32-byte key, `&[u8]` | 64-char lowercase hex string |
//! | `blake3_derive_key` | context `&str`, key material `&[u8]` | 32-byte derived key (`Vec<u8>`) |
//!
//! The keyed helpers return `Err` when the key is not exactly 32 bytes long.

// Re-export core types for advanced usage
pub use blake3::{Hash, Hasher};

// region: Core hashing functions

/// Compute the BLAKE3 hash of a UTF-8 string.
///
/// Returns a 64-character lowercase hex string.
///
/// # Example
///
/// ```ignore
/// let hash = blake3_str("");
/// assert_eq!(hash, "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262");
/// ```
#[inline]
pub fn blake3_str(s: &str) -> String {
    blake3_hex(s.as_bytes())
}

/// Compute the BLAKE3 hash of raw bytes, hex-encoded.
///
/// Returns a 64-character lowercase hex string.
#[inline]
pub fn blake3_hex(data: &[u8]) -> String {
    blake3::hash(data).to_hex().to_string()
}

/// Compute the BLAKE3 hash of raw bytes.
///
/// Returns the 32-byte raw digest.
#[inline]
pub fn blake3_bytes(data: &[u8]) -> Vec<u8> {
    blake3::hash(data).as_bytes().to_vec()
}
// endregion

// region: Keyed hashing (MAC mode)

/// Borrow a caller's key as the 32-byte array BLAKE3 takes.
///
/// The error names the length only, never the key's bytes.
fn mac_key(key: &[u8]) -> Result<&[u8; blake3::KEY_LEN], String> {
    key.try_into().map_err(|_| {
        format!(
            "BLAKE3 key must be exactly {} bytes, got {}",
            blake3::KEY_LEN,
            key.len()
        )
    })
}

/// Compute the BLAKE3 keyed hash of a UTF-8 string.
///
/// Returns a 64-character lowercase hex string, or an error when `key` is not
/// exactly 32 bytes long. See [`blake3_keyed_bytes`] for choosing a key and
/// checking a tag.
///
/// # Example
///
/// ```ignore
/// #[miniextendr]
/// fn sign(key: &[u8], message: &str) -> Result<String, String> {
///     blake3_keyed_str(key, message)
/// }
/// ```
#[inline]
pub fn blake3_keyed_str(key: &[u8], s: &str) -> Result<String, String> {
    blake3_keyed_hex(key, s.as_bytes())
}

/// Compute the BLAKE3 keyed hash of raw bytes, hex-encoded.
///
/// Returns a 64-character lowercase hex string, or an error when `key` is not
/// exactly 32 bytes long. See [`blake3_keyed_bytes`] for choosing a key and
/// checking a tag.
#[inline]
pub fn blake3_keyed_hex(key: &[u8], data: &[u8]) -> Result<String, String> {
    Ok(blake3::keyed_hash(mac_key(key)?, data).to_hex().to_string())
}

/// Compute the BLAKE3 keyed hash of raw bytes.
///
/// Returns the 32-byte raw digest, which authenticates `data` to anyone who
/// holds the same key, or an error when `key` is not exactly 32 bytes long.
///
/// The key must be secret and uniformly random, or come from a key derivation
/// function such as [`blake3_derive_key`]. A password is not a key.
///
/// To check a received tag, compare [`Hash`](struct@Hash) values: their `==` runs in
/// constant time, while `==` on the returned `Vec<u8>` or on a hex `String`
/// can leak through timing how much of a forged tag is right.
#[inline]
pub fn blake3_keyed_bytes(key: &[u8], data: &[u8]) -> Result<Vec<u8>, String> {
    Ok(blake3::keyed_hash(mac_key(key)?, data).as_bytes().to_vec())
}
// endregion

// region: Key derivation (KDF mode)

/// Derive a 32-byte key from key material with BLAKE3.
///
/// `context` must be a hard-coded, globally unique, application-specific
/// string: a literal in the source that names the application, the date it was
/// written and the purpose of the derived key. It keeps keys derived for
/// different purposes apart. It is not a secret, and it must never hold
/// variable data: no user input, salt, identifier or anything else known only
/// at run time. Don't expose it as an argument of an R function. Input that
/// varies belongs in `key_material`.
///
/// `key_material` can have any length but needs enough entropy of its own.
/// This is not a password hash: derive keys from passwords with a deliberately
/// slow function such as Argon2.
///
/// # Example
///
/// ```ignore
/// #[miniextendr]
/// fn cache_key(key_material: &[u8]) -> Vec<u8> {
///     blake3_derive_key("mypackage 2026-01-15 cache authentication key", key_material)
/// }
/// ```
#[inline]
pub fn blake3_derive_key(context: &str, key_material: &[u8]) -> Vec<u8> {
    blake3::derive_key(context, key_material).to_vec()
}
// endregion

// region: Vector helpers

/// Compute BLAKE3 hex digests for a vector of strings.
pub fn blake3_str_vec(strings: &[&str]) -> Vec<String> {
    strings.iter().map(|s| blake3_str(s)).collect()
}

/// Compute BLAKE3 keyed hex digests for a vector of strings, all with one key.
///
/// Returns an error when `key` is not exactly 32 bytes long, also for an empty
/// `strings`.
pub fn blake3_keyed_str_vec(key: &[u8], strings: &[&str]) -> Result<Vec<String>, String> {
    let key = mac_key(key)?;
    Ok(strings
        .iter()
        .map(|s| blake3::keyed_hash(key, s.as_bytes()).to_hex().to_string())
        .collect())
}
// endregion

// region: Unit tests

#[cfg(test)]
mod tests;
// endregion
