//! Receiver formals of generated wrappers (#1677), driven by
//! `tests/testthat/test-receiver-formals.R`.
//!
//! Env methods, Env/R6 trait namespace functions and S7 fast-path shortcuts
//! bind their receiver as `.mx_self`, so a parameter may be named `self`, `x`,
//! `private` or `obj` (`_self` / `_private` in Rust). S3, S4 and S7 methods on
//! a generic another package defines take that generic's first formal as the
//! receiver (known for R's own generics, else `receiver = "..."`) and attach
//! to that generic instead of defining one.
//! Each `_self` beside `&self` allows clippy's `duplicate_underscore_argument`.

use miniextendr_api::{Invisible, miniextendr};

// region: Env and R6: `self`, `x` and `private` are free

/// Env class whose methods take parameters named like the old receivers.
#[derive(miniextendr_api::ExternalPtr)]
pub struct FormalsEnv {
    value: i32,
}

#[miniextendr(env, noexport)]
impl FormalsEnv {
    /// Create an object holding `value`.
    /// @param value The initial value.
    pub fn new(value: i32) -> Self {
        Self { value }
    }

    /// The object's value, then `self`, `x` and `obj`.
    /// @param self,x,obj Returned in order.
    #[allow(clippy::duplicate_underscore_argument)]
    pub fn echo(&self, _self: i32, x: i32, obj: i32) -> Vec<i32> {
        vec![self.value, _self, x, obj]
    }

    /// Add `self` to the value and return the receiver.
    /// @param self The amount to add.
    #[allow(clippy::duplicate_underscore_argument)]
    pub fn add(&mut self, _self: i32) {
        self.value += _self;
    }
}

/// R6 class for the trait namespace case.
#[derive(miniextendr_api::ExternalPtr)]
pub struct FormalsR6 {
    value: i32,
}

#[miniextendr(r6, noexport)]
impl FormalsR6 {
    /// Create an object holding `value`.
    /// @param value The initial value.
    pub fn new(value: i32) -> Self {
        Self { value }
    }
}

/// Trait whose parameters take the names Env and R6 trait methods used to
/// reserve.
#[miniextendr]
pub trait FormalNames {
    /// The receiver's value followed by each argument, in order.
    #[allow(clippy::duplicate_underscore_argument)]
    fn echo_formals(&self, _self: i32, x: i32, _private: i32, obj: i32) -> Vec<i32>;

    /// Add `x` to the value; returns the receiver.
    fn bump(&mut self, x: i32);
}

#[miniextendr(env, noexport)]
impl FormalNames for FormalsEnv {
    /// @param self,x,private,obj Returned in order.
    #[allow(clippy::duplicate_underscore_argument)]
    fn echo_formals(&self, _self: i32, x: i32, _private: i32, obj: i32) -> Vec<i32> {
        vec![self.value, _self, x, _private, obj]
    }

    /// @param x The amount to add.
    fn bump(&mut self, x: i32) {
        self.value += x;
    }
}

#[miniextendr(r6, noexport)]
impl FormalNames for FormalsR6 {
    /// @param self,x,private,obj Returned in order.
    #[allow(clippy::duplicate_underscore_argument)]
    fn echo_formals(&self, _self: i32, x: i32, _private: i32, obj: i32) -> Vec<i32> {
        vec![self.value, _self, x, _private, obj]
    }

    /// @param x The amount to add.
    fn bump(&mut self, x: i32) {
        self.value += x;
    }
}

// endregion

// region: S7 shortcuts: `self` is free

/// S7 class whose methods take a parameter named `self`.
#[derive(miniextendr_api::ExternalPtr)]
pub struct FormalsS7 {
    value: i32,
}

/// @param self Amount to add in `FormalsS7_formals_add_self()`. In
///   `FormalsS7_formals_echo_self()` and `FormalsS7_shortcut_self()`, the
///   value to return after the object's value.
#[miniextendr(s7, internal)]
impl FormalsS7 {
    /// Create an object holding `value`.
    /// @param value The initial value.
    pub fn new(value: i32) -> Self {
        Self { value }
    }

    /// The object's value, then `self`.
    #[allow(clippy::duplicate_underscore_argument)]
    pub fn formals_echo_self(&self, _self: i32) -> Vec<i32> {
        vec![self.value, _self]
    }

    /// Add `self` to the value and return the receiver.
    #[allow(clippy::duplicate_underscore_argument)]
    pub fn formals_add_self(&mut self, _self: i32) {
        self.value += _self;
    }

    /// The object's value.
    pub fn formals_value(&self) -> i32 {
        self.value
    }
}

/// Trait whose S7 shortcut takes a parameter named `self`.
#[miniextendr]
pub trait ShortcutSelf {
    /// The receiver's value, then `self`.
    #[allow(clippy::duplicate_underscore_argument)]
    fn shortcut_self(&self, _self: i32) -> Vec<i32>;
}

#[miniextendr(s7, internal)]
impl ShortcutSelf for FormalsS7 {
    #[allow(clippy::duplicate_underscore_argument)]
    fn shortcut_self(&self, _self: i32) -> Vec<i32> {
        vec![self.value, _self]
    }
}

// endregion

// region: S3 and S4 methods on generics another package defines

/// Counts the calls its `summary()` / `show()` method receives.
#[miniextendr]
pub trait FormalReport {
    /// Count this call and return the count.
    fn report(&mut self) -> i32;
}

/// S3 class with methods for base's `all.equal(target, current, ...)` and
/// `summary(object, ...)`.
#[derive(miniextendr_api::ExternalPtr)]
pub struct FormalsS3 {
    value: i32,
    reports: i32,
}

#[miniextendr(s3, internal)]
impl FormalsS3 {
    /// Create an object holding `value`.
    /// @param value The initial value.
    pub fn new(value: i32) -> Self {
        Self { value, reports: 0 }
    }

    /// Whether the value equals `current`.
    /// @param current The value to compare with.
    #[miniextendr(s3(generic = "all.equal", receiver = "target"))]
    pub fn same_value(&self, current: i32) -> bool {
        self.value == current
    }
}

#[miniextendr(s3, internal)]
impl FormalReport for FormalsS3 {
    #[miniextendr(s3(generic = "summary", receiver = "object"))]
    fn report(&mut self) -> i32 {
        self.reports += 1;
        self.reports
    }
}

/// S4 class with methods for `methods::show(object)`, the primitive
/// `length(x)` and a generic the package defines under an explicit name.
#[derive(miniextendr_api::ExternalPtr, Default)]
pub struct FormalsS4 {
    shown: i32,
}

#[miniextendr(s4, internal)]
impl FormalsS4 {
    /// Create an object that has not been shown.
    pub fn new() -> Self {
        Self::default()
    }

    /// Count a `show()` call. Invisible, as `show()` methods are.
    #[miniextendr(s4(generic = "show", receiver = "object", no_dots))]
    pub fn display(&mut self) -> Invisible<()> {
        self.shown += 1;
        Invisible(())
    }

    /// The number of `show()` calls.
    pub fn shown(&self) -> i32 {
        self.shown
    }

    /// A fixed length.
    #[miniextendr(s4(generic = "length", no_dots))]
    pub fn fixed_length(&self) -> i32 {
        42
    }

    /// A generic no other package defines.
    #[miniextendr(s4(generic = "formals_fresh_generic", receiver = "item", own))]
    pub fn fresh(&self) -> i32 {
        7
    }
}

/// S4 class whose `show()` method comes from a trait impl.
#[derive(miniextendr_api::ExternalPtr, Default)]
pub struct FormalsS4Trait {
    reports: i32,
}

#[miniextendr(s4, internal)]
impl FormalsS4Trait {
    /// Create an object that has not been shown.
    pub fn new() -> Self {
        Self::default()
    }

    /// The number of `show()` calls.
    pub fn reports(&self) -> i32 {
        self.reports
    }
}

/// @rdname FormalsS4Trait
/// @aliases show,FormalsS4Trait-method
#[miniextendr(s4, internal)]
impl FormalReport for FormalsS4Trait {
    #[miniextendr(s4(generic = "show", receiver = "object", no_dots))]
    fn report(&mut self) -> i32 {
        self.reports += 1;
        self.reports
    }
}

/// S3 class whose methods attach to base's generics by their own name, so they
/// take `object`, `con`, `a` and `_data` as the receiver, and `x` is free.
#[derive(miniextendr_api::ExternalPtr)]
pub struct BaseGenericsS3 {
    scale: f64,
    closed: bool,
}

/// @param x A `BaseGenericsS3` object for `is_closed_s3()`. For `transform()`,
///   a numeric vector to scale; for `predict()`, a single number to scale.
#[miniextendr(s3, internal)]
impl BaseGenericsS3 {
    /// Create an open object that scales by `scale`.
    /// @param scale The factor.
    pub fn new(scale: f64) -> Self {
        Self {
            scale,
            closed: false,
        }
    }

    /// The factor, then `digits`.
    /// @param digits Returned after the factor.
    pub fn summary(&self, digits: f64) -> Vec<f64> {
        vec![self.scale, digits]
    }

    /// Close the object. Returns it.
    pub fn close(&mut self) {
        self.closed = true;
    }

    /// Whether the object is closed, from a method with its own generic.
    pub fn is_closed_s3(&self) -> bool {
        self.closed
    }

    /// Divide `b` by the factor.
    /// @param b The right-hand side.
    pub fn solve(&self, b: f64) -> f64 {
        b / self.scale
    }

    /// Multiply `x` by the factor.
    pub fn transform(&self, x: Vec<f64>) -> Vec<f64> {
        x.into_iter().map(|value| value * self.scale).collect()
    }

    /// The factor times `x`, through stats' `predict(object, ...)`.
    #[miniextendr(s3(generic = "stats::predict"))]
    pub fn forecast(&self, x: f64) -> f64 {
        x * self.scale
    }
}

/// S4 class whose `show()` method needs no `receiver`.
#[derive(miniextendr_api::ExternalPtr, Default)]
pub struct BaseGenericsS4 {
    shown: i32,
}

#[miniextendr(s4, internal)]
impl BaseGenericsS4 {
    /// Create an object that has not been shown.
    pub fn new() -> Self {
        Self::default()
    }

    /// Count a `show()` call.
    #[miniextendr(s4(generic = "show", no_dots))]
    pub fn display(&mut self) -> Invisible<()> {
        self.shown += 1;
        Invisible(())
    }

    /// The number of `show()` calls, through `labels(object, ...)`. The method
    /// makes an S4 generic of base's function in the package, which S7 methods
    /// on the same function can't attach to, so not `summary()`.
    #[miniextendr(s4(generic = "labels"))]
    pub fn count(&self) -> i32 {
        self.shown
    }
}

/// S7 class with a method for base's `summary(object, ...)`.
#[derive(miniextendr_api::ExternalPtr)]
pub struct BaseGenericsS7 {
    value: i32,
}

#[miniextendr(s7, internal)]
impl BaseGenericsS7 {
    /// Create an object holding `value`.
    /// @param value The value.
    pub fn new(value: i32) -> Self {
        Self { value }
    }

    /// The value.
    pub fn summary(&self) -> i32 {
        self.value
    }
}

// endregion
