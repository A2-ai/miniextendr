use super::*;

#[test]
fn roundtrip() {
    let data: Vec<u8> = (0u8..=255).cycle().take(10_000).collect();
    let compressed = zstd_compress(&data, 3).unwrap();
    assert!(compressed.len() < data.len());
    assert_eq!(zstd_decompress(&compressed).unwrap(), data);
}

#[test]
fn roundtrip_empty() {
    let compressed = zstd_compress(&[], 1).unwrap();
    assert_eq!(zstd_decompress(&compressed).unwrap(), Vec::<u8>::new());
}

#[test]
fn level_zero_is_default() {
    let data = b"hello hello hello hello";
    assert_eq!(
        zstd_decompress(&zstd_compress(data, 0).unwrap()).unwrap(),
        data.to_vec()
    );
}

#[test]
fn level_bounds() {
    let range = compression_level_range();
    // Range is -131072..=22 in zstd 0.13 (negative = fast levels)
    assert!(zstd_compress(b"x", *range.start()).is_ok());
    assert!(zstd_compress(b"x", *range.end()).is_ok());
    // Beyond max level
    assert!(zstd_compress(b"x", range.end() + 1).is_err());
    // Below min level
    assert!(zstd_compress(b"x", range.start() - 1).is_err());
}

#[test]
fn decompress_garbage_errors() {
    assert!(zstd_decompress(&[0xDE, 0xAD, 0xBE, 0xEF]).is_err());
}

#[test]
fn bounded_buffer_accepts_exact_fit_without_reserving_the_limit() {
    let data = vec![42; 256 * 1024];
    let frame = zstd_compress(&data, 0).unwrap();
    assert_eq!(zstd_decompress_bounded(&frame, data.len()).unwrap(), data);
    assert_eq!(zstd_decompress_bounded(&frame, usize::MAX).unwrap(), data);
    let error = zstd_decompress_bounded(&frame, data.len() - 1).unwrap_err();
    assert!(
        error.contains("exceeds the limit of 262143 bytes"),
        "{error}"
    );
}

#[test]
fn zero_limit_requires_valid_empty_output() {
    let mut frame = Vec::new();
    zstd_compress_stream(io::empty(), &mut frame, 0).unwrap();
    assert!(zstd_decompress_bounded(&frame, 0).unwrap().is_empty());
    assert!(zstd_decompress_bounded(&[], 0).is_err());
    assert!(zstd_decompress_bounded(b"garbage", 0).is_err());

    let frame = zstd_compress(b"x", 1).unwrap();
    let mut output = Vec::new();
    let error = zstd_decompress_stream(&frame[..], &mut output, 0).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert!(output.is_empty());
}

#[test]
fn limit_spans_all_frames_and_never_overshoots_the_writer() {
    let mut frames = zstd_compress(b"abc", 1).unwrap();
    frames.extend(zstd_compress(b"def", 1).unwrap());
    frames.extend(zstd_compress(b"", 1).unwrap());
    assert_eq!(zstd_decompress_bounded(&frames, 6).unwrap(), b"abcdef");
    assert!(zstd_decompress_bounded(&frames, 3).is_err());

    let mut output = Vec::new();
    let error = zstd_decompress_stream(&frames[..], &mut output, 5).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    assert_eq!(output, b"abcde");
}

#[test]
fn exact_fit_still_checks_the_rest_of_the_stream() {
    let mut frames = zstd_compress(b"abc", 1).unwrap();
    let mut truncated = zstd_compress(b"def", 1).unwrap();
    truncated.pop();
    assert!(zstd_decompress_bounded(&truncated, 3).is_err());
    frames.extend(truncated);
    assert!(zstd_decompress_bounded(&frames, 3).is_err());
    assert!(zstd_decompress_bounded(&frames, 6).is_err());
}

#[test]
fn streaming_roundtrip_counts_bytes_written() {
    let mut frame = Vec::new();
    let source = io::repeat(7).take(500_000);
    let count = zstd_compress_stream(source, &mut frame, -1).unwrap();
    assert_eq!(usize::try_from(count).unwrap(), frame.len());
    let mut output = Vec::new();
    let count = zstd_decompress_stream(&frame[..], &mut output, u64::MAX).unwrap();
    assert_eq!(count, 500_000);
    assert_eq!(output, vec![7; 500_000]);
}

#[test]
fn streaming_rejects_bad_levels_before_io() {
    let mut input = &b"abc"[..];
    let mut output = Vec::new();
    let level = compression_level_range().end() + 1;
    let error = zstd_compress_stream(&mut input, &mut output, level).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidInput);
    assert_eq!(input, b"abc");
    assert!(output.is_empty());
}

#[test]
fn streaming_propagates_io_errors_even_at_the_limit() {
    struct BrokenReader;
    impl Read for BrokenReader {
        fn read(&mut self, _: &mut [u8]) -> io::Result<usize> {
            Err(io::ErrorKind::ConnectionReset.into())
        }
    }

    let error = zstd_compress_stream(BrokenReader, &mut io::sink(), 0).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);

    let frame = zstd_compress(b"abc", 1).unwrap();
    let mut output = Vec::new();
    let error = zstd_decompress_stream(frame[..].chain(BrokenReader), &mut output, 3).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::ConnectionReset);
    assert_eq!(output, b"abc");

    let mut full = &mut [][..];
    let error = zstd_compress_stream(io::empty(), &mut full, 1).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WriteZero);
    let error = zstd_decompress_stream(&frame[..], &mut full, 3).unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::WriteZero);
}
