//! Whole-buffer and streaming compression with `zstd`.
//!
//! Use [`zstd_compress`] and [`zstd_decompress_bounded`] for byte buffers
//! such as R raw vectors. For files and other streams, [`zstd_compress_stream`]
//! and [`zstd_decompress_stream`] copy between [`std::io::Read`] and [`std::io::Write`].
//! Both stream helpers return the number of bytes written. Flush buffered
//! writers yourself to catch any final I/O errors.
//!
//! # Features
//!
//! Enable this module with the `zstd` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["zstd"] }
//! ```
//!
//! # Build note
//!
//! `zstd` compiles the bundled zstd C library via `zstd-sys` (the `cc` crate
//! with pregenerated bindings). No cmake or pkg-config is required; the C
//! toolchain R already mandates is sufficient.
//!
//! # Compression levels
//!
//! [`zstd::compression_level_range()`] includes negative levels for faster compression.
//! Level `0` selects [`zstd::DEFAULT_COMPRESSION_LEVEL`].
//! Out-of-range levels return an error.
//!
//! # Output limits
//!
//! The limit counts decoded bytes across all concatenated frames. It does
//! not bound compressed input, the decoder's working memory or spare capacity
//! in the output buffer. [`zstd_decompress`] has no limit. Use it only with
//! data of known, manageable decompressed size.
//!
//! # Example
//!
//! ```
//! use miniextendr_api::prelude::{zstd_compress_stream, zstd_decompress_stream};
//!
//! let mut frame = Vec::new();
//! zstd_compress_stream(&b"hello"[..], &mut frame, 0)?;
//! let mut output = Vec::new();
//! let written = zstd_decompress_stream(&frame[..], &mut output, 5)?;
//! assert_eq!(written, 5);
//! assert_eq!(output, b"hello");
//! # Ok::<(), std::io::Error>(())
//! ```

use std::io::{self, Read, Write};
pub use zstd::DEFAULT_COMPRESSION_LEVEL;
pub use zstd::compression_level_range;

// region: Core compression functions

fn validate_level(level: i32) -> Result<(), String> {
    let range = compression_level_range();
    if level != 0 && !range.contains(&level) {
        return Err(format!(
            "zstd compression level {level} out of range {}..={} (0 = default)",
            range.start(),
            range.end()
        ));
    }
    Ok(())
}

/// Compress a byte buffer with zstd at the given level.
///
/// `level == 0` selects zstd's default level (3). Other values must fall in
/// [`compression_level_range()`].
///
/// # Errors
///
/// Returns an error if the level is out of range or compression fails.
pub fn zstd_compress(data: &[u8], level: i32) -> Result<Vec<u8>, String> {
    validate_level(level)?;
    zstd::stream::encode_all(data, level).map_err(|e| format!("zstd compression failed: {e}"))
}

/// Decompress all zstd frames into a byte buffer without an output limit.
///
/// Use [`zstd_decompress_bounded`] when the decompressed size is unknown.
///
/// # Errors
///
/// Returns an error if the input is not valid zstd data.
pub fn zstd_decompress(data: &[u8]) -> Result<Vec<u8>, String> {
    zstd::stream::decode_all(data).map_err(|e| format!("zstd decompression failed: {e}"))
}

/// Decompress all zstd frames into at most `max_output` bytes.
///
/// The buffer grows as bytes are decoded. An exact fit succeeds, including
/// an empty frame at a zero limit.
///
/// # Errors
///
/// Invalid input or output exceeding the limit returns an error without a
/// partial buffer.
pub fn zstd_decompress_bounded(data: &[u8], max_output: usize) -> Result<Vec<u8>, String> {
    let limit = u64::try_from(max_output).map_err(|e| format!("invalid zstd output limit: {e}"))?;
    let mut output = Vec::new();
    zstd_decompress_stream(data, &mut output, limit)
        .map_err(|e| format!("zstd decompression failed: {e}"))?;
    Ok(output)
}
// endregion

// region: Streaming I/O

/// Compress `reader` through EOF as one zstd frame and return the compressed
/// byte count. Accepts the same levels as [`zstd_compress`].
///
/// # Errors
///
/// An invalid level returns [`io::ErrorKind::InvalidInput`] before any I/O.
/// Compression and I/O errors can leave a partial frame in `writer`.
pub fn zstd_compress_stream(
    reader: impl Read,
    writer: &mut (impl Write + ?Sized),
    level: i32,
) -> io::Result<u64> {
    validate_level(level).map_err(|e| io::Error::new(io::ErrorKind::InvalidInput, e))?;
    let mut encoder = zstd::stream::read::Encoder::new(reader, level)?;
    io::copy(&mut encoder, writer)
}

/// Decompress all zstd frames through EOF and return the decoded byte count.
///
/// At most `max_output` bytes are written, even on failure. An exact fit
/// succeeds, including an empty frame at a zero limit.
///
/// # Errors
///
/// Excess output returns [`io::ErrorKind::InvalidData`]. Decoding and I/O
/// errors propagate. On any error, `writer` may already contain a prefix.
pub fn zstd_decompress_stream(
    reader: impl Read,
    writer: &mut (impl Write + ?Sized),
    max_output: u64,
) -> io::Result<u64> {
    let mut decoder = zstd::stream::read::Decoder::new(reader)?;
    let written = io::copy(&mut decoder.by_ref().take(max_output), writer)?;
    // At the limit, probe for EOF without sending an extra byte to the writer.
    if written == max_output && io::copy(&mut decoder.take(1), &mut io::sink())? != 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            format!("decoded output exceeds the limit of {max_output} bytes"),
        ));
    }
    Ok(written)
}
// endregion

// region: Unit tests

#[cfg(test)]
mod tests;
// endregion
