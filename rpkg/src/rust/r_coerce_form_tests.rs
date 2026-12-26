//! `as.<class>()` methods in both forms: `#[miniextendr(as = "...")]` on a
//! method of the class, and `#[miniextendr] impl RCoerce* for T` (#3016).
//!
//! For each class system one type uses the attribute and one the traits, with
//! the same bodies, so `test-r-coerce-forms.R` can compare their R methods and
//! what they return. Further types cover S7 inheritance, a renamed class, the
//! `noexport` settings, and an impl in another module than its class.

use miniextendr_api::prelude::*;

macro_rules! both_forms {
    ($system:ident, $attribute:ident, $by_trait:ident) => {
        /// A person whose class has `as = "..."` methods.
        #[derive(ExternalPtr)]
        pub struct $attribute {
            name: String,
            age: i32,
        }

        /// A person with an `as.<class>()` method per attribute.
        #[miniextendr($system, internal)]
        impl $attribute {
            /// @param name A name.
            /// @param age Age in years. A negative one can't be converted.
            pub fn new(name: String, age: i32) -> Self {
                Self { name, age }
            }

            /// Name and age as text.
            #[miniextendr(as = "character")]
            pub fn coerced_text(&self) -> Result<String, RCoerceError> {
                Ok(format!("{} ({})", self.name, self.age))
            }

            /// Age in years.
            #[miniextendr(as = "numeric")]
            pub fn coerced_age(&self) -> Result<f64, RCoerceError> {
                u8::try_from(self.age)
                    .map(f64::from)
                    .map_err(|_| RCoerceError::InvalidData {
                        message: format!("{} is not an age", self.age),
                    })
            }
        }

        /// The same person, whose type implements the `RCoerce*` traits.
        #[derive(ExternalPtr)]
        pub struct $by_trait {
            name: String,
            age: i32,
        }

        /// A person with an `as.<class>()` method per trait.
        #[miniextendr($system, internal)]
        impl $by_trait {
            /// @param name A name.
            /// @param age Age in years. A negative one can't be converted.
            pub fn new(name: String, age: i32) -> Self {
                Self { name, age }
            }
        }

        #[miniextendr]
        impl RCoerceCharacter for $by_trait {
            /// Name and age as text.
            fn as_character(&self) -> Result<String, RCoerceError> {
                Ok(format!("{} ({})", self.name, self.age))
            }
        }

        #[miniextendr]
        impl RCoerceNumeric for $by_trait {
            /// Age in years.
            fn as_numeric(&self) -> Result<f64, RCoerceError> {
                u8::try_from(self.age)
                    .map(f64::from)
                    .map_err(|_| RCoerceError::InvalidData {
                        message: format!("{} is not an age", self.age),
                    })
            }
        }
    };
}

both_forms!(s3, CoerceAttrS3, CoerceTraitS3);
both_forms!(env, CoerceAttrEnv, CoerceTraitEnv);
both_forms!(r6, CoerceAttrR6, CoerceTraitR6);
both_forms!(s4, CoerceAttrS4, CoerceTraitS4);
both_forms!(s7, CoerceAttrS7, CoerceTraitS7);

// region: S7 inheritance

/// A child of an S7 class with conversions, with one conversion of its own.
#[derive(ExternalPtr)]
pub struct CoerceChildS7 {
    school: String,
}

/// A child, converted by its own method and not its parent's.
#[miniextendr(s7(parent = "CoerceAttrS7"), internal)]
impl CoerceChildS7 {
    /// @param school The child's school.
    pub fn new(school: String) -> Self {
        Self { school }
    }
}

#[miniextendr]
impl RCoerceCharacter for CoerceChildS7 {
    /// The school instead of name and age.
    fn as_character(&self) -> Result<String, RCoerceError> {
        Ok(format!("pupil of {}", self.school))
    }
}
// endregion

// region: class names and exports

/// A type whose R class has another name.
#[derive(ExternalPtr)]
pub struct CoerceRenamed {
    days: i32,
}

/// A class with a name of its own.
#[miniextendr(s7, class = "CoerceRenamedClass", internal)]
impl CoerceRenamed {
    /// @param days Days.
    pub fn new(days: i32) -> Self {
        Self { days }
    }

    /// Days as text.
    #[miniextendr(as = "character")]
    pub fn renamed_text(&self) -> String {
        format!("{} days", self.days)
    }
}

/// A method on the page of the class, named by the class's R name.
#[miniextendr]
impl RCoerceInteger for CoerceRenamed {
    /// Days as a number.
    ///
    /// @rdname CoerceRenamedClass
    fn as_integer(&self) -> Result<i32, RCoerceError> {
        Ok(self.days)
    }
}

/// A type of a `noexport` S7 class.
#[derive(ExternalPtr)]
pub struct CoerceHiddenS7 {
    days: i32,
}

#[miniextendr(s7, noexport)]
impl CoerceHiddenS7 {
    pub fn new(days: i32) -> Self {
        Self { days }
    }

    #[miniextendr(as = "character")]
    pub fn hidden_text(&self) -> String {
        format!("{} days", self.days)
    }
}

#[miniextendr]
impl RCoerceInteger for CoerceHiddenS7 {
    /// Never on a help page.
    fn as_integer(&self) -> Result<i32, RCoerceError> {
        Ok(self.days)
    }
}

/// One method kept out of the registered ones of its class.
#[miniextendr(noexport)]
impl RCoerceLogical for CoerceTraitS3 {
    /// Whether the person is of age.
    fn as_logical(&self) -> Result<bool, RCoerceError> {
        Ok(self.age >= 18)
    }
}
// endregion

// region: where the impls are

/// A class behind a `cfg`, which its trait impl is not.
#[derive(ExternalPtr)]
pub struct CoerceGated {
    days: i32,
}

/// A class that a `cfg` could leave out of the build.
#[cfg(any(unix, windows, target_arch = "wasm32"))]
#[miniextendr(env, internal)]
impl CoerceGated {
    /// @param days Days.
    pub fn new(days: i32) -> Self {
        Self { days }
    }
}

/// The impls of another module, which imports neither the types nor the
/// traits under their own names.
mod elsewhere {
    use miniextendr_api::miniextendr;
    use miniextendr_api::r_coerce::{RCoerceError, RCoerceInteger as WholeNumber};

    type Converted<T> = Result<T, RCoerceError>;

    #[miniextendr]
    impl WholeNumber for super::CoerceGated {
        /// Days, through an alias of the trait and of its `Result`.
        fn as_integer(&self) -> Converted<i32> {
            if self.days < 0 {
                return Err("no days".into());
            }
            Ok(self.days)
        }
    }

    #[miniextendr]
    impl miniextendr_api::RCoerceList for super::CoerceTraitR6 {
        /// The name in a list.
        fn as_list(&self) -> Converted<Vec<Vec<String>>> {
            Ok(vec![vec![self.name.clone()]])
        }
    }
}
// endregion

/// Text of a person through the trait, whichever form implements it.
/// @param x A `CoerceAttrS3` object.
/// @param y A `CoerceTraitS3` object.
#[miniextendr(internal)]
pub fn coerce_forms_in_rust(
    x: &CoerceAttrS3,
    y: &CoerceTraitS3,
) -> Result<Vec<String>, RCoerceError> {
    Ok(vec![
        RCoerceCharacter::as_character(x)?,
        RCoerceCharacter::as_character(y)?,
    ])
}
