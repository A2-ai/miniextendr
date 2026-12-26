//! The class of a type is defined by its own impl block, so an `RCoerce*` impl
//! takes no option about it, and no second name for its method.

use miniextendr_api::prelude::*;

#[derive(ExternalPtr)]
pub struct Person {
    name: String,
}

#[miniextendr(r6)]
impl RCoerceCharacter for Person {
    fn as_character(&self) -> Result<String, RCoerceError> {
        Ok(self.name.clone())
    }
}

#[miniextendr(class = "person")]
impl RCoerceList for Person {
    fn as_list(&self) -> Result<List, RCoerceError> {
        Err("none".into())
    }
}

#[miniextendr(noexport, blanket)]
impl RCoerceNumeric for Person {
    fn as_numeric(&self) -> Result<f64, RCoerceError> {
        Ok(1.0)
    }
}

#[miniextendr]
impl RCoerceInteger for Person {
    #[miniextendr(as = "integer")]
    fn as_integer(&self) -> Result<i32, RCoerceError> {
        Ok(1)
    }
}

#[miniextendr]
impl RCoerceLogical for Person {
    #[miniextendr(r_name = "is_person")]
    fn as_logical(&self) -> Result<bool, RCoerceError> {
        Ok(true)
    }
}

fn main() {}
