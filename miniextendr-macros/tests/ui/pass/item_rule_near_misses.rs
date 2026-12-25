//! The nearest valid code to the per-item refusals: an `@export` tag on a
//! private function, `internal` with `noexport`, a parameter named after an R
//! reserved word, and an S4 generic with a doubled `s4_` prefix.

#![allow(dead_code)]

use miniextendr_api::{ExternalPtr, miniextendr};

/// The tag on a `pub fn` repeats the default.
/// @export
#[miniextendr]
pub fn tagged_public(x: i32) -> i32 {
    x
}

/// `export` says that the private function is exported on purpose.
/// @export
#[miniextendr(export)]
fn exported_on_purpose(x: i32) -> i32 {
    x
}

/// An address such as me@export.example is no tag, and neither is `@export`
/// inside a line.
#[miniextendr]
fn mentions_the_tag(x: i32) -> i32 {
    x
}

/// Registering an S3 method exports no name.
/// @exportS3Method
#[miniextendr(s3(generic = "format", class = "near_miss"))]
fn format_near_miss(x: i32) -> i32 {
    x
}

#[miniextendr(internal = true, noexport = false)]
pub fn internal_alone(x: i32) -> i32 {
    x
}

#[miniextendr(internal = false, noexport)]
pub fn noexport_alone(x: i32) -> i32 {
    x
}

/// The R argument decides, not the Rust name.
#[miniextendr]
pub fn reserved_only_in_rust(
    #[miniextendr(r_name = "times")] repeat: i32,
    repeat_: i32,
    r#type: i32,
    next: ...
) -> i32 {
    repeat + repeat_ + r#type + next.len() as i32
}

#[derive(ExternalPtr)]
pub struct Gauge {
    level: i32,
}

#[miniextendr(s4, internal)]
impl Gauge {
    // A static method is `Gauge_s4_empty()`, not a generic.
    pub fn s4_empty() -> i32 {
        0
    }

    pub fn new(level: i32) -> Self {
        Gauge { level }
    }

    pub fn level(&self) -> i32 {
        self.level
    }

    // The R name decides: the generic is `s4_height`.
    #[miniextendr(r_name = "height")]
    pub fn s4_height(&self) -> i32 {
        self.level
    }

    // An explicit generic is used as written.
    #[miniextendr(s4(generic = "s4_depth"))]
    pub fn s4_depth(&self) -> i32 {
        -self.level
    }

    // The generic is `s4_s4x`.
    pub fn s4x(&self) -> i32 {
        self.level
    }
}

#[miniextendr]
pub trait Unit {
    fn s4_unit(&self) -> String;
}

// A trait method's generic is `s4_trait_Unit_s4_unit`.
#[miniextendr(s4, internal)]
impl Unit for Gauge {
    fn s4_unit(&self) -> String {
        "m".to_string()
    }
}

#[derive(ExternalPtr)]
pub struct Meter;

#[miniextendr(r6, noexport)]
impl Meter {
    pub fn new() -> Self {
        Meter
    }

    // Only S4 puts a prefix in front of the method name.
    pub fn s4_level(&self) -> i32 {
        0
    }
}

fn main() {}
