//! S3 methods of S7 classes (#3031). The class attribute of an S7 object is
//! `miniextendr::S3OnS7`, so R finds a method only if it is registered under
//! that name too, which the wrapper writer does for every S3 method.
//!
//! `test-s3-methods-on-s7.R` calls each generic. The `as.<class>()` methods are
//! in `r_coerce_form_tests`, `all.equal()` in `all_equal_tests`.

use miniextendr_api::prelude::*;

/// A length, whose S7 class has S3 methods from trait impls and functions.
#[derive(ExternalPtr)]
pub struct S3OnS7 {
    metres: f64,
}

/// A length with S3 methods.
#[miniextendr(s7, internal)]
impl S3OnS7 {
    /// @param metres Metres.
    pub fn new(metres: f64) -> Self {
        Self { metres }
    }
}

// region: trait impls

/// What an `s3` trait impl can write: a generic of its own, one of base R, one
/// of a suggested package, and one that is an S7 generic already.
#[miniextendr]
pub trait DescribesLength {
    fn s3_on_s7_describe(&self) -> String;
    fn formatted(&self) -> String;
    fn tidied(&self) -> f64;
    fn s3_on_s7_measure(&self) -> f64;
}

#[miniextendr(s3, internal)]
impl DescribesLength for S3OnS7 {
    fn s3_on_s7_describe(&self) -> String {
        format!("{} metres", self.metres)
    }
    #[miniextendr(s3(generic = "format"))]
    fn formatted(&self) -> String {
        format!("{} m", self.metres)
    }
    #[miniextendr(s3(generic = "generics::tidy"))]
    fn tidied(&self) -> f64 {
        self.metres
    }
    fn s3_on_s7_measure(&self) -> f64 {
        self.metres
    }
}

/// Defines `s3_on_s7_measure` as an S7 generic.
#[derive(ExternalPtr)]
pub struct MeasuresInS7 {
    metres: f64,
}

/// A length with an S7 method.
#[miniextendr(s7, internal)]
impl MeasuresInS7 {
    /// @param metres Metres.
    pub fn new(metres: f64) -> Self {
        Self { metres }
    }

    /// Twice the length, to tell this method from the trait's.
    pub fn s3_on_s7_measure(&self) -> f64 {
        self.metres * 2.0
    }
}
// endregion

// region: functions with `s3(generic = ..., class = "S3OnS7")`

/// Summary of a length.
/// @param object An `S3OnS7` object.
/// @param ... Unused.
/// @keywords internal
/// @export
#[miniextendr(s3(generic = "summary", class = "S3OnS7"))]
pub fn summary_s3_on_s7(object: &S3OnS7, _dots: ...) -> f64 {
    object.metres
}

/// Print a length.
/// @param x An `S3OnS7` object.
/// @param ... Unused.
/// @keywords internal
/// @export
#[miniextendr(s3(generic = "print", class = "S3OnS7"))]
pub fn print_s3_on_s7(x: &S3OnS7, _dots: ...) {
    r_println!("<{} metres>", x.metres);
}

/// A part of a length.
/// @param x An `S3OnS7` object.
/// @param name The part.
/// @keywords internal
/// @export
#[miniextendr(s3(generic = "$", class = "S3OnS7"))]
pub fn dollar_s3_on_s7(x: &S3OnS7, name: String) -> Option<f64> {
    (name == "metres").then_some(x.metres)
}

/// A method kept to the package, which roxygen2 must not report.
#[miniextendr(s3(generic = "length", class = "S3OnS7"), noexport)]
pub fn length_s3_on_s7(_x: &S3OnS7) -> i32 {
    42
}

/// A method its author registers under the full name.
/// @param x An `S3OnS7` object.
/// @param ... Unused.
/// @keywords internal
/// @export
/// @rawNamespace S3method(toString, "miniextendr::S3OnS7", toString.S3OnS7)
#[miniextendr(s3(generic = "toString", class = "S3OnS7"))]
pub fn to_string_s3_on_s7(x: &S3OnS7, _dots: ...) -> String {
    format!("{}", x.metres)
}
// endregion

// region: class settings

/// A type whose S7 class has another name.
#[derive(ExternalPtr)]
pub struct S3OnRenamed {
    metres: f64,
}

/// A renamed length.
#[miniextendr(s7, class = "S3OnS7Renamed", internal)]
impl S3OnRenamed {
    /// @param metres Metres.
    pub fn new(metres: f64) -> Self {
        Self { metres }
    }
}

/// One generic for the renamed and the `noexport` class.
#[miniextendr]
pub trait SaysLength {
    fn s3_on_s7_say(&self) -> String;
}

#[miniextendr(s3, internal)]
impl SaysLength for S3OnRenamed {
    fn s3_on_s7_say(&self) -> String {
        format!("renamed, {} metres", self.metres)
    }
}

/// A type of a `noexport` S7 class.
#[derive(ExternalPtr)]
pub struct S3OnHidden {
    metres: f64,
}

#[miniextendr(s7, noexport)]
impl S3OnHidden {
    pub fn new(metres: f64) -> Self {
        Self { metres }
    }
}

#[miniextendr(s3, noexport)]
impl SaysLength for S3OnHidden {
    fn s3_on_s7_say(&self) -> String {
        format!("hidden, {} metres", self.metres)
    }
}
// endregion
