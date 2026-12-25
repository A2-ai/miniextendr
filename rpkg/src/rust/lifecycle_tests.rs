//! Tests for lifecycle support integration.
//!
//! Tests `#[deprecated]`, `#[miniextendr(lifecycle = "...")]` and the return
//! markers of `miniextendr_api::lifecycle`.

use miniextendr_api::{
    AsResult, Defunct, Experimental, Invisible, SoftDeprecated, Superseded, miniextendr,
};

// region: Tests using #[deprecated] attribute

/// A function marked with Rust's `#[deprecated]` attribute.
/// This should generate lifecycle::deprecate_warn in the R wrapper.
/// @param x Integer input value.
#[deprecated(since = "0.5.0", note = "Use new_api() instead")]
#[miniextendr]
pub fn old_deprecated_fn(x: i32) -> i32 {
    x * 2
}

/// A deprecated function without replacement info.
#[deprecated]
#[miniextendr]
pub fn also_deprecated() -> String {
    "deprecated".to_string()
}
// endregion

// region: Tests using #[miniextendr(lifecycle = "...")]

/// An experimental function that may change.
/// @param x Numeric input value.
#[miniextendr(lifecycle = "experimental")]
pub fn experimental_feature(x: f64) -> f64 {
    x.powf(2.0)
}

/// A superseded function with a better alternative.
/// @param x Integer input value.
#[miniextendr(lifecycle = "superseded")]
pub fn superseded_fn(x: i32) -> i32 {
    x + 1
}

/// A soft-deprecated function (warning on first use only).
/// @param x Integer input value.
#[miniextendr(lifecycle = "soft-deprecated")]
pub fn soft_deprecated_fn(x: i32) -> i32 {
    x - 1
}
// endregion

// region: Tests using full lifecycle(...) syntax

/// A deprecated function with full lifecycle spec.
/// @param x Integer input value.
#[miniextendr(lifecycle(stage = "deprecated", when = "1.0.0", with = "better_fn()"))]
pub fn fully_deprecated(x: i32) -> i32 {
    x
}

/// A defunct function that should error.
/// @param x Integer input value (unused, function is defunct).
#[miniextendr(lifecycle(
    stage = "defunct",
    when = "2.0.0",
    details = "This function has been removed"
))]
pub fn defunct_fn(_x: i32) -> i32 {
    panic!("This should never be called")
}
// endregion

// region: Method-level lifecycle tests (R6)

/// An R6 class demonstrating lifecycle on methods.
#[derive(miniextendr_api::ExternalPtr)]
pub struct LifecycleDemo {
    value: i32,
}

/// R6 class demonstrating lifecycle attributes on methods.
/// @param value Integer initial value.
#[miniextendr(r6)]
impl LifecycleDemo {
    /// Creates a new LifecycleDemo.
    pub fn new(value: i32) -> Self {
        LifecycleDemo { value }
    }

    /// Returns the value.
    pub fn get_value(&self) -> i32 {
        self.value
    }

    /// A deprecated method using lifecycle attribute.
    #[miniextendr(lifecycle(
        stage = "deprecated",
        when = "0.3.0",
        with = "LifecycleDemo$get_value()"
    ))]
    pub fn old_value(&self) -> i32 {
        self.value
    }

    /// An experimental method.
    #[miniextendr(lifecycle = "experimental")]
    pub fn experimental_method(&self) -> i32 {
        self.value * 2
    }

    /// A method marked with Rust's `#[deprecated]` attribute.
    #[deprecated(since = "0.2.0", note = "Use get_value() instead")]
    pub fn legacy_value(&self) -> i32 {
        self.value
    }
}
// endregion

// region: Return markers and their attributes, side by side (#3016)
//
// Each pair has one body and one help text, so that the test can compare the
// two R functions.

/// Lifecycle marker pairs
///
/// The stage of a function named in its return type (`marked_*`) and in its
/// attribute (`tagged_*`).
/// @name lifecycle_marker_pairs
/// @param x Integer input value.
#[miniextendr]
pub fn marked_experimental(x: i32) -> Experimental<i32> {
    Experimental(x + 1)
}

/// @rdname lifecycle_marker_pairs
#[miniextendr(lifecycle = "experimental")]
pub fn tagged_experimental(x: i32) -> i32 {
    x + 1
}

/// @rdname lifecycle_marker_pairs
#[miniextendr]
pub fn marked_superseded(x: i32) -> Option<Superseded<i32>> {
    (x > 0).then_some(Superseded(x + 1))
}

/// @rdname lifecycle_marker_pairs
#[miniextendr(lifecycle = "superseded")]
pub fn tagged_superseded(x: i32) -> Option<i32> {
    (x > 0).then_some(x + 1)
}

/// @rdname lifecycle_marker_pairs
#[miniextendr(lifecycle(when = "0.4.0", with = "marked_experimental"))]
pub fn marked_soft_deprecated(x: i32) -> Result<SoftDeprecated<Invisible<i32>>, String> {
    let next = x.checked_add(1).ok_or("too large")?;
    Ok(SoftDeprecated(Invisible(next)))
}

/// @rdname lifecycle_marker_pairs
#[miniextendr(
    invisible,
    lifecycle(
        stage = "soft-deprecated",
        when = "0.4.0",
        with = "marked_experimental"
    )
)]
pub fn tagged_soft_deprecated(x: i32) -> Result<i32, String> {
    x.checked_add(1).ok_or("too large".to_string())
}

/// @rdname lifecycle_marker_pairs
#[deprecated(since = "0.3.0", note = "Use the new solver instead")]
#[miniextendr]
pub fn marked_defunct(_x: i32) -> Defunct<i32> {
    unreachable!("the R function stops first")
}

/// @rdname lifecycle_marker_pairs
#[deprecated(since = "0.3.0", note = "Use the new solver instead")]
#[miniextendr(lifecycle = "defunct")]
pub fn tagged_defunct(_x: i32) -> i32 {
    unreachable!("the R function stops first")
}

/// Experimental, and kept out of the exports.
#[miniextendr(noexport)]
pub fn experimental_noexport() -> Experimental<i32> {
    Experimental(1)
}

/// Experimental, and internal.
#[miniextendr(internal)]
pub fn experimental_internal() -> Experimental<i32> {
    Experimental(1)
}

/// Experimental, and private in Rust.
#[miniextendr]
fn experimental_private() -> Experimental<i32> {
    Experimental(1)
}

/// `AsResult<T, E>` next to `unwrap_in_r`: an `Err` is a value.
/// @param text Text to read as an integer.
#[miniextendr(noexport)]
pub fn marked_as_result(text: String) -> AsResult<i32, std::num::ParseIntError> {
    AsResult(text.parse())
}

/// The attribute form.
/// @param text Text to read as an integer.
#[miniextendr(unwrap_in_r, noexport)]
pub fn tagged_as_result(text: String) -> Result<i32, std::num::ParseIntError> {
    text.parse()
}

/// Stage markers on the members of a class, its constructor included.
#[derive(miniextendr_api::ExternalPtr)]
pub struct LifecycleMarked {
    value: i32,
}

/// R6 class whose members name their stage in the return type.
/// @param value Integer value.
#[miniextendr(r6)]
impl LifecycleMarked {
    /// Creates a new LifecycleMarked.
    pub fn new(value: i32) -> Superseded<Self> {
        Superseded(LifecycleMarked { value })
    }

    /// Chainable and experimental.
    pub fn bump(&mut self) -> Experimental<&mut Self> {
        self.value += 1;
        Experimental(self)
    }

    /// Soft-deprecated.
    #[miniextendr(lifecycle(when = "0.4.0", with = "LifecycleMarked$get()"))]
    pub fn old_value(&self) -> SoftDeprecated<i32> {
        SoftDeprecated(self.value)
    }

    /// The value.
    pub fn get(&self) -> i32 {
        self.value
    }

    /// Defunct.
    pub fn gone(&self) -> Defunct<i32> {
        Defunct(self.value)
    }
}

/// A trait whose declaration names the stage of a method for every type.
#[miniextendr]
pub trait StagedReading {
    /// Soft-deprecated for every implementing type.
    fn reading(&self) -> SoftDeprecated<i32>;
}

#[miniextendr(r6)]
impl StagedReading for LifecycleMarked {
    fn reading(&self) -> SoftDeprecated<i32> {
        SoftDeprecated(self.value)
    }
}
// endregion

// region: The names lifecycle is told (`what` and `with`)

/// One function per stage and spelling of `what`: lifecycle reads it as R
/// code and refuses anything but one call.
macro_rules! lifecycle_what {
    ($($name:ident: $stage:literal, $what:literal;)*) => {$(
        /// Report another name.
        #[miniextendr(noexport, lifecycle(stage = $stage, when = "1.0.0", what = $what, with = "fresh"))]
        pub fn $name() -> i32 {
            1
        }
    )*};
}

lifecycle_what! {
    what_soft_bare: "soft-deprecated", "stale";
    what_soft_call: "soft-deprecated", "stale()";
    what_soft_method: "soft-deprecated", "Person$old()";
    what_deprecated_bare: "deprecated", "stale";
    what_deprecated_call: "deprecated", "stale()";
    what_deprecated_method: "deprecated", "Person$old()";
    what_defunct_bare: "defunct", "stale";
    what_defunct_call: "defunct", "stale()";
    what_defunct_method: "defunct", "Person$old()";
    what_superseded_bare: "superseded", "stale";
    what_superseded_call: "superseded", "stale()";
    what_superseded_method: "superseded", "Person$old()";
    what_experimental_bare: "experimental", "stale";
    what_experimental_call: "experimental", "stale()";
    what_experimental_method: "experimental", "Person$old()";
}

/// A deprecated S3 method on an operator, whose name R reads only in quotes.
/// @param x An object of class `lifecycle_box`.
/// @param i Index.
#[miniextendr(
    s3(generic = "[[", class = "lifecycle_box"),
    lifecycle(stage = "deprecated", when = "1.0.0")
)]
pub fn lifecycle_box_get(x: miniextendr_api::SEXP, i: i32) -> i32 {
    let _ = x;
    i
}

/// The note names no call, so it is shown as written.
#[deprecated(since = "1.0.0", note = "Use the new API instead")]
#[miniextendr(noexport)]
pub fn deprecated_with_prose() -> i32 {
    1
}
// endregion
