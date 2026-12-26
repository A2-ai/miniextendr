//! Condition macros and signal enum for the Rust→R condition pipeline.
//!
//! This module provides two things:
//!
//! 1. **[`struct@RCondition`] struct** — the internal panic payload used by `error!()`,
//!    `warning!()`, `message!()`, and `condition!()` macros. Caught by
//!    [`crate::unwind_protect::with_r_unwind_protect`] before the generic
//!    panic→error path, then forwarded to R as a structured condition with
//!    `rust_*` class layering via
//!    [`crate::error_value::make_rust_condition_value`].
//!
//! 2. **[`AsRError`] struct** — wraps any `E: std::error::Error` and
//!    preserves the full error chain (cause/source) when converting to an R
//!    error message. Use as the `Err` type in `Result` returns.
//!
//! # When to reach for what
//!
//! There are three Rust→R error-emission paths and they are not
//! interchangeable. The crate-level rationale (why tagged-SEXP at all, what
//! `error_in_r` defaults imply, and the `with_r_unwind_protect` leak) lives
//! on [`crate::error_value`]; the practical picking-one summary:
//!
//! - **`panic!`** — escape hatch. Becomes class `c("rust_error",
//!   "simpleError", "error", "condition")` with `kind = "panic"`. Use for
//!   genuine bugs or impossible states. Cheapest in source; coarsest in R
//!   (callers can only match `rust_error` / `error`, not a specific class).
//! - **`error!` / `warning!` / `message!` / `condition!`** (this module) —
//!   typed conditions. Same transport, but allow an optional `class =
//!   "name"` so R-side `tryCatch` can route by class. `warning!` /
//!   `message!` / `condition!` are the only way to emit non-error
//!   conditions; `panic!` is always an error.
//! - **`Result<T, E>` with [`AsRError<E>`]** — value-style propagation
//!   through Rust code. Converts at the boundary; `kind = "result_err"`.
//!   Best when the failure path is real-and-recoverable in Rust and the
//!   error chain (`std::error::Error::source`) is worth preserving.
//!
//! The runtime keeps `Rf_error` private because an R jump skips Rust
//! destructors. See the discussion of tagged conditions in
//! [`crate::error_value`].
//!
//! # Macro-vs-module name collision
//!
//! `#[macro_export]` puts each macro at the *crate root*, where `error!` and
//! `condition!` collide with the same-named modules `pub mod error` and `pub
//! mod condition`. The practical implication: `use miniextendr_api::{error,
//! condition}` imports the *modules*, not the macros, and a subsequent
//! `error!(...)` call fails to resolve.
//!
//! Workarounds, in rough order of ergonomics:
//!
//! 1. Invoke via fully-qualified path: `miniextendr_api::error!("...")`.
//! 2. `use miniextendr_api as mx;` then `mx::error!("...")`.
//! 3. `warning!` and `message!` have no module conflict — `use
//!    miniextendr_api::{warning, message};` works directly.
//!
//! See the individual macro docs for the per-macro reminder.
//!
//! # Condition macros
//!
//! The four macros are the user-facing API for raising non-panic conditions from
//! Rust. They ride the tagged-condition transport that every `#[miniextendr]`
//! function uses:
//!
//! ```ignore
//! use miniextendr_api::{error, warning, message, condition};
//!
//! #[miniextendr]
//! fn demo_error() {
//!     error!("something went wrong: {}", 42);
//! }
//!
//! #[miniextendr]
//! fn demo_warning() {
//!     warning!("something looks suspicious");
//! }
//!
//! #[miniextendr]
//! fn demo_message() {
//!     message!("progress: {} of {}", 1, 10);
//! }
//!
//! #[miniextendr]
//! fn demo_condition() {
//!     condition!("a signallable condition");
//! }
//! ```
//!
//! Optional `class =` extension for programmatic catching:
//!
//! ```ignore
//! #[miniextendr]
//! fn typed_error(name: &str) {
//!     error!(class = "my_error", "missing field: {name}");
//! }
//! ```
//!
//! ```r
//! tryCatch(typed_error("x"), my_error = function(e) "caught!")
//! # [1] "caught!"
//! ```
//!
//! Optional `data =` extension attaches structured fields readable as
//! `e$<name>` in handlers (rlang-`abort()`-style):
//!
//! ```ignore
//! #[miniextendr]
//! fn validate(value: i32) {
//!     if !(0..=100).contains(&value) {
//!         miniextendr_api::error!(
//!             class = "validation_error",
//!             data = [("value", value), ("min", 0), ("max", 100)],
//!             "value {value} out of range"
//!         );
//!     }
//! }
//! ```
//!
//! ```r
//! tryCatch(validate(150L), validation_error = function(e) c(e$value, e$min, e$max))
//! # [1] 150   0 100
//! ```
//!
//! Supported `data` value types (anything with `RValue: From<_>`): scalars and
//! `Vec`s of `i32`, `f64`, `bool`, `String` / `&str`; their NA-aware `Option` /
//! `Vec<Option<_>>` forms (`None` → R `NA`); the wide-integer ladder (`i64` /
//! `u32`, narrowed to `integer(1)` when it fits, `double(1)` otherwise); and the
//! [`RValue::debug`](crate::RValue::debug) escape hatch, which stringifies any
//! `T: Debug`. For nested lists or complex/raw/NA-bearing values build an
//! [`RValue`](crate::RValue) directly. The payload is built as a Send-safe owned
//! value at the call site and materialised as R objects at the unwind
//! boundary.
//!
//! Three `data =` grammars are accepted (see [`crate::error!`]):
//! - single pair: `data = ("name", value)`
//! - bracketed list: `data = [("a", v1), ("b", v2)]`
//! - keyed builder sugar: `data = { value = 42, code = 7 }` (bare-ident keys)
//!
//! # `AsRError`
//!
//! ```ignore
//! use miniextendr_api::condition::AsRError;
//!
//! #[miniextendr]
//! fn parse_config(path: &str) -> Result<i32, AsRError<std::io::Error>> {
//!     let content = std::fs::read_to_string(path).map_err(AsRError)?;
//!     Ok(content.len() as i32)
//! }
//! ```

// region: ConditionData — Send-safe owned condition-data payload

/// Named condition-data payload: an ordered list of `(name, value)` pairs.
///
/// Produced by the macros' `data = ...` form and consumed by
/// [`crate::error_value::make_rust_condition_value`]. Each value is an
/// [`RValue`](crate::RValue) — an owned, `Send`, R-native value tree. Send-safe
/// by construction (no live `SEXP`), so the payload can travel through
/// `panic_any`, whose payload must be `Send`; the R objects are materialised
/// on the main thread at the unwind boundary.
///
/// The macros accept any value with `RValue: From<_>` (scalars and `Vec`s of
/// `i32` / `f64` / `bool` / `String` / `&str`; their NA-aware `Option` /
/// `Vec<Option<_>>` forms; the `i64` / `u32` wide-integer ladder); a scalar
/// `7i32` becomes `integer(1)` and a `Vec<i32>` becomes `integer(n)`. Any
/// `T: Debug` rides along via [`RValue::debug`](crate::RValue::debug). For
/// nested lists or complex/raw values build an [`RValue`](crate::RValue)
/// directly.
pub type ConditionData = Vec<(String, crate::RValue)>;

// endregion

// region: ConditionCall — whether a condition reports a call

/// Which call a condition reports (`conditionCall()`): R's
/// `warning(..., call. = FALSE)` / `stop(..., call. = FALSE)` per condition,
/// or a call the function builds.
///
/// Every condition a `#[miniextendr]` function raises carries the call its
/// transport captured: the wrapper's call as written (or the caller's, under
/// `call = caller`), `NULL` in ALTREP and connection callbacks. A condition
/// about the data rather than the call opts out with [`ConditionCall::None`];
/// one that should read like the code the user wrote, such as
/// `x$table <- value` from a replacement method, names it with
/// [`ConditionCall::Given`]. Its siblings from the same function keep their
/// call.
///
/// Spellings, first in [`crate::warning!`], [`crate::error!`],
/// [`crate::condition!`], [`crate::arg_error!`] and the `defer_*!` macros:
/// `call = none`, or `call = <expr>` for an [`RCallValue`](crate::RCallValue)
/// (or a `ConditionCall`). Also [`RError::without_call`] /
/// [`RError::with_call`]; `#[condition(call = none)]` or
/// `#[condition(call = <expr>)]` on a `#[derive(RCondition)]` type or
/// variant; or an [`RConditionData::call`] impl.
///
/// On the tagged condition value the choice is the `call` slot itself:
/// `FALSE` for [`ConditionCall::None`], the call for
/// [`ConditionCall::Given`], read back by the R helper (and by the trait-ABI
/// re-panic, [`RCondition::from_tagged_sexp`]).
#[derive(Debug, Clone, Default)]
pub enum ConditionCall {
    /// The call the transport captured (the default).
    #[default]
    Inherit,
    /// No call: `conditionCall()` is `NULL` and the printed condition has no
    /// `In f(...) :` prefix.
    None,
    /// This call, built on R's main thread when the condition is raised. A
    /// call R can't build (a name R refuses, see
    /// [`RCallValue::unbuildable`](crate::RCallValue::unbuildable)) falls back
    /// to [`Inherit`](Self::Inherit), so the condition is still raised. A
    /// condition carried inside another (its `e$parent`, an entry of
    /// `e$errors`) reports the call the transport captured instead, as for
    /// `Inherit` (#2414). Boxed, so a choice stays small inside every error
    /// type that carries one.
    Given(Box<crate::RCallValue>),
}

impl From<crate::RCallValue> for ConditionCall {
    fn from(call: crate::RCallValue) -> Self {
        ConditionCall::Given(Box::new(call))
    }
}

// endregion

// region: RCondition — structured condition payload

/// Which R signal an [`RCondition`](struct@RCondition) raises: one kind of the tagged condition
/// value ([`crate::error_value::kind`]).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum ConditionKind {
    /// An R error raised by `error!(...)`.
    #[default]
    Error,
    /// A Rust panic caught by the producer's boundary.
    Panic,
    /// A failed result or return-value conversion.
    ResultErr,
    /// A required return value was absent.
    NoneErr,
    /// An R warning (`kind = "warning"`): raised by `warning!(...)`.
    Warning,
    /// An R message (`kind = "message"`): raised by `message!(...)`, and
    /// queued by [`crate::defer_message()`]. A message never reports a call,
    /// whatever the condition's `call` says.
    Message,
    /// A plain R condition (`kind = "condition"`): raised by
    /// `condition!(...)`.
    Condition,
    /// An argument error (`kind = "conversion"`): raised by
    /// [`crate::arg_error!`] / [`ArgError::raise`] (built by
    /// [`RCondition::__mx_arg_error`]), and a failed argument conversion once
    /// reconstructed across a package boundary.
    Conversion,
}

impl ConditionKind {
    /// The kind as the tagged condition value writes it, one of
    /// [`crate::error_value::kind`].
    pub fn as_str(self) -> &'static str {
        use crate::error_value::kind;
        match self {
            ConditionKind::Error => kind::ERROR,
            ConditionKind::Panic => kind::PANIC,
            ConditionKind::ResultErr => kind::RESULT_ERR,
            ConditionKind::NoneErr => kind::NONE_ERR,
            ConditionKind::Warning => kind::WARNING,
            ConditionKind::Message => kind::MESSAGE,
            ConditionKind::Condition => kind::CONDITION,
            ConditionKind::Conversion => kind::CONVERSION,
        }
    }
}

/// Owned payload for structured R conditions.
///
/// `#[derive(RCondition)]` gives a struct or enum a conversion into this
/// payload. Its `#[condition(kind = warning)]` (or `error` / `message` /
/// `condition`) chooses the signal; an enum variant can override the kind.
/// Convert with `RCondition::from(value)`, then call [`defer`](Self::defer)
/// to accompany a return value, or [`raise`](Self::raise) to leave Rust.
///
/// Raised by the `error!()`, `warning!()`, `message!()`, and `condition!()`
/// macros via `std::panic::panic_any`. Caught by `with_r_unwind_protect`
/// before the generic panic→string path and forwarded to R as a tagged SEXP
/// with `rust_*` class layering. The `defer_*` family
/// ([`crate::deferred_condition`]) queues the same payloads instead of
/// panicking, so the call still returns its value.
///
/// The [`kind`](Self::kind) chooses the signal; the other parts are the
/// message, the user classes (prepended to the `rust_*` layering, empty for
/// none), the optional `data` fields and the [`ConditionCall`] choice. All
/// are owned and `Send`, so the payload can travel through `panic_any`.
///
/// The default is an error with an empty message, no classes, no fields and
/// the captured call, so a literal names only what differs:
///
/// ```ignore
/// RCondition {
///     kind: ConditionKind::Warning,
///     message: "the fit did not converge".into(),
///     class: vec!["pkg_warning_convergence".into()],
///     ..Default::default()
/// }
/// .defer();
/// ```
#[derive(Debug, Clone, Default)]
pub struct RCondition {
    /// The R signal: error, warning, message, condition or argument error.
    pub kind: ConditionKind,
    /// Human-readable condition message, as `conditionMessage()` reads it.
    pub message: String,
    /// User classes, most specific first, before the framework's classes.
    pub class: Vec<String>,
    /// Named fields attached to the R condition, read as `e$<name>`.
    pub data: Option<ConditionData>,
    /// Which call the condition reports; a message never reports one.
    pub call: ConditionCall,
    /// The original error object forwarded through a trait View. When present,
    /// the R handler receives this object with its own call, classes and fields.
    pub r_condition: Option<RConditionObject>,
    /// The cause, raised as `e$parent` ([`with_parent`](Self::with_parent)).
    pub parent: Option<ConditionParent>,
}

/// The cause of a condition, raised as its `e$parent`
/// ([`RCondition::with_parent`], [`RError::with_parent`]).
///
/// The cause is not signalled, and its classes stay out of the condition's
/// own class vector.
#[derive(Debug, Clone)]
pub enum ConditionParent {
    /// A condition Rust built: `e$parent` is built like the condition itself,
    /// with its own classes, fields, call and parent.
    Rust(Box<RCondition>),
    /// An existing R condition: `e$parent` is that object as it is,
    /// with R's classes, fields and call.
    R(RConditionObject),
}

impl From<RConditionObject> for ConditionParent {
    fn from(object: RConditionObject) -> Self {
        Self::R(object)
    }
}

impl From<RCondition> for ConditionParent {
    fn from(cause: RCondition) -> Self {
        ConditionParent::Rust(Box::new(cause))
    }
}

/// The condition the evaluation raised (for a failure R raised nothing for,
/// a parse failure say, the `simpleError` Rust built with the message).
impl From<&crate::expression::REvalError> for ConditionParent {
    fn from(e: &crate::expression::REvalError) -> Self {
        Self::R(e.into())
    }
}

impl From<&crate::expression::REvalError> for RConditionObject {
    fn from(e: &crate::expression::REvalError) -> Self {
        // Only a caught condition can carry our evaluator's tryCatch frame.
        // SAFETY: REvalError roots its condition on R's main thread. Protect
        // any copy before preserving it.
        unsafe {
            let object = crate::OwnedProtect::new(crate::expression::without_try_catch_frame_call(
                e.condition(),
            ));
            Self::new(object.get(), e.message().to_owned(), e.classes().to_vec())
        }
    }
}

impl From<crate::expression::REvalError> for ConditionParent {
    fn from(e: crate::expression::REvalError) -> Self {
        ConditionParent::from(&e)
    }
}

/// An R condition object kept for signalling or as a cause ([`ConditionParent::R`]).
///
/// The object is on R's precious list until the last copy drops. Copies share
/// it, so cloning one, or the condition holding it, does not touch R, and it
/// can move to another thread with the condition. Dropped on R's main
/// thread, the object is released at once; dropped on another thread, it is
/// released by R's next evaluation from Rust. The cached message and classes
/// can be read on any thread.
#[derive(Clone)]
pub struct RConditionObject(std::sync::Arc<KeptConditionObject>);

struct KeptConditionObject {
    object: crate::SEXP,
    message: String,
    classes: Vec<String>,
}

// SAFETY: the object is read only on R's main thread (when a tagged value is
// built from the condition holding it), and released there (`Drop`).
unsafe impl Sync for KeptConditionObject {}

impl Drop for KeptConditionObject {
    fn drop(&mut self) {
        // SAFETY: the last owner releases the entry added in `new`.
        unsafe { crate::unwind_protect::release_preserved(self.object) };
    }
}

impl RConditionObject {
    /// Keep an existing R condition for [`RError::with_parent`] or
    /// [`RCondition::with_parent`], without signalling or evaluating it.
    ///
    /// Call on R's main thread with an object inheriting from `condition`.
    /// The supplied message is the Rust-side [`message`](Self::message).
    /// This does not call `conditionMessage()` or change the object's fields.
    /// The handle roots the condition and everything it references. Create
    /// it when attaching the cause to avoid rooting a long-lived cycle.
    pub fn from_sexp_with_message(
        object: crate::SEXP,
        message: impl Into<String>,
    ) -> Result<Self, crate::from_r::SexpError> {
        use crate::SexpExt;
        use crate::from_r::SexpClassError;

        if object.is_null_ptr() {
            return Err(crate::from_r::SexpError::InvalidValue(
                "expected an R condition, got a null pointer".into(),
            ));
        }
        // SAFETY: root the input immediately, including while copying its
        // classes and preserving the object on the R thread.
        let _guard = unsafe { crate::OwnedProtect::new(object) };
        if !object.inherits_class(c"condition") {
            return Err(SexpClassError {
                expected: "an R condition",
                actual: object.type_of(),
            }
            .into());
        }
        // SAFETY: the guard keeps the object's class vector reachable.
        let classes = unsafe { crate::expression::string_vector(object.get_class()) };
        Ok(unsafe { Self::new(object, message.into(), classes) })
    }

    /// Keep `object`, with its `message` and `classes`.
    ///
    /// # Safety
    ///
    /// R's main thread; `object` rooted until this returns.
    pub(crate) unsafe fn new(object: crate::SEXP, message: String, classes: Vec<String>) -> Self {
        unsafe { crate::sys::R_PreserveObject(object) };
        RConditionObject(std::sync::Arc::new(KeptConditionObject {
            object,
            message,
            classes,
        }))
    }

    /// The message supplied by the caller or captured from `conditionMessage()`.
    pub fn message(&self) -> &str {
        &self.0.message
    }

    /// The condition's class vector (`class()`).
    pub fn classes(&self) -> &[String] {
        &self.0.classes
    }

    /// The object, rooted while `self` lives. Read it on R's main thread only.
    pub(crate) fn sexp(&self) -> crate::SEXP {
        self.0.object
    }
}

impl std::fmt::Debug for RConditionObject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RConditionObject")
            .field("message", &self.0.message)
            .field("classes", &self.0.classes)
            .finish_non_exhaustive()
    }
}

impl RCondition {
    /// Leave the current Rust body with this condition.
    ///
    /// The enclosing miniextendr guard forwards it to R with its kind and
    /// metadata intact. Like `warning!`, raising a warning still exits Rust:
    /// muffling it in R does not resume this Rust body. Use [`defer`](Self::defer)
    /// to keep computing and return a value.
    #[track_caller]
    pub fn raise(self) -> ! {
        std::panic::panic_any(self)
    }

    /// Queue this condition until the current guarded call returns.
    ///
    /// Preserves its declared kind, classes, fields and call policy, including
    /// for a mixed-kind enum. Errors queued here stop R at that boundary.
    ///
    /// From another thread it goes to R's main thread over a channel; see
    /// [Threads and boundaries](crate::deferred_condition#threads-and-boundaries).
    pub fn defer(self) {
        crate::deferred_condition::defer(self);
    }

    /// The error condition of a classed error value: its
    /// [`message`](RConditionData::message), [`class`](RConditionData::class),
    /// [`data`](RConditionData::data) fields and
    /// [`call`](RConditionData::call) choice, as a `Result` return raises it.
    ///
    /// For raising a typed error by hand where no `Result` reaches the
    /// generated code, such as a helper deep inside a body:
    ///
    /// ```ignore
    /// let model = load(path).unwrap_or_else(|e| RCondition::from_data(&e).raise());
    /// ```
    ///
    /// Raised, it is `kind = "error"`; returned as `Err` it would be
    /// `"result_err"`. Both are R errors with the same classes and fields.
    /// A `data()` field with a reserved name (`message`, `call`, `kind`)
    /// panics here, as in a generated `Err` arm.
    ///
    /// The cause `e` carries is kept as the parent. For an
    /// [`REvalError`](crate::expression::REvalError) that is the condition R
    /// raised: the error has R's message, and `e$parent` is R's object.
    #[track_caller]
    pub fn from_data<E: RConditionData + ?Sized>(e: &E) -> RCondition {
        RCondition {
            kind: ConditionKind::Error,
            message: e.message(),
            class: e.class(),
            data: check_err_fields(e.data(), e.__mx_keeps_internal_fields()),
            call: e.call(),
            parent: e.__mx_parent(),
            r_condition: None,
        }
    }

    /// Split into the kind (one of [`crate::error_value::kind`]) and the
    /// [`ErrParts`] (message, class, data, call choice) that
    /// `crate::error_value::condition_parts_value` builds the tagged value
    /// from.
    pub(crate) fn into_parts(self) -> (&'static str, ErrParts) {
        (
            self.kind.as_str(),
            ErrParts {
                r_condition: self.r_condition,
                message: self.message,
                class: self.class,
                data: self.data,
                call: self.call,
                parent: self.parent,
            },
        )
    }

    /// This condition with `parent` as its cause, as `rlang::abort(parent = )`
    /// chains conditions.
    ///
    /// R gets the cause as the field `e$parent`, not signalled. The cause's
    /// classes stay out of this condition's class vector, so a handler
    /// written for the cause's class does not catch this condition; code that
    /// wants the cause branches on it: `inherits(e$parent, "pkg_error_config")`.
    ///
    /// - An [`RCondition`](struct@RCondition) cause is a condition object
    ///   built like this one, with its own classes, message, fields and
    ///   parent. It reports its call choice: a given call
    ///   ([`ConditionCall::Given`]), none for `call = none`, else the call the
    ///   transport captured, which is this condition's unless this one was
    ///   given a call.
    /// - An [`REvalError`](crate::expression::REvalError) cause is the
    ///   condition R raised, as it is: `e$parent` has R's classes, fields
    ///   and call.
    /// - [`RConditionObject::from_sexp_with_message`] keeps a condition
    ///   supplied as an argument without signalling it.
    ///
    /// A second `with_parent` replaces the first, and the cause replaces a
    /// `data` field this condition names `parent`.
    ///
    /// ```ignore
    /// match catch_condition(|| load_config(path)) {
    ///     Ok(value) => value,
    ///     Err(cause) => RCondition {
    ///         message: format!("could not load the model: {}", cause.message),
    ///         class: vec!["pkg_error_load".into()],
    ///         ..Default::default()
    ///     }
    ///     .with_parent(cause)
    ///     .raise(),
    /// }
    /// ```
    pub fn with_parent(mut self, parent: impl Into<ConditionParent>) -> Self {
        self.parent = Some(parent.into());
        self
    }

    /// The payload of [`crate::arg_error!`] and [`ArgError::raise`]: the
    /// argument error of parameter `param` (its R name) with `message`.
    ///
    /// `kind = "conversion"`, `e$param` as the only data field, and the class
    /// `CONVERSION_ERROR_CLASS_MARKER`, which the generated R replaces with
    /// the crate's `conversion_error_class`: the condition the wrapper's own
    /// argument checks raise (`.miniextendr_arg_error`).
    #[doc(hidden)]
    pub fn __mx_arg_error(param: impl Into<String>, message: String, call: ConditionCall) -> Self {
        RCondition {
            kind: ConditionKind::Conversion,
            message,
            class: vec![CONVERSION_ERROR_CLASS_MARKER.to_string()],
            data: Some(vec![(
                CONVERSION_PARAM_FIELD.to_string(),
                crate::RValue::from(param.into()),
            )]),
            call,
            ..Default::default()
        }
    }
}

/// The class that stands for the crate's `conversion_error_class` in a tagged
/// condition value (#1740).
///
/// A `macro_rules!` macro cannot read `[package.metadata.miniextendr]`, so
/// [`crate::arg_error!`] cannot name the crate's classes the way the
/// generated conversion arms do. It writes this class instead, and the
/// generated R wrapper's `.miniextendr_raise_condition` replaces it with
/// `.miniextendr_conversion_error_class`, the binding its own argument checks
/// read. The string is that binding's name. Where no generated wrapper raises
/// the condition (a raising guard: an ALTREP `RUnwind` callback,
/// [`crate::unwind_protect::with_r_unwind_protect_or_raise`]) Rust replaces it
/// with the classes `miniextendr_init!` registered for the package
/// (`resolve_conversion_error_class_marker`). So does a trait-ABI shim
/// ([`crate::unwind_protect::with_r_unwind_protect_shim`]): the condition is
/// raised by another package's wrapper, and takes the implementing package's
/// classes, as from that package's own wrapper.
pub(crate) const CONVERSION_ERROR_CLASS_MARKER: &str = ".miniextendr_conversion_error_class";

/// `class` with `CONVERSION_ERROR_CLASS_MARKER` replaced by `crate_classes`,
/// in place, as the generated `.miniextendr_raise_condition` replaces it in R.
/// A raising guard has no generated R to do it, so it calls this with
/// [`crate_conversion_error_class`].
pub(crate) fn resolve_conversion_error_class_marker(
    class: Vec<String>,
    crate_classes: &[&str],
) -> Vec<String> {
    let mut resolved = Vec::with_capacity(class.len() + crate_classes.len());
    for c in class {
        if c == CONVERSION_ERROR_CLASS_MARKER {
            resolved.extend(crate_classes.iter().map(|&k| k.to_string()));
        } else {
            resolved.push(c);
        }
    }
    resolved
}

/// The package crate's `conversion_error_class`, from the entry
/// `miniextendr_init!` registers in
/// [`MX_CONVERSION_ERROR_CLASS`](static@crate::registry::MX_CONVERSION_ERROR_CLASS)
/// (each package links its own copy of this crate, so it is that package's),
/// or on wasm32 from the `wasm_registry.rs` snapshot (#1768). Empty when the
/// crate sets none.
pub(crate) fn crate_conversion_error_class() -> &'static [&'static str] {
    crate::registry::conversion_error_class()
}

/// Run `f`, returning a condition raised inside it as `Err` instead of
/// letting it reach R; any other unwind carries on.
///
/// For a body that turns another function's failure into its own result: a
/// refusal that names the reason, a fallback, a retry.
///
/// ```ignore
/// use miniextendr_api::condition::catch_condition;
///
/// match catch_condition(|| load_config(path)) {
///     Ok(object) => object,
///     Err(cause) => error!(
///         class = "pkg_error_load",
///         data = ("cause", cause.message.clone()),
///         "cannot load the model: {}", cause.message
///     ),
/// }
/// ```
///
/// **Caught:** every [`RCondition`](struct@RCondition) payload, with its kind, classes, data
/// and call choice: [`error!`](crate::error!) / [`rust_error!`](crate::rust_error!),
/// [`warning!`](crate::warning!), [`message!`](crate::message!),
/// [`condition!`](crate::condition!), [`RCondition::raise`], the argument and
/// conversion errors ([`RCondition::__mx_arg_error`]) and the `ExternalPtr` type
/// errors. An `Err` can be raised again with [`RCondition::raise`] or queued
/// with [`RCondition::defer`].
///
/// **Resumed** unchanged, with [`std::panic::resume_unwind`]:
/// - an R error, interrupt or other R exit crossing the Rust frames (R code
///   run through [`with_r_unwind_protect`](crate::unwind_protect::with_r_unwind_protect)
///   or [`eval_with_handlers`](crate::expression::eval_with_handlers)), so
///   R carries on to the context it was jumping to;
/// - a plain `panic!()` or any other payload, which still becomes an R error
///   at the boundary, with its source location.
///
/// Use [`try_eval_with_handlers`](crate::expression::try_eval_with_handlers)
/// to get an R error back as a value.
///
/// Deferred conditions queued inside `f` stay queued (see
/// [`deferred_condition::capture`](crate::deferred_condition::capture)). A
/// caught raise still runs the panic hook: with `MINIEXTENDR_BACKTRACE=true`
/// it prints the panic to stderr.
pub fn catch_condition<T>(f: impl FnOnce() -> T) -> Result<T, RCondition> {
    match std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)) {
        Ok(value) => Ok(value),
        Err(payload) => match payload.downcast::<RCondition>() {
            Ok(condition) => Err(*condition),
            Err(payload) => std::panic::resume_unwind(payload),
        },
    }
}

// endregion

// region: Macros

/// Internal: one condition-data field name, validated against the reserved
/// slots. Not part of the public API.
///
/// - `lit "name"` / `ident name`: the name is a literal, so the reserved-name
///   check runs at compile time (`const` assertion) and the field costs one
///   `to_string()` at runtime.
/// - `expr <e>`: a computed name; checked at runtime by
///   [`crate::condition::check_condition_field_name`].
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_condition_field_name {
    (lit $name:literal) => {{
        const _: () = ::core::assert!(
            !$crate::condition::is_reserved_condition_field($name),
            "condition data field name is reserved: `message`, `call` and `kind` are the condition's own slots, and `.mx_parent` and `.mx_errors` carry its parent and its failed elements; rename the field"
        );
        ::std::string::String::from($name)
    }};
    (ident $name:ident) => {{
        const _: () = ::core::assert!(
            !$crate::condition::is_reserved_condition_field(::core::stringify!($name)),
            "condition data field name is reserved: `message`, `call` and `kind` are the condition's own slots, and `.mx_parent` and `.mx_errors` carry its parent and its failed elements; rename the field"
        );
        ::std::string::String::from(::core::stringify!($name))
    }};
    (expr $name:expr) => {
        $crate::condition::check_condition_field_name(::std::string::ToString::to_string(&($name)))
    };
}

/// Internal: one `(name, value)` pair of a bracketed `data = [...]` list; the
/// name goes through the reserved-slot check (compile time for literals).
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_condition_pair {
    (($name:literal, $value:expr $(,)?)) => {
        ($crate::__mx_condition_field_name!(lit $name), $crate::RValue::from($value))
    };
    (($name:expr, $value:expr $(,)?)) => {
        ($crate::__mx_condition_field_name!(expr $name), $crate::RValue::from($value))
    };
}

/// Internal: normalise a macro `data = ...` argument into
/// `Option<ConditionData>`. Not part of the public API.
///
/// Three forms are accepted:
/// - a single pair: `("name", value)`
/// - a bracketed list of pairs: `[("a", v1), ("b", v2)]`
/// - keyed builder sugar: `{ name = value, other = value }` — the field name is
///   a bare identifier (stringified by the macro), so `{ value = 42, code = 7 }`
///   is shorthand for `[("value", 42), ("code", 7)]`.
///
/// Each `value` is converted via `RValue::from`, so any type with an `RValue`
/// `From` impl (the scalar/vector/`Option`/wide-integer set, and tuples of
/// those as unnamed lists) works without ceremony.
///
/// Field names are checked against the condition's own slots (`message` /
/// `call` / `kind`): at compile time when the name is a literal or bare
/// identifier, at runtime otherwise.
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_condition_data {
    (($name:literal, $value:expr $(,)?)) => {
        ::std::option::Option::Some(::std::vec![(
            $crate::__mx_condition_field_name!(lit $name),
            $crate::RValue::from($value),
        )])
    };
    (($name:expr, $value:expr $(,)?)) => {
        ::std::option::Option::Some(::std::vec![(
            $crate::__mx_condition_field_name!(expr $name),
            $crate::RValue::from($value),
        )])
    };
    ([ $($pair:tt),* $(,)? ]) => {
        ::std::option::Option::Some(::std::vec![
            $( $crate::__mx_condition_pair!($pair), )*
        ])
    };
    ({ $($name:ident = $value:expr),* $(,)? }) => {
        ::std::option::Option::Some(::std::vec![
            $(
                (
                    $crate::__mx_condition_field_name!(ident $name),
                    $crate::RValue::from($value),
                ),
            )*
        ])
    };
}

/// Internal: parse the shared option grid of `error!` / `warning!` /
/// `condition!` and the `defer_*!` macros into `(call, class, data, message)`.
/// Not part of the public API.
///
/// Accepted orders (every part optional except the message):
/// `call = none` or `call = <expr>`, then `class = ..`, then `data = ..`,
/// then the `format!` arguments. `<expr>` is a
/// [`RCallValue`](crate::RCallValue) or a
/// [`ConditionCall`]. `class` takes anything
/// implementing [`crate::condition::ConditionClass`] (one string or several).
/// `call = wrapper` / `call = caller` (the `#[miniextendr(call = ...)]`
/// settings), or a `call` after `class` / `data`, is a compile error: a
/// `format!` string must start with a literal, so `call` as the first token is
/// never a message.
///
/// ```compile_fail
/// # use miniextendr_api as mx;
/// # fn f() {
/// mx::warning!(call = wrapper, "no such call option");
/// # }
/// ```
///
/// ```compile_fail
/// # use miniextendr_api as mx;
/// # fn f() {
/// mx::warning!(class = "pkg_warning", call = none, "`call` goes first");
/// # }
/// ```
///
/// ```
/// # use miniextendr_api as mx;
/// # fn f() {
/// mx::warning!(call = none, class = "pkg_warning", data = { n = 1 }, "plain");
/// # }
/// ```
///
/// ```
/// # use miniextendr_api as mx;
/// # fn f() {
/// let call = mx::RCallValue::new("f").arg(mx::RCallPart::symbol("x"));
/// mx::warning!(call = call, class = "pkg_warning", "given");
/// # }
/// ```
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_condition_parts {
    // The option grid after the `call` choice: `(class, data, message)`.
    (@options class = $class:expr, call $($rest:tt)*) => {
        $crate::__mx_condition_parts!(@misplaced_call)
    };
    (@options class = $class:expr, data = $data:tt, call $($rest:tt)*) => {
        $crate::__mx_condition_parts!(@misplaced_call)
    };
    (@options data = $data:tt, call $($rest:tt)*) => {
        $crate::__mx_condition_parts!(@misplaced_call)
    };
    (@options class = $class:expr, data = $data:tt, $($arg:tt)*) => {
        (
            $crate::condition::ConditionClass::into_condition_class($class),
            $crate::__mx_condition_data!($data),
            ::std::format!($($arg)*),
        )
    };
    (@options data = $data:tt, $($arg:tt)*) => {
        (
            ::std::vec::Vec::<::std::string::String>::new(),
            $crate::__mx_condition_data!($data),
            ::std::format!($($arg)*),
        )
    };
    (@options class = $class:expr, $($arg:tt)*) => {
        (
            $crate::condition::ConditionClass::into_condition_class($class),
            ::std::option::Option::<$crate::condition::ConditionData>::None,
            ::std::format!($($arg)*),
        )
    };
    (@options $($arg:tt)*) => {
        (
            ::std::vec::Vec::<::std::string::String>::new(),
            ::std::option::Option::<$crate::condition::ConditionData>::None,
            ::std::format!($($arg)*),
        )
    };
    (@options call $($rest:tt)*) => {
        ::core::compile_error!("condition macros: `call = ...` is given twice")
    };
    (@misplaced_call) => {
        ::core::compile_error!(
            "condition macros: `call = ...` comes first, before `class = ...` and `data = ...`: \
             `warning!(call = none, class = \"...\", \"...\")`"
        )
    };
    // Entry: the optional `call = none` / `call = <expr>`, then the option
    // grid. `none` is also an expression, so its arm comes first.
    (call = none, $($rest:tt)+) => {
        $crate::__mx_condition_parts!(@call $crate::condition::ConditionCall::None; $($rest)+)
    };
    (call = wrapper $($rest:tt)*) => {
        $crate::__mx_condition_parts!(@wrapper_or_caller)
    };
    (call = caller $($rest:tt)*) => {
        $crate::__mx_condition_parts!(@wrapper_or_caller)
    };
    (call = $call:expr, $($rest:tt)+) => {
        $crate::__mx_condition_parts!(
            @call <$crate::condition::ConditionCall as ::core::convert::From<_>>::from($call);
            $($rest)+
        )
    };
    (call $($rest:tt)*) => {
        ::core::compile_error!(
            "condition macros: the call option is `call = none` (no call, like R's \
             `call. = FALSE`) or `call = <expr>` (an `RCallValue`), and it comes first, \
             followed by a comma: `warning!(call = none, \"...\")`"
        )
    };
    (@wrapper_or_caller) => {
        ::core::compile_error!(
            "condition macros: `wrapper` and `caller` are `#[miniextendr(call = ...)]` settings; \
             a condition's `call` is `none` or an expression giving the call (an `RCallValue`)"
        )
    };
    (@call $call:expr; $($rest:tt)+) => {{
        let (__mx_class, __mx_data, __mx_message) =
            $crate::__mx_condition_parts!(@options $($rest)+);
        ($call, __mx_class, __mx_data, __mx_message)
    }};
    ($($rest:tt)*) => {{
        let (__mx_class, __mx_data, __mx_message) =
            $crate::__mx_condition_parts!(@options $($rest)*);
        (
            $crate::condition::ConditionCall::Inherit,
            __mx_class,
            __mx_data,
            __mx_message,
        )
    }};
}

/// Raise an R error from Rust with `rust_error` class layering.
///
/// Rides the tagged-condition transport that every `#[miniextendr]` function uses.
/// The raised condition has class `c("rust_error", "simpleError", "error", "condition")`.
///
/// An optional `class = "name"` form prepends a custom class for programmatic catching:
/// `c("name", "rust_error", "simpleError", "error", "condition")`. `class` also
/// takes a vector (`class = ["pkg_error_missing_field", "pkg_error"]`, or any
/// [`ConditionClass`] value) so handlers can catch the family or the member.
///
/// The framework layers (`rust_error`, `simpleError`, `error`, `condition`)
/// always follow the user classes; no option leaves them out. Handlers and
/// `inherits()` see the user classes as on an R `errorCondition()`; a test
/// that compares the whole class vector with an R implementation's compares
/// the leading classes instead.
///
/// # Structured `data = ...` payloads
///
/// An optional `data = ...` form (after `class`, before the message) attaches
/// named fields to the condition object, rlang-`abort()`-style. Handlers read
/// them as `e$<name>` instead of parsing the message string:
///
/// ```ignore
/// // Single field:
/// mx::error!(class = "range_error", data = ("value", value), "value {value} out of range");
///
/// // Multiple fields (bracketed list of pairs):
/// mx::error!(
///     class = "validation_error",
///     data = [("value", value), ("min", 0), ("max", 100)],
///     "value {value} out of range"
/// );
///
/// // Keyed builder sugar (bare-ident keys, stringified by the macro):
/// mx::error!(
///     class = "validation_error",
///     data = { value = value, min = 0, max = 100 },
///     "value {value} out of range"
/// );
/// ```
///
/// ```r
/// tryCatch(validate(150L), validation_error = function(e) c(e$value, e$min, e$max))
/// # [1] 150   0 100
/// ```
///
/// Argument order is fixed: `call = none` or `call = <expr>` (optional), then
/// `class = ...` (optional), then `data = ...` (optional), then the format
/// message.
///
/// Field names `message`, `call` and `kind` are the condition's own slots and
/// are rejected (at compile time for literal / bare-identifier names, at
/// runtime otherwise); give the field another name (`rule` instead of `kind`,
/// say). A downstream error type with such a field renames it where the
/// payload is built (`#[serde(rename)]`, a different key).
///
/// **Supported value types**: scalars and `Vec`s of `i32`, `f64`, `bool`, and
/// `String` (plus `&str` / `Vec<&str>`, converted to owned); their NA-aware
/// `Option` / `Vec<Option<_>>` forms (→ R `NA`); the wide-integer ladder (`i64`
/// / `u32`); and the [`RValue::debug`](crate::RValue::debug) escape hatch for
/// any `T: Debug`. The payload is owned — it travels through `panic_any`, so
/// live `SEXP`s cannot ride along; the R objects are materialised on the main
/// thread at the unwind boundary. For nested lists or complex/raw values build an
/// [`RValue`](crate::RValue) directly.
///
/// # Conditions without a call
///
/// A leading `call = none` raises the condition with no call, like R's
/// `stop(..., call. = FALSE)`: `conditionCall(e)` is `NULL` and the error
/// prints as `Error: <message>` instead of `Error in f(...) : <message>`. Use
/// it for a condition about the data rather than about the call. Classes and
/// `data` are unchanged:
///
/// ```ignore
/// mx::error!(call = none, class = "pkg_bad_row", data = { row = row }, "row {row} is malformed");
/// ```
///
/// The same marker exists as [`RError::without_call`] for `Result` errors and
/// as `#[condition(call = none)]` on a `#[derive(RCondition)]` type or
/// variant; see [`ConditionCall`].
///
/// # Conditions with a given call
///
/// A leading `call = <expr>` raises the condition with that call, an
/// [`RCallValue`](crate::RCallValue) the function builds, so that it reads
/// like the code the user wrote. A replacement method reports the
/// assignment:
///
/// ```ignore
/// use mx::{RCallPart, RCallValue};
/// let call = RCallValue::new("<-")
///     .arg(RCallValue::new("$").arg(RCallPart::symbol("x")).arg(RCallPart::symbol("table")))
///     .arg(RCallPart::symbol("value"));
/// mx::error!(call = call, class = "pkg_bad_table", "the table has no `id` column");
/// // Error in x$table <- value : the table has no `id` column
/// ```
///
/// The call is built on R's main thread when the condition is raised; the
/// value itself is `Send`, like `data`. [`RError::with_call`] and
/// `#[condition(call = <expr>)]` are the same for `Result` errors and derived
/// types; see [`ConditionCall::Given`].
///
/// # See also
///
/// - [`crate::warning!`] / [`crate::message!`] / [`crate::condition!`] — the
///   non-error sibling kinds (warning continues execution; message is muffled
///   by `suppressMessages`; condition is silent without a handler).
/// - [`std::panic!`] — escape hatch with the same `rust_error` class layering
///   but no custom-class slot. Use for true bugs / impossible states; reach for
///   `error!` when callers might want to route by class.
/// - [`AsRError`] — wraps `Result<_, E: std::error::Error>` for value-style
///   propagation through Rust code; converts at the boundary.
/// - [`crate::error_value`] — module-level rationale for the tagged-SEXP
///   transport and the `error_in_r` default.
///
/// **Name-collision note.** Because `pub mod error` exists at the crate root,
/// `use miniextendr_api::error` imports the module rather than this macro, and
/// glob imports (`use miniextendr_api::*;`) hit the same shadow. Prefer the
/// collision-free alias [`crate::rust_error!`], which has the identical
/// expansion; otherwise invoke via `miniextendr_api::error!(...)` (fully
/// qualified) or `mx::error!(...)` after `use miniextendr_api as mx;`.
///
/// # Examples
///
/// ```ignore
/// use miniextendr_api as mx;
///
/// #[miniextendr]
/// fn fail() {
///     mx::error!("something went wrong: {}", 42);
/// }
///
/// // With a custom class for tryCatch:
/// #[miniextendr]
/// fn typed_fail(name: &str) {
///     mx::error!(class = "my_error", "missing field: {name}");
/// }
/// ```
///
/// ```r
/// tryCatch(fail(), rust_error = function(e) conditionMessage(e))
/// # [1] "something went wrong: 42"
///
/// tryCatch(typed_fail("x"), my_error = function(e) "caught!")
/// # [1] "caught!"
/// ```
#[macro_export]
macro_rules! error {
    ($($t:tt)*) => {{
        let (__mx_call, __mx_class, __mx_data, __mx_message) =
            $crate::__mx_condition_parts!($($t)*);
        $crate::condition::RCondition::raise($crate::condition::RCondition {
            kind: $crate::condition::ConditionKind::Error,
            message: __mx_message,
            class: __mx_class,
            data: __mx_data,
            call: __mx_call,
            ..::core::default::Default::default()
        })
    }};
}

/// Collision-free alias for [`crate::error!`].
///
/// Identical expansion and grammar (`call = none`, `class = …`, `data = …`,
/// and the plain `format!` forms) — it exists so that `use miniextendr_api::*;` or
/// `use miniextendr_api::rust_error;` gives you a usable macro name. The bare
/// `error!` name is shadowed at the crate root by `pub mod error` (see the
/// name-collision note on [`crate::error!`]), so a glob or direct import
/// resolves to the module, not the macro. `rust_error!` has no such clash.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::rust_error;
///
/// #[miniextendr]
/// fn typed_fail(name: &str) {
///     rust_error!(class = "my_error", "missing field: {name}");
/// }
/// ```
#[macro_export]
macro_rules! rust_error {
    ($($t:tt)*) => { $crate::error!($($t)*) };
}

/// Raise an R warning from Rust with `rust_warning` class layering.
///
/// Rides the tagged-condition transport that every `#[miniextendr]` function uses.
/// Unlike `panic!`, execution continues after `warning!` is caught by a handler.
/// The raised condition has class `c("rust_warning", "simpleWarning", "warning", "condition")`.
///
/// An optional `class = "name"` form prepends a custom class. An optional
/// `data = ...` form (after `class`, before the message) attaches named fields
/// readable as `w$<name>` in handlers — same grammar and supported value types
/// as [`crate::error!`] (see there for details):
///
/// ```ignore
/// warning!(class = "truncation", data = ("dropped", n), "dropped {n} rows");
/// ```
///
/// A leading `call = none` raises the warning without a call, like R's
/// `warning(..., call. = FALSE)`: `conditionCall(w)` is `NULL` and the
/// printed warning has no `In f(...) :` prefix. Use it for a warning about the
/// data rather than about the call (see
/// [conditions without a call](crate::error!#conditions-without-a-call)); a
/// leading `call = <expr>` gives the warning that call instead (see
/// [conditions with a given call](crate::error!#conditions-with-a-given-call)):
///
/// ```ignore
/// warning!(call = none, class = "pkg_override", data = { row = row }, "row {row} overrides an earlier row");
/// ```
///
/// # See also
///
/// - [`crate::error!`] — fatal sibling; aborts the call instead of continuing.
/// - [`crate::defer_warning!`] / [`crate::defer_warning()`] — queue the warning
///   and still return the value (signalled when the call returns).
/// - [`crate::message!`] / [`crate::condition!`] — softer signal kinds (muffled
///   by `suppressMessages` / silent without handler, respectively).
/// - [`std::panic!`] — escape hatch when "continue after this" is not a sensible
///   semantic.
/// - [`crate::error_value`] — tagged-SEXP transport rationale.
///
/// No name-collision caveat: there is no `pub mod warning`, so
/// `use miniextendr_api::warning;` then `warning!(...)` works directly.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::warning;
///
/// #[miniextendr]
/// fn maybe_warn(x: i32) -> i32 {
///     if x > 100 {
///         warning!("x is large: {x}");
///     }
///     x * 2
/// }
/// ```
///
/// ```r
/// withCallingHandlers(
///   maybe_warn(200L),
///   warning = function(w) { cat("saw:", conditionMessage(w)); invokeRestart("muffleWarning") }
/// )
/// # saw: x is large: 200
/// # [1] 400
/// ```
#[macro_export]
macro_rules! warning {
    ($($t:tt)*) => {{
        let (__mx_call, __mx_class, __mx_data, __mx_message) =
            $crate::__mx_condition_parts!($($t)*);
        $crate::condition::RCondition::raise($crate::condition::RCondition {
            kind: $crate::condition::ConditionKind::Warning,
            message: __mx_message,
            class: __mx_class,
            data: __mx_data,
            call: __mx_call,
            ..::core::default::Default::default()
        })
    }};
}

/// Emit an R message from Rust with `rust_message` class layering.
///
/// Rides the tagged-condition transport that every `#[miniextendr]` function uses.
/// The raised condition has class `c("rust_message", "simpleMessage", "message", "condition")`.
/// Muffled by `suppressMessages()` automatically (standard R restart mechanism).
///
/// An optional `data = ...` form (before the message) attaches named fields
/// readable as `m$<name>` in `withCallingHandlers` — same grammar and
/// supported value types as [`crate::error!`] (see there for details). There
/// is no `class =` form for `message!`, and no `call =` form: an R message
/// carries no call (`conditionCall(m)` is `NULL`), so there is nothing to drop.
///
/// # See also
///
/// - [`crate::warning!`] / [`crate::condition!`] — louder/quieter sibling kinds.
/// - [`crate::error!`] — for fatal failures.
/// - [`std::panic!`] — escape hatch.
/// - [`crate::error_value`] — tagged-SEXP transport rationale.
///
/// No name-collision caveat: there is no `pub mod message`, so
/// `use miniextendr_api::message;` then `message!(...)` works directly.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::message;
///
/// #[miniextendr]
/// fn log_step(step: i32) {
///     message!("step {} complete", step);
/// }
/// ```
///
/// ```r
/// log_step(3L)
/// # step 3 complete
///
/// suppressMessages(log_step(3L))  # no output
/// ```
#[macro_export]
macro_rules! message {
    (call $($rest:tt)*) => {
        ::core::compile_error!(
            "message!: there is no `call` option, an R message carries no call"
        )
    };
    (data = $data:tt, $($arg:tt)*) => {
        $crate::condition::RCondition::raise($crate::condition::RCondition {
            kind: $crate::condition::ConditionKind::Message,
            message: ::std::format!($($arg)*),
            class: ::std::vec::Vec::new(),
            data: $crate::__mx_condition_data!($data),
            call: $crate::condition::ConditionCall::Inherit,
            ..::core::default::Default::default()
        })
    };
    ($($arg:tt)*) => {
        $crate::condition::RCondition::raise($crate::condition::RCondition {
            kind: $crate::condition::ConditionKind::Message,
            message: ::std::format!($($arg)*),
            class: ::std::vec::Vec::new(),
            data: ::std::option::Option::None,
            call: $crate::condition::ConditionCall::Inherit,
            ..::core::default::Default::default()
        })
    };
}

/// Signal a generic R condition from Rust with `rust_condition` class layering.
///
/// Rides the tagged-condition transport that every `#[miniextendr]` function uses.
/// Unlike `error!`, a bare condition is a silent no-op if there is no handler.
/// The raised condition has class `c("rust_condition", "simpleCondition", "condition")`.
///
/// An optional `class = "name"` form prepends a custom class. An optional
/// `data = ...` form (after `class`, before the message) attaches named fields
/// readable as `c$<name>` in handlers — same grammar and supported value types
/// as [`crate::error!`] (see there for details). A leading `call = none`
/// signals the condition without a call (`conditionCall(c)` is `NULL`), and
/// `call = <expr>` with that call, like [`crate::error!`]'s.
///
/// # See also
///
/// - [`crate::error!`] / [`crate::warning!`] / [`crate::message!`] — louder
///   condition kinds. Pick `condition!` when "no handler = silent" is the
///   right default (progress events, structured logging hooks).
/// - [`std::panic!`] — escape hatch when the failure cannot be ignored.
/// - [`crate::error_value`] — tagged-SEXP transport rationale.
///
/// **Name-collision note.** Because `pub mod condition` exists at the crate
/// root, `use miniextendr_api::condition` imports the module rather than this
/// macro, and glob imports (`use miniextendr_api::*;`) hit the same shadow.
/// Prefer the collision-free alias [`crate::rust_condition!`], which has the
/// identical expansion; otherwise invoke via `miniextendr_api::condition!(...)`
/// (fully qualified) or `mx::condition!(...)` after `use miniextendr_api as mx;`.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::condition;
///
/// #[miniextendr]
/// fn signal_progress(n: i32) {
///     condition!(class = "my_progress", "processed {n} items");
/// }
/// ```
///
/// ```r
/// withCallingHandlers(
///   signal_progress(42L),
///   my_progress = function(c) cat("progress:", conditionMessage(c), "\n")
/// )
/// # progress: processed 42 items
/// ```
#[macro_export]
macro_rules! condition {
    ($($t:tt)*) => {{
        let (__mx_call, __mx_class, __mx_data, __mx_message) =
            $crate::__mx_condition_parts!($($t)*);
        $crate::condition::RCondition::raise($crate::condition::RCondition {
            kind: $crate::condition::ConditionKind::Condition,
            message: __mx_message,
            class: __mx_class,
            data: __mx_data,
            call: __mx_call,
            ..::core::default::Default::default()
        })
    }};
}

/// Collision-free alias for [`crate::condition!`].
///
/// Identical expansion and grammar (`call = none`, `class = …`, `data = …`,
/// and the plain `format!` forms) — it exists so that `use miniextendr_api::*;` or
/// `use miniextendr_api::rust_condition;` gives you a usable macro name. The
/// bare `condition!` name is shadowed at the crate root by `pub mod condition`
/// (see the name-collision note on [`crate::condition!`]), so a glob or direct
/// import resolves to the module, not the macro. `rust_condition!` has no such
/// clash.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::rust_condition;
///
/// #[miniextendr]
/// fn signal_progress(n: i32) {
///     rust_condition!(class = "my_progress", "processed {n} items");
/// }
/// ```
#[macro_export]
macro_rules! rust_condition {
    ($($t:tt)*) => { $crate::condition!($($t)*) };
}

/// Raise the argument error the generated R wrapper raises for a bad
/// argument, from a `#[miniextendr]` function body.
///
/// `arg_error!(param = "mode", "'mode' should be one of {}", choices)` raises
/// the condition of the wrapper's own argument checks (`match_arg`,
/// `inherits`, `no_na`, type preconditions) and of a failed argument
/// conversion: `kind = "conversion"`, `e$param` set to `param` (the
/// argument's R name), the message as formatted, and the crate's
/// `conversion_error_class` (`[package.metadata.miniextendr]`) before the
/// `rust_error` layering:
///
/// ```r
/// class(e)
/// # [1] "pkg_error_argument" "pkg_error" "rust_error" "simpleError" "error" "condition"
/// ```
///
/// Use it for a check that applies on some paths only, where a
/// `#[miniextendr]` attribute on the parameter would check every call: an
/// argument passed on to another function's body, say, which skips that
/// function's R wrapper and its checks. [`crate::match_arg_param`] matches a
/// raw choice argument with the wrapper's semantics and message and raises
/// through this macro.
///
/// It diverges like [`crate::error!`] (the same `panic_any` transport), and
/// conditions queued with [`crate::defer_warning!`] & co. are signalled first.
/// The call is the one the wrapper's checks report: the wrapper's call as
/// written, or under `#[miniextendr(call = caller)]` its caller's. A leading
/// `call = none` raises it without a call, and `call = <expr>` with that call,
/// as for the other condition macros.
/// There is no `class =` or `data =`: the classes are the crate's and the only
/// field is `param`, so the condition is the wrapper's.
///
/// ```ignore
/// use miniextendr_api::{arg_error, miniextendr};
///
/// #[miniextendr]
/// pub fn in_metres(x: f64, unit: &str) -> f64 {
///     match unit {
///         "m" => x,
///         "cm" => x / 100.0,
///         _ => arg_error!(param = "unit", "'unit' should be one of \"m\", \"cm\""),
///     }
/// }
/// ```
///
/// # How the crate's classes get there
///
/// A `macro_rules!` macro cannot read `[package.metadata.miniextendr]`, so the
/// tagged condition value carries the marker class
/// `CONVERSION_ERROR_CLASS_MARKER`
/// and the generated wrapper's `.miniextendr_raise_condition` replaces it with
/// `.miniextendr_conversion_error_class`, the binding its own checks use. Across
/// a trait-ABI call the consumer package's wrapper raises the condition, so
/// its crate's classes apply. A raising guard (an ALTREP `RUnwind` callback,
/// `with_r_unwind_protect_or_raise`) has no generated R: it resolves the
/// marker in Rust against the classes `miniextendr_init!` registered (on
/// wasm32, the copy in the `wasm_registry.rs` snapshot), then raises the same
/// condition, `kind = "conversion"` included (#1768). A connection callback
/// returns its fallback, as for any panic.
///
/// The generated `no_na` check after a conversion builds the same condition
/// with [`crate::error_value::arg_check_condition_value`], which takes the
/// classes the macro read at expansion time.
///
/// # Grammar
///
/// `arg_error!([call = none | call = <expr>,] param = <expr>, <format string>, <args>...)`.
/// `param` is anything `Into<String>`; a `call` expression is a
/// [`RCallValue`](crate::RCallValue) (or a [`ConditionCall`]), the call the
/// error reports, such as `x$table <- value` from a replacement method. A
/// `call` anywhere but first, a repeated one, a missing `param`, and
/// `class =` / `data =` are compile errors:
///
/// ```compile_fail
/// # use miniextendr_api as mx;
/// # fn f() {
/// mx::arg_error!(param = "mode", call = none, "bad");
/// # }
/// ```
///
/// ```compile_fail
/// # use miniextendr_api as mx;
/// # fn f() {
/// mx::arg_error!("'mode' is bad");
/// # }
/// ```
///
/// ```compile_fail
/// # use miniextendr_api as mx;
/// # fn f() {
/// mx::arg_error!(param = "mode", class = "pkg_error", "bad");
/// # }
/// ```
///
/// ```
/// # use miniextendr_api as mx;
/// # fn f(mode: &str) -> ! {
/// mx::arg_error!(call = none, param = "mode", "'mode' is {mode:?}")
/// # }
/// ```
///
/// ```
/// # use miniextendr_api as mx;
/// # fn f() -> ! {
/// let call = mx::RCallValue::new("<-")
///     .arg(mx::RCallValue::new("$").arg(mx::RCallPart::symbol("x")).arg(mx::RCallPart::symbol("table")))
///     .arg(mx::RCallPart::symbol("value"));
/// mx::arg_error!(call = call, param = "value", "'value' must be a data frame")
/// # }
/// ```
#[macro_export]
macro_rules! arg_error {
    // Internal: after the optional `call = ...`.
    (@param $call:expr; call $($rest:tt)*) => {
        ::core::compile_error!("arg_error!: `call = ...` is given twice")
    };
    (@param $call:expr; param = $param:expr, call $($rest:tt)*) => {
        ::core::compile_error!(
            "arg_error!: `call = ...` comes first, before `param`: \
             `arg_error!(call = none, param = \"mode\", \"...\")`"
        )
    };
    (@param $call:expr; param = $param:expr, class $($rest:tt)*) => {
        $crate::arg_error!(@no_class_or_data)
    };
    (@param $call:expr; param = $param:expr, data $($rest:tt)*) => {
        $crate::arg_error!(@no_class_or_data)
    };
    (@param $call:expr; param = $param:expr, $($arg:tt)+) => {
        $crate::condition::RCondition::raise($crate::condition::RCondition::__mx_arg_error(
            $param,
            ::std::format!($($arg)+),
            $call,
        ))
    };
    (@param $call:expr; $($rest:tt)*) => {
        ::core::compile_error!(
            "arg_error!: name the argument, then give the message: \
             `arg_error!(param = \"mode\", \"'mode' should be one of ...\")`"
        )
    };
    (@no_class_or_data) => {
        ::core::compile_error!(
            "arg_error!: takes no `class` or `data`: its classes are the crate's \
             `conversion_error_class` and its only field is `param`, as for the wrapper's \
             own argument errors; use `error!` for a classed error"
        )
    };
    // Entry: the optional `call = none` / `call = <expr>`, then
    // `param = ...` and the message. `none` is also an expression, so its arm
    // comes first.
    (call = none, $($rest:tt)*) => {
        $crate::arg_error!(@param $crate::condition::ConditionCall::None; $($rest)*)
    };
    (call = wrapper $($rest:tt)*) => {
        $crate::arg_error!(@wrapper_or_caller)
    };
    (call = caller $($rest:tt)*) => {
        $crate::arg_error!(@wrapper_or_caller)
    };
    (call = $call:expr, $($rest:tt)*) => {
        $crate::arg_error!(
            @param <$crate::condition::ConditionCall as ::core::convert::From<_>>::from($call);
            $($rest)*
        )
    };
    (call $($rest:tt)*) => {
        ::core::compile_error!(
            "arg_error!: the call option is `call = none` (no call, like R's \
             `call. = FALSE`) or `call = <expr>` (an `RCallValue`), and it comes first, \
             followed by a comma: `arg_error!(call = none, param = \"mode\", \"...\")`"
        )
    };
    (@wrapper_or_caller) => {
        ::core::compile_error!(
            "arg_error!: `wrapper` and `caller` are `#[miniextendr(call = ...)]` settings; \
             a condition's `call` is `none` or an expression giving the call (an `RCallValue`)"
        )
    };
    ($($rest:tt)*) => {
        $crate::arg_error!(@param $crate::condition::ConditionCall::Inherit; $($rest)*)
    };
}

// endregion

// region: Class vectors and reserved field names

/// What the condition macros' `class = …` (and [`RError::class`]) accept: one
/// class or several, as `&str` / `String` / arrays / `Vec` / slices.
///
/// The classes are prepended in order to the `rust_*` layering, so put the most
/// specific first: `class = ["pkg_error_missing_field", "pkg_error"]` renders
/// as `c("pkg_error_missing_field", "pkg_error", "rust_error", …)` and both
/// `tryCatch(pkg_error_missing_field = …)` and `tryCatch(pkg_error = …)` match.
pub trait ConditionClass {
    /// The class vector, most specific first.
    fn into_condition_class(self) -> Vec<String>;
}

impl ConditionClass for &str {
    fn into_condition_class(self) -> Vec<String> {
        vec![self.to_string()]
    }
}
impl ConditionClass for String {
    fn into_condition_class(self) -> Vec<String> {
        vec![self]
    }
}
impl ConditionClass for &String {
    fn into_condition_class(self) -> Vec<String> {
        vec![self.clone()]
    }
}
impl<const N: usize> ConditionClass for [&str; N] {
    fn into_condition_class(self) -> Vec<String> {
        self.iter().map(|s| s.to_string()).collect()
    }
}
impl<const N: usize> ConditionClass for [String; N] {
    fn into_condition_class(self) -> Vec<String> {
        self.into_iter().collect()
    }
}
impl ConditionClass for Vec<&str> {
    fn into_condition_class(self) -> Vec<String> {
        self.into_iter().map(str::to_string).collect()
    }
}
impl ConditionClass for Vec<String> {
    fn into_condition_class(self) -> Vec<String> {
        self
    }
}
impl ConditionClass for &[&str] {
    fn into_condition_class(self) -> Vec<String> {
        self.iter().map(|s| s.to_string()).collect()
    }
}
impl ConditionClass for &[String] {
    fn into_condition_class(self) -> Vec<String> {
        self.to_vec()
    }
}

/// Condition-data field names that would overwrite the condition object's own
/// slots when the R helper splices `data` in (`utils::modifyList` over
/// `list(message, call, kind)`).
pub const RESERVED_CONDITION_FIELDS: &[&str] = &["message", "call", "kind"];

/// `true` for [`RESERVED_CONDITION_FIELDS`]. `const` so the macros can reject a
/// literal field name at compile time:
///
/// ```compile_fail
/// # use miniextendr_api as mx;
/// # fn f() {
/// mx::rust_error!(data = ("kind", 1), "boom");
/// # }
/// ```
///
/// Any other name is fine, so the fix for a clash is a rename at the source:
///
/// ```
/// # use miniextendr_api as mx;
/// # fn f() {
/// mx::rust_error!(data = ("rule", 1), "boom");
/// # }
/// ```
pub const fn is_reserved_condition_field(name: &str) -> bool {
    str_eq(name, "message")
        || str_eq(name, "call")
        || str_eq(name, "kind")
        || str_eq(name, PARENT_FIELD)
        || str_eq(name, ERRORS_FIELD)
}

/// `a == b`, usable in `const fn`.
const fn str_eq(a: &str, b: &str) -> bool {
    let (a, b) = (a.as_bytes(), b.as_bytes());
    if a.len() != b.len() {
        return false;
    }
    let mut i = 0;
    while i < a.len() {
        if a[i] != b[i] {
            return false;
        }
        i += 1;
    }
    true
}

/// The `data` field under which a condition's cause
/// ([`RCondition::parent`], [`RError::with_parent`]) reaches R: the tagged
/// value built for it, added when the condition's own tagged value is built.
/// The raise helper turns it into the condition object `e$parent`. Never a
/// field of [`RConditionData::data`].
pub(crate) const PARENT_FIELD: &str = ".mx_parent";
/// Cached text on an R parent's tagged value. The object itself is untouched.
pub(crate) const PARENT_MESSAGE: &str = ".mx_parent_message";

/// Failed elements ([`IntoRError::Elements`](crate::into_r_error::IntoRError::Elements))
/// and sibling causes in error reports travel as `list(index, condition)` entries whose
/// `condition` is a tagged value. The raise helper turns it into `e$errors`,
/// each entry's condition built like `e$parent`.
pub(crate) const ERRORS_FIELD: &str = ".mx_errors";

/// Whether `name` is a field the framework itself puts among a condition's
/// data ([`ERRORS_FIELD`]). A single cause travels as the condition's
/// `parent`, and [`PARENT_FIELD`] is added only when the tagged value is built.
fn is_internal_field(name: &str) -> bool {
    name == ERRORS_FIELD
}

/// Runtime half of the reserved-name check, for computed field names (the
/// macros' `expr` path and [`RConditionData::data`] on user types). Panics
/// when `name` is reserved; the panic becomes a plain `rust_error` in R,
/// replacing the former silent overwrite.
#[track_caller]
pub fn check_condition_field_name(name: String) -> String {
    if is_reserved_condition_field(&name) {
        panic!(
            "condition data field `{name}` is reserved: `message`, `call` and `kind` are the \
             condition's own slots, and `.mx_parent` and `.mx_errors` carry its parent and its \
             failed elements; rename the field."
        );
    }
    name
}

/// Apply [`check_condition_field_name`] to every field of a payload.
#[track_caller]
pub fn check_condition_data(data: Option<ConditionData>) -> Option<ConditionData> {
    data.map(|fields| {
        fields
            .into_iter()
            .map(|(name, value)| (check_condition_field_name(name), value))
            .collect()
    })
}

// endregion

// region: Classed `Result` errors — RConditionData + RError

/// Give a `Result<T, E>` error type an R class vector and structured fields.
///
/// Every `#[miniextendr]` function or method returning `Result<T, E>` raises
/// `Err(e)` as an R error. Implement this trait for `E` (or return
/// [`RError`], which implements it) and the `Err` arm raises
/// `c(<class()…>, "rust_error", "simpleError", "error", "condition")` with
/// every `data()` field readable as `e$<name>`, so a thiserror-style error enum
/// can keep `?` composition *and* give R handlers something to dispatch on.
///
/// Without an impl, the `Err` arm falls back in two steps. Under the `serde`
/// feature an `E: serde::Serialize + Display` is classed from its serde shape
/// (see `serde_err_parts`: variant → member class, fields → data, `Display`
/// → message). Anything else is a bare `rust_error` whose message is
/// `format!("{e:?}")`.
///
/// ```ignore
/// use miniextendr_api::condition::{ConditionData, RConditionData};
///
/// #[derive(Debug, thiserror::Error)]
/// pub enum PkgError {
///     #[error("column `{column}` is missing")]
///     MissingColumn { column: String },
///     #[error("{value} exceeds {max}")]
///     TooLarge { value: f64, max: f64 },
/// }
///
/// impl RConditionData for PkgError {
///     fn message(&self) -> String { self.to_string() }
///     fn class(&self) -> Vec<String> {
///         let member = match self {
///             PkgError::MissingColumn { .. } => "pkg_error_missing_column",
///             PkgError::TooLarge { .. } => "pkg_error_too_large",
///         };
///         vec![member.into(), "pkg_error".into()]
///     }
///     fn data(&self) -> Option<ConditionData> {
///         Some(match self {
///             PkgError::MissingColumn { column } => vec![("column".into(), column.clone().into())],
///             PkgError::TooLarge { value, max } => vec![("value".into(), (*value).into()), ("max".into(), (*max).into())],
///         })
///     }
/// }
///
/// #[miniextendr]
/// pub fn check(value: f64) -> Result<f64, PkgError> { /* uses `?` freely */ }
/// ```
///
/// ```r
/// tryCatch(check(1e9), pkg_error_too_large = function(e) e$max)   # member
/// tryCatch(check(1e9), pkg_error = function(e) conditionMessage(e)) # family
/// ```
///
/// Detection is by trait, not by attribute: the generated `Err` arm probes
/// `E: RConditionData` first and falls back to the `Debug` rendering
/// otherwise, so existing `Result<T, String>` / `Result<T, MyDebugError>`
/// functions are unchanged. The condition's `kind` stays `"result_err"`.
///
/// The same impl classes argument-conversion failures: when a parameter
/// type's `TryFromSexp::Error` implements this trait, a failed conversion
/// raises its classes and fields with `kind = "conversion"`, the message
/// `'<p>' must be <expected>: <message()>` (or `invalid '<p>' argument:
/// <message()>` when the argument's type has no R-facing expectation), the
/// parameter's R name as `e$param` and the Rust type as `e$rust_type`
/// (unless `data()` has a field of the same name, which then wins). An error
/// type without the impl renders with `Display` and keeps the plain
/// `rust_error` class vector.
///
/// `data()` field names must not be `message`, `call` or `kind` (see
/// [`RESERVED_CONDITION_FIELDS`]); a reserved name raises a plain
/// `rust_error` explaining the clash, so rename such a field at the source.
///
/// [`call()`](RConditionData::call) returning [`ConditionCall::None`] drops
/// the call (`conditionCall(e)` is `NULL`), for errors and warnings about the
/// data rather than the call.
pub trait RConditionData {
    /// The condition message (`conditionMessage(e)`).
    fn message(&self) -> String;
    /// User classes, most specific first; empty for none.
    fn class(&self) -> Vec<String> {
        Vec::new()
    }
    /// Structured fields spliced into the condition object (`e$<name>`).
    fn data(&self) -> Option<ConditionData> {
        None
    }
    /// Which call the condition reports. [`ConditionCall::None`] makes
    /// `conditionCall()` `NULL`, like R's `call. = FALSE`, for a condition
    /// about the data rather than the call; [`ConditionCall::Given`] names a
    /// call the function builds; the default keeps the call the transport
    /// captured. Honoured by `defer_*` and by `Result` returns; an
    /// argument-conversion error always keeps the call (see
    /// `conversion_err_parts`). `#[condition(call = none)]` or
    /// `#[condition(call = <expr>)]` on a derived type or variant overrides
    /// this.
    fn call(&self) -> ConditionCall {
        ConditionCall::Inherit
    }
    /// The whole message when this error refuses an argument, or `None`.
    ///
    /// When the error comes out of a parameter's conversion (the type's
    /// `TryFromSexp`, or its [`check_sexp`](crate::TryFromSexpElement::check_sexp)
    /// under `Option<T>` / `Vec<T>` / `Vec<Option<T>>`), a `Some` is the
    /// condition's message as given, in place of
    /// `'<p>' must be <expected>: <message()>`. The classes, `kind`,
    /// `e$param`, `e$rust_type` and the call are unchanged. This is how a type
    /// words a refusal once for every parameter of that type, as
    /// `#[miniextendr(inherits(..., message = ...))]` does for one parameter:
    /// both use the author's message as given and name the argument in
    /// `e$param`. Ignored everywhere else (`Result` returns, `defer_*`), and
    /// inside an `Either`, whose message names both arms. For a refused
    /// element of a list of objects (`Vec<T>` of a newtype over `List`), it
    /// is that element's reason, before the element's position, in the
    /// prefixed batched message: an element is not the whole argument.
    fn argument_message(&self) -> Option<String> {
        None
    }
    /// Internal: whether the framework's own field among
    /// [`data()`](RConditionData::data) is what it says, which the generated
    /// `Err` arms pass on: a `.mx_errors` field holds the failed elements of a
    /// container conversion or the sibling causes in a report (`e$errors`).
    /// Every other reserved name is refused ([`check_condition_data`]).
    #[doc(hidden)]
    fn __mx_keeps_internal_fields(&self) -> bool {
        false
    }

    /// Internal: the R condition object an `Err` arm raises as it is, in
    /// place of a condition built from the other methods. An
    /// [`REvalError`](crate::expression::REvalError) gives the error R raised,
    /// so a returned `Err(e)` is R's own condition: its classes, fields and
    /// call, which methods for those classes read. The handle keeps it rooted
    /// until the tagged value holds it.
    #[doc(hidden)]
    fn __mx_r_condition(&self) -> Option<RConditionObject> {
        None
    }

    /// Internal: the cause, raised as `e$parent` of a condition built from
    /// this value ([`RCondition::from_data`], the conversion into
    /// [`SexpError`](crate::from_r::SexpError), a generated `Err` arm). An
    /// [`RCondition`](struct@RCondition) or an [`RError`] gives the one
    /// attached with `with_parent`, an
    /// [`REvalError`](crate::expression::REvalError) the condition R raised.
    #[doc(hidden)]
    fn __mx_parent(&self) -> Option<ConditionParent> {
        None
    }
}

/// [`check_condition_data`] for an `Err` arm's fields, passing the
/// framework's own fields when `keeps_internal_fields`
/// ([`RConditionData::__mx_keeps_internal_fields`]).
#[track_caller]
fn check_err_fields(
    data: Option<ConditionData>,
    keeps_internal_fields: bool,
) -> Option<ConditionData> {
    data.map(|fields| {
        fields
            .into_iter()
            .map(|(name, value)| (check_err_field(name, keeps_internal_fields), value))
            .collect()
    })
}

/// [`check_condition_field_name`], passing the framework's own field
/// (`.mx_errors`) when `keeps_internal_fields`.
#[track_caller]
fn check_err_field(name: String, keeps_internal_fields: bool) -> String {
    if keeps_internal_fields && is_internal_field(&name) {
        name
    } else {
        check_condition_field_name(name)
    }
}

/// `#[derive(RCondition)]`: [`RConditionData`] generated from a type's shape
/// (`#[condition(class = "…")]`, `#[condition(message = "…")]`, the
/// `rename` / `skip` / `debug` field options) and `From<T>` for
/// [`RCondition`](struct@RCondition) with the declared kind
/// (`#[condition(kind = …)]`, default `error`).
#[doc(inline)]
pub use miniextendr_macros::RCondition;

/// A ready-made classed error value for `Result<T, RError>` returns.
///
/// Carries a message, an optional class vector, structured fields and the
/// call choice, and implements [`RConditionData`]. Any
/// `std::error::Error` converts into it with `?` / [`From`] (the message keeps
/// the `caused by:` chain, like [`AsRError`]), after which the builder methods
/// add the R-facing parts ([`RError::class`], [`RError::data`],
/// [`RError::without_call`]):
///
/// ```ignore
/// use miniextendr_api::condition::RError;
///
/// #[miniextendr]
/// pub fn parse_port(s: &str) -> Result<i32, RError> {
///     let port: i32 = s
///         .parse()
///         .map_err(|e| RError::from(e).class(["pkg_bad_port", "pkg_error"]).data("input", s))?;
///     Ok(port)
/// }
/// ```
///
/// ```r
/// e <- tryCatch(parse_port("x"), pkg_bad_port = function(e) e)
/// e$input          # "x"
/// class(e)[1:2]    # "pkg_bad_port" "pkg_error"
/// ```
///
/// `RError` deliberately does **not** implement `std::error::Error`: that
/// keeps the blanket `From<E: Error>` coherent. It does implement `Display`
/// (the message), so it also works with `#[miniextendr(unwrap_in_r)]`.
#[derive(Debug, Clone)]
pub struct RError {
    message: String,
    class: Vec<String>,
    data: ConditionData,
    call: ConditionCall,
    /// A `Box<str>`, not a `String`, so that `RError` (and the
    /// [`SexpError`](crate::from_r::SexpError) holding one) stays under
    /// clippy's `result_large_err` size.
    argument_message: Option<Box<str>>,
    /// Preserve the source's failed elements or sibling causes
    /// ([`RConditionData::__mx_keeps_internal_fields`]).
    keeps_internal_fields: bool,
    /// The cause, raised as `e$parent` ([`RError::with_parent`]); boxed to
    /// keep [`SexpError`](crate::from_r::SexpError), the `Err` of every
    /// conversion, small.
    parent: Option<Box<ConditionParent>>,
}

impl RError {
    /// A classless error with `message`.
    pub fn new(message: impl Into<String>) -> Self {
        RError {
            message: message.into(),
            class: Vec::new(),
            data: Vec::new(),
            call: ConditionCall::Inherit,
            argument_message: None,
            keeps_internal_fields: false,
            parent: None,
        }
    }

    /// Keep a typed error's R condition when returning `Result<T, RError>`.
    /// Use `result.map_err(RError::from_condition)?` for an error implementing
    /// [`RConditionData`]. The standard [`From`] conversion records the
    /// [`std::error::Error`] message and cause chain.
    pub fn from_condition(e: impl RConditionData) -> Self {
        Self {
            message: e.message(),
            class: e.class(),
            data: e.data().unwrap_or_default(),
            call: e.call(),
            argument_message: e.argument_message().map(String::into_boxed_str),
            keeps_internal_fields: e.__mx_keeps_internal_fields(),
            parent: e.__mx_parent().map(Box::new),
        }
    }

    /// Raise the condition without a call: `conditionCall(e)` is `NULL` and
    /// the printed condition has no `In f(...) :` prefix, like R's
    /// `stop(..., call. = FALSE)`. For an error or warning about the data, not
    /// the call. Applies to `Result` returns and the `defer_*` functions; see
    /// [`ConditionCall`].
    pub fn without_call(mut self) -> Self {
        self.call = ConditionCall::None;
        self
    }

    /// Raise the condition with `call` as its call (`conditionCall(e)`), in
    /// place of the one the transport captured: the call the user wrote, such
    /// as `x$table <- value` from a replacement method. Applies where
    /// [`without_call`](Self::without_call) does; see
    /// [`ConditionCall::Given`].
    pub fn with_call(mut self, call: crate::RCallValue) -> Self {
        self.call = ConditionCall::from(call);
        self
    }

    /// Append user classes (most specific first). Accepts one string or a
    /// vector, see [`ConditionClass`].
    pub fn class(mut self, class: impl ConditionClass) -> Self {
        self.class.extend(class.into_condition_class());
        self
    }

    /// This error with `class` (most specific first) in place of the classes
    /// it has. Its message, fields, call and cause stay, so a step can raise
    /// the error of the code it calls under a class of its own:
    ///
    /// ```
    /// use miniextendr_api::condition::RError;
    ///
    /// fn read_model(path: &str) -> Result<String, RError> {
    ///     Err(RError::new("no such model").class(["pkg_io_error", "pkg_error"]).data("path", path))
    /// }
    ///
    /// let refused = read_model("a.toml")
    ///     .map_err(|e| e.replace_class(["pkg_preflight_error", "pkg_error"]))
    ///     .unwrap_err();
    /// assert_eq!(refused.classes(), ["pkg_preflight_error", "pkg_error"]);
    /// assert_eq!(refused.message_str(), "no such model");
    /// assert_eq!(refused.fields().len(), 1);
    /// ```
    pub fn replace_class(mut self, class: impl ConditionClass) -> Self {
        self.class = class.into_condition_class();
        self
    }

    /// Attach a structured field readable as `e$<name>`. Any value with an
    /// [`RValue`](crate::RValue) `From` impl works. The name must not be
    /// `message`, `call` or `kind`; see [`RESERVED_CONDITION_FIELDS`].
    pub fn data(mut self, name: impl Into<String>, value: impl Into<crate::RValue>) -> Self {
        self.data.push((name.into(), value.into()));
        self
    }

    /// The whole message of the argument error when this error refuses an
    /// argument, used as given instead of `'<p>' must be <expected>:
    /// <message>`; see [`RConditionData::argument_message`]. `message` stays
    /// the message everywhere else.
    ///
    /// ```ignore
    /// fn model_object(x: SEXP) -> Result<(), RError> {
    ///     if x.inherits_class(c"data.frame") {
    ///         return Err(RError::new("got a data frame")
    ///             .argument_message("use model_from_df() for a data frame"));
    ///     }
    ///     Ok(())
    /// }
    /// ```
    pub fn argument_message(mut self, message: impl Into<String>) -> Self {
        self.argument_message = Some(message.into().into_boxed_str());
        self
    }

    /// This error with `parent` as its cause, raised as `e$parent`, as
    /// [`RCondition::with_parent`] attaches one. A
    /// [`SexpError`](crate::from_r::SexpError) converted with `?` from an
    /// [`REvalError`](crate::expression::REvalError) already has R's
    /// condition as its cause; `RError::from(e)` keeps only the message, so
    /// attach it here: `RError::new(e.message()).with_parent(e)`.
    pub fn with_parent(mut self, parent: impl Into<ConditionParent>) -> Self {
        self.parent = Some(Box::new(parent.into()));
        self
    }

    /// The message.
    pub fn message_str(&self) -> &str {
        &self.message
    }

    /// The whole argument-error message, if one was given
    /// ([`RError::argument_message`]).
    pub fn argument_message_str(&self) -> Option<&str> {
        self.argument_message.as_deref()
    }

    /// The user classes, most specific first.
    pub fn classes(&self) -> &[String] {
        &self.class
    }

    /// The structured fields as attached (unprefixed).
    pub fn fields(&self) -> &ConditionData {
        &self.data
    }

    /// The cause, if one is attached ([`RError::with_parent`]).
    pub fn parent(&self) -> Option<&ConditionParent> {
        self.parent.as_deref()
    }
}

impl<E: std::error::Error> From<E> for RError {
    /// Message = the error's `Display` plus its `source()` chain, one
    /// `caused by:` line per link (same rendering as [`AsRError`]).
    fn from(err: E) -> Self {
        let mut message = err.to_string();
        let mut current: &dyn std::error::Error = &err;
        while let Some(source) = current.source() {
            message.push_str("\n  caused by: ");
            message.push_str(&source.to_string());
            current = source;
        }
        RError::new(message)
    }
}

impl std::fmt::Display for RError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl RConditionData for RError {
    fn message(&self) -> String {
        self.message.clone()
    }
    fn class(&self) -> Vec<String> {
        self.class.clone()
    }
    fn data(&self) -> Option<ConditionData> {
        (!self.data.is_empty()).then(|| self.data.clone())
    }
    fn call(&self) -> ConditionCall {
        self.call.clone()
    }
    fn argument_message(&self) -> Option<String> {
        self.argument_message.as_deref().map(str::to_owned)
    }
    fn __mx_keeps_internal_fields(&self) -> bool {
        self.keeps_internal_fields
    }
    fn __mx_parent(&self) -> Option<ConditionParent> {
        self.parent.as_deref().cloned()
    }
}

/// An [`RCondition`](struct@RCondition) returned as an `Err` (#2217): from a
/// `#[miniextendr]` function or method returning `Result<T, RCondition>`.
/// Its message, classes, fields and call choice reach R as given. Like any `Err`, it is an
/// R error whatever its kind: the kind is read only where the condition is
/// raised or deferred ([`RCondition::raise`], [`RCondition::defer`]). A cause
/// attached with [`RCondition::with_parent`], as a caught refusal of a
/// restored object carries one, stays its `e$parent`, also through the
/// [`SexpError`](crate::from_r::SexpError) it converts into.
///
/// It is how a body hands on a condition [`catch_condition`] caught, or one
/// built by [`serde_condition!`](crate::serde_condition):
///
/// ```ignore
/// #[miniextendr]
/// pub fn load(path: &str) -> Result<Model, RCondition> {
///     let config = catch_condition(|| read_config(path))?;
///     Ok(Model::new(config))
/// }
/// ```
impl RConditionData for RCondition {
    fn message(&self) -> String {
        self.message.clone()
    }
    fn class(&self) -> Vec<String> {
        self.class.clone()
    }
    fn data(&self) -> Option<ConditionData> {
        self.data.clone()
    }
    fn call(&self) -> ConditionCall {
        self.call.clone()
    }
    /// Carry forward failed elements or sibling causes in `.mx_errors`.
    fn __mx_keeps_internal_fields(&self) -> bool {
        true
    }
    fn __mx_r_condition(&self) -> Option<RConditionObject> {
        self.r_condition.clone()
    }
    /// The cause [`RCondition::with_parent`] attached (a refusal
    /// [`catch_condition`] caught carries one).
    fn __mx_parent(&self) -> Option<ConditionParent> {
        self.parent.clone()
    }
}

/// The error of a conversion that cannot fail (an
/// [`IntoR`](crate::into_r::IntoR) with `Error = Infallible`): no value
/// exists, so nothing is ever read.
impl RConditionData for std::convert::Infallible {
    fn message(&self) -> String {
        match *self {}
    }
}

/// Any classed error (an [`RError`], a `#[derive(RCondition)]` type)
/// converts into a [`SexpError::Condition`](crate::from_r::SexpError::Condition)
/// with its message, classes, fields and call choice, so a newtype's
/// [`check_sexp`](crate::TryFromSexpElement::check_sexp) can refuse with it
/// and a conversion whose error converts into `SexpError` keeps its classes.
impl<E: RConditionData> From<E> for crate::from_r::SexpError {
    fn from(e: E) -> Self {
        crate::from_r::SexpError::Condition(RError::from_condition(e))
    }
}

/// An argument error as a value: the parameter's R name and the message.
/// [`ArgError::raise`] raises it as the generated wrapper's own argument
/// error, through [`crate::arg_error!`].
///
/// [`crate::match_arg_param`] returns it for a choice argument the body
/// matches itself. Raise it where the argument is bad, or handle it:
///
/// ```ignore
/// use miniextendr_api::{SEXP, match_arg_param, miniextendr};
///
/// #[miniextendr]
/// pub fn prepare(data: SEXP, mode: SEXP) -> String {
///     if is_data_frame(data) {
///         let mode: Mode = match_arg_param(mode, "mode").unwrap_or_else(|e| e.raise());
///         // ...
///     }
///     // ...
/// }
/// ```
///
/// It does not implement [`RConditionData`]: returned as a body's `Err` it
/// would take the `Result` path (`kind = "result_err"`), not the argument
/// error's.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ArgError {
    param: String,
    message: String,
    index: Vec<usize>,
}

impl ArgError {
    /// The argument error of parameter `param` (its R name) with `message`,
    /// used as given.
    pub fn new(param: impl Into<String>, message: impl Into<String>) -> Self {
        ArgError {
            param: param.into(),
            message: message.into(),
            index: Vec::new(),
        }
    }

    pub(crate) fn with_indices(mut self, index: &[usize]) -> Self {
        self.index = index.to_vec();
        self
    }

    /// The parameter's R name (`e$param`).
    pub fn param(&self) -> &str {
        &self.param
    }

    /// The message (`conditionMessage(e)`).
    pub fn message(&self) -> &str {
        &self.message
    }

    /// Raise it: `arg_error!(param = <param>, "{}", <message>)`. The
    /// condition is the one the generated wrapper raises for that parameter;
    /// see [`crate::arg_error!`].
    pub fn raise(self) -> ! {
        let mut condition =
            RCondition::__mx_arg_error(self.param, self.message, ConditionCall::Inherit);
        add_element_indices(&mut condition.data, &self.index);
        std::panic::panic_any(condition)
    }
}

impl std::fmt::Display for ArgError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

impl std::error::Error for ArgError {}

/// The payload of an [`RCondition`](struct@RCondition) without its signal kind.
///
/// Generated `Err` arms pass these parts, including the [`ConditionCall`] choice,
/// to [`crate::error_value::result_err_condition_value`] or
/// [`crate::error_value::conversion_condition_value`].
#[doc(hidden)]
#[derive(Debug, Clone)]
pub struct ErrParts {
    /// R's own condition object, raised as it is instead of a condition
    /// built from the other parts: the error R raised that an
    /// [`REvalError`](crate::expression::REvalError) holds
    /// ([`RConditionData::__mx_r_condition`]). The handle roots it until the
    /// tagged value contains it.
    pub r_condition: Option<RConditionObject>,
    pub message: String,
    pub class: Vec<String>,
    pub data: Option<ConditionData>,
    pub call: ConditionCall,
    /// The cause, built into the tagged value as `.mx_parent` (`e$parent`).
    pub parent: Option<ConditionParent>,
}

/// Autoref-specialisation probe, first stage, preferred arm: `E: RConditionData`.
///
/// Under the `serde` feature a declared-shape stage runs before this one: a
/// shape that `serde_error_shape!` declared for `E` wins over the impl (see
/// `ErrShapeDeclared`).
///
/// The generated code calls `(&e).__mx_classed_parts()` with both first-stage
/// traits in scope. Method resolution tries the receiver type `&E` by value
/// first, which only the impls on `E`, taking `&self`, satisfy; the
/// [`ErrPartsUnclassed`] arm on `&E` needs one more auto-ref and is only
/// reached when `E` does not implement [`RConditionData`]. Only that arm
/// passes `&E` to the second stage ([`ErrPartsSerde`] / [`ErrPartsDebug`]).
/// Rust type-checks both arms of the match. The preferred arm has no error
/// left to format, so its error type is uninhabited. A classed `E` therefore
/// needs neither `Debug` nor the serde bounds.
///
/// Two two-way probes rather than one three-way probe: the `Serialize` and
/// `Debug` bounds both hold for `&E` whenever they hold for `E`, so a single
/// method name with three impls at increasing reference depth is ambiguous at
/// the first step. Each stage has exactly one impl on `E` and one on `&E`.
#[doc(hidden)]
pub trait ErrPartsClassed {
    fn __mx_classed_parts(&self) -> Result<ErrParts, &std::convert::Infallible>;
}

impl<E: RConditionData> ErrPartsClassed for E {
    #[track_caller]
    fn __mx_classed_parts(&self) -> Result<ErrParts, &std::convert::Infallible> {
        Ok(into_r_err_parts(self))
    }
}

/// The errors of `TryFromSexp` conversions, which have no [`RConditionData`]
/// impl, are worded for R when a function returns them, as they are when an
/// argument fails to convert: `entry 'dose': expected numeric, got character`.
/// A check's refusal keeps its classes and fields.
macro_rules! conversion_error_parts {
    ($($error:ty),+ $(,)?) => {$(
        impl ErrPartsClassed for $error {
            #[track_caller]
            fn __mx_classed_parts(&self) -> Result<ErrParts, &std::convert::Infallible> {
                Ok(ConversionErrBuiltin::__mx_conversion_parts(self, false))
            }
        }
    )+};
}

conversion_error_parts!(
    crate::from_r::SexpError,
    crate::from_r::SexpTypeError,
    crate::from_r::SexpClassError,
    crate::from_r::SexpLengthError,
    crate::from_r::SexpNaError,
    crate::match_arg::MatchArgError,
);

/// First stage, fallback arm: no [`RConditionData`] impl.
#[doc(hidden)]
pub trait ErrPartsUnclassed: Sized {
    fn __mx_classed_parts(&self) -> Result<ErrParts, Self>;
}

impl<E> ErrPartsUnclassed for &E {
    fn __mx_classed_parts(&self) -> Result<ErrParts, Self> {
        Err(*self)
    }
}

/// Second stage, preferred arm: `E: Serialize + Display` under the `serde`
/// feature, classed via `serde_err_parts` with the defaults (`kind` tag,
/// the `<crate>_error` prefix the macro passes in, no shapes).
/// `#[miniextendr(serde_error(..))]` bypasses the probe with explicit options.
///
/// The trait exists without the feature so the generated `use` resolves; it
/// then has no impl and every type takes the [`ErrPartsDebug`] arm.
#[doc(hidden)]
pub trait ErrPartsSerde {
    fn __mx_fallback_parts(&self, prefix: &str) -> ErrParts;
}

#[cfg(feature = "serde")]
impl<E: ::serde::Serialize + std::fmt::Display> ErrPartsSerde for E {
    #[track_caller]
    fn __mx_fallback_parts(&self, prefix: &str) -> ErrParts {
        serde_err_parts(self, prefix, &[])
    }
}

/// Second stage, fallback arm. Keep method lookup infallible and check
/// `Debug` on [`ResultError`], where a failure names the user's options.
#[doc(hidden)]
pub trait ErrPartsDebug {
    fn __mx_fallback_parts(&self, prefix: &str) -> Self;
}

impl<E> ErrPartsDebug for &E {
    fn __mx_fallback_parts(&self, _prefix: &str) -> Self {
        self
    }
}

/// The bound a generated wrapper checks for a `Result<T, E>` error.
///
/// The wrapper satisfies it automatically for [`RConditionData`] errors
/// (`#[derive(RCondition)]`) and, with the `serde` feature, for errors
/// implementing `Serialize` and `Display`. For a plain error message,
/// derive `Debug` on `E`. Do not implement this trait yourself.
#[diagnostic::on_unimplemented(
    message = "the `Result` error `{E}` has no message for R",
    label = "derive `Debug` or implement `RConditionData` for `{E}`",
    note = "the `serde` feature also accepts errors implementing both `Serialize` and `Display`"
)]
pub trait ResultError<E> {
    #[doc(hidden)]
    fn __mx_result_parts(self) -> ErrParts;
}

#[diagnostic::do_not_recommend]
impl ResultError<ErrParts> for ErrParts {
    fn __mx_result_parts(self) -> ErrParts {
        self
    }
}

#[diagnostic::do_not_recommend]
impl<E: std::fmt::Debug> ResultError<E> for &E {
    fn __mx_result_parts(self) -> ErrParts {
        plain_err_parts(format!("{self:?}"))
    }
}

/// Internal: the `Err(e)` probe used by generated wrappers. Not public API.
///
/// `$prefix` is the family class for the serde arms (`<crate>_error`, computed
/// by the macro from `CARGO_CRATE_NAME` at expansion time). `$marker` is the
/// calling crate's marker type (`crate::__MiniextendrInitMarker`), under which
/// [`serde_error_shape!`](crate::serde_error_shape) declarations are looked up
/// first, under the `serde` feature: a declared shape wins over the stages
/// below (the `ErrShapeDeclared` probe).
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_result_err_parts {
    ($e:expr, $prefix:expr, $marker:ty) => {{
        #[allow(unused_imports)]
        use $crate::condition::{
            ErrPartsClassed as _, ErrPartsDebug as _, ErrPartsSerde as _, ErrPartsUnclassed as _,
        };
        match &$e {
            __mx_e => match $crate::__mx_declared_err_parts!(__mx_e, $prefix, $marker) {
                ::core::option::Option::Some(__mx_parts) => __mx_parts,
                ::core::option::Option::None => match __mx_e.__mx_classed_parts() {
                    ::core::result::Result::Ok(__mx_parts) => __mx_parts,
                    ::core::result::Result::Err(__mx_other) => {
                        $crate::condition::ResultError::__mx_result_parts(
                            __mx_other.__mx_fallback_parts($prefix),
                        )
                    }
                },
            },
        }
    }};
}

/// Internal: the condition parts of a failed return conversion
/// (`IntoR::try_into_sexp` returned `Err(e)`) in generated code, and of each
/// failed element of a container's conversion. Not public API.
///
/// Every `IntoR::Error` implements [`RConditionData`], so the error gives its
/// message, classes, fields and call choice wherever it fails, in a generic
/// trait shim and inside a tuple too. No declared serde shape, so the call
/// site needs no `__MiniextendrInitMarker`.
#[doc(hidden)]
#[track_caller]
pub fn into_r_err_parts<E: RConditionData + ?Sized>(e: &E) -> ErrParts {
    let r_condition = e.__mx_r_condition();
    ErrParts {
        // R's own condition is raised as it is, so no parent is built for it.
        parent: if r_condition.is_some() {
            None
        } else {
            e.__mx_parent()
        },
        r_condition,
        message: e.message(),
        class: e.class(),
        data: check_err_fields(e.data(), e.__mx_keeps_internal_fields()),
        call: e.call(),
    }
}

// endregion

// region: Classed argument-conversion errors

/// Conversion probe, preferred arm: `E: RConditionData`.
///
/// When an argument fails its `TryFromSexp` conversion, the generated wrapper
/// calls `(&e).__mx_conversion_parts(expected_known)` with the three
/// conversion-probe traits in scope (see [`crate::__mx_conversion_err_parts!`]).
/// This impl, on `E` taking `&self`, matches the receiver `&E` by value, so a
/// `TryFromSexp::Error` that implements [`RConditionData`] contributes its
/// class vector, message and data. [`ConversionErrBuiltin`] matches at the
/// same step for the built-in conversion errors, which never implement
/// [`RConditionData`], so the two never compete. [`ConversionErrDisplay`]
/// needs one more auto-ref and is only reached otherwise.
///
/// Unlike the `Result` probe ([`crate::__mx_result_err_parts!`]) there is no
/// serde stage and the fallback is `Display`, not `Debug`: the generated code
/// has always rendered conversion errors with `Display`, which every built-in
/// error type (`SexpError`, `MatchArgError`, ...) implements.
#[doc(hidden)]
pub trait ConversionErrClassed {
    fn __mx_conversion_parts(&self, expected_known: bool) -> ErrParts;
}

impl<E: RConditionData> ConversionErrClassed for E {
    #[track_caller]
    fn __mx_conversion_parts(&self, _expected_known: bool) -> ErrParts {
        ErrParts {
            r_condition: None,
            parent: self.__mx_parent(),
            message: self.message(),
            class: self.class(),
            data: check_err_fields(self.data(), self.__mx_keeps_internal_fields()),
            call: self.call(),
        }
    }
}

/// Conversion probe, built-in arm: the framework's own conversion errors
/// ([`SexpError`](crate::from_r::SexpError) and the
/// [`SexpTypeError`](crate::from_r::SexpTypeError) /
/// [`SexpClassError`](crate::from_r::SexpClassError) /
/// [`SexpLengthError`](crate::from_r::SexpLengthError) /
/// [`SexpNaError`](crate::from_r::SexpNaError) it wraps, and
/// [`MatchArgError`](crate::match_arg::MatchArgError)), reworded for R
/// users (#1591).
///
/// Their `Display` text is written for the package author: SEXPTYPE names
/// (`expected INTSXP, got STRSXP`) and a variant prefix (`invalid value: ...`).
/// The condition message says instead what the argument should have been,
/// with the reason from `SexpError::r_reason` (`got character`,
/// `got length 2`, `NA is not allowed`, the invalid value's own text, ...)
/// or `MatchArgError::r_reason` (`got "zzz"`).
///
/// `expected_known` is set by the macro when it knows the argument's R-facing
/// expectation and puts it in the message prefix (`'x' must be a single
/// integer`); the reason then does not repeat it. The type names are those of
/// [`sexptype_name`](crate::typed_list::sexptype_name) (`numeric` for a
/// double, `list`, `NULL`, ...).
#[doc(hidden)]
pub trait ConversionErrBuiltin {
    fn __mx_conversion_parts(&self, expected_known: bool) -> ErrParts;
}

/// A plain message without classes or data, including the R-facing reason
/// for a built-in [`ConversionErrBuiltin`] error.
pub(crate) fn plain_err_parts(message: String) -> ErrParts {
    ErrParts {
        r_condition: None,
        parent: None,
        message,
        class: Vec::new(),
        data: None,
        call: ConditionCall::Inherit,
    }
}

impl ConversionErrBuiltin for crate::from_r::SexpTypeError {
    fn __mx_conversion_parts(&self, expected_known: bool) -> ErrParts {
        plain_err_parts(self.r_reason(expected_known))
    }
}

impl ConversionErrBuiltin for crate::from_r::SexpClassError {
    fn __mx_conversion_parts(&self, expected_known: bool) -> ErrParts {
        plain_err_parts(self.r_reason(expected_known))
    }
}

impl ConversionErrBuiltin for crate::from_r::SexpLengthError {
    fn __mx_conversion_parts(&self, expected_known: bool) -> ErrParts {
        plain_err_parts(self.r_reason(expected_known))
    }
}

impl ConversionErrBuiltin for crate::from_r::SexpNaError {
    fn __mx_conversion_parts(&self, _expected_known: bool) -> ErrParts {
        plain_err_parts("NA is not allowed".to_string())
    }
}

/// A `SexpError` also carries the classes and fields of the check refusals
/// ([`SexpError::Condition`](crate::from_r::SexpError::Condition)) whose
/// reasons its message reports, directly or from an `Either` arm, and the
/// cause of the first one that has one.
impl ConversionErrBuiltin for crate::from_r::SexpError {
    fn __mx_conversion_parts(&self, expected_known: bool) -> ErrParts {
        let mut parts = plain_err_parts(self.r_reason(expected_known));
        let mut data = ConditionData::new();
        for refusal in self.reported_conditions() {
            if parts.parent.is_none() {
                parts.parent = refusal.parent().cloned();
            }
            for class in refusal.classes() {
                if !parts.class.contains(class) {
                    parts.class.push(class.clone());
                }
            }
            for (name, value) in refusal.fields() {
                if !data.iter().any(|(seen, _)| seen == name) {
                    data.push((
                        check_err_field(name.clone(), refusal.keeps_internal_fields),
                        value.clone(),
                    ));
                }
            }
        }
        parts.data = (!data.is_empty()).then_some(data);
        add_element_indices(&mut parts.data, &self.element_indices());
        parts
    }
}

// Add the framework field after collecting the author's fields. In particular,
// a check can supply its own index, which takes precedence.
fn add_element_indices(data: &mut Option<ConditionData>, index: &[usize]) {
    if !index.is_empty() {
        let data = data.get_or_insert_with(Vec::new);
        if !data.iter().any(|(name, _)| name == "index") {
            data.push(("index".into(), crate::into_r_error::index_rvalue(index)));
        }
    }
}

impl ConversionErrBuiltin for crate::match_arg::MatchArgError {
    fn __mx_conversion_parts(&self, expected_known: bool) -> ErrParts {
        let mut parts = plain_err_parts(self.r_reason(expected_known));
        add_element_indices(&mut parts.data, self.element_indices());
        parts
    }
}

/// Conversion probe, fallback arm. Return the borrowed error even when it
/// lacks `Display` so [`ConversionError`] reports the missing bound instead
/// of rustc suggesting the three internal probe traits.
#[doc(hidden)]
pub trait ConversionErrDisplay {
    fn __mx_conversion_parts(&self, expected_known: bool) -> Self;
}

impl<E> ConversionErrDisplay for &E {
    fn __mx_conversion_parts(&self, _expected_known: bool) -> Self {
        self
    }
}

/// The bound a generated wrapper checks for an argument conversion error.
///
/// For a classed error implement [`RConditionData`] on
/// [`TryFromSexp::Error`](crate::TryFromSexp::Error) with `#[derive(RCondition)]`.
/// For a plain message implement [`std::fmt::Display`]. The wrapper satisfies
/// this bound automatically in either case. Do not implement it yourself.
#[diagnostic::on_unimplemented(
    message = "the argument conversion error `{E}` must implement `RConditionData` or `Display`",
    label = "this argument needs a conversion error message for R",
    note = "derive `RCondition` with `#[condition(message = \"...\")]` or implement `std::fmt::Display`"
)]
pub trait ConversionError<E> {
    #[doc(hidden)]
    fn __mx_argument_parts(self) -> ErrParts;
}

#[diagnostic::do_not_recommend]
impl ConversionError<ErrParts> for ErrParts {
    fn __mx_argument_parts(self) -> ErrParts {
        self
    }
}

#[diagnostic::do_not_recommend]
impl<E: std::fmt::Display> ConversionError<E> for &E {
    fn __mx_argument_parts(self) -> ErrParts {
        plain_err_parts(self.to_string())
    }
}

/// Internal: the argument-conversion `Err(e)` probe used by generated
/// wrappers. Not public API. Yields the error's own [`ErrParts`];
/// [`crate::error_value::conversion_condition_value`] adds the parameter
/// context.
///
/// The second argument is `expected_known` (see [`ConversionErrBuiltin`]):
/// `true` when the message prefix already states what the argument should
/// be. It defaults to `false`.
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_conversion_err_parts {
    ($e:expr) => {
        $crate::__mx_conversion_err_parts!($e, false)
    };
    ($e:expr, $expected_known:expr) => {{
        #[allow(unused_imports)]
        use $crate::condition::{
            ConversionErrBuiltin as _, ConversionErrClassed as _, ConversionErrDisplay as _,
        };
        match &$e {
            __mx_e => $crate::condition::ConversionError::__mx_argument_parts(
                __mx_e.__mx_conversion_parts($expected_known),
            ),
        }
    }};
}

/// Expectation probe, built-in arm: an error that knows what the value should
/// have been. A `match_arg` choice error (`MatchArgError`, or a `SexpError`
/// carrying one, as `#[derive(MatchArg)]`'s `TryFromSexp` returns) names its
/// choices: `one of "fast", "slow"`; a class error names the class
/// (`a data frame`); an `Either` whose arms both refused the kind of value
/// names both (`one of "fast", "slow", or numeric`).
#[doc(hidden)]
pub trait ConversionExpectBuiltin {
    fn __mx_conversion_expectation(&self) -> Option<String>;
}

impl ConversionExpectBuiltin for crate::from_r::SexpError {
    fn __mx_conversion_expectation(&self) -> Option<String> {
        self.r_expectation()
    }
}

impl ConversionExpectBuiltin for crate::match_arg::MatchArgError {
    fn __mx_conversion_expectation(&self) -> Option<String> {
        Some(self.expectation())
    }
}

/// Expectation probe, fallback arm: any other error type says nothing about
/// what the value should have been.
#[doc(hidden)]
pub trait ConversionExpectNone {
    fn __mx_conversion_expectation(&self) -> Option<String>;
}

impl<E> ConversionExpectNone for &E {
    fn __mx_conversion_expectation(&self) -> Option<String> {
        None
    }
}

/// Internal: what a failed argument conversion's error says the value should
/// have been, for a parameter whose Rust type gives the macro no R-facing
/// expectation (#1594). `Some("one of \"fast\", \"slow\"")` for a `match_arg`
/// choice error, `Some("a data frame")` for a class error, the joined
/// expectation of an `Either` whose arms both refused the kind of value,
/// `None` otherwise. Not public API.
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_conversion_expectation {
    ($e:expr) => {{
        #[allow(unused_imports)]
        use $crate::condition::{ConversionExpectBuiltin as _, ConversionExpectNone as _};
        match &$e {
            __mx_e => __mx_e.__mx_conversion_expectation(),
        }
    }};
}

/// Whole-message probe, built-in arm: a `match_arg` choice error, as a
/// [`MatchArgError`](crate::match_arg::MatchArgError) or at the top of a
/// `SexpError` (`#[derive(MatchArg)]`'s `TryFromSexp` returns one), words the
/// whole argument error the way the wrapper's R-side `match_arg` check
/// (`.miniextendr_match_arg`) does, from the same
/// [`MatchArgError::arg_error`](crate::match_arg::MatchArgError::arg_error)
/// (#1767): `'mode' should be one of "fast", "slow"`, `'mode' must be of
/// length 1`, `'mode' must be NULL or a character vector`. So a `match_arg`
/// type converted without `#[miniextendr(match_arg)]` and one checked by the
/// wrapper raise the same message.
///
/// A choice error inside an `Either` is not one: the `Either` names both of
/// its arms (`'x' must be one of "oral", "bolus", or a single double: got
/// logical`).
#[doc(hidden)]
pub trait ConversionArgMessageBuiltin {
    fn __mx_conversion_arg_message(&self, name: &str) -> Option<String>;
}

impl ConversionArgMessageBuiltin for crate::match_arg::MatchArgError {
    fn __mx_conversion_arg_message(&self, name: &str) -> Option<String> {
        Some(self.arg_error(name).message().to_string())
    }
}

impl ConversionArgMessageBuiltin for crate::from_r::SexpError {
    fn __mx_conversion_arg_message(&self, name: &str) -> Option<String> {
        match self {
            crate::from_r::SexpError::MatchArg(e) => Some(e.arg_error(name).message().to_string()),
            // A type's check refusal (`check_sexp` under `Option<T>` /
            // `Vec<T>`, or a conversion whose error converted into
            // `SexpError`) with its own whole message (#1833).
            crate::from_r::SexpError::Condition(e) => e.argument_message_str().map(str::to_string),
            _ => None,
        }
    }
}

/// Whole-message probe, classed arm: any [`RConditionData`] answers with its
/// [`argument_message`](RConditionData::argument_message), so a type's own
/// conversion error can word the whole argument error (#1833). Same autoref
/// level as [`ConversionArgMessageBuiltin`], like [`ConversionErrClassed`]:
/// no built-in error type implements [`RConditionData`].
#[doc(hidden)]
pub trait ConversionArgMessageClassed {
    fn __mx_conversion_arg_message(&self, name: &str) -> Option<String>;
}

impl<E: RConditionData> ConversionArgMessageClassed for E {
    fn __mx_conversion_arg_message(&self, _name: &str) -> Option<String> {
        self.argument_message()
    }
}

/// Whole-message probe, fallback arm: any other error leaves the message to
/// the prefix and the error's reason.
#[doc(hidden)]
pub trait ConversionArgMessageNone {
    fn __mx_conversion_arg_message(&self, name: &str) -> Option<String>;
}

impl<E> ConversionArgMessageNone for &E {
    fn __mx_conversion_arg_message(&self, _name: &str) -> Option<String> {
        None
    }
}

/// Internal: the whole message of a failed argument conversion whose error
/// words it itself (a `match_arg` choice error, see
/// [`ConversionArgMessageBuiltin`], or an error with an
/// [`argument_message`](RConditionData::argument_message), see
/// [`ConversionArgMessageClassed`]), for the argument `$name`; `None`
/// otherwise. [`crate::error_value::conversion_condition_value`] then uses it
/// in place of `<prefix>: <reason>`. Not public API.
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_conversion_arg_message {
    ($e:expr, $name:expr) => {{
        #[allow(unused_imports)]
        use $crate::condition::{
            ConversionArgMessageBuiltin as _, ConversionArgMessageClassed as _,
            ConversionArgMessageNone as _,
        };
        match &$e {
            __mx_e => __mx_e.__mx_conversion_arg_message($name),
        }
    }};
}

/// The message prefix of a conversion failure whose expectation comes from
/// the error at run time (see [`crate::__mx_conversion_expectation!`]):
/// `'<p>' must be <expected>` (`'<p>' must be NULL or <expected>` for an
/// `Option<_>` parameter, `nullable`), else `invalid '<p>' argument`.
#[doc(hidden)]
pub fn conversion_prefix(param: &str, nullable: bool, expected: Option<&str>) -> String {
    match expected {
        Some(expected) if nullable => format!("'{param}' must be NULL or {expected}"),
        Some(expected) => format!("'{param}' must be {expected}"),
        None => format!("invalid '{param}' argument"),
    }
}

/// The name of the structured field that carries the failing parameter's R
/// name on every argument-conversion condition (`e$param`).
const CONVERSION_PARAM_FIELD: &str = "param";

/// The name of the structured field that carries the Rust type an argument
/// failed to convert to (`e$rust_type`, #1591).
const CONVERSION_RUST_TYPE_FIELD: &str = "rust_type";

/// Combine an argument-conversion error's own parts with the wrapper's
/// parameter context.
///
/// - The message becomes `<prefix>: <error message>`. For an argument the
///   macro writes the prefix in R terms (#1591): `'<p>' must be <expected>`
///   when it knows what the argument should be (`'x' must be a single
///   integer`, `'dv' must be numeric`), `invalid '<p>' argument` otherwise.
///   A sidecar setter passes its own prefix. An error that words the whole
///   argument error itself, a `match_arg` choice error (#1767) or one with an
///   [`argument_message`](RConditionData::argument_message) (#1833), gives
///   `arg_message` ([`crate::__mx_conversion_arg_message!`]), which is the
///   message instead.
/// - The class vector is the error's own (empty for the built-in and
///   `Display` arms), followed by `crate_class`, the crate's
///   `conversion_error_class` from `[package.metadata.miniextendr]`, minus
///   any class the error already names. The R helper appends the
///   `rust_error` layering after both.
/// - `param` (the parameter's R name) is added as the first data field,
///   `e$param`, and `rust_type` (the Rust type as written in the signature,
///   when given) after it, `e$rust_type`. Neither is added when the error's
///   own data already has a field of that name: the type author's value is
///   kept, since the framework never overwrites a field the type author
///   chose, and R's `e$name` reads only the first of two same-named fields.
/// - The call is always the wrapper's ([`ConditionCall::Inherit`]), whatever
///   the error type's [`RConditionData::call`] says: the R-side checks
///   (`.miniextendr_arg_error`) raise the same condition with the call
///   (#1591), and an argument error must not differ by which side caught it.
pub(crate) fn conversion_err_parts(
    prefix: &str,
    param: &str,
    rust_type: Option<&str>,
    crate_class: &[&str],
    parts: ErrParts,
    arg_message: Option<String>,
) -> ErrParts {
    let ErrParts {
        r_condition: _,
        message,
        mut class,
        data,
        call: _,
        parent,
    } = parts;
    let message = arg_message.unwrap_or_else(|| format!("{prefix}: {message}"));
    for extra in crate_class {
        if !class.iter().any(|c| c == extra) {
            class.push((*extra).to_string());
        }
    }
    let mut fields = data.unwrap_or_default();
    let has_field =
        |fields: &ConditionData, field: &str| fields.iter().any(|(name, _)| name == field);
    let mut at = 0;
    if !has_field(&fields, CONVERSION_PARAM_FIELD) {
        fields.insert(0, (CONVERSION_PARAM_FIELD.to_string(), param.into()));
        at = 1;
    }
    if let Some(rust_type) = rust_type
        && !has_field(&fields, CONVERSION_RUST_TYPE_FIELD)
    {
        fields.insert(
            at,
            (CONVERSION_RUST_TYPE_FIELD.to_string(), rust_type.into()),
        );
    }
    ErrParts {
        r_condition: None,
        message,
        class,
        data: Some(fields),
        call: ConditionCall::Inherit,
        parent,
    }
}

/// The parts of an argument check that failed in Rust after the conversion:
/// `#[miniextendr(no_na)]` on a reading marker (`AsNumeric*`, `AsInteger*`,
/// `AsCharacter*`) whose converted value holds an `NA` that R's `anyNA()`
/// did not see (the hidden `TryFromSexp::__mx_has_na` says so), or on an
/// `Either`, which has no R guard, an `NA` the arm taken refuses
/// (`TryFromSexp::__mx_input_has_na`).
///
/// The shape is the R guard's (`.miniextendr_arg_error`): `message` as given
/// (the macro writes `'<p>' must not be NA` or the author's own message),
/// the classes `crate_class` (the crate's `conversion_error_class`), and
/// `param` as the only data field, `e$param`. No `rust_type`: the R guard
/// has none, and the two paths raise one condition.
pub(crate) fn arg_check_parts(message: &str, param: &str, crate_class: &[&str]) -> ErrParts {
    ErrParts {
        r_condition: None,
        parent: None,
        message: message.to_string(),
        class: crate_class.iter().map(|c| (*c).to_string()).collect(),
        data: Some(vec![(CONVERSION_PARAM_FIELD.to_string(), param.into())]),
        call: ConditionCall::Inherit,
    }
}

// endregion

// region: SerdeErrorShape — `serde_error` options as a shared const (#2207)

/// The options of `#[miniextendr(serde_error(..))]` as a value: declared once,
/// shared by every function that returns one error type.
///
/// ```
/// use miniextendr_api::condition::SerdeErrorShape;
///
/// pub const ENGINE: SerdeErrorShape = SerdeErrorShape::new()
///     .prefix("engine")
///     .skip(&["message"])
///     .as_character(&["rule", "column"])
///     .as_integer(&["n"]);
/// ```
///
/// Declare it for the error type with
/// [`serde_error_shape!`](crate::serde_error_shape), and every
/// `#[miniextendr]` function or method of the crate that returns that type
/// uses it, without naming it:
///
/// ```ignore
/// miniextendr_api::serde_error_shape!(EngineError = ENGINE);
///
/// #[miniextendr]
/// pub fn check(x: f64) -> Result<f64, EngineError> { /* ... */ }
/// ```
///
/// A function can override it for itself: with options of its own, or with
/// another shape named by path, which applies after the declared one:
///
/// ```ignore
/// #[miniextendr(serde_error(as_double("n")))]
/// pub fn rate(x: f64) -> Result<f64, EngineError> { /* ... */ }
///
/// #[miniextendr(serde_error(shape = STRICT, as_double("n")))]
/// pub fn strict_rate(x: f64) -> Result<f64, EngineError> { /* ... */ }
/// ```
///
/// The path resolves where the function is defined (`STRICT`,
/// `crate::errors::STRICT`, or `Self::SHAPE` on a method for an associated
/// const of its type), so a misspelt one is a compile error. The options act
/// on the serde-classed `Err` arm, which needs the `serde` feature.
///
/// # Options
///
/// One method per `serde_error` option. Fields are named as the error
/// serializes them, before any `rename`:
///
/// - [`tag`](Self::tag): the internally tagged discriminator field consumed
///   as the variant; `"kind"` when unset.
/// - [`prefix`](Self::prefix): the family class; `<crate>_error`, from the
///   function's crate, when unset.
/// - [`skip`](Self::skip): fields to drop.
/// - [`rename`](Self::rename): `(from, to)` pairs; field `from` reaches R as
///   `e$to`.
/// - [`as_character`](Self::as_character), [`as_integer`](Self::as_integer),
///   [`as_double`](Self::as_double), [`as_logical`](Self::as_logical): the
///   field's usual serialization as one vector of that R type, as the
///   `miniextendr_api::serde::as_character` & co. field helpers give it from
///   the error type's own `#[serde(serialize_with = ..)]`: `character(0)` for
///   an empty sequence, `NA` for a `None` element. A value that doesn't fit
///   (a string under `as_integer`) raises an R error naming the field and the
///   option.
///
/// A field that a variant doesn't carry is a no-op for that variant, so one
/// shape covers an enum whose variants differ.
///
/// # Precedence
///
/// Shapes apply in order: the one declared for the error type, then
/// `serde_error(shape = ..)`, then the function's own options; for a field
/// set by more than one, the later wins. A later `skip` drops a field an
/// earlier shape types or renames, and a later `as_*` or `rename` keeps a
/// field an earlier shape skips. A type and a new name compose: the
/// function's `rename(n = "count")` keeps the shape's `as_integer(&["n"])`.
/// A later `tag` or `prefix` replaces an earlier one.
///
/// # Contradictions don't compile
///
/// Each method checks its fields against the options already set and panics
/// during const evaluation, so a `const` holding a contradictory shape is a
/// compile error (E0080) naming the field:
///
/// - a field in two `as_*` lists;
/// - a field skipped and also typed or renamed;
/// - a field listed twice, renamed twice, or two renames onto one name;
/// - a `rename` target that is one of the condition's own slots (`message`,
///   `call`, `kind`);
/// - an empty list or name, and an option set twice.
///
/// ```compile_fail,E0080
/// use miniextendr_api::condition::SerdeErrorShape;
///
/// const ENGINE: SerdeErrorShape = SerdeErrorShape::new()
///     .as_integer(&["n"])
///     .as_double(&["n"]);
/// ```
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SerdeErrorShape {
    tag: Option<&'static str>,
    prefix: Option<&'static str>,
    skip: &'static [&'static str],
    rename: &'static [(&'static str, &'static str)],
    /// The `as_*` lists, in [`SHAPE_TYPE_OPTIONS`] order.
    types: [&'static [&'static str]; 4],
}

/// The `as_*` options, in the order of [`SerdeErrorShape`]'s type lists.
const SHAPE_TYPE_OPTIONS: [&str; 4] = ["as_logical", "as_integer", "as_double", "as_character"];

impl SerdeErrorShape {
    /// The discriminator field when no shape names one.
    #[cfg(feature = "serde")]
    const DEFAULT_TAG: &'static str = "kind";

    /// A shape that sets nothing.
    pub const fn new() -> Self {
        SerdeErrorShape {
            tag: None,
            prefix: None,
            skip: &[],
            rename: &[],
            types: [&[]; 4],
        }
    }

    /// The internally tagged discriminator field (`#[serde(tag = "...")]`),
    /// consumed as the variant.
    #[track_caller]
    pub const fn tag(mut self, tag: &'static str) -> Self {
        self.tag = Some(scalar_option("tag", self.tag, tag));
        self
    }

    /// The family class: conditions get `c("<prefix>_<variant>", "<prefix>")`.
    #[track_caller]
    pub const fn prefix(mut self, prefix: &'static str) -> Self {
        self.prefix = Some(scalar_option("prefix", self.prefix, prefix));
        self
    }

    /// Drop these payload fields.
    #[track_caller]
    pub const fn skip(mut self, fields: &'static [&'static str]) -> Self {
        check_field_list("skip", self.skip.is_empty(), fields);
        let mut i = 0;
        while i < fields.len() {
            let name = fields[i];
            if let Some(option) = self.type_option(name) {
                conflict(name, option, "skip", "a skipped field has no R type");
            }
            if self.renames(name) {
                conflict(name, "rename", "skip", "a skipped field has no name");
            }
            i += 1;
        }
        self.skip = fields;
        self
    }

    /// Splice field `from` as `to`, for each `(from, to)` pair.
    #[track_caller]
    pub const fn rename(mut self, pairs: &'static [(&'static str, &'static str)]) -> Self {
        if !self.rename.is_empty() {
            set_twice("rename");
        }
        if pairs.is_empty() {
            fail(ShapeMessage::new().push("`rename` needs at least one pair"));
        }
        let mut i = 0;
        while i < pairs.len() {
            let (from, to) = pairs[i];
            if from.is_empty() || to.is_empty() {
                fail(ShapeMessage::new().push("`rename` has an empty name"));
            }
            if is_reserved_condition_field(to) {
                fail(ShapeMessage::new().push("`rename` target `").push(to).push(
                    "` is reserved: `message`, `call` and `kind` are the condition's own slots",
                ));
            }
            let mut j = 0;
            while j < i {
                if str_eq(pairs[j].0, from) {
                    fail(
                        ShapeMessage::new()
                            .push("field `")
                            .push(from)
                            .push("` is renamed twice"),
                    );
                }
                if str_eq(pairs[j].1, to) {
                    fail(
                        ShapeMessage::new()
                            .push("two `rename` pairs target `")
                            .push(to)
                            .push("`; R would read only the first"),
                    );
                }
                j += 1;
            }
            if const_contains(self.skip, from) {
                conflict(from, "skip", "rename", "a skipped field has no name");
            }
            i += 1;
        }
        self.rename = pairs;
        self
    }

    /// Give these fields an R `logical` vector.
    #[track_caller]
    pub const fn as_logical(self, fields: &'static [&'static str]) -> Self {
        self.with_type(0, fields)
    }

    /// Give these fields an R `integer` vector; a value outside R's integer
    /// range is an error, not a double.
    #[track_caller]
    pub const fn as_integer(self, fields: &'static [&'static str]) -> Self {
        self.with_type(1, fields)
    }

    /// Give these fields an R `double` vector; integers widen.
    #[track_caller]
    pub const fn as_double(self, fields: &'static [&'static str]) -> Self {
        self.with_type(2, fields)
    }

    /// Give these fields an R `character` vector.
    #[track_caller]
    pub const fn as_character(self, fields: &'static [&'static str]) -> Self {
        self.with_type(3, fields)
    }

    #[track_caller]
    const fn with_type(mut self, index: usize, fields: &'static [&'static str]) -> Self {
        let option = SHAPE_TYPE_OPTIONS[index];
        check_field_list(option, self.types[index].is_empty(), fields);
        let mut i = 0;
        while i < fields.len() {
            let name = fields[i];
            if const_contains(self.skip, name) {
                conflict(name, "skip", option, "a skipped field has no R type");
            }
            if let Some(other) = self.type_option(name) {
                conflict(name, other, option, "a field has one R type");
            }
            i += 1;
        }
        self.types[index] = fields;
        self
    }

    /// The `as_*` option that lists `name`.
    const fn type_option(&self, name: &str) -> Option<&'static str> {
        let mut i = 0;
        while i < self.types.len() {
            if const_contains(self.types[i], name) {
                return Some(SHAPE_TYPE_OPTIONS[i]);
            }
            i += 1;
        }
        None
    }

    /// Whether a `rename` pair renames `name`.
    const fn renames(&self, name: &str) -> bool {
        let mut i = 0;
        while i < self.rename.len() {
            if str_eq(self.rename[i].0, name) {
                return true;
            }
            i += 1;
        }
        false
    }
}

impl Default for SerdeErrorShape {
    fn default() -> Self {
        Self::new()
    }
}

/// `tag` / `prefix`: set once, never empty.
#[track_caller]
const fn scalar_option(
    option: &str,
    current: Option<&'static str>,
    value: &'static str,
) -> &'static str {
    if current.is_some() {
        set_twice(option);
    }
    if value.is_empty() {
        fail(
            ShapeMessage::new()
                .push("`")
                .push(option)
                .push("` must not be empty"),
        );
    }
    value
}

/// A field list: set once, not empty, each name non-empty and listed once.
#[track_caller]
const fn check_field_list(option: &str, unset: bool, fields: &[&str]) {
    if !unset {
        set_twice(option);
    }
    if fields.is_empty() {
        fail(
            ShapeMessage::new()
                .push("`")
                .push(option)
                .push("` needs at least one field"),
        );
    }
    let mut i = 0;
    while i < fields.len() {
        if fields[i].is_empty() {
            fail(
                ShapeMessage::new()
                    .push("`")
                    .push(option)
                    .push("` has an empty field name"),
            );
        }
        let mut j = 0;
        while j < i {
            if str_eq(fields[j], fields[i]) {
                fail(
                    ShapeMessage::new()
                        .push("field `")
                        .push(fields[i])
                        .push("` is listed twice in `")
                        .push(option)
                        .push("`"),
                );
            }
            j += 1;
        }
        i += 1;
    }
}

#[track_caller]
const fn set_twice(option: &str) -> ! {
    fail(
        ShapeMessage::new()
            .push("`")
            .push(option)
            .push("` is set twice; set each option once"),
    )
}

#[track_caller]
const fn conflict(name: &str, first: &str, second: &str, why: &str) -> ! {
    fail(
        ShapeMessage::new()
            .push("field `")
            .push(name)
            .push("` is in both `")
            .push(first)
            .push("` and `")
            .push(second)
            .push("`; ")
            .push(why),
    )
}

const fn const_contains(list: &[&str], name: &str) -> bool {
    let mut i = 0;
    while i < list.len() {
        if str_eq(list[i], name) {
            return true;
        }
        i += 1;
    }
    false
}

/// A const-evaluation panic message. `const fn` can't `format!`, so the parts
/// are copied into a fixed buffer.
struct ShapeMessage {
    buf: [u8; 256],
    len: usize,
}

impl ShapeMessage {
    const fn new() -> Self {
        ShapeMessage {
            buf: [0; 256],
            len: 0,
        }
        .push("SerdeErrorShape: ")
    }

    const fn push(mut self, text: &str) -> Self {
        let bytes = text.as_bytes();
        let mut i = 0;
        while i < bytes.len() && self.len < self.buf.len() {
            self.buf[self.len] = bytes[i];
            self.len += 1;
            i += 1;
        }
        self
    }
}

/// Panic with `message`. `#[track_caller]` here and on every caller puts the
/// compile error at the user's `const`, not in this crate.
#[track_caller]
const fn fail(message: ShapeMessage) -> ! {
    let (text, _) = message.buf.split_at(message.len);
    match core::str::from_utf8(text) {
        Ok(text) => panic!("{}", text),
        // The buffer ended inside a long field name's character.
        Err(_) => {
            panic!("SerdeErrorShape: contradictory options; a field name is too long to quote")
        }
    }
}

// endregion

// region: Serde-tagged Result errors (#[miniextendr(serde_error)])

/// Build the `Err`-arm parts from the error's serde shape.
///
/// Reached three ways: for a `Result<T, E>` whose `E` has a shape declared
/// by [`serde_error_shape!`](crate::serde_error_shape) (the
/// [`ErrShapeDeclared`] probe arm, that one shape); automatically, for every
/// other `E` that is `Serialize + Display` without an [`RConditionData`] impl
/// (the [`ErrPartsSerde`] probe arm, no shapes); or explicitly through
/// `#[miniextendr(serde_error(..))]`, whose options arrive as `shapes`: the
/// declared shape first (one that sets nothing when there is none), then the
/// named `shape = ..`, then the function's own options as an inline const,
/// each applied in order (see [`SerdeErrorShape`], "Precedence").
/// `prefix` is the macro's `<crate>_error`, used when no shape sets one.
///
/// Message from `Display`; classes `[<prefix>_<variant>, <prefix>]` when the
/// serialized value carries a variant, `[<prefix>]` otherwise; data from the
/// serialized fields (checked against the reserved names). `tag` names the
/// internally-tagged discriminator field (`#[serde(tag = "kind")]`), which is
/// consumed as the member class rather than spliced as data; externally tagged
/// enums (serde's default) yield the variant name directly. See
/// `docs/CONDITIONS.md`, "Classed `Result` errors".
///
/// Field control, applied to the payload fields before the reserved-name
/// check (`serde_error(skip(..), rename(..), as_*(..))`, #1457, #2207):
///
/// - `skip`: fields with these names are dropped.
/// - `as_character` / `as_integer` / `as_double` / `as_logical`: the field's
///   value becomes one vector of that type, through the same conversion as
///   the `serde::as_*` field helpers; a value that doesn't fit panics, naming
///   the field and the option.
/// - `rename`: `(from, to)` pairs; a field named `from` is spliced as `to`.
/// - A remaining field named `message` whose value is the single string equal
///   to the `Display` output is dropped: it duplicates the condition's own
///   `message` slot, so a wrapped parser error of the shape
///   `Variant { message: String }` reaches R without any option.
///
/// Names that a given variant does not carry are a no-op for that variant.
/// Any other collision with `message`, `call` or `kind` still panics via
/// [`check_condition_data`].
///
/// After `skip` / `rename` the field names must be distinct: a `rename` whose
/// target is a name the variant already carries (or two payload fields that
/// serialize under one name) would give the condition two entries with the
/// same name, of which R's `e$name` reads only the first. That panics too,
/// naming the field and the rename that produced it (#1459).
///
/// Serialization failing (a map with non-string keys, a custom `Serialize`
/// erroring) panics with both failures in the message: the original error
/// text must not be lost behind the reporting problem.
#[cfg(feature = "serde")]
#[doc(hidden)]
#[track_caller]
pub fn serde_err_parts<E: ?Sized + ::serde::Serialize + std::fmt::Display>(
    e: &E,
    prefix: &str,
    shapes: &[&SerdeErrorShape],
) -> ErrParts {
    let message = e.to_string();
    let tag = shapes
        .iter()
        .rev()
        .find_map(|s| s.tag)
        .unwrap_or(SerdeErrorShape::DEFAULT_TAG);
    let prefix = shapes.iter().rev().find_map(|s| s.prefix).unwrap_or(prefix);
    let (member, fields) = match crate::serde::rvalue_ser::tagged_parts(e, tag) {
        Ok(parts) => parts,
        Err(err) => panic!(
            "#[miniextendr(serde_error)]: serializing `{}` for its condition data failed ({err}); \
             the original error was: {message}",
            std::any::type_name::<E>()
        ),
    };
    let mut class = Vec::with_capacity(2);
    if let Some(member) = member {
        class.push(format!("{prefix}_{member}"));
    }
    class.push(prefix.to_string());
    let mut renames = Vec::new();
    let mut data: ConditionData = Vec::with_capacity(fields.len());
    for (name, value) in fields {
        let Some(field) = FieldShape::resolve(shapes, &name) else {
            continue;
        };
        let value = match field.atomic {
            None => value,
            Some(atomic) => match atomic.try_coerce(value) {
                Ok(value) => value,
                Err(element) => panic!(
                    "#[miniextendr(serde_error)]: `{}` on condition data field `{name}` failed: \
                     {}; the original error was: {message}",
                    atomic.helper(),
                    atomic.mismatch(element)
                ),
            },
        };
        if let Some((from, to)) = field.rename {
            renames.push((from, to));
            data.push((to.to_string(), value));
            continue;
        }
        let echoes_display = name == "message"
            && matches!(&value, crate::RValue::Character(v)
                if v.len() == 1 && v[0].as_deref() == Some(message.as_str()));
        if !echoes_display {
            data.push((name, value));
        }
    }
    check_distinct_field_names(&data, &renames);
    ErrParts {
        r_condition: None,
        parent: None,
        message,
        class,
        data: check_condition_data((!data.is_empty()).then_some(data)),
        call: ConditionCall::Inherit,
    }
}

/// What the shapes, applied in order, give one payload field.
#[cfg(feature = "serde")]
#[derive(Default)]
struct FieldShape {
    atomic: Option<crate::serde::rvalue_ser::Atomic>,
    rename: Option<(&'static str, &'static str)>,
}

#[cfg(feature = "serde")]
impl FieldShape {
    /// `None` when the last shape that names the field skips it. A later
    /// `skip` drops what earlier shapes set; a later type or rename replaces
    /// that setting and keeps the field.
    fn resolve(shapes: &[&SerdeErrorShape], name: &str) -> Option<Self> {
        let mut skipped = false;
        let mut field = FieldShape::default();
        for shape in shapes {
            if shape.skip.contains(&name) {
                skipped = true;
                field = FieldShape::default();
            }
            if let Some(i) = shape.types.iter().position(|list| list.contains(&name)) {
                skipped = false;
                field.atomic = Some(crate::serde::rvalue_ser::Atomic::ALL[i]);
            }
            if let Some(&pair) = shape.rename.iter().find(|(from, _)| *from == name) {
                skipped = false;
                field.rename = Some(pair);
            }
        }
        (!skipped).then_some(field)
    }
}

/// Panic when two payload fields share a name after `skip` / `rename`.
///
/// R's `e$<name>` returns the first entry with that name and the second is
/// unreachable, which is the silent-overwrite failure the reserved-name rule
/// exists to remove (#1440). Neither first-wins nor last-wins would report it.
#[cfg(feature = "serde")]
#[track_caller]
fn check_distinct_field_names(fields: &[(String, crate::RValue)], rename: &[(&str, &str)]) {
    let mut seen = std::collections::HashSet::with_capacity(fields.len());
    for (name, _) in fields {
        if seen.insert(name.as_str()) {
            continue;
        }
        let renames: Vec<String> = rename
            .iter()
            .filter(|(_, to)| *to == name)
            .map(|(from, to)| format!("`rename({from} = \"{to}\")`"))
            .collect();
        if renames.is_empty() {
            panic!(
                "#[miniextendr(serde_error)]: condition data field `{name}` appears twice in the \
                 serialized payload; R's `e${name}` would read only the first. Give the fields \
                 distinct names or `skip` one of them."
            );
        }
        panic!(
            "#[miniextendr(serde_error)]: condition data field `{name}` appears twice: {} targets \
             a name this variant already carries; R's `e${name}` would read only the first. Pick \
             another target or `skip` the existing field.",
            renames.join(" and ")
        );
    }
}

// endregion

// region: Declared shapes — one SerdeErrorShape per error type (#2207)

/// The [`SerdeErrorShape`] declared for the error type `Self` by the crate
/// whose marker type is `M`. Implemented by
/// [`serde_error_shape!`](crate::serde_error_shape), not by hand.
///
/// `M` is a type local to the declaring crate (`miniextendr_init!` defines it
/// at the crate root). That is what lets an R-facing crate declare a shape
/// for an error type from a crate that doesn't depend on miniextendr: the
/// orphan rule accepts `impl ForeignTrait<LocalType> for ForeignType`. It also
/// scopes the declaration to the crate: another crate returning the same type
/// looks up its own declaration.
///
/// The supertraits make a declaration for a type that can't be serialized, or
/// has no `Display` for the condition message, an error at the declaration.
#[cfg(feature = "serde")]
pub trait SerdeErrorShapeFor<M>: ::serde::Serialize + std::fmt::Display {
    /// The declared shape.
    const SHAPE: &'static SerdeErrorShape;
}

/// Declare the [`SerdeErrorShape`] of an error type once, for every
/// `#[miniextendr]` function and method of this crate that returns it.
///
/// ```ignore
/// use miniextendr_api::condition::SerdeErrorShape;
///
/// pub const ENGINE: SerdeErrorShape = SerdeErrorShape::new()
///     .prefix("engine")
///     .as_character(&["rule"])
///     .as_integer(&["n"]);
///
/// miniextendr_api::serde_error_shape!(engine::Error = ENGINE);
///
/// // Both raise with ENGINE's field types; neither names it.
/// #[miniextendr]
/// pub fn check(x: f64) -> Result<f64, engine::Error> { /* ... */ }
///
/// #[miniextendr]
/// pub fn rate(x: f64) -> Result<f64, engine::Error> { /* ... */ }
/// ```
///
/// The right-hand side is any constant expression of type
/// `SerdeErrorShape`: a path, as above, or the builder chain itself. The type
/// must be `Serialize + Display` and may come from any crate, including one
/// that can't depend on miniextendr. The declaration goes anywhere in the
/// crate that calls `miniextendr_init!`, which defines the marker type it is
/// keyed by (see [`SerdeErrorShapeFor`]); it applies to that crate's
/// functions only.
///
/// # Precedence
///
/// Every `Err` of the type, from a function with or without
/// `#[miniextendr(serde_error(..))]`, is classed through serde with the
/// declared shape applied first. A function's `serde_error(shape = X)` applies
/// next and its own options last; for a field set more than once, the later
/// setting wins, by the rules under [`SerdeErrorShape`], "Precedence".
///
/// The declaration also wins over an [`RConditionData`] impl of the type: it is
/// the R-facing crate's choice for its own functions, where the impl is the
/// error crate's general one.
///
/// # One declaration per type
///
/// A second declaration for a type in the same crate is the compiler's
/// conflicting-implementations error:
///
/// ```compile_fail,E0119
/// use miniextendr_api::condition::SerdeErrorShape;
///
/// miniextendr_api::miniextendr_init!(pkg);
///
/// const A: SerdeErrorShape = SerdeErrorShape::new().prefix("a");
/// const B: SerdeErrorShape = SerdeErrorShape::new().prefix("b");
///
/// miniextendr_api::serde_error_shape!(String = A);
/// miniextendr_api::serde_error_shape!(String = B);
///
/// fn main() {}
/// ```
#[cfg(feature = "serde")]
#[macro_export]
// `crate::` is meant: the marker is the calling crate's.
#[allow(clippy::crate_in_macro_def)]
macro_rules! serde_error_shape {
    ($error:ty = $shape:expr $(,)?) => {
        impl $crate::condition::SerdeErrorShapeFor<crate::__MiniextendrInitMarker> for $error {
            const SHAPE: &'static $crate::condition::SerdeErrorShape = &$shape;
        }
    };
}

/// Declare the `SerdeErrorShape` of an error type once, for every
/// `#[miniextendr]` function and method of this crate that returns it. Needs
/// the `serde` feature, without which a declaration is a compile error.
#[cfg(not(feature = "serde"))]
#[macro_export]
macro_rules! serde_error_shape {
    ($($input:tt)*) => {
        ::core::compile_error!(
            "`serde_error_shape!` needs the `serde` feature of miniextendr-api; \
             enable it to class errors through serde"
        );
    };
}

/// The [`RCondition`](struct@RCondition) an error type that is
/// `Serialize + Display` gives as a `#[miniextendr]` function's `Err`, for
/// code that is not an entry point (#2217): a helper returning
/// `Result<T, RCondition>`, a body mixing it with conditions
/// [`catch_condition`] caught.
///
/// `serde_condition!(&err)` takes a reference to the error and runs the probe
/// a `Result` return's `Err` arm runs, with the calling crate's marker and
/// family class: the shape [`serde_error_shape!`]
/// declared for the type in this crate, else the type's [`RConditionData`]
/// impl, else its serde shape with the `<crate>_error` family class. The
/// condition is an error ([`ConditionKind::Error`]) with the classes, message,
/// fields and call choice an entry point returning `Err(err)` would raise.
///
/// ```ignore
/// use miniextendr_api::condition::{RCondition, catch_condition};
///
/// miniextendr_api::serde_error_shape!(engine::Error = ENGINE);
///
/// impl Model {
///     fn load(path: &str) -> Result<Self, RCondition> {
///         let spec = catch_condition(|| Self::spec(path))?;
///         let engine = engine::Engine::load(&spec)
///             .map_err(|e| miniextendr_api::serde_condition!(&e))?;
///         Ok(Model::new(spec, engine))
///     }
/// }
/// ```
///
/// The type must be `Serialize + Display`, which the macro checks. The marker
/// is the one `miniextendr_init!` defines at the crate root, so the crate must
/// call it, as every R package does. Without the `serde` feature the macro
/// is a compile error.
///
/// Pass one reference. An error already held as `&E` (`if let Err(e) =
/// &result`) goes in as it is, `serde_condition!(e)`: `&e` is a `&&E`, which
/// compiles, since `&E` is `Serialize + Display` too, but skips the declared
/// shape and the `RConditionData` impl, as an entry point returning `&E`
/// would.
#[cfg(feature = "serde")]
#[macro_export]
// `crate::` is meant: the marker is the calling crate's.
#[allow(clippy::crate_in_macro_def)]
macro_rules! serde_condition {
    // A `match`, not a `let`: a temporary in `$err` (`&Error::new(..)`) lives
    // to the end of the scrutinee's match.
    ($err:expr $(,)?) => {
        match $crate::condition::__mx_serde_condition_arg($err) {
            __mx_err => {
                let __mx_parts = $crate::__mx_result_err_parts!(
                    *__mx_err,
                    ::core::concat!(::core::env!("CARGO_CRATE_NAME"), "_error"),
                    crate::__MiniextendrInitMarker
                );
                $crate::condition::RCondition {
                    kind: $crate::condition::ConditionKind::Error,
                    message: __mx_parts.message,
                    class: __mx_parts.class,
                    data: __mx_parts.data,
                    call: __mx_parts.call,
                    parent: __mx_parts.parent,
                    r_condition: __mx_parts.r_condition,
                }
            }
        }
    };
}

/// The `RCondition` a `Serialize + Display` error gives as an entry point's
/// `Err`. Needs the `serde` feature, without which it is a compile error.
#[cfg(not(feature = "serde"))]
#[macro_export]
macro_rules! serde_condition {
    ($($input:tt)*) => {
        ::core::compile_error!(
            "`serde_condition!` needs the `serde` feature of miniextendr-api; \
             enable it to class errors through serde"
        )
    };
}

/// Internal: [`serde_condition!`]'s argument, a
/// reference to a `Serialize + Display` error, unchanged. Taking `&E` fixes
/// the reference depth the probe's stages see: one reference more would
/// skip the declared shape and the [`RConditionData`] stage.
#[cfg(feature = "serde")]
#[doc(hidden)]
#[inline]
pub fn __mx_serde_condition_arg<E: ::serde::Serialize + std::fmt::Display>(err: &E) -> &E {
    err
}

/// The receiver of the declared-shape probe: the error, and the marker `M` of
/// the crate whose declaration to look up.
#[cfg(feature = "serde")]
#[doc(hidden)]
pub struct DeclaredShapeProbe<'a, M, E>(pub &'a E, pub std::marker::PhantomData<fn() -> M>);

/// Declared-shape probe, preferred arm: `E` has a shape declared under `M`.
///
/// The generated code calls `(&probe).__mx_declared_parts(..)` with both
/// traits in scope. This impl, on the probe taking `&self`, matches the
/// receiver `&DeclaredShapeProbe` by value; [`ErrShapeUndeclared`] on
/// `&DeclaredShapeProbe` needs one more auto-ref and is only reached when
/// nothing is declared.
#[cfg(feature = "serde")]
#[doc(hidden)]
pub trait ErrShapeDeclared {
    /// The parts under the declared shape, for an `Err` arm without
    /// `serde_error(..)`. The call to [`serde_err_parts`] lives here, where
    /// `E: Serialize + Display` holds, so an undeclared `E` needn't be.
    fn __mx_declared_parts(&self, prefix: &str) -> Option<ErrParts>;
    /// The declared shape, first in `serde_error(..)`'s shape list.
    fn __mx_declared_shape(&self) -> &'static SerdeErrorShape;
}

#[cfg(feature = "serde")]
impl<M, E: SerdeErrorShapeFor<M>> ErrShapeDeclared for DeclaredShapeProbe<'_, M, E> {
    #[track_caller]
    fn __mx_declared_parts(&self, prefix: &str) -> Option<ErrParts> {
        Some(serde_err_parts(self.0, prefix, &[E::SHAPE]))
    }

    fn __mx_declared_shape(&self) -> &'static SerdeErrorShape {
        E::SHAPE
    }
}

/// Declared-shape probe, fallback arm: no declaration. No parts, and a shape
/// that sets nothing.
#[cfg(feature = "serde")]
#[doc(hidden)]
pub trait ErrShapeUndeclared {
    fn __mx_declared_parts(&self, prefix: &str) -> Option<ErrParts>;
    fn __mx_declared_shape(&self) -> &'static SerdeErrorShape;
}

#[cfg(feature = "serde")]
impl<M, E> ErrShapeUndeclared for &DeclaredShapeProbe<'_, M, E> {
    fn __mx_declared_parts(&self, _prefix: &str) -> Option<ErrParts> {
        None
    }

    fn __mx_declared_shape(&self) -> &'static SerdeErrorShape {
        const NONE: &SerdeErrorShape = &SerdeErrorShape::new();
        NONE
    }
}

/// Internal: the declared-shape stage of [`crate::__mx_result_err_parts!`].
/// Without the `serde` feature it is `None` and `$marker` is never resolved,
/// so a crate without `miniextendr_init!` (a test crate) still compiles.
#[cfg(feature = "serde")]
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_declared_err_parts {
    ($e:ident, $prefix:expr, $marker:ty) => {{
        #[allow(unused_imports)]
        use $crate::condition::{ErrShapeDeclared as _, ErrShapeUndeclared as _};
        (&$crate::condition::DeclaredShapeProbe::<$marker, _>($e, ::core::marker::PhantomData))
            .__mx_declared_parts($prefix)
    }};
}

/// Internal: the declared-shape stage of [`crate::__mx_result_err_parts!`];
/// nothing can be declared without the `serde` feature.
#[cfg(not(feature = "serde"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_declared_err_parts {
    ($e:ident, $prefix:expr, $marker:ty) => {
        ::core::option::Option::None::<$crate::condition::ErrParts>
    };
}

/// Internal: the shape `serde_error_shape!` declared for the type of `$e`
/// under `$marker`, or one that sets nothing. It leads the shape list of a
/// `#[miniextendr(serde_error(..))]` `Err` arm.
#[cfg(feature = "serde")]
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_declared_serde_shape {
    ($e:expr, $marker:ty) => {{
        #[allow(unused_imports)]
        use $crate::condition::{ErrShapeDeclared as _, ErrShapeUndeclared as _};
        (&$crate::condition::DeclaredShapeProbe::<$marker, _>(&$e, ::core::marker::PhantomData))
            .__mx_declared_shape()
    }};
}

/// Internal: without the `serde` feature, a shape that sets nothing.
/// `serde_error(..)` needs the feature anyway: its `serde_err_parts` call
/// reports that, and `$marker` is never resolved.
#[cfg(not(feature = "serde"))]
#[doc(hidden)]
#[macro_export]
macro_rules! __mx_declared_serde_shape {
    ($e:expr, $marker:ty) => {{
        const NONE: &$crate::condition::SerdeErrorShape =
            &$crate::condition::SerdeErrorShape::new();
        NONE
    }};
}

// endregion

// region: from_tagged_sexp + repanic_if_rust_error — shim re-panic helpers

impl RCondition {
    /// Reconstruct an [`RCondition`](struct@RCondition) from a tagged SEXP produced by
    /// [`crate::error_value::make_rust_condition_value`].
    ///
    /// Returns `Some(RCondition)` when `sexp` has class `"rust_condition_value"` AND
    /// the `"__rust_condition__"` attribute is `TRUE`. Returns `None` for all other
    /// SEXPs (normal return values, `R_NilValue`, etc.).
    ///
    /// Reconstructs the matching [`ConditionKind`] for each kind, with class,
    /// message, data and a [`ConditionCall::None`] or [`ConditionCall::Given`]
    /// choice kept. An argument error keeps its conversion marker, which the
    /// consumer's wrapper resolves. Unknown kinds degrade to [`ConditionKind::Error`]
    /// with the kind string prefixed to the message.
    ///
    /// When a trait method's return conversion fails with the error R raised,
    /// its message slot carries the R condition itself. Keep that object through
    /// the consumer's guard so R can signal it after any deferred conditions.
    ///
    /// # Safety
    ///
    /// Must be called from R's main thread.
    pub unsafe fn from_tagged_sexp(sexp: crate::SEXP) -> Option<Self> {
        use crate::SexpExt;
        use crate::from_r::TryFromSexp;

        // Use SexpExt::inherits_class — wraps Rf_inherits, already main-thread.
        if !sexp.inherits_class(c"rust_condition_value") {
            return None;
        }

        // PROTECT across the full inspection window. The string reads below
        // allocate when they translate a Latin-1 string (`string_elt_str`
        // translates into R's memory stack), and R-devel's GC is aggressive
        // enough (see MEMORY.md "Common gotchas") that every SEXP read here
        // must stay reachable from the guarded `sexp`.
        let _guard = unsafe { crate::gc_protect::OwnedProtect::new(sexp) };

        // Verify the __rust_condition__ marker attribute is TRUE (a length-1 LGLSXP
        // with value 1). This guards against coincidental class attribute collisions.
        let attr_sym = crate::cached_class::rust_condition_attr_symbol();
        let marker = sexp.get_attr(attr_sym);
        // marker should be a scalar logical TRUE: is_logical() and logical_elt(0) == 1
        if !marker.is_logical() || marker.logical_elt(0) != 1 {
            return None;
        }

        // It's a tagged SEXP. Read the elements.
        // Both 3-element (legacy) and 4-element (condition) forms have:
        //   [0] = error message (STRSXP), or the condition object R raised
        //   [1] = kind string (STRSXP)
        //   [2] = class name or NULL (only in 4-element form; absent in legacy)

        let len = sexp.len();

        // Defense-in-depth: a tagged SEXP must have at least the message and kind
        // slots. inherits_class + __rust_condition__ marker should already imply this,
        // but a corrupted/spoofed SEXP that satisfies both checks shouldn't OOB
        // the vector_elt reads below.
        if len < 2 {
            return None;
        }

        // The message slot holds a condition object when the error was the
        // condition R raised (`RConditionData::__mx_r_condition`: an
        // `REvalError` as a trait method's return conversion error, #2437).
        let msg_sexp = sexp.vector_elt(0);
        let r_object = msg_sexp.inherits_class(c"condition").then(|| {
            // SAFETY: R's main thread; `msg_sexp` is reachable from the
            // guarded `sexp`.
            unsafe {
                RConditionObject::new(
                    msg_sexp,
                    crate::expression::condition_message(msg_sexp),
                    crate::expression::string_vector(msg_sexp.get_class()),
                )
            }
        });
        let msg: String = match &r_object {
            Some(object) => object.message().to_string(),
            None if msg_sexp.is_character() => msg_sexp
                .string_elt_str(0)
                .unwrap_or("<invalid error message>")
                .to_string(),
            None => "<invalid error message>".to_string(),
        };

        let kind_sexp = sexp.vector_elt(1);
        let kind: &str = kind_sexp
            .string_elt_str(0)
            .unwrap_or(crate::error_value::kind::PANIC);

        // Class slot is element [2] in the 4-element form (NULL in legacy form):
        // a STRSXP of any length (the user class vector, family last).
        let class: Vec<String> = if len >= 4 {
            let class_sexp = sexp.vector_elt(2);
            if class_sexp.is_nil() || !class_sexp.is_character() {
                Vec::new()
            } else {
                (0..class_sexp.len() as isize)
                    .filter_map(|i| class_sexp.string_elt_str(i).map(str::to_string))
                    .collect()
            }
        } else {
            Vec::new()
        };

        use crate::error_value::kind as kind_const;

        // Slot [4] is the optional named-list condition data, present when `len >= 5`.
        //
        // Each field value is decoded through the single SEXP→owned-tree walker,
        // [`RValue::try_from_sexp`], so structured fields survive the cross-package
        // trait-ABI re-panic path (`repanic_if_rust_error`): the consumer's outer
        // `with_r_unwind_protect` guard rebuilds the tagged SEXP from the
        // reconstructed `RCondition`, which now carries the data — so `e$field_name`
        // is accessible in R handlers even when the error crossed a package boundary.
        //
        // `RValue` is NA-aware (logical/integer/character carry `None`; double
        // carries the `NA_REAL` bit), so NA-bearing fields now round-trip faithfully
        // rather than being dropped. Fields whose name is missing/empty, or whose
        // value is not R data (closures, environments, …, which `try_from_sexp`
        // rejects) are dropped — safe degradation that preserves message/class/kind.
        //
        // All reads here are copies into owned Rust values: they create no SEXP
        // to root (a Latin-1 name's translation lives on R's memory stack), and
        // every element read is reachable from `sexp`, so the existing `_guard`
        // OwnedProtect suffices.
        //
        // The cause travels as the field `.mx_parent`, a nested tagged value
        // (see `error_value::condition_parts_value`), read back into `parent`:
        // one whose message slot holds a condition object is the condition R
        // raised, kept as it is; any other is decoded like this one.
        let mut parent = None;
        let data: Option<ConditionData> = if len >= 5 {
            let data_sexp = sexp.vector_elt(4);
            if data_sexp.is_nil() || !data_sexp.is_list() {
                None
            } else {
                let data_len = data_sexp.len();
                let names_sexp = data_sexp.get_names();
                let mut fields: ConditionData = Vec::with_capacity(data_len);
                for i in 0..data_len as isize {
                    // Read the field name from the names attribute. If missing/empty, skip.
                    let name: String = if names_sexp.is_nil() || !names_sexp.is_character() {
                        continue;
                    } else {
                        match names_sexp.string_elt_str(i) {
                            Some(s) if !s.is_empty() => s.to_string(),
                            _ => continue,
                        }
                    };
                    let value = data_sexp.vector_elt(i);
                    if name == PARENT_FIELD {
                        // A tagged value is a list; read its message slot
                        // only then (`VECTOR_ELT` raises on anything else).
                        let object = (value.is_list()
                            && value.len() >= 1
                            && value.inherits_class(c"rust_condition_value"))
                        .then(|| value.vector_elt(0))
                        .filter(|object| object.inherits_class(c"condition"));
                        parent = if let Some(object) = object {
                            // The producer cached the message. Calling
                            // conditionMessage() here could re-enter user code.
                            let text = value.get_attr(crate::SEXP::symbol(PARENT_MESSAGE));
                            let message = String::try_from_sexp(text).ok()?;
                            Some(ConditionParent::R(
                                RConditionObject::from_sexp_with_message(object, message).ok()?,
                            ))
                        } else {
                            // SAFETY: R's main thread.
                            unsafe { Self::from_tagged_sexp(value) }
                                .map(|cause| ConditionParent::Rust(Box::new(cause)))
                        };
                        continue;
                    }
                    if let Ok(value) = crate::RValue::read_data(value, name == ERRORS_FIELD) {
                        fields.push((name, value));
                    }
                }
                if fields.is_empty() {
                    None
                } else {
                    Some(fields)
                }
            }
        } else {
            None
        };

        // Slot [3] is the call: the "no call" marker (`FALSE`, see
        // `make_rust_condition_value_with_data`), a call the producer gave
        // (`ConditionCall::Given`), or `NULL`. A vtable shim's guard captures
        // no call, so a call there is a given one. One that `RCallValue` can't
        // read (a function object in it, an environment) leaves the consumer's
        // outer guard to attribute the condition to its own call.
        let call = if len < 4 {
            ConditionCall::Inherit
        } else {
            let call = sexp.vector_elt(3);
            if is_no_call_marker(call) {
                ConditionCall::None
            } else if call.is_language() {
                crate::RCallValue::try_from_sexp(call)
                    .map_or(ConditionCall::Inherit, ConditionCall::from)
            } else {
                ConditionCall::Inherit
            }
        };

        let (kind, message) = match kind {
            kind_const::ERROR | kind_const::OTHER_RUST_ERROR => (ConditionKind::Error, msg),
            kind_const::PANIC => (ConditionKind::Panic, msg),
            kind_const::RESULT_ERR => (ConditionKind::ResultErr, msg),
            kind_const::NONE_ERR => (ConditionKind::NoneErr, msg),
            kind_const::CONVERSION => (ConditionKind::Conversion, msg),
            kind_const::WARNING => (ConditionKind::Warning, msg),
            kind_const::MESSAGE => (ConditionKind::Message, msg),
            kind_const::CONDITION => (ConditionKind::Condition, msg),
            // Unknown kind: degrade to an error.
            other => (ConditionKind::Error, format!("[{other}] {msg}")),
        };
        Some(RCondition {
            kind,
            message,
            class,
            data,
            call,
            parent,
            r_condition: r_object,
        })
    }
}

/// `true` for the tagged value's "no call" marker in the `call` slot: a
/// length-1 logical `FALSE` ([`ConditionCall::None`]). A call or `NULL` is
/// not the marker.
fn is_no_call_marker(call: crate::SEXP) -> bool {
    use crate::SexpExt;
    call.is_logical() && call.len() == 1 && call.logical_elt(0) == 0
}

/// Inspect a SEXP returned by a trait-ABI vtable shim and, if it is a tagged
/// error value, re-panic with the reconstructed [`struct@RCondition`].
///
/// This is the "re-panic at the View boundary" step of Approach 1 from the
/// issue-345 plan. The caller (a generated View method wrapper) does:
///
/// ```ignore
/// let result = { vtable_call };
/// ::miniextendr_api::trait_abi::repanic_if_rust_error(result);
/// // ... convert result normally if we reach here
/// ```
///
/// When `sexp` is a tagged error value:
/// - any kind → `panic_any!(cond)`.
///   The outer `with_r_unwind_protect` in the consumer's C entry point will
///   catch this and produce a tagged SEXP for the consumer's R wrapper.
///
/// When `sexp` is a normal value: this is a no-op.
///
/// # Safety
///
/// Must be called from R's main thread. `sexp` must be a valid (possibly
/// tagged) SEXP.
pub unsafe fn repanic_if_rust_error(sexp: crate::SEXP) {
    if let Some(cond) = unsafe { RCondition::from_tagged_sexp(sexp) } {
        std::panic::panic_any(cond);
    }
}

// endregion

// region: AsRError struct — wraps std::error::Error for Result returns

/// Structured error wrapper that preserves the `std::error::Error` cause chain.
///
/// When displayed, formats the error message with its full source chain:
/// ```text
/// top-level message
///   caused by: middle error
///   caused by: root cause
/// ```
///
/// Implements `From<E>` so it works with `?` and `.map_err(AsRError)`.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::condition::AsRError;
/// use std::num::ParseIntError;
///
/// #[miniextendr]
/// fn parse_number(s: &str) -> Result<i32, AsRError<ParseIntError>> {
///     s.parse::<i32>().map_err(AsRError)
/// }
/// ```
pub struct AsRError<E: std::error::Error>(pub E);

impl<E: std::error::Error> From<E> for AsRError<E> {
    #[inline]
    fn from(err: E) -> Self {
        AsRError(err)
    }
}

impl<E: std::error::Error> std::fmt::Display for AsRError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        // Write the top-level message
        write!(f, "{}", self.0)?;

        // Walk the cause chain
        let mut current: &dyn std::error::Error = &self.0;
        while let Some(source) = current.source() {
            write!(f, "\n  caused by: {source}")?;
            current = source;
        }

        Ok(())
    }
}

impl<E: std::error::Error> std::fmt::Debug for AsRError<E> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "AsRError<{}>({})", std::any::type_name::<E>(), self)
    }
}

impl<E: std::error::Error> AsRError<E> {
    /// Get the inner error.
    #[inline]
    pub fn into_inner(self) -> E {
        self.0
    }

    /// Collect the full cause chain as a `Vec<String>`.
    pub fn cause_chain(&self) -> Vec<String> {
        let mut chain = vec![self.0.to_string()];
        let mut current: &dyn std::error::Error = &self.0;
        while let Some(source) = current.source() {
            chain.push(source.to_string());
            current = source;
        }
        chain
    }
}

// endregion

// region: Tests — macro grammar + payload contents (no R runtime needed)

#[cfg(test)]
mod tests;

// endregion
