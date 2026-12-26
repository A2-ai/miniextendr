//! Return-visibility markers: [`Invisible<T>`] and [`Visible<T>`].
//!
//! An R function's result is either printed at the console when the call is
//! the top-level expression (visible) or not (invisible, as `invisible(x)`
//! returns it). `#[miniextendr]` wrappers decide this per function or method:
//!
//! - A bare function whose R value is `NULL` (no return type, `-> ()`,
//!   `Option<()>`, `Result<(), E>` on success) returns it invisibly, so a
//!   side-effect call does not print `NULL`.
//! - Every other return is visible, including a method that hands back its
//!   receiver for chaining (`&mut self -> ()`, `&mut self -> &mut Self`,
//!   `self -> Self`): `counter$increment()` prints the counter, exactly as an
//!   R function returning `self` would.
//!
//! Wrapping the return type changes that decision without touching the
//! value: `Invisible<T>` makes the wrapper return `invisible(...)`,
//! `Visible<T>` forces a visible return where the default is invisible (a
//! visible `NULL`, say). The attribute spelling, `#[miniextendr(invisible)]`
//! / `#[miniextendr(visible)]` on a function or `r6(invisible)` & co. on a
//! method, does the identical thing; use whichever reads better. A marker and
//! an attribute that disagree are a compile error.
//!
//! ```ignore
//! use miniextendr_api::{Invisible, miniextendr};
//!
//! #[derive(miniextendr_api::ExternalPtr)]
//! pub struct Counter { n: i32 }
//!
//! #[miniextendr(r6)]
//! impl Counter {
//!     pub fn new() -> Self { Counter { n: 0 } }
//!     /// Chainable and silent: `c$bump()` prints nothing, `c$bump()$bump()` works.
//!     pub fn bump(&mut self) -> Invisible<()> { self.n += 1; Invisible(()) }
//!     /// Chainable and visible (the default): `c$tick()` prints the counter.
//!     pub fn tick(&mut self) { self.n += 1; }
//!     /// A value returned invisibly, `withVisible(c$peek())$visible` is `FALSE`.
//!     pub fn peek(&self) -> Invisible<i32> { Invisible(self.n) }
//! }
//! ```
//!
//! The marker is transparent everywhere else: `Invisible<Option<i32>>` gives
//! `NA_integer_` for `None`, as `Option<i32>` does, `Invisible<Self>` still wraps the
//! returned handle in the class, `Invisible<Result<T, E>>` still raises on
//! `Err`. It may also sit inside: `Result<Invisible<T>, E>` and
//! `Option<Invisible<T>>` are the same functions to R as
//! `Invisible<Result<T, E>>` and `Invisible<Option<T>>`, so the `NA` or `NULL`
//! of a `None` is invisible too, and `?` works in the body of the `Result`
//! form.
//!
//! Both types implement [`IntoR`] by forwarding to `T`, so a value that
//! reaches a conversion without the macro having peeled the marker (a type
//! alias, a `use Invisible as Quiet` rename) still converts correctly; only
//! the visibility falls back to the default. Markers are return-position only:
//! `Invisible<T>` as a parameter type is a compile error, as is nesting one
//! marker inside another.

use crate::into_r::IntoR;
use crate::return_marker::return_marker;

return_marker!(
    /// Return-position marker: the R wrapper returns this value with
    /// `invisible()`. See the [module docs](self).
    Invisible
);

return_marker!(
    /// Return-position marker: the R wrapper returns this value visibly even where
    /// the default is invisible (a `NULL` from a unit-returning function). See the
    /// [module docs](self).
    Visible
);

macro_rules! forward_into_r {
    ($name:ident) => {
        /// Forwards to `T`: the marker only informs the generated R wrapper.
        impl<T: IntoR> IntoR for $name<T> {
            type Error = T::Error;

            #[inline]
            fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
                self.0.try_into_sexp()
            }

            #[inline]
            unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
                // SAFETY: same contract as the caller's.
                unsafe { self.0.try_into_sexp_unchecked() }
            }
        }
    };
}

forward_into_r!(Invisible);
forward_into_r!(Visible);

#[cfg(test)]
mod tests;
