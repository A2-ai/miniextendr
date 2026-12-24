//! BLAKE3 adapter tests
use miniextendr_api::miniextendr;

/// BLAKE3 hash of a string, as 64-char hex.
/// @param input String to hash.
#[miniextendr]
pub fn blake3_str(input: String) -> String {
    miniextendr_api::blake3_impl::blake3_str(&input)
}

/// BLAKE3 hash of a raw vector, as a 32-byte raw digest.
/// @param data Raw vector to hash.
#[miniextendr]
pub fn blake3_bytes(data: Vec<u8>) -> Vec<u8> {
    miniextendr_api::blake3_impl::blake3_bytes(&data)
}

/// BLAKE3 hash of a raw vector, as 64-char hex.
/// @param data Raw vector to hash.
#[miniextendr]
pub fn blake3_hex(data: Vec<u8>) -> String {
    miniextendr_api::blake3_impl::blake3_hex(&data)
}

/// BLAKE3 keyed hash of a string, as 64-char hex.
/// @param key Raw vector of exactly 32 bytes.
/// @param input String to hash.
#[miniextendr]
pub fn blake3_keyed_str(key: Vec<u8>, input: String) -> Result<String, String> {
    miniextendr_api::blake3_impl::blake3_keyed_str(&key, &input)
}

/// BLAKE3 keyed hash of a raw vector, as a 32-byte raw digest.
/// @param key Raw vector of exactly 32 bytes.
/// @param data Raw vector to hash.
#[miniextendr]
pub fn blake3_keyed_bytes(key: Vec<u8>, data: Vec<u8>) -> Result<Vec<u8>, String> {
    miniextendr_api::blake3_impl::blake3_keyed_bytes(&key, &data)
}

/// BLAKE3 keyed hash of a raw vector, as 64-char hex.
/// @param key Raw vector of exactly 32 bytes.
/// @param data Raw vector to hash.
#[miniextendr]
pub fn blake3_keyed_hex(key: Vec<u8>, data: Vec<u8>) -> Result<String, String> {
    miniextendr_api::blake3_impl::blake3_keyed_hex(&key, &data)
}

/// 32-byte key derived from key material with BLAKE3.
///
/// The context string is fixed in the Rust source, as BLAKE3 requires. This
/// one is the context of the official BLAKE3 test vectors.
/// @param key_material Raw vector to derive the key from.
#[miniextendr]
pub fn blake3_derive_key(key_material: Vec<u8>) -> Vec<u8> {
    miniextendr_api::blake3_impl::blake3_derive_key(
        "BLAKE3 2019-12-27 16:29:52 test vectors context",
        &key_material,
    )
}
