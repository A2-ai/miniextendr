use super::*;

#[test]
fn test_blake3_empty() {
    // Official BLAKE3 test vector for empty input
    assert_eq!(
        blake3_str(""),
        "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
    );
}

#[test]
fn test_blake3_bytes_len_and_hex_agreement() {
    let raw = blake3_bytes(b"abc");
    assert_eq!(raw.len(), 32);
    let hex: String = raw.iter().map(|b| format!("{b:02x}")).collect();
    assert_eq!(hex, blake3_str("abc"));
}

#[test]
fn test_blake3_deterministic_and_distinct() {
    assert_eq!(blake3_str("hello"), blake3_str("hello"));
    assert_ne!(blake3_str("hello"), blake3_str("world"));
}

#[test]
fn test_blake3_str_vec() {
    let hashes = blake3_str_vec(&["a", "b"]);
    assert_eq!(hashes.len(), 2);
    assert_eq!(hashes[0].len(), 64);
    assert_ne!(hashes[0], hashes[1]);
}

// The values below come from the official vectors: `test_vectors/test_vectors.json`
// in the BLAKE3-team/BLAKE3 repository. The file's digests are extended output;
// these are their first 32 bytes. The input of length n is the first n bytes of
// the repeating sequence 0, 1, ..., 250.
const VECTOR_KEY: &[u8; 32] = b"whats the Elvish word for friend";
const VECTOR_CONTEXT: &str = "BLAKE3 2019-12-27 16:29:52 test vectors context";
/// Input length, `hash`, `keyed_hash`, `derive_key`.
const VECTORS: [(usize, &str, &str, &str); 5] = [
    (
        0,
        "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262",
        "92b2b75604ed3c761f9d6f62392c8a9227ad0ea3f09573e783f1498a4ed60d26",
        "2cc39783c223154fea8dfb7c1b1660f2ac2dcbd1c1de8277b0b0dd39b7e50d7d",
    ),
    (
        1,
        "2d3adedff11b61f14c886e35afa036736dcd87a74d27b5c1510225d0f592e213",
        "6d7878dfff2f485635d39013278ae14f1454b8c0a3a2d34bc1ab38228a80c95b",
        "b3e2e340a117a499c6cf2398a19ee0d29cca2bb7404c73063382693bf66cb06c",
    ),
    (
        1023,
        "10108970eeda3eb932baac1428c7a2163b0e924c9a9e25b35bba72b28f70bd11",
        "c951ecdf03288d0fcc96ee3413563d8a6d3589547f2c2fb36d9786470f1b9d6e",
        "74a16c1c3d44368a86e1ca6df64be6a2f64cce8f09220787450722d85725dea5",
    ),
    (
        1024,
        "42214739f095a406f3fc83deb889744ac00df831c10daa55189b5d121c855af7",
        "75c46f6f3d9eb4f55ecaaee480db732e6c2105546f1e675003687c31719c7ba4",
        "7356cd7720d5b66b6d0697eb3177d9f8d73a4a5c5e968896eb6a689684302706",
    ),
    (
        1025,
        "d00278ae47eb27b34faecf67b4fe263f82d5412916c1ffd97c8cb7fb814b8444",
        "357dc55de0c7e382c900fd6e320acc04146be01db6a8ce7210b7189bd664ea69",
        "effaa245f065fbf82ac186839a249707c3bddf6d3fdda22d1b95a3c970379bcb",
    ),
];

fn vector_input(len: usize) -> Vec<u8> {
    (0..=250u8).cycle().take(len).collect()
}

#[test]
fn test_blake3_official_vectors() {
    for (len, hash, keyed_hash, derive_key) in VECTORS {
        let input = vector_input(len);
        assert_eq!(blake3_hex(&input), hash, "hash, length {len}");
        assert_eq!(
            blake3_keyed_hex(VECTOR_KEY, &input).as_deref(),
            Ok(keyed_hash),
            "keyed_hash, length {len}"
        );
        assert_eq!(
            blake3_keyed_bytes(VECTOR_KEY, &input).unwrap(),
            Hash::from_hex(keyed_hash).unwrap().as_bytes(),
            "keyed_hash bytes, length {len}"
        );
        assert_eq!(
            blake3_derive_key(VECTOR_CONTEXT, &input),
            Hash::from_hex(derive_key).unwrap().as_bytes(),
            "derive_key, length {len}"
        );
    }
}

#[test]
fn test_blake3_keyed_str_forms_agree() {
    let expected = blake3_keyed_hex(VECTOR_KEY, "h\u{e9}llo".as_bytes()).unwrap();
    assert_eq!(
        blake3_keyed_str(VECTOR_KEY, "h\u{e9}llo").unwrap(),
        expected
    );
    assert_eq!(
        blake3_keyed_str_vec(VECTOR_KEY, &["h\u{e9}llo", ""]).unwrap(),
        [expected, VECTORS[0].2.to_string()]
    );
}

#[test]
fn test_blake3_keyed_rejects_wrong_key_length() {
    for len in [0, 31, 33] {
        let key = vec![b'k'; len];
        let expected = format!("BLAKE3 key must be exactly 32 bytes, got {len}");
        assert_eq!(blake3_keyed_str(&key, "a").unwrap_err(), expected);
        assert_eq!(blake3_keyed_hex(&key, b"a").unwrap_err(), expected);
        assert_eq!(blake3_keyed_bytes(&key, b"a").unwrap_err(), expected);
        assert_eq!(blake3_keyed_str_vec(&key, &["a"]).unwrap_err(), expected);
        assert_eq!(blake3_keyed_str_vec(&key, &[]).unwrap_err(), expected);
    }
}

#[test]
fn test_blake3_modes_differ() {
    let plain = blake3_bytes(b"abc");
    let keyed = blake3_keyed_bytes(VECTOR_KEY, b"abc").unwrap();
    let derived = blake3_derive_key(VECTOR_CONTEXT, b"abc");
    assert_ne!(plain, keyed);
    assert_ne!(plain, derived);
    assert_ne!(keyed, derived);
    assert_ne!(derived, blake3_derive_key("another context", b"abc"));
    assert_ne!(keyed, blake3_keyed_bytes(&[0; 32], b"abc").unwrap());
}
