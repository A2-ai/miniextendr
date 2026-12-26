//! A method that doesn't have the trait's signature: one error each, rustc's
//! unless `#[miniextendr]` knows what to write instead.

use miniextendr_api::prelude::*;

#[derive(ExternalPtr)]
pub struct Person {
    name: String,
}

#[miniextendr]
impl RCoerceDataFrame for Person {
    fn as_data_frame(&self, wide: bool) -> Result<List, RCoerceError> {
        let _ = wide;
        Err("none".into())
    }
}

#[miniextendr]
impl RCoerceCharacter for Person {
    fn as_character(&self) -> String {
        self.name.clone()
    }
}

#[miniextendr]
impl RCoerceInteger for Person {
    fn as_integer(&mut self) -> Result<i32, RCoerceError> {
        Ok(1)
    }
}

#[miniextendr]
impl RCoerceList for Person {}

pub struct NotConvertible;

#[miniextendr]
impl RCoerceVector for Person {
    fn as_vector(&self) -> Result<NotConvertible, RCoerceError> {
        Ok(NotConvertible)
    }
}

fn main() {}
