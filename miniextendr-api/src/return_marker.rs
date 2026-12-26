//! The types `#[miniextendr]` reads in a return type to shape the R function.
//!
//! | Marker | The R function | Attribute |
//! |---|---|---|
//! | [`Invisible<T>`](crate::Invisible), [`Visible<T>`](crate::Visible) | returns its value with or without printing it | `invisible`, `visible` |
//! | [`Experimental<T>`](crate::Experimental), [`Superseded<T>`](crate::Superseded), [`SoftDeprecated<T>`](crate::SoftDeprecated), [`Defunct<T>`](crate::Defunct) | documents and signals its lifecycle stage | `lifecycle = "..."` |
//! | [`AsResult<T, E>`](crate::convert::AsResult) | returns an `Err` as `list(error = ...)` | `unwrap_in_r` |
//!
//! A marker and its attribute generate the same R code. The macro takes the
//! marker off before it looks at the rest of the type, so everything else
//! about the return stays as it is without the marker.
//!
//! # Where a marker goes
//!
//! Around the whole return type, in any order, or around the value of a
//! `Result`, `Option` or `Nullable`:
//!
//! ```ignore
//! pub fn a() -> Invisible<Result<f64, String>> { .. }
//! pub fn b() -> Result<Invisible<f64>, String> { .. } // the same, and `?` works in the body
//! pub fn c() -> Invisible<Experimental<f64>> { .. }
//! ```
//!
//! `AsResult<T, E>` stands for the whole `Result`, so it goes around it only.
//! Wherever the marker sits, it describes the R function: a `None` or an `Err`
//! that R receives as a value is as invisible as a `Some`.
//!
//! # Names
//!
//! A macro sees the text of a type and not the type, so it recognises a marker
//! by the last part of its path. A type of your own with one of these names
//! and one type argument (`AsResult`: two) is taken for the marker, and fails
//! to compile with an error that says so ([`ReturnMarker`] is not implemented
//! for it). Rename it, or return it through a type alias:
//!
//! ```ignore
//! type Fit = my_crate::Experimental<f64>;
//!
//! #[miniextendr]
//! pub fn fit() -> Fit { .. }
//! ```
//!
//! An alias hides a marker of this crate the same way.

/// A type that `#[miniextendr]` takes off a return type, see the
/// [module docs](self).
///
/// The generated wrapper unwraps the returned value through this trait. It is
/// implemented for the markers of this crate only; there is nothing to
/// implement by hand.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has the name of a miniextendr return marker, but is another type",
    label = "`#[miniextendr]` takes this name for its own marker",
    note = "`#[miniextendr]` recognises `Invisible`, `Visible`, `Experimental`, `Superseded`, \
            `SoftDeprecated`, `Defunct` and `AsResult` in a return type by name",
    note = "to return a type of your own, name it through an alias \
            (`type Fit = Experimental<f64>;`, then `-> Fit`), or rename it"
)]
pub trait ReturnMarker {
    /// The type inside the marker.
    type Value;

    /// Take the value out of the marker.
    #[doc(hidden)]
    fn __mx_into_value(self) -> Self::Value;
}

/// A marker around one value: a transparent tuple struct that derefs to it.
macro_rules! return_marker {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
        pub struct $name<T>(pub T);

        impl<T> $name<T> {
            /// Wrap a value.
            #[inline]
            pub const fn new(value: T) -> Self {
                $name(value)
            }

            /// Unwrap the value.
            #[inline]
            pub fn into_inner(self) -> T {
                self.0
            }
        }

        impl<T> From<T> for $name<T> {
            #[inline]
            fn from(value: T) -> Self {
                $name(value)
            }
        }

        impl<T> ::std::ops::Deref for $name<T> {
            type Target = T;

            #[inline]
            fn deref(&self) -> &T {
                &self.0
            }
        }

        impl<T> ::std::ops::DerefMut for $name<T> {
            #[inline]
            fn deref_mut(&mut self) -> &mut T {
                &mut self.0
            }
        }

        impl<T> $crate::return_marker::ReturnMarker for $name<T> {
            type Value = T;

            #[inline]
            fn __mx_into_value(self) -> T {
                self.0
            }
        }
    };
}
pub(crate) use return_marker;
