//! The parent of an R6 or S7 class, named by its Rust type.
//!
//! ```ignore
//! use miniextendr_api::{ExternalPtr, RSubclass, miniextendr};
//!
//! #[derive(ExternalPtr)]
//! pub struct Shape { name: String }
//!
//! #[miniextendr(s7(abstract))]
//! impl Shape {
//!     pub fn new(name: String) -> Self { Shape { name } }
//! }
//!
//! #[derive(ExternalPtr)]
//! pub struct Circle { radius: f64 }
//!
//! #[miniextendr(s7)]
//! impl Circle {
//!     pub fn new(radius: f64) -> Self { Circle { radius } }
//! }
//!
//! impl RSubclass for Circle {
//!     type Parent = Shape;
//! }
//! ```
//!
//! This writes the same R code as `#[miniextendr(s7(parent = "Shape"))]`:
//! `Circle <- S7::new_class("Circle", parent = Shape, ...)`. For an R6 class
//! it is `r6(inherit = "Shape")`. See [`RSubclass`] for what each form covers.

use crate::externalptr::TypedExternal;

/// States that the R class of this type is a subclass of
/// [`Parent`](Self::Parent)'s R class, for R6 and S7 classes.
///
/// The impl is plain Rust, without an attribute. Every `#[miniextendr(r6)]`
/// or `#[miniextendr(s7)]` impl block of the type reads it, in whatever module
/// either is, so a type split over several blocks states its parent once. The
/// compiler checks that the parent exists, and the R name comes from the
/// parent's own impl block, a `class = "..."` rename included.
///
/// # The attribute form
///
/// `#[miniextendr(r6(inherit = "Shape"))]` and
/// `#[miniextendr(s7(parent = "Shape"))]` say the same with the type's name in
/// a string, on every impl block of the type. Only the string can name a class
/// that is no Rust type of this package: one of another package
/// (`"shapes::Base"`), or one written by hand in R. It is also the form for a
/// parent less visible than the child, since Rust refuses a private type as
/// [`Parent`](Self::Parent) of a public one.
///
/// A type can have both forms if they name one class. If they differ, the
/// package doesn't install, and the error names the impl block with the
/// attribute.
///
/// `s7(parent_args = "...")`, the R arguments for a parent's constructor, goes
/// with either form.
///
/// # What is refused
///
/// - The parent has no `#[miniextendr]` impl block, or its class is of another
///   class system than this type's: an error when the package is installed.
///   One impl block can't see another type's, so the compiler can't tell.
/// - This type's impl block is `env`, `s3`, `s4` or `vctrs`, which have no
///   parent class: a compile error.
///
/// For a type without a `#[miniextendr]` impl block, this trait does nothing in
/// R: there is no class to give a parent.
pub trait RSubclass: TypedExternal {
    /// The Rust type whose R class this type's class extends.
    type Parent: TypedExternal;
}

/// What an impl block's expansion reads the parent of `T` from. The inherent
/// constant exists where `T: RSubclass`; elsewhere the path finds
/// [`NoParent`]'s.
#[doc(hidden)]
pub struct ParentOf<T>(std::marker::PhantomData<T>);

impl<T: RSubclass> ParentOf<T> {
    /// The `core::any::type_name` of the parent, which finds its impl blocks
    /// in the registry.
    pub const __MX_PARENT: Option<fn() -> &'static str> = Some(std::any::type_name::<T::Parent>);
}

/// [`ParentOf`] for a type without a parent.
#[doc(hidden)]
pub trait NoParent {
    /// No parent.
    const __MX_PARENT: Option<fn() -> &'static str> = None;
}

impl<T> NoParent for ParentOf<T> {}
