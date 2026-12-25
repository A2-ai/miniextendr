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

// region: serde_json::Value inside a Borsh struct (upstream `serde_json_value.rs`)

#[cfg(feature = "serde_json")]
mod json_document {
    use borsh::io::{self, ErrorKind, Read, Write};
    use borsh::{BorshDeserialize, BorshSerialize};
    use miniextendr_api::condition::RError;
    use miniextendr_api::serde_impl::{JsonValue, serde_json::Number};
    use miniextendr_api::{Borsh, miniextendr};

    /// A JSON value as Borsh: one tag byte, then the value.
    #[derive(BorshSerialize, BorshDeserialize)]
    struct Json(#[borsh(serialize_with = "write_json", deserialize_with = "read_json")] JsonValue);

    /// A struct with a JSON field, as a package would store it.
    #[derive(BorshSerialize, BorshDeserialize)]
    pub struct Document {
        name: String,
        body: Json,
    }

    fn write_len<W: Write>(len: usize, writer: &mut W) -> io::Result<()> {
        u32::try_from(len)
            .map_err(|_| ErrorKind::InvalidData)?
            .serialize(writer)
    }

    fn write_json<W: Write>(value: &JsonValue, writer: &mut W) -> io::Result<()> {
        match value {
            JsonValue::Null => 0_u8.serialize(writer),
            JsonValue::Bool(b) => (1_u8, *b).serialize(writer),
            JsonValue::Number(n) => {
                if let Some(u) = n.as_u64() {
                    (2_u8, u).serialize(writer)
                } else if let Some(i) = n.as_i64() {
                    (3_u8, i).serialize(writer)
                } else {
                    let f = n.as_f64().ok_or(ErrorKind::InvalidData)?;
                    (4_u8, f).serialize(writer)
                }
            }
            JsonValue::String(s) => {
                5_u8.serialize(writer)?;
                s.serialize(writer)
            }
            JsonValue::Array(items) => {
                6_u8.serialize(writer)?;
                write_len(items.len(), writer)?;
                items.iter().try_for_each(|item| write_json(item, writer))
            }
            JsonValue::Object(fields) => {
                7_u8.serialize(writer)?;
                write_len(fields.len(), writer)?;
                fields.iter().try_for_each(|(key, value)| {
                    key.serialize(writer)?;
                    write_json(value, writer)
                })
            }
        }
    }

    fn read_json<R: Read>(reader: &mut R) -> io::Result<JsonValue> {
        Ok(match u8::deserialize_reader(reader)? {
            0 => JsonValue::Null,
            1 => JsonValue::Bool(bool::deserialize_reader(reader)?),
            2 => JsonValue::Number(u64::deserialize_reader(reader)?.into()),
            3 => JsonValue::Number(i64::deserialize_reader(reader)?.into()),
            4 => Number::from_f64(f64::deserialize_reader(reader)?)
                .map(JsonValue::Number)
                .ok_or(ErrorKind::InvalidData)?,
            5 => JsonValue::String(String::deserialize_reader(reader)?),
            6 => (0..u32::deserialize_reader(reader)?)
                .map(|_| read_json(reader))
                .collect::<io::Result<_>>()?,
            7 => (0..u32::deserialize_reader(reader)?)
                .map(|_| Ok((String::deserialize_reader(reader)?, read_json(reader)?)))
                .collect::<io::Result<_>>()
                .map(JsonValue::Object)?,
            tag => {
                return Err(io::Error::new(
                    ErrorKind::InvalidData,
                    format!("{tag} is not a JSON tag"),
                ));
            }
        })
    }

    /// Write a named JSON value as Borsh bytes.
    /// @param name Name stored next to the value.
    /// @param json JSON text.
    #[miniextendr]
    pub fn borsh_json_write(name: String, json: &str) -> Result<Borsh<Document>, RError> {
        let body = Json(json.parse::<JsonValue>()?);
        Ok(Borsh(Document { name, body }))
    }

    /// Read the bytes of `borsh_json_write()` back, as the name and JSON text.
    /// @param bytes Raw vector.
    #[miniextendr]
    pub fn borsh_json_read(bytes: Borsh<Document>) -> [String; 2] {
        let Borsh(Document { name, body }) = bytes;
        [name, body.0.to_string()]
    }
}

// endregion
