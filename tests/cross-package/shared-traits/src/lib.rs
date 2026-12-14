//! Shared trait definitions for cross-package trait ABI tests.
//!
//! This crate defines traits that are implemented by types in different test
//! packages and dispatched across package boundaries.
//!
//! The `#[miniextendr]` macro on traits generates ABI-compatible items:
//! - `TAG_*` - type tag constants (stable hash for ABI compatibility)
//! - `*VTable` - vtable structs with function pointers
//! - `*View` - view types for dynamic dispatch
//!
//! Both producer and consumer test packages depend on this crate so they share
//! the same generated tags and vtables, ensuring ABI compatibility.

use miniextendr_api::miniextendr;

/// A counter trait for demonstrating cross-package trait dispatch.
///
/// This trait is implemented by:
/// - `SimpleCounter` in producer.pkg (increments by 1)
/// - `DoubleCounter` in consumer.pkg (increments by 2)
///
/// Both implementations can be used via generic functions in either package.
#[miniextendr]
pub trait Counter {
    /// Get the current counter value.
    fn value(&self) -> i32;

    /// Increment the counter by its default step.
    fn increment(&mut self);

    /// Add a specific value to the counter.
    fn add(&mut self, n: i32);

    /// Panic with a plain message — used by spike tests to verify rust_error class.
    fn panic_plain(&self);

    /// Panic with a custom class via error!() — used to verify user-class layering.
    fn error_with_class(&self, class_name: String);

    /// Raise a bare `error!()` (no user class) — verifies `rust_error` layering
    /// and `e$kind == "error"` across the trait-ABI boundary.
    fn raise_error(&self, msg: String);

    /// Raise a `warning!()` — verifies `rust_warning` layering and
    /// `e$kind == "warning"` across the trait-ABI boundary.
    fn raise_warning(&self, msg: String);

    /// Raise a `warning!(call = none, ...)` — verifies that the "no call"
    /// marker survives the trait-ABI re-panic, so the consumer's warning has
    /// `conditionCall() = NULL` (#1725).
    fn raise_warning_without_call(&self, msg: String);

    /// Raise a `warning!(call = <expr>, ...)` with the call
    /// `x$table <- value` — verifies that a given call survives the
    /// trait-ABI re-panic, so the consumer's warning reports it instead of
    /// the consumer's own call (#1852).
    fn raise_warning_with_call(&self, msg: String);

    /// Raise a `message!()` — verifies `rust_message` layering and
    /// `e$kind == "message"` across the trait-ABI boundary.
    fn raise_message(&self, msg: String);

    /// Raise a classed `condition!()` — verifies the custom class is catchable
    /// and `e$kind == "condition"` across the trait-ABI boundary.
    fn raise_condition_classed(&self, class_name: String, msg: String);

    /// Raise an `error!()` with structured `data =` fields — verifies that
    /// `ConditionData` survives the trait-ABI vtable re-panic path
    /// (`from_tagged_sexp` slot [4] round-trip, issue #996 path-1).
    fn raise_error_with_data(&self);

    /// Raise an `arg_error!()` for argument `mode` — verifies that the
    /// argument error keeps `e$kind == "conversion"` and `e$param` across the
    /// trait-ABI boundary and takes the implementing package's
    /// `conversion_error_class`, whichever package calls it.
    fn raise_arg_error(&self, mode: String);

    /// Raise an error whose cause is a Rust condition with its own call,
    /// whose own cause is the condition R raised: verifies that both kinds of
    /// cause (`e$parent`, #1874) survive the trait-ABI re-panic, the given
    /// call included.
    fn raise_error_with_parents(&self) {
        // SAFETY: R's main thread, inside the vtable shim's boundary.
        let r_cause = unsafe {
            miniextendr_api::expression::r_eval_str_global(
                "stop(errorCondition('r cause', class = 'cross_r_cause', row = 3L, \
                 call = quote(read_row(3L))))",
            )
        }
        .expect_err("stop() raises");
        let rust_cause = miniextendr_api::condition::RCondition {
            message: "rust cause".into(),
            class: vec!["cross_rust_cause".into()],
            call: miniextendr_api::RCallValue::new("load")
                .arg(miniextendr_api::RCallPart::symbol("path"))
                .into(),
            ..Default::default()
        }
        .with_parent(r_cause);
        miniextendr_api::condition::RCondition {
            message: "top".into(),
            class: vec!["cross_parent_top".into()],
            ..Default::default()
        }
        .with_parent(rust_cause)
        .raise()
    }
}

/// A trait for types that can be reset to their default state.
///
/// This trait tests multiple trait impls on the same type across packages.
/// It is implemented alongside Counter by:
/// - `SimpleCounter` in producer.pkg (resets to 0)
/// - `StatefulCounter` in producer.pkg (resets to 0, clears history)
#[miniextendr]
pub trait Resettable {
    /// Reset to the default state.
    fn reset(&mut self);

    /// Check if the object is in its default state.
    fn is_default(&self) -> bool;
}

/// A trait whose methods take the owner, so they reach the implementing type's
/// `Sidecar` values.
///
/// `ExternalPtrRef` / `ExternalPtrMut` receivers make each vtable slot an
/// `mx_owner_meth` and add the receiver shapes to the trait's tag. It is
/// implemented by `LabelledValue` in producer.pkg and called by consumer.pkg
/// through `TaggedView`, which passes the owner it roots.
#[miniextendr]
pub trait Tagged: miniextendr_api::TypedExternal {
    /// The labels kept in the implementor's sidecar.
    fn labels(self: miniextendr_api::ExternalPtrRef<'_, Self>) -> Vec<String>;

    /// Append a label to the sidecar.
    fn add_label(self: miniextendr_api::ExternalPtrMut<'_, Self>, label: String);
}

/// A trait whose method calls back into R while it holds the object.
///
/// Implemented by `SimpleCounter` in producer.pkg and called by consumer.pkg
/// through `CallsBackView`. A callback that reaches the same object through a
/// View meets the borrow the producer's shim holds (#1965).
#[miniextendr]
pub trait CallsBack {
    /// Call the R function `f` with no arguments while holding the object
    /// mutably, then add 1 to it and return the new value.
    fn add_around(&mut self, f: miniextendr_api::SEXP) -> i32;

    /// Queue a warning, then add 1 to the object and return the new value.
    /// The implementing package's shim signals the warning as it returns.
    fn warn_and_add(&mut self) -> i32;
}

mod aliased_signature {
    type LocalValues<T> = Vec<T>;

    /// Generic defaults whose argument aliases belong to this crate.
    #[miniextendr_api::miniextendr]
    pub trait AliasedValues<T> {
        fn count(&self) -> i32;
        /// Return the supplied values unchanged.
        fn echo(&self, values: LocalValues<T>) -> LocalValues<T> {
            values
        }
    }
}

pub use aliased_signature::{
    AliasedValues as RenamedValues, AliasedValuesVTable, TAG_AliasedValues,
};

/// A value trait methods borrow: [`Weighs`] takes it as `&Weight` (#2134).
///
/// producer.pkg makes one (`new_weight()`); its shims borrow it for a call.
pub struct Weight {
    /// The weight's value.
    pub value: i32,
}

miniextendr_api::impl_typed_external!(Weight);

/// A trait whose methods take a borrowed external value and the dots (#2134).
///
/// Implemented by `SimpleCounter` in producer.pkg and called by consumer.pkg
/// through `WeighsView`, which takes the `Weight` as its R object and the dots
/// as their list.
#[miniextendr]
pub trait Weighs {
    /// The implementor's value plus the weight's.
    fn weigh(&self, weight: &Weight) -> i32;

    /// Add the implementor's value to the weight, held mutably for the call.
    fn load(&self, weight: &mut Weight);

    /// How many arguments the dots hold.
    fn count_dots(&self, dots: &miniextendr_api::dots::Dots) -> i32;
}

/// The caller's expression and environment survive a vtable call (#1839).
#[miniextendr]
pub trait Captures {
    fn capture(
        &self,
        cond: miniextendr_api::Quoted,
        tidy: miniextendr_api::Missing<miniextendr_api::Quosure>,
        environment: bool,
    ) -> miniextendr_api::SEXP;
}
