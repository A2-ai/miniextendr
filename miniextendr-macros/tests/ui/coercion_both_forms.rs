//! One `as.<class>()` method per class: rustc names both places, the `as`
//! option and the trait impl, in whatever modules they are.

use miniextendr_api::prelude::*;

#[derive(ExternalPtr)]
pub struct Person {
    name: String,
}

#[miniextendr(s3)]
impl Person {
    #[miniextendr(as = "character")]
    pub fn text(&self) -> Result<String, RCoerceError> {
        Ok(self.name.clone())
    }

    // One R generic, `as.double()`.
    #[miniextendr(as = "numeric")]
    pub fn age(&self) -> Result<f64, RCoerceError> {
        Ok(36.0)
    }

    #[miniextendr(as = "double")]
    pub fn height(&self) -> Result<f64, RCoerceError> {
        Ok(1.65)
    }
}

mod elsewhere {
    use miniextendr_api::prelude::*;

    #[miniextendr]
    impl RCoerceCharacter for super::Person {
        fn as_character(&self) -> Result<String, RCoerceError> {
            Ok("someone".to_string())
        }
    }
}

fn main() {}
