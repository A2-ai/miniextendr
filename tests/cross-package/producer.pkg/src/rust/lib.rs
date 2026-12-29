// Producer package: Creates objects with various class systems for cross-package testing
//
// This demonstrates cross-package interoperability:
// - Env-style (default): SharedData, EnvPoint
// - R6-style: R6Point
// - S3-style: S3Point
// - S4-style: S4Point
// - S7-style: S7Point
// - Trait dispatch: SimpleCounter implements shared Counter trait

use miniextendr_api::{
    AsNumeric, AsNumericVec, Checked, ExternalPtr, SEXP, miniextendr, trait_abi::ccall,
};
// Condition macros — use fully-qualified paths to avoid module/macro name collision
// (pub mod error and pub mod condition at crate root shadow the macros if imported).

miniextendr_api::miniextendr_init!();

// The shared traits, their Views and tags. Implementing a trait needs only the
// trait itself: its vtable type, tag and builder come with it (#2065).
pub use shared_traits::{Counter, CounterView, TAG_Counter};
pub use shared_traits::{Resettable, ResettableView, TAG_Resettable};
// Tagged has owner receivers.
pub use shared_traits::{Tagged, TaggedView};

// Import the shared CallsBack trait (a method that calls back into R)
pub use shared_traits::{
    __CallsBack_build_vtable, CallsBack, CallsBackVTable, CallsBackView, TAG_CallsBack,
};

// region: Env-style types (default class system)

/// A simple data container for testing cross-package ExternalPtr dispatch.
/// Uses the default Env-style class system.
#[derive(ExternalPtr)]
pub struct SharedData {
    pub x: f64,
    pub y: f64,
    pub label: String,
}

/// @title SharedData (Env-style)
/// @name SharedData
/// @description A point with label using Env-style class system.
#[miniextendr]
impl SharedData {
    /// Create a new SharedData
    fn create(x: f64, y: f64, label: String) -> Self {
        Self { x, y, label }
    }

    /// Get the x coordinate
    fn get_x(&self) -> f64 {
        self.x
    }

    /// Get the y coordinate
    fn get_y(&self) -> f64 {
        self.y
    }

    /// Get the label
    fn get_label(&self) -> String {
        self.label.clone()
    }
}

/// A 2D point using Env-style class system (default).
#[derive(ExternalPtr)]
pub struct EnvPoint {
    x: f64,
    y: f64,
}

/// @title EnvPoint (Env-style)
/// @name EnvPoint
/// @description A 2D point using the default Env-style class system.
#[miniextendr]
impl EnvPoint {
    /// Create a new point
    fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Get x coordinate
    fn x(&self) -> f64 {
        self.x
    }

    /// Get y coordinate
    fn y(&self) -> f64 {
        self.y
    }

    /// Calculate distance from origin
    fn distance_from_origin(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// Add another point's coordinates
    fn add(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
    }
}
// endregion

// region: R6-style type

/// A 2D point using R6-style class system.
#[derive(ExternalPtr)]
pub struct R6Point {
    x: f64,
    y: f64,
}

/// @title R6Point (R6-style)
/// @name R6Point
/// @description A 2D point using R6-style class system.
#[miniextendr(r6)]
impl R6Point {
    /// Create a new point
    /// @param x X coordinate.
    /// @param y Y coordinate.
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Get x coordinate
    pub fn x(&self) -> f64 {
        self.x
    }

    /// Get y coordinate
    pub fn y(&self) -> f64 {
        self.y
    }

    /// Calculate distance from origin
    pub fn distance_from_origin(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// Add to coordinates
    /// @param dx Amount to add to x.
    /// @param dy Amount to add to y.
    pub fn add(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
    }
}
// endregion

// region: S3-style type

/// A 2D point using S3-style class system.
#[derive(ExternalPtr)]
pub struct S3Point {
    x: f64,
    y: f64,
}

/// @title S3Point (S3-style)
/// @name S3Point
/// @description A 2D point using S3-style class system.
/// @aliases new_s3point s3point_x s3point_y s3point_distance
#[miniextendr(s3)]
impl S3Point {
    /// Create a new point
    /// @param x X coordinate for `new_s3point()`; an `S3Point` object for the methods.
    /// @param y Y coordinate.
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Get x coordinate
    pub fn s3point_x(&self) -> f64 {
        self.x
    }

    /// Get y coordinate
    pub fn s3point_y(&self) -> f64 {
        self.y
    }

    /// Calculate distance from origin
    pub fn s3point_distance(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// Add to coordinates
    pub fn s3point_add(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
    }
}
// endregion

// region: S4-style type

/// A 2D point using S4-style class system.
#[derive(ExternalPtr)]
pub struct S4Point {
    x: f64,
    y: f64,
}

/// @title S4Point (S4-style)
/// @name S4Point
/// @description A 2D point using S4-style class system.
/// @aliases S4Point s4point_x s4point_y s4point_distance
#[miniextendr(s4)]
impl S4Point {
    /// Create a new point
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Get x coordinate
    pub fn x(&self) -> f64 {
        self.x
    }

    /// Get y coordinate
    pub fn y(&self) -> f64 {
        self.y
    }

    /// Calculate distance from origin
    pub fn distance(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// Add to coordinates
    pub fn add(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
    }
}
// endregion

// region: S7-style type

/// A 2D point using S7-style class system.
#[derive(ExternalPtr)]
pub struct S7Point {
    x: f64,
    y: f64,
}

/// @title S7Point (S7-style)
/// @name S7Point
/// @description A 2D point using S7-style class system.
#[miniextendr(s7)]
impl S7Point {
    /// Create a new point
    pub fn new(x: f64, y: f64) -> Self {
        Self { x, y }
    }

    /// Get x coordinate
    pub fn s7point_x(&self) -> f64 {
        self.x
    }

    /// Get y coordinate
    pub fn s7point_y(&self) -> f64 {
        self.y
    }

    /// Calculate distance from origin
    pub fn s7point_distance(&self) -> f64 {
        (self.x * self.x + self.y * self.y).sqrt()
    }

    /// Add to coordinates
    pub fn s7point_add(&mut self, dx: f64, dy: f64) {
        self.x += dx;
        self.y += dy;
    }
}
// endregion

// region: SimpleCounter with trait dispatch (for cross-package trait testing)

#[derive(ExternalPtr)]
pub struct SimpleCounter {
    value: i32,
}

impl SimpleCounter {
    fn create(initial: i32) -> Self {
        Self { value: initial }
    }
}

// `new_counter()` creates the objects, returning them wrapped for trait
// dispatch as a `SEXP`, which the lint cannot trace to `SimpleCounter`.
// mxl::allow(MXL121)
#[miniextendr]
impl SimpleCounter {
    /// Get current value (inherent method)
    fn get_value(&self) -> i32 {
        self.value
    }
}

#[miniextendr]
impl Counter for SimpleCounter {
    fn value(&self) -> i32 {
        self.value
    }

    fn increment(&mut self) {
        self.value += 1;
    }

    fn add(&mut self, n: i32) {
        self.value += n;
    }

    /// Panic with a plain message so the consumer can test rust_error class layering.
    fn panic_plain(&self) {
        panic!(
            "SimpleCounter::panic_plain triggered (value={})",
            self.value
        );
    }

    /// Use error!() with a custom class so the consumer can test user-class layering.
    fn error_with_class(&self, class_name: String) {
        miniextendr_api::error!(
            class = class_name,
            "SimpleCounter::error_with_class triggered (value={})",
            self.value
        );
    }

    /// Bare error!() — no user class, so the consumer verifies plain rust_error.
    fn raise_error(&self, msg: String) {
        miniextendr_api::error!("{}", msg);
    }

    /// warning!() — consumer verifies rust_warning + e$kind round-trip.
    fn raise_warning(&self, msg: String) {
        miniextendr_api::warning!("{}", msg);
    }

    fn raise_warning_without_call(&self, msg: String) {
        miniextendr_api::warning!(call = none, class = "data_warning", "{}", msg);
    }

    fn raise_warning_with_call(&self, msg: String) {
        use miniextendr_api::{RCallPart, RCallValue};
        let call = RCallValue::new("<-")
            .arg(
                RCallValue::new("$")
                    .arg(RCallPart::symbol("x"))
                    .arg(RCallPart::symbol("table")),
            )
            .arg(RCallPart::symbol("value"));
        miniextendr_api::warning!(call = call, class = "table_warning", "{}", msg);
    }

    /// message!() — consumer verifies rust_message + e$kind round-trip.
    fn raise_message(&self, msg: String) {
        miniextendr_api::message!("{}", msg);
    }

    /// condition!() with a custom class — consumer verifies catchability + kind.
    fn raise_condition_classed(&self, class_name: String, msg: String) {
        miniextendr_api::condition!(class = class_name, "{}", msg);
    }

    /// Raise an error with structured data fields — tests ConditionData
    /// round-trip through from_tagged_sexp slot \[4\] (issue #996 path-1).
    fn raise_error_with_data(&self) {
        miniextendr_api::error!(
            class = "data_bearing_error",
            data = [
                ("field_a", self.value),
                ("field_b", "hello from producer"),
                ("flag", true),
                ("score", 1.23_f64)
            ],
            "error with structured data (value={})",
            self.value
        );
    }

    /// arg_error!() — consumer verifies kind, param and its own crate classes.
    fn raise_arg_error(&self, mode: String) {
        miniextendr_api::arg_error!(param = "mode", "'mode' is not a counter mode: {mode:?}");
    }
}

#[miniextendr]
impl CallsBack for SimpleCounter {
    fn add_around(&mut self, f: SEXP) -> i32 {
        // An R error in `f` unwinds through this frame, which ends the borrow.
        miniextendr_api::expression::RCall::from_sexp(f)
            .eval_with_handlers(miniextendr_api::expression::REnv::global().as_sexp());
        self.value += 1;
        self.value
    }

    fn warn_and_add(&mut self) -> i32 {
        miniextendr_api::defer_warning!("queued by warn_and_add");
        self.value += 1;
        self.value
    }
}

#[miniextendr]
impl Resettable for SimpleCounter {
    fn reset(&mut self) {
        self.value = 0;
    }

    fn is_default(&self) -> bool {
        self.value == 0
    }
}
// endregion

// region: StatefulCounter: tracks history and implements both Counter and Resettable

#[derive(ExternalPtr, miniextendr_api::serde::Serialize, miniextendr_api::serde::Deserialize)]
#[serde(crate = "miniextendr_api::serde_crate")]
pub struct StatefulCounter {
    value: i32,
    history: Vec<i32>,
}

impl StatefulCounter {
    fn create(initial: i32) -> Self {
        Self {
            value: initial,
            history: vec![initial],
        }
    }
}

// `new_stateful_counter()` creates the objects, returning them wrapped for
// trait dispatch as a `SEXP`, which the lint cannot trace to `StatefulCounter`.
// mxl::allow(MXL121)
#[miniextendr]
impl StatefulCounter {
    /// Get current value (inherent method)
    fn get_value(&self) -> i32 {
        self.value
    }

    /// Get how many history entries exist
    fn history_len(&self) -> i32 {
        self.history.len() as i32
    }
}

#[miniextendr]
impl Counter for StatefulCounter {
    fn value(&self) -> i32 {
        self.value
    }

    fn increment(&mut self) {
        self.value += 1;
        self.history.push(self.value);
    }

    fn add(&mut self, n: i32) {
        self.value += n;
        self.history.push(self.value);
    }

    fn panic_plain(&self) {
        panic!(
            "StatefulCounter::panic_plain triggered (value={})",
            self.value
        );
    }

    fn error_with_class(&self, class_name: String) {
        miniextendr_api::error!(
            class = class_name,
            "StatefulCounter::error_with_class triggered (value={})",
            self.value
        );
    }

    fn raise_error(&self, msg: String) {
        miniextendr_api::error!("{}", msg);
    }

    fn raise_warning(&self, msg: String) {
        miniextendr_api::warning!("{}", msg);
    }

    fn raise_warning_without_call(&self, msg: String) {
        miniextendr_api::warning!(call = none, class = "data_warning", "{}", msg);
    }

    fn raise_warning_with_call(&self, msg: String) {
        use miniextendr_api::{RCallPart, RCallValue};
        let call = RCallValue::new("<-")
            .arg(
                RCallValue::new("$")
                    .arg(RCallPart::symbol("x"))
                    .arg(RCallPart::symbol("table")),
            )
            .arg(RCallPart::symbol("value"));
        miniextendr_api::warning!(call = call, class = "table_warning", "{}", msg);
    }

    fn raise_message(&self, msg: String) {
        miniextendr_api::message!("{}", msg);
    }

    fn raise_condition_classed(&self, class_name: String, msg: String) {
        miniextendr_api::condition!(class = class_name, "{}", msg);
    }

    fn raise_error_with_data(&self) {
        miniextendr_api::error!(
            class = "data_bearing_error",
            data = [
                ("field_a", self.value),
                ("field_b", "hello from stateful producer"),
                ("flag", true),
                ("score", 1.23_f64)
            ],
            "stateful error with structured data (value={})",
            self.value
        );
    }

    fn raise_arg_error(&self, mode: String) {
        miniextendr_api::arg_error!(param = "mode", "'mode' is not a counter mode: {mode:?}");
    }
}

#[miniextendr]
impl Resettable for StatefulCounter {
    fn reset(&mut self) {
        self.value = 0;
        self.history.clear();
        self.history.push(0);
    }

    fn is_default(&self) -> bool {
        self.value == 0 && self.history.len() == 1
    }
}

/// Create a new StatefulCounter with cross-package trait dispatch support
/// @param initial Initial counter value
/// @return An external pointer to the wrapped stateful counter
/// @export
#[miniextendr]
pub fn new_stateful_counter(initial: i32) -> SEXP {
    let counter = StatefulCounter::create(initial);
    let erased = __mx_wrap_StatefulCounter(counter);
    unsafe { ccall::mx_wrap(erased) }
}

/// Create a new counter with cross-package trait dispatch support
/// @param initial Initial counter value
/// @return An external pointer to the wrapped counter
/// @export
#[miniextendr]
pub fn new_counter(initial: i32) -> SEXP {
    let counter = SimpleCounter::create(initial);
    let erased = __mx_wrap_SimpleCounter(counter);
    unsafe { ccall::mx_wrap(erased) }
}

/// Get the value from a trait-wrapped counter
/// @param counter_sexp An external pointer from new_counter()
/// @return The counter's current value
/// @export
#[miniextendr]
pub fn counter_get_value(counter_sexp: SEXP) -> i32 {
    let view = unsafe { CounterView::try_from_sexp(counter_sexp) }
        .expect("Object does not implement Counter trait");
    view.value()
}
// endregion

// region: LabelledValue: the shared Tagged trait's owner receivers over a sidecar

/// Labels kept in a sidecar. The shared `Tagged` trait reads and writes them
/// through its owner receivers.
#[derive(ExternalPtr, miniextendr_api::serde::Serialize, miniextendr_api::serde::Deserialize)]
#[serde(crate = "miniextendr_api::serde_crate")]
pub struct LabelledValue {
    #[serde(skip)]
    #[r_data]
    tags: miniextendr_api::externalptr::Sidecar<Vec<String>>,
}

/// @title LabelledValue (Env-style)
/// @name LabelledValue
/// @description Labels kept in a sidecar, reached through the `Tagged` trait.
#[miniextendr]
impl LabelledValue {
    /// Create a LabelledValue with one label
    /// @param first The first label
    fn new(first: String) -> Self {
        Self {
            tags: miniextendr_api::externalptr::Sidecar::new(vec![first]),
        }
    }
}

#[miniextendr]
impl Tagged for LabelledValue {
    fn labels(self: miniextendr_api::ExternalPtrRef<'_, Self>) -> Vec<String> {
        Self::tags(&self)
    }

    /// @param label The label to append
    fn add_label(mut self: miniextendr_api::ExternalPtrMut<'_, Self>, label: String) {
        let mut tags = Self::tags(&self);
        tags.push(label);
        Self::set_tags(&mut self, tags);
    }
}

/// Create a LabelledValue for cross-package trait dispatch
///
/// The label starts as a pending sidecar value, which wrapping moves into the
/// object's protection list.
/// @param first The first label
/// @return An external pointer to the wrapped value
/// @export
#[miniextendr]
pub fn new_labelled(first: String) -> SEXP {
    let value = LabelledValue {
        tags: miniextendr_api::externalptr::Sidecar::new(vec![first]),
    };
    unsafe { ccall::mx_wrap(__mx_wrap_LabelledValue(value)) }
}
// endregion

// region: Debug/utility functions

/// Debug: Get TAG_Counter as hex string
/// @export
#[miniextendr]
pub fn debug_tag_counter() -> String {
    format!("{:016x}{:016x}", TAG_Counter.hi, TAG_Counter.lo)
}

/// Debug: Get TAG_Resettable as hex string
/// @export
#[miniextendr]
pub fn debug_tag_resettable() -> String {
    format!("{:016x}{:016x}", TAG_Resettable.hi, TAG_Resettable.lo)
}

/// Debug: Get the ExternalPtr type name for SharedData
/// @export
#[miniextendr]
pub fn debug_shared_data_type_name() -> String {
    use miniextendr_api::externalptr::TypedExternal;
    SharedData::TYPE_NAME.to_string()
}

/// Get class of any R object (for cross-package testing)
/// @param x Any R object
/// @return Character vector of class names
/// @export
#[miniextendr]
pub fn get_r_class(x: SEXP) -> SEXP {
    use miniextendr_api::prelude::SexpExt;
    x.get_class()
}
// endregion

// region: Cross-package vctrs type export (producer_temp)

// A vctrs vector type the consumer package constructs and dispatches on.
//
// vctrs types are pure-R-attribute objects (class vector + data), and their
// behaviour (format, coercion, proxy) is implemented by S3 methods registered
// in NAMESPACE via `S3method()`. Once producer.pkg is loaded, those S3 methods
// live in R's global S3 method table, so ANY package — including consumer.pkg —
// dispatches on `producer_temp` correctly. No `R_GetCCallable` / vtable shim is
// involved: unlike trait-ABI ExternalPtr objects, vctrs export rides entirely
// on R's S3 method registry plus an exported constructor the consumer imports.
//
// `coerce = "double"` additionally emits `vec_ptype2.producer_temp.double` /
// `vec_cast.producer_temp.double` (and the reverse), so the consumer can cast a
// producer_temp to/from a bare double across the boundary.
#[cfg(feature = "vctrs")]
#[derive(miniextendr_api::Vctrs)]
#[vctrs(
    class = "producer_temp",
    base = "double",
    abbr = "degC",
    coerce = "double"
)]
pub struct ProducerTemp {
    #[vctrs(data)]
    values: Vec<f64>,
}

/// Create a `producer_temp` vctrs vector (Celsius temperatures).
///
/// This is the exported constructor consumer.pkg imports via
/// `importFrom(producer.pkg, new_temperature)` to build a producer-owned vctrs
/// type. Dispatch (format/coercion/`vec_c`) then resolves through R's S3 method
/// registry once producer.pkg is loaded.
///
/// @param x Numeric temperatures in Celsius.
/// @return A `producer_temp` vctrs vector.
/// @export
#[cfg(feature = "vctrs")]
#[miniextendr]
pub fn new_temperature(x: Vec<f64>) -> miniextendr_api::AsVctrs<ProducerTemp> {
    miniextendr_api::AsVctrs(ProducerTemp { values: x })
}
// endregion

// region: Cross-package vctrs inheritance (producer_oven_temp extends producer_temp)

// A vctrs type that inherits from `producer_temp` via `extends`. The derive:
//   1. Prepends the parent into the class vector:
//      c("producer_oven_temp", "producer_temp", "vctrs_vctr", "double").
//      Because `producer_oven_temp` defines no `format`/`vec_ptype_abbr` method,
//      S3 dispatch falls through the class vector to the parent's
//      `format.producer_temp` / `vec_ptype_abbr.producer_temp` automatically.
//   2. Emits bidirectional vec_ptype2/vec_cast stubs between child and parent.
//      Following vctrs' supertype rule, the common type of child and parent is
//      the PARENT, so `vec_c(child, parent)` resolves to `producer_temp`.
// The parent shares this type's `base = "double"`.
#[cfg(feature = "vctrs")]
#[derive(miniextendr_api::Vctrs)]
#[vctrs(
    class = "producer_oven_temp",
    base = "double",
    extends = "producer_temp"
)]
pub struct ProducerOvenTemp {
    #[vctrs(data)]
    values: Vec<f64>,
}

/// Create a `producer_oven_temp` vctrs vector that inherits from `producer_temp`.
///
/// Exercises `extends` (#1039): the child inherits the parent's format/abbr S3
/// methods through the class vector, and coercion between the two resolves to
/// the parent (the supertype). consumer.pkg imports this constructor to verify
/// inheritance dispatches across the package boundary.
///
/// @param x Numeric oven temperatures in Celsius.
/// @return A `producer_oven_temp` vctrs vector inheriting from `producer_temp`.
/// @export
#[cfg(feature = "vctrs")]
#[miniextendr]
pub fn new_oven_temperature(x: Vec<f64>) -> miniextendr_api::AsVctrs<ProducerOvenTemp> {
    miniextendr_api::AsVctrs(ProducerOvenTemp { values: x })
}
// endregion

// region: crate-level noexport postfix (#1454)

/// Internal entry point named through the crate default: `Cargo.toml` sets
/// `[package.metadata.miniextendr] noexport_postfix = "_impl"`, so the R
/// wrapper is `producer_internal_probe_impl` while the C symbol keeps the
/// Rust name.
#[miniextendr(noexport)]
pub fn producer_internal_probe() -> i32 {
    1454
}

/// The per-item `postfix` wins over the crate default.
#[miniextendr(noexport, postfix = "_own")]
pub fn producer_internal_probe_explicit() -> i32 {
    1
}

/// `r_name` wins over the crate default.
#[miniextendr(noexport, r_name = "producer_internal_probe_renamed")]
pub fn producer_internal_probe_r_name() -> i32 {
    2
}

/// Exported functions keep their Rust name; the default is for internal entry
/// points only.
#[miniextendr]
pub fn producer_exported_probe() -> i32 {
    3
}

// endregion

// region: crate-level call attribution (#1566)

/// Internal entry point attributed through the crate default: `Cargo.toml`
/// sets `call_attribution = "caller"`, so this wrapper binds `.mx_call` and
/// reports its hand-written caller (`producer_attributed()` in
/// `R/call-attribution.R`) without a per-item `call = caller`.
#[miniextendr(noexport)]
pub fn producer_attributed_probe(x: i32) -> Result<i32, String> {
    if x <= 0 {
        return Err(format!("x must be positive, got {x}"));
    }
    Ok(x)
}

/// The per-item attribute wins over the crate default: this one keeps the
/// wrapper's own call.
#[miniextendr(noexport, call = wrapper)]
pub fn producer_self_attributed_probe(x: i32) -> Result<i32, String> {
    if x <= 0 {
        return Err(format!("x must be positive, got {x}"));
    }
    Ok(x)
}

/// A crate default of `caller` never applies to an exported function: its
/// caller is arbitrary user code, so it falls back to `wrapper`.
#[miniextendr]
pub fn producer_exported_attributed_probe(x: i32) -> Result<i32, String> {
    if x <= 0 {
        return Err(format!("x must be positive, got {x}"));
    }
    Ok(x)
}

// endregion

// region: crate-level conversion error class

/// A positive count. Its `TryFromSexp::Error` implements `RConditionData`
/// with classes of its own; `Cargo.toml` sets `conversion_error_class =
/// ["producer_error_argument", "producer_error"]`, which follows them
/// (without repeating `producer_error`).
pub struct ProducerCount(i32);

/// Why an argument is not a [`ProducerCount`].
#[derive(Debug, miniextendr_api::condition::RCondition)]
#[condition(class = "producer_error")]
pub enum ProducerCountError {
    /// Not an integer scalar.
    #[condition(message = "expected an integer count ({reason})")]
    NotInteger {
        /// The underlying conversion error.
        reason: String,
    },
    /// Zero or negative.
    #[condition(message = "expected a positive count, got {value}")]
    NotPositive {
        /// The rejected value.
        value: i32,
    },
}

impl miniextendr_api::TryFromSexp for ProducerCount {
    type Error = ProducerCountError;

    ::miniextendr_api::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let value = <i32 as miniextendr_api::TryFromSexp>::try_from_sexp(sexp).map_err(|e| {
            ProducerCountError::NotInteger {
                reason: e.to_string(),
            }
        })?;
        if value <= 0 {
            return Err(ProducerCountError::NotPositive { value });
        }
        Ok(ProducerCount(value))
    }
}

/// Classed conversion error plus the crate default: a bad `n` raises
/// `c("producer_error_not_positive", "producer_error", "producer_error_argument", "rust_error", ...)`.
/// @param n A positive integer count.
#[miniextendr]
pub fn producer_count_twice(n: ProducerCount) -> i32 {
    n.0 * 2
}

/// Built-in type, refused in Rust: a bad `x` gets only
/// the crate default, `c("producer_error_argument", "producer_error", "rust_error", ...)`.
/// @param x An integer scalar.
#[miniextendr]
pub fn producer_int_twice(x: i32) -> i32 {
    x * 2
}

/// Scalar `AsNumeric` arguments: two values for `num` fail its R-side length
/// check, which raises the crate classes like a failed conversion (#1591).
/// The crate default `preconditions = false` drops the R-side checks, so
/// `num` keeps its own with `Checked` (#1566); `den` leaves them to the
/// conversion. The crate default `call = caller` names the delegate
/// `producer_ratio_caller()` (`R/call-attribution.R`).
/// @param num,den A number, string or factor label of length 1.
#[miniextendr(noexport)]
pub fn producer_ratio(num: Checked<AsNumeric>, den: AsNumeric) -> Option<f64> {
    let Checked(AsNumeric(num)) = num;
    Some(num? / den.0?)
}

/// An `AsNumericVec` argument: `"BLQ"` passes the R-side type check and fails
/// the Rust conversion, with the same classes as the length check above.
/// @param dv Numbers, strings or factor labels.
#[miniextendr(noexport)]
pub fn producer_peak(dv: AsNumericVec) -> Option<f64> {
    dv.0.into_iter().flatten().reduce(f64::max)
}

/// `no_na`, `inherits` and `choices` failures carry the crate classes too;
/// `call = wrapper` keeps the helpers' default call, the wrapper's own.
/// @param x A classed double vector without NA.
/// @param mode One of `"fast"`, `"slow"`.
#[miniextendr(noexport, call = wrapper)]
pub fn producer_named_checks(
    #[miniextendr(no_na)]
    #[miniextendr(inherits = "producer_num")]
    x: Vec<f64>,
    #[miniextendr(choices("fast", "slow"))] mode: &str,
) -> String {
    format!("{mode}: {}", x.iter().sum::<f64>())
}

/// `no_na` / `inherits` with the author's messages: the message is the
/// author's, the classes still the crate's. `x` keeps its type check under
/// the crate's `preconditions = false`, so the class message covers it.
/// @param x A classed double vector without NA.
#[miniextendr(noexport, call = wrapper)]
pub fn producer_named_checks_msg(
    #[miniextendr(no_na(message = "`x` must not contain NA"))]
    #[miniextendr(inherits(class = "producer_num", message = "`x` must be a `producer_num`"))]
    #[miniextendr(preconditions)]
    x: Vec<f64>,
) -> f64 {
    x.iter().sum()
}

/// `no_na` on a reading marker: the text `"NA"` passes `anyNA()` and is
/// refused after the conversion, with the crate classes like the R guard.
/// @param dv Numbers, strings or factor labels, none of them missing.
#[miniextendr(noexport, call = wrapper)]
pub fn producer_no_na_dv(#[miniextendr(no_na)] dv: AsNumericVec) -> f64 {
    dv.0.into_iter().flatten().sum()
}

/// The choices of `producer_named_checks()`'s `mode`, as an enum.
#[derive(Copy, Clone, Debug, PartialEq, miniextendr_api::MatchArg)]
#[match_arg(rename_all = "snake_case")]
pub enum ProducerMode {
    Fast,
    Slow,
}

/// `arg_error!` from a body (#1740): `mode` is checked by the body, which
/// raises the condition `producer_named_checks()`'s choices check raises,
/// crate classes included (the generated R fills them in).
/// @param mode A string; anything but `"fast"` or `"slow"` raises.
#[miniextendr(noexport, call = wrapper)]
pub fn producer_arg_error(mode: &str) -> String {
    if !matches!(mode, "fast" | "slow") {
        miniextendr_api::arg_error!(param = "mode", r#"'mode' should be one of "fast", "slow""#);
    }
    mode.to_string()
}

/// `match_arg_param()` on a raw `mode` (#1741): the result and the argument
/// error of `producer_named_checks()`'s check.
/// @param mode One of `"fast"`, `"slow"`, matched by the body.
#[miniextendr(noexport, call = wrapper)]
pub fn producer_match_arg_param(mode: SEXP) -> String {
    let mode: ProducerMode =
        miniextendr_api::match_arg_param(mode, "mode").unwrap_or_else(|e| e.raise());
    miniextendr_api::MatchArg::to_choice(&mode).to_string()
}

/// `producer_arg_error` under the crate default `call = caller`: the
/// condition names the call the wrapper's checks name.
/// @param mode A string; anything but `"fast"` or `"slow"` raises.
#[miniextendr(noexport)]
pub fn producer_arg_error_attributed(mode: &str) -> String {
    if !matches!(mode, "fast" | "slow") {
        miniextendr_api::arg_error!(param = "mode", r#"'mode' should be one of "fast", "slow""#);
    }
    mode.to_string()
}

/// `arg_error!` inside the raising guard ALTREP `RUnwind` callbacks use: no
/// generated R raises it, so Rust fills in the crate classes that
/// `miniextendr_init!` registered.
/// @param mode A string; anything but `"fast"` or `"slow"` raises.
#[miniextendr(noexport, call = wrapper)]
pub fn producer_arg_error_guard(mode: &str) -> String {
    miniextendr_api::unwind_protect::with_r_unwind_protect_or_raise(
        || {
            if !matches!(mode, "fast" | "slow") {
                miniextendr_api::arg_error!(
                    param = "mode",
                    r#"'mode' should be one of "fast", "slow""#
                );
            }
            mode.to_string()
        },
        None,
    )
}

// endregion

// region: crate-level roxygen prose links

/// Leading prose written for roxygen2: `Cargo.toml` sets
/// `roxygen_prose_links = "keep"`, so [producer_int_twice()] and
/// [producer_count_twice()] stay links on the generated page, as in the
/// `@param` below. Under the default they would lose their brackets.
/// @templateVar explanation The input is doubled.
///   One is added to the result.
/// @template calculation
/// @param x An integer scalar, doubled by [producer_int_twice()].
/// @eval paste0(
///   # Keep the newline after this R comment.
///   "@return Twice the input plus one."
/// )
/// @examples
/// producer_prose_links_probe(2L)
#[miniextendr]
pub fn producer_prose_links_probe(x: i32) -> i32 {
    producer_int_twice(x) + 1
}

// endregion

// The shared trait's private alias must not resolve to this conflicting one.
pub type LocalValues<T> = Vec<Vec<T>>;

/// Inherit the shared generic trait's echo method through its re-export.
#[miniextendr(env)]
impl shared_traits::RenamedValues<i32> for SimpleCounter {
    fn count(&self) -> i32 {
        self.value
    }
}

/// Create an ordinary external pointer for inherited-wrapper tests.
/// @param initial Initial counter value.
/// @return A SimpleCounter external pointer.
#[miniextendr]
pub fn new_counter_external(initial: i32) -> SimpleCounter {
    SimpleCounter::create(initial)
}

// region: borrowed external values and dots in trait methods (#2134)

/// Borrow a `Weight` and read the dots through the shared trait.
#[miniextendr]
impl shared_traits::Weighs for SimpleCounter {
    fn weigh(&self, weight: &shared_traits::Weight) -> i32 {
        self.value + weight.value
    }

    fn load(&self, weight: &mut shared_traits::Weight) {
        weight.value += self.value;
    }

    // Only the producer's R wrapper restricts names. The consumer's View
    // still passes the list through the same shared trait (#2175).
    #[miniextendr(dots = empty(allow = ["trace"]))]
    fn count_dots(&self, dots: &miniextendr_api::dots::Dots) -> i32 {
        i32::try_from(dots.as_list().len()).unwrap()
    }
}

/// Make a weight, the value the Weighs trait's methods borrow
/// @param value Integer scalar.
/// @return An external pointer to the weight
/// @export
#[miniextendr]
pub fn new_weight(value: i32) -> shared_traits::Weight {
    shared_traits::Weight { value }
}

/// Read a weight's value
/// @param weight A weight from new_weight()
/// @return The weight's value
/// @export
#[miniextendr]
pub fn weight_value(weight: &shared_traits::Weight) -> i32 {
    weight.value
}

// endregion

/// @noRd
#[miniextendr(env, noexport)]
impl shared_traits::Captures for SimpleCounter {
    fn capture(
        &self,
        cond: miniextendr_api::Quoted,
        tidy: miniextendr_api::Missing<miniextendr_api::Quosure>,
        environment: bool,
    ) -> SEXP {
        match tidy {
            miniextendr_api::Missing::Present(q) => q.sexp(),
            miniextendr_api::Missing::Absent if environment => cond.env(),
            miniextendr_api::Missing::Absent => cond.expr(),
        }
    }
}
