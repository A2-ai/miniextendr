//! Lifecycle stages as return types: [`Experimental<T>`], [`Superseded<T>`],
//! [`SoftDeprecated<T>`] and [`Defunct<T>`].
//!
//! R's lifecycle package describes how settled a function is. A marker around
//! the return type of a `#[miniextendr]` function or method names its stage,
//! exactly as the attribute does:
//!
//! | Return type | Attribute | A call from R |
//! |---|---|---|
//! | `Experimental<T>` | `lifecycle = "experimental"` | signals the stage, silently |
//! | `Superseded<T>` | `lifecycle = "superseded"` | signals the stage, silently |
//! | `SoftDeprecated<T>` | `lifecycle = "soft-deprecated"` | warns callers who use the function directly |
//! | `T`, with Rust's `#[deprecated]` | `lifecycle = "deprecated"` | warns |
//! | `Defunct<T>` | `lifecycle = "defunct"` | is an error, before Rust runs |
//!
//! The help page gets the stage's badge. The package needs lifecycle in the
//! `Imports` of its `DESCRIPTION`.
//!
//! ```ignore
//! use miniextendr_api::{Experimental, SoftDeprecated, miniextendr};
//!
//! /// Fit the model with the new solver.
//! #[miniextendr]
//! pub fn fit_fast(x: Vec<f64>) -> Experimental<f64> {
//!     Experimental(x.iter().sum())
//! }
//!
//! /// Fit the model.
//! #[miniextendr(lifecycle(when = "0.4.0", with = "fit_fast"))]
//! pub fn fit(x: Vec<f64>) -> Result<SoftDeprecated<f64>, String> {
//!     let first = x.first().ok_or("`x` is empty")?;
//!     Ok(SoftDeprecated(first + 1.0))
//! }
//! ```
//!
//! A type holds no text, so the version, the replacement and the other details
//! stay in `lifecycle(when = "...", with = "...", what = "...", details = "...",
//! id = "...")`, which then needs no `stage`. For a deprecation they can also
//! come from `#[deprecated(since = "...", note = "...")]`, which warns the
//! Rust callers too.
//!
//! The marker goes around the whole return type or around the value of a
//! `Result`, `Option` or `Nullable`, next to `Invisible<T>` / `Visible<T>` in
//! either order. On a trait method it is part of the declaration, so it holds
//! for every implementing type. A marker that disagrees with a `stage`, or an
//! `Experimental` / `Superseded` function with `#[deprecated]`, is a compile
//! error.
//!
//! # From Rust
//!
//! Each marker is a transparent wrapper: it derefs to the value, and
//! `into_inner()` or `.0` takes it out. The stage is for R only, so calling
//! the function from Rust has no effect beyond the wrapper.
//!
//! ```
//! use miniextendr_api::Experimental;
//!
//! fn fit_fast(x: &[f64]) -> Experimental<f64> {
//!     Experimental(x.iter().sum())
//! }
//!
//! let fitted = fit_fast(&[1.0, 2.0]);
//! assert_eq!(*fitted, 3.0);
//! assert_eq!(fitted.sqrt(), 3f64.sqrt());
//! assert_eq!(fitted.into_inner(), 3.0);
//! ```
//!
//! # A hidden marker does not compile
//!
//! The markers have no [`IntoR`](crate::IntoR) conversion of their own. Behind
//! a type alias the macro can't see them, and the function would lose its
//! stage without a word, so it doesn't compile:
//!
//! ```compile_fail,E0277
//! use miniextendr_api::prelude::*;
//! type Fit = Experimental<f64>;
//!
//! #[miniextendr]
//! pub fn fit() -> Fit { Experimental(1.0) }
//! ```

use crate::return_marker::return_marker;

return_marker!(
    /// The R function is experimental: it may change or go away. See the
    /// [module docs](self).
    Experimental
);

return_marker!(
    /// The R function has a better alternative and stays as it is. See the
    /// [module docs](self).
    Superseded
);

return_marker!(
    /// The R function is on its way to deprecation: only those who call it
    /// directly are warned. See the [module docs](self).
    SoftDeprecated
);

return_marker!(
    /// The R function no longer works: calling it is an error that names the
    /// replacement, and its Rust body never runs. See the [module docs](self).
    Defunct
);

#[cfg(test)]
mod tests;
