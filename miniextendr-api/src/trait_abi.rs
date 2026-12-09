//! # Trait ABI Runtime Support
//!
//! This module provides runtime support for cross-package trait dispatch.
//! It bridges between R's external pointer system and Rust's trait objects
//! using a stable C ABI.
//!
//! ## Overview
//!
//! The trait ABI system enables:
//!
//! 1. **Cross-package dispatch**: Package A can call trait methods on objects
//!    created by Package B, without compile-time knowledge of the concrete type.
//!
//! 2. **Type safety**: Runtime type checking via [`mx_tag`] ensures safe downcasts.
//!
//! 3. **Memory safety**: R's garbage collector manages object lifetime via
//!    external pointer finalizers.
//!
//! ## Architecture
//!
//! ```text
//! ┌─────────────────┐     ┌──────────────────┐     ┌─────────────────┐
//! │ R Code          │     │ C-callables      │     │ Rust Runtime    │
//! │                 │     │ (rpkg)           │     │ (miniextendr)   │
//! │ .Call("method", │────►│ mx_query()       │────►│ vtable lookup   │
//! │       obj, ...) │     │ mx_wrap()        │     │ method shim     │
//! │                 │◄────│ mx_get()         │◄────│ type conversion │
//! └─────────────────┘     └──────────────────┘     └─────────────────┘
//! ```
//!
//! ## Submodules
//!
//! - [`ccall`]: Direct FFI wrappers for `mx_abi.rs` functions
//! - [`conv`]: Type conversion helpers for method shims
//!
//! ## Integration with ExternalPtr / TypedExternal
//!
//! Trait ABI support is integrated with the [`ExternalPtr`] and [`TypedExternal`]
//! system. `ExternalPtr<T>` serves as the "traitless" case (equivalent to `Any`
//! in dynamic typing). Trait dispatch wrappers are automatically registered
//! when you annotate `impl Trait for Type` with `#[miniextendr]`:
//!
//! ```ignore
//! #[derive(ExternalPtr)]
//! struct Circle { radius: f64 }
//!
//! #[miniextendr]
//! impl Shape for Circle { /* ... */ }
//! ```
//!
//! This generates the wrapper structures, vtable references, and query
//! implementations for cross-package trait dispatch.
//!
//! ## Exporting traits you don't own
//!
//! You cannot apply `#[miniextendr]` to external traits. Instead, define a
//! **local adapter trait** that exposes the subset you want in R, then provide
//! a blanket impl for any type that implements the external trait:
//!
//! ```ignore
//! use num_traits::Num;
//!
//! #[miniextendr]
//! pub trait RNum {
//!     fn add(&self, other: &Self) -> Self;
//!     fn to_string(&self) -> String;
//! }
//!
//! impl<T: Num + Clone + ToString> RNum for T {
//!     fn add(&self, other: &Self) -> Self { self.clone() + other.clone() }
//!     fn to_string(&self) -> String { ToString::to_string(self) }
//! }
//! ```
//!
//! This keeps the ABI stable while avoiding generics in the trait itself.
//!
//! ## Initialization
//!
//! Each package includes `mx_abi.rs` (from miniextendr-api) which provides the
//! `mx_wrap`/`mx_get`/`mx_query` functions. `package_init()` (via `miniextendr_init!`)
//! calls `mx_abi_register()` to initialize the tag symbol and register C-callables.
//!
//! ## Thread Safety
//!
//! All trait ABI operations are **main-thread only**:
//!
//! - R invokes `.Call` on the main thread
//! - Method shims do not route through `with_r_thread`
//!
//! ## Example Usage
//!
//! ### Defining a trait (provider package)
//!
//! ```ignore
//! // In package "shapes"
//! #[miniextendr]
//! pub trait Shape {
//!     fn area(&self) -> f64;
//!     fn perimeter(&self) -> f64;
//! }
//!
//! #[derive(ExternalPtr)]
//! pub struct Circle { radius: f64 }
//!
//! #[miniextendr]
//! impl Shape for Circle {
//!     fn area(&self) -> f64 { std::f64::consts::PI * self.radius * self.radius }
//!     fn perimeter(&self) -> f64 { 2.0 * std::f64::consts::PI * self.radius }
//! }
//! ```
//!
//! ### Using across packages (consumer package)
//!
//! ```ignore
//! // In package "geometry" (depends on "shapes")
//! use shapes::ShapeView;
//! use miniextendr_api::trait_abi::TraitView;
//!
//! fn calculate_area(obj: SEXP) -> f64 {
//!     unsafe {
//!         let view = ShapeView::try_from_sexp(obj)
//!             .expect("object does not implement Shape");
//!         // Call method through vtable
//!         view.area()
//!     }
//! }
//! ```
//!
//! [`ccall`]: crate::trait_abi::ccall
//! [`conv`]: crate::trait_abi::conv
//! [`mx_tag`]: crate::abi::mx_tag
//! [`ExternalPtr`]: crate::externalptr::ExternalPtr
//! [`TypedExternal`]: crate::externalptr::TypedExternal

pub mod ccall;
pub mod conv;
#[doc(hidden)]
pub mod signature;
mod view_data;

#[doc(hidden)]
pub use view_data::TraitViewData;

// Re-export commonly used items
#[doc(hidden)]
pub use crate::registry::conversion_error_class;
pub use conv::{check_arity, from_sexp, missing_to_sexp, nil, to_sexp, try_from_sexp};

// Re-export for use in macro-generated View method wrappers (Approach 1, issue #345).
// The View method wrapper calls this immediately after the vtable call to re-panic
// with the reconstructed RCondition if the shim returned a tagged error SEXP.
pub use crate::condition::repanic_if_rust_error;

use crate::SEXP;
use crate::abi::mx_tag;
use std::os::raw::c_void;

/// Call a trait-ABI shim from a View method.
///
/// The implementing package's shim resumes an R exit that started in the
/// method (an R error or restart from R code it evaluated, a queued warning an
/// exiting handler catches as the shim signals it) with `R_ContinueUnwind`.
/// Inside a miniextendr boundary the shim runs under
/// [`call_unwinding`](crate::unwind_protect::call_unwinding), so that jump
/// stops here and unwinds the caller's Rust frames as an `RUnwind` before the
/// caller's boundary resumes it (#1507). Outside a boundary nothing could
/// resume it, so the shim is called directly.
///
/// # Safety
///
/// R's main thread. `shim` calls the vtable slot and nothing else: it must not
/// panic, and it holds nothing to drop across an R jump.
#[doc(hidden)]
#[inline]
pub unsafe fn call_shim<F: Fn() -> SEXP>(shim: F) -> SEXP {
    unsafe extern "C-unwind" fn run<F: Fn() -> SEXP>(data: *mut c_void) -> SEXP {
        unsafe { (*data.cast::<F>())() }
    }

    if !crate::unwind_protect::Boundary::active() {
        return shim();
    }
    unsafe { crate::unwind_protect::call_unwinding(run::<F>, (&raw const shim).cast_mut().cast()) }
}

// region: TraitView - Trait for macro-generated View structs

/// Trait for view types that can be created from SEXP via trait dispatch.
///
/// This trait is implemented by the macro-generated `<Trait>View` structs.
/// It provides a common interface for:
/// - Querying whether an object implements a trait
/// - Creating a view from an SEXP
///
/// # Generated by `#[miniextendr]` on traits
///
/// When you write:
/// ```ignore
/// #[miniextendr]
/// pub trait Counter {
///     fn value(&self) -> i32;
///     fn increment(&mut self);
/// }
/// ```
///
/// The generated view keeps its pointers in [`TraitViewData`]. Views made
/// from an R external pointer root that owner until they are dropped;
/// raw Rust-owned views instead require the caller to keep their data alive.
///
/// # Usage
///
/// ```ignore
/// // Try to get a Counter view from an R object
/// let view = CounterView::try_from_sexp(obj)?;
///
/// // Call methods through the view
/// view.increment();
/// let val = view.value();
/// ```
///
/// # Safety
///
/// The `from_raw_parts` method is unsafe because:
/// - `data` must be a valid pointer to the `RefCell` holding the concrete
///   object (the vtable's shims borrow it for each call)
/// - `vtable` must be a valid pointer to the trait's vtable
/// - The vtable must remain valid for the lifetime of the view
/// - The owner, when supplied, must keep `data` alive; otherwise the caller must
///   keep `data` alive for the lifetime of the view
pub trait TraitView: Sized {
    /// The type tag for this trait.
    ///
    /// This is a compile-time constant generated by `#[miniextendr]` on the trait.
    const TAG: mx_tag;

    /// Create a view from raw data and vtable pointers.
    ///
    /// # Safety
    ///
    /// - `data` must be a valid, non-null pointer to the `RefCell` holding the
    ///   concrete object
    /// - `vtable` must be a valid, non-null pointer to the trait's vtable
    /// - `vtable` must remain valid for the lifetime of the view
    /// - `owner`, when present, must be a live R object owning `data`; the
    ///   implementation must root it for the lifetime of the view
    /// - Without an owner, the caller must keep `data` alive for that lifetime
    /// - A call that conflicts with one still running on the same object raises
    ///   the `miniextendr_borrow_conflict` error (the shims borrow its `RefCell`)
    /// - Construction, use and drop must all run on R's main thread
    unsafe fn from_raw_parts(data: *mut c_void, vtable: *const c_void, owner: Option<SEXP>)
    -> Self;

    /// Try to create a view from an R SEXP.
    ///
    /// Queries the object for this trait's vtable using `mx_query`. If the
    /// object implements the trait, returns `Some(view)`. Otherwise returns `None`.
    ///
    /// # Safety
    ///
    /// - `sexp` must be a valid R external pointer (EXTPTRSXP)
    /// - The object must stay live through construction; the view then roots it
    /// - A call that conflicts with one still running on the same object raises
    ///   the `miniextendr_borrow_conflict` error (the shims borrow its `RefCell`)
    /// - Construction, use and drop must all run on R's main thread
    ///
    /// # Returns
    ///
    /// - `Some(Self)` if the object implements the trait
    /// - `None` if the object does not implement the trait
    ///
    /// # Example
    ///
    /// ```ignore
    /// let counter = unsafe { CounterView::try_from_sexp(obj) }
    ///     .expect("Object does not implement Counter");
    /// ```
    #[inline]
    unsafe fn try_from_sexp(sexp: SEXP) -> Option<Self> {
        // SAFETY: Caller guarantees sexp is valid and we're on main thread
        unsafe {
            // Get the vtable for this trait
            let vtable = ccall::mx_query(sexp, Self::TAG);
            if vtable.is_null() {
                return None;
            }

            // Get the erased pointer (points to the wrapper struct header)
            let raw_ptr = crate::sys::R_ExternalPtrAddr(sexp);
            if raw_ptr.is_null() {
                return None;
            }
            let erased_ptr = raw_ptr.cast::<crate::abi::mx_erased>();

            // The wrapper struct layout is:
            //   #[repr(C)]
            //   struct ErasedObject<T> {
            //       erased: mx_erased,  // offset 0
            //       data: RefCell<T>,   // offset = size_of::<mx_erased>() rounded up to its alignment
            //   }
            // When T has stricter alignment than mx_erased, padding exists between
            // erased and data. The correct offset is stored in the base vtable.
            // The view never looks behind it: the producer's shims borrow the cell.
            let base = (*erased_ptr).base;
            let data_offset = (*base).data_offset;
            let data = erased_ptr.cast::<u8>().add(data_offset).cast::<c_void>();

            Some(Self::from_raw_parts(data, vtable, Some(sexp)))
        }
    }

    /// Try to create a view, returning an error message on failure.
    ///
    /// Similar to `try_from_sexp` but returns an error string suitable for
    /// use as an R error message if the object does not implement the trait.
    ///
    /// # Safety
    ///
    /// Same as `try_from_sexp`.
    #[inline]
    unsafe fn try_from_sexp_or_error(sexp: SEXP, trait_name: &str) -> Result<Self, String> {
        // SAFETY: Delegated to try_from_sexp
        unsafe {
            Self::try_from_sexp(sexp)
                .ok_or_else(|| format!("Object does not implement {} trait", trait_name))
        }
    }
}
// endregion
