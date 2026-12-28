//! Dependency of the registration integration test. The host links this crate
//! without naming any of its generated routines or registration statics.
use miniextendr_api::miniextendr;

#[miniextendr(noexport)]
pub fn dependency_value(x: i32) -> i32 {
    x
}

#[miniextendr(noexport)]
#[cfg(feature = "extra-routine")]
pub fn gated_value() -> i32 {
    3
}
