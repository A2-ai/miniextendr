//! A trait that only shares its name with an `RCoerce*` trait is not taken
//! for it, not even next to a glob import that brings the hidden macro of the
//! real one into scope.

use miniextendr_api::prelude::*;

#[derive(ExternalPtr)]
pub struct Person {
    name: String,
}

pub trait RCoerceCharacter {
    fn as_character(&self) -> Result<String, RCoerceError>;
}

#[miniextendr]
impl RCoerceCharacter for Person {
    fn as_character(&self) -> Result<String, RCoerceError> {
        Ok(self.name.clone())
    }
}

fn main() {}
