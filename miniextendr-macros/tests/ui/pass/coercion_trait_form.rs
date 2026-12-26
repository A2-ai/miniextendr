//! Compile-pass test for `#[miniextendr] impl RCoerce* for T` (#3016): every
//! way to name the trait and the type, and the attribute methods that must
//! compile whether or not they can implement the trait.

#![allow(dead_code)]
#![deny(warnings)]

use miniextendr_api::{ExternalPtr, List, SEXP, miniextendr};

#[derive(ExternalPtr)]
pub struct Person {
    name: String,
    age: i32,
}

#[miniextendr(s3)]
impl Person {
    pub fn new(name: String, age: i32) -> Self {
        Self { name, age }
    }

    /// An ordinary method with the name of a trait's.
    pub fn as_character(&self) -> i32 {
        self.age
    }
}

// region: the trait's import paths

mod from_module {
    use miniextendr_api::r_coerce::RCoerceCharacter;
    use miniextendr_api::{RCoerceError, miniextendr};

    #[miniextendr]
    impl RCoerceCharacter for super::Person {
        /// The borrowed name.
        fn as_character(&self) -> Result<&str, RCoerceError> {
            Ok(&self.name)
        }
    }
}

mod from_root {
    use miniextendr_api::{RCoerceError, RCoerceNumeric, miniextendr};

    #[miniextendr(strict, call = none)]
    impl RCoerceNumeric for crate::Person {
        fn as_numeric(&self) -> Result<Vec<f64>, RCoerceError> {
            Ok(vec![f64::from(self.age)])
        }
    }
}

mod from_prelude {
    use super::Person;
    use miniextendr_api::prelude::*;

    #[miniextendr(noexport)]
    impl RCoerceLogical for Person {
        fn as_logical(&self) -> Result<bool, RCoerceError> {
            Ok(self.age >= 18)
        }
    }
}

mod by_path {
    #[miniextendr_api::miniextendr]
    impl miniextendr_api::r_coerce::RCoerceTibble for super::Person {
        fn as_tibble(&self) -> Result<miniextendr_api::List, miniextendr_api::RCoerceError> {
            Err("none".into())
        }
    }
}

mod alias {
    pub use miniextendr_api::RCoerceInteger as WholeNumber;
}

type Converted<T> = Result<T, miniextendr_api::RCoerceError>;

#[miniextendr]
impl alias::WholeNumber for Person {
    #[miniextendr(check_interrupt, lifecycle = "deprecated")]
    fn as_integer(&self) -> Converted<i32> {
        Ok(self.age)
    }
}
// endregion

// region: other items around the impl

/// A user's own `#[miniextendr]` trait of the same name is that trait.
mod own_trait {
    use miniextendr_api::{ExternalPtr, miniextendr};

    #[miniextendr]
    pub trait RCoerceList {
        fn count(&self) -> i32;
    }

    #[derive(ExternalPtr)]
    pub struct Basket {
        fruit: i32,
    }

    #[miniextendr(env)]
    impl Basket {
        pub fn new(fruit: i32) -> Self {
            Self { fruit }
        }
    }

    #[miniextendr(env)]
    impl RCoerceList for Basket {
        fn count(&self) -> i32 {
            self.fruit
        }
    }
}

macro_rules! list_of {
    ($ty:ty, $field:ident) => {
        #[miniextendr]
        impl miniextendr_api::RCoerceList for $ty {
            fn as_list(&self) -> Result<List, miniextendr_api::RCoerceError> {
                Ok(miniextendr_api::IntoList::into_list(vec![self.$field.clone()]))
            }
        }
    };
}
list_of!(Person, name);

#[cfg(any())]
#[miniextendr]
impl miniextendr_api::RCoerceRaw for Person {
    fn as_raw(&self) -> Missing {}
}

#[miniextendr]
#[cfg(any())]
impl miniextendr_api::RCoerceRaw for Person {
    fn as_raw(&self) -> Missing {}
}

/// An impl for Rust alone needs no `#[miniextendr]`.
impl miniextendr_api::RCoerceComplex for Person {
    fn as_complex(
        &self,
    ) -> Result<impl miniextendr_api::IntoR, miniextendr_api::RCoerceError> {
        Ok(f64::from(self.age))
    }
}

/// The traits work as bounds, and the concrete type keeps the impl's.
fn both<T: miniextendr_api::RCoerceCharacter>(x: &T, person: &Person) -> Converted<String> {
    use miniextendr_api::{IntoR as _, RCoerceCharacter};
    let _: SEXP = x.as_character()?.into_sexp();
    let name: &str = RCoerceCharacter::as_character(person)?;
    Ok(name.to_string())
}
// endregion

// region: attribute methods the trait can't take as they are

#[derive(ExternalPtr, Clone)]
pub struct Odd {
    values: Vec<i32>,
}

#[miniextendr(env)]
impl Odd {
    pub fn new(values: Vec<i32>) -> Self {
        Self { values }
    }

    #[miniextendr(as = "vector")]
    pub fn itself(&self) -> Result<Self, miniextendr_api::RCoerceError> {
        Ok(self.clone())
    }

    #[miniextendr(as = "function")]
    pub fn nothing(&self) -> Result<(), miniextendr_api::RCoerceError> {
        Ok(())
    }

    #[miniextendr(as = "list")]
    pub fn plain(&self) -> List {
        miniextendr_api::IntoList::into_list(self.values.clone())
    }

    #[miniextendr(as = "raw")]
    pub fn named_lifetime<'a>(&'a self) -> Result<&'a [i32], miniextendr_api::RCoerceError> {
        Ok(&self.values)
    }

    #[miniextendr(as = "integer")]
    pub fn hidden(&self) -> miniextendr_api::Invisible<Result<i32, miniextendr_api::RCoerceError>> {
        miniextendr_api::Invisible(Ok(1))
    }

    #[miniextendr(as = "numeric", rng)]
    pub fn drawn(&self, rng: &miniextendr_api::RngGuard) -> Result<f64, miniextendr_api::RCoerceError> {
        Ok(rng.unif_rand())
    }

    #[miniextendr(as = "double", strict)]
    #[cfg(any())]
    pub fn left_out(&self) -> Result<f64, miniextendr_api::RCoerceError> {
        Ok(0.0)
    }

    #[miniextendr(as = "complex", strict)]
    pub fn wide(&self) -> Result<i64, miniextendr_api::RCoerceError> {
        Ok(1)
    }

    #[miniextendr(as = "array", wrap = "s3")]
    pub fn wrapped(&self) -> Result<Odd, miniextendr_api::RCoerceError> {
        Ok(self.clone())
    }

    #[miniextendr(as = "logical")]
    pub fn other_error(&self) -> Result<bool, String> {
        Ok(true)
    }

    #[miniextendr(as = "data.frame")]
    pub fn with_argument(&self, wide: bool) -> Result<List, miniextendr_api::RCoerceError> {
        let _ = wide;
        Err("none".into())
    }

    #[miniextendr(as = "matrix")]
    pub fn grows(&mut self) -> Result<i32, miniextendr_api::RCoerceError> {
        self.values.push(1);
        Ok(1)
    }
}
// endregion

fn main() {}
