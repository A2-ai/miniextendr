//! Plain-data values in raw vectors (`Raw`, `RawTagged`), and the reason each
//! refuses bytes that hold something else (`RawError`).

use miniextendr_api::miniextendr;
use miniextendr_api::raw_conversions::{Raw, RawTagged, raw_from_bytes};

/// Two integers as their eight bytes, in the machine's own order.
/// @param x An integer vector of length two.
#[miniextendr]
pub fn raw_value_write(x: [i32; 2]) -> Raw<[i32; 2]> {
    Raw(x)
}

/// Read what `raw_value_write()` wrote.
/// @param bytes A raw vector.
#[miniextendr]
pub fn raw_value_read(bytes: Raw<[i32; 2]>) -> [i32; 2] {
    bytes.into_inner()
}

/// Two integers behind a header that names their type.
/// @param x An integer vector of length two.
#[miniextendr]
pub fn raw_value_write_tagged(x: [i32; 2]) -> RawTagged<[i32; 2]> {
    RawTagged(x)
}

/// Read what `raw_value_write_tagged()` wrote.
/// @param bytes A raw vector.
#[miniextendr]
pub fn raw_value_read_tagged(bytes: RawTagged<[i32; 2]>) -> [i32; 2] {
    bytes.into_inner()
}

/// Read the same number of bytes as another type, which the tag refuses.
/// @param bytes A raw vector.
#[miniextendr]
pub fn raw_value_read_tagged_f32(bytes: RawTagged<[f32; 2]>) -> [f32; 2] {
    bytes.into_inner()
}

/// Read one integer with the plain function, whose error is a `RawError`.
/// @param bytes A raw vector.
#[miniextendr]
pub fn raw_value_from_bytes(bytes: &[u8]) -> Result<i32, miniextendr_api::condition::RError> {
    Ok(raw_from_bytes(bytes)?)
}
