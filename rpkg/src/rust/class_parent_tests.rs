//! The two forms of a class's parent: `s7(parent = "...")` / `r6(inherit =
//! "...")`, and `RSubclass`.
//!
//! The parents' classes are in `s7_tests.rs` and `r6_tests.rs`, which the
//! wrappers file takes after this one.

use miniextendr_api::{ExternalPtr, RSubclass, miniextendr};

// region: S7. The parent's R class is `Shape`

#[derive(ExternalPtr)]
pub struct S7NamedParent {
    side: f64,
}

/// @noRd
#[miniextendr(s7(parent = "S7OverrideShape"), noexport)]
impl S7NamedParent {
    pub fn new(side: f64) -> Self {
        Self { side }
    }

    pub fn doubled_side(&self) -> Self {
        Self {
            side: self.side * 2.0,
        }
    }

    pub fn parent_form_side(&self) -> f64 {
        self.side
    }
}

#[derive(ExternalPtr)]
pub struct S7TypedParent {
    side: f64,
}

/// @noRd
#[miniextendr(s7, noexport)]
impl S7TypedParent {
    pub fn new(side: f64) -> Self {
        Self { side }
    }

    pub fn doubled_side(&self) -> Self {
        Self {
            side: self.side * 2.0,
        }
    }

    pub fn parent_form_side(&self) -> f64 {
        self.side
    }
}

impl RSubclass for S7TypedParent {
    type Parent = crate::s7_tests::S7OverrideShape;
}
// endregion

// region: R6

#[derive(ExternalPtr)]
pub struct R6NamedParent {
    breed: String,
}

/// @noRd
#[miniextendr(r6(inherit = "R6Animal"), noexport)]
impl R6NamedParent {
    pub fn new(breed: String) -> Self {
        Self { breed }
    }

    pub fn breed(&self) -> String {
        self.breed.clone()
    }
}

/// The parent is named by the trait, for the two impl blocks.
#[derive(ExternalPtr)]
pub struct R6TypedParent {
    breed: String,
}

/// @noRd
#[miniextendr(r6, noexport)]
impl R6TypedParent {
    pub fn new(breed: String) -> Self {
        Self { breed }
    }
}

/// @noRd
#[miniextendr(r6, noexport)]
impl R6TypedParent {
    pub fn breed(&self) -> String {
        self.breed.clone()
    }
}

mod relations {
    impl miniextendr_api::RSubclass for super::R6TypedParent {
        type Parent = crate::r6_tests::R6Animal;
    }
}
// endregion
