//! Borsh adapter tests -- binary serialization via R raw vectors.

use miniextendr_api::borsh_impl::{borsh_from_raw, borsh_to_raw};
use miniextendr_api::condition::RError;
use miniextendr_api::{Borsh, IntoR, RBorshOps, TryFromSexp, miniextendr};

/// Test roundtripping a double vector through Borsh serialization and deserialization.
/// @param values Numeric vector to serialize.
#[miniextendr]
pub fn borsh_roundtrip_doubles(values: Vec<f64>) -> Result<Vec<f64>, RError> {
    let raw = borsh_to_raw(&values)?;
    borsh_from_raw(raw).map_err(RError::from)
}

/// Test roundtripping a string through the Borsh SEXP wrapper conversion path.
/// @param input String to serialize.
#[miniextendr]
pub fn borsh_roundtrip_string(input: String) -> Result<String, RError> {
    let sexp = Borsh(input).try_into_sexp()?;
    let Borsh(recovered) = Borsh::<String>::try_from_sexp(sexp)?;
    Ok(recovered)
}

/// Test Borsh serialized byte length of a tuple (i32, String, bool).
#[miniextendr]
pub fn borsh_tuple_size() -> Result<i32, RError> {
    let value: (i32, String, bool) = (42, "hello".to_string(), true);
    i32::try_from(value.borsh_size()?).map_err(RError::from)
}

fn roundtrip<T: RBorshOps>(value: &T) -> Result<T, RError> {
    let bytes = value.borsh_serialize()?;
    T::borsh_deserialize(&bytes).map_err(RError::new)
}

/// Test roundtripping a nested structure through Borsh serialization.
#[miniextendr]
pub fn borsh_nested_roundtrip() -> Result<bool, RError> {
    let original: Vec<(String, Vec<u8>)> = vec![
        ("alpha".to_string(), vec![1, 2, 3]),
        ("beta".to_string(), vec![4, 5]),
    ];
    Ok(roundtrip(&original)? == original)
}

/// Test that deserializing invalid bytes returns an error message.
#[miniextendr]
pub fn borsh_invalid_data() -> String {
    let bad: &[u8] = &[0xff, 0xff];
    match <String as RBorshOps>::borsh_deserialize(bad) {
        Ok(_) => "unexpected success".to_string(),
        Err(e) => e,
    }
}

/// Test roundtripping Option<i32> values (Some and None) through Borsh.
#[miniextendr]
pub fn borsh_option_roundtrip() -> Result<bool, RError> {
    let some_val: Option<i32> = Some(99);
    let none_val: Option<i32> = None;
    Ok(roundtrip(&some_val)? == some_val && roundtrip(&none_val)? == none_val)
}

// region: Upstream example-derived fixtures

/// Test roundtripping a HashMap<String, i32> through Borsh.
#[miniextendr]
pub fn borsh_hashmap_roundtrip() -> Result<bool, RError> {
    use std::collections::HashMap;
    let mut original = HashMap::new();
    original.insert("alpha".to_string(), 1i32);
    original.insert("beta".to_string(), 2);
    original.insert("gamma".to_string(), 3);
    Ok(roundtrip(&original)? == original)
}

/// Test roundtripping a Vec<bool> through Borsh.
#[miniextendr]
pub fn borsh_vec_bool_roundtrip() -> Result<bool, RError> {
    let original = vec![true, false, true, true, false];
    Ok(roundtrip(&original)? == original)
}

// endregion
