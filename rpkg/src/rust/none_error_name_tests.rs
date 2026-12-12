//! None diagnostics use the R entry point's name (#2063).
//!
//! The fixtures that raise return `Option<()>`, which raises on `None` in
//! every path. A `None` of `Option<scalar>` is a typed `NA` instead (#1415),
//! so it would not reach the message these tests check.

use miniextendr_api::{ExternalPtr, miniextendr};

/// @noRd
#[miniextendr(noexport, r_name = "none_named_main")]
pub fn none_rust_main() -> Option<()> {
    None
}

/// @noRd
#[miniextendr(noexport, postfix = "_entry")]
pub fn none_postfix_main() -> Option<()> {
    None
}

/// @noRd
#[miniextendr(noexport, r_name = "none_named_scalar")]
pub fn none_rust_scalar() -> Option<i32> {
    None
}

#[derive(ExternalPtr)]
pub struct NoneNameLookup;

/// @noRd
#[miniextendr(env, noexport)]
impl NoneNameLookup {
    pub fn new() -> Self {
        Self
    }

    #[miniextendr(r_name = "find_value")]
    pub fn rust_find(&self) -> Option<()> {
        None
    }

    #[miniextendr(postfix = "_entry")]
    pub fn find(&self) -> Option<()> {
        None
    }
}

#[derive(ExternalPtr)]
pub struct NoneNameS4;

/// @noRd
#[miniextendr(s4, noexport, class = "MissingLookup")]
impl NoneNameS4 {
    pub fn new() -> Self {
        Self
    }

    pub fn find_missing_value(&self) -> Option<()> {
        None
    }

    pub fn unavailable() -> Option<()> {
        None
    }
}

/// @noRd
#[miniextendr]
pub trait MissingMethod {
    /// A static trait method whose required return is missing.
    fn no_result() -> Option<()>;
}

#[miniextendr(s4, noexport)]
impl MissingMethod for NoneNameS4 {
    fn no_result() -> Option<()> {
        None
    }
}

#[derive(ExternalPtr)]
pub struct NoneNameS7;

/// @noRd
#[miniextendr(s7, noexport)]
impl NoneNameS7 {
    pub fn new() -> Self {
        Self
    }

    pub fn absent_entry(&self) -> Option<miniextendr_api::SEXP> {
        None
    }
}

#[derive(ExternalPtr)]
pub struct NoneNameS3;

/// @noRd
#[miniextendr(s3, noexport)]
impl NoneNameS3 {
    pub fn new() -> Self {
        Self
    }

    #[miniextendr(s3(generic = "as.integer"))]
    pub fn missing_integer(&self) -> Option<()> {
        None
    }
}

#[derive(ExternalPtr)]
pub struct NoneNameR6;

/// @noRd
#[miniextendr(r6, noexport)]
impl NoneNameR6 {
    pub fn new() -> Self {
        Self
    }

    pub fn unavailable(&self) -> Option<()> {
        None
    }
}

pub struct NoneNameVctrs;

/// @noRd
#[miniextendr(vctrs(kind = "vctr", base = "double", abbr = "nnv"), noexport)]
impl NoneNameVctrs {
    pub fn unavailable() -> Option<()> {
        None
    }
}
