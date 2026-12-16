//! Choose the conversion of one value in a `#[miniextendr]` signature.
//!
//! | Marker | Position | Scalar types |
//! |---|---|---|
//! | `Strict` | Input or return | `i64`, `u64`, `isize`, `usize` |
//! | `Lax` | Input | The same four integers plus `i8`, `i16`, `u16`, `i32`, `u32`, `f32`, `f64`, `bool` |
//!
//! Both accept `T`, `Vec<T>`, `Option<T>` and `Vec<Option<T>>`. `Lax` also
//! accepts `Nullable<T>`. A strict input accepts integers and whole-valued
//! doubles, a double object only when R's `is.numeric()` returns `TRUE`.
//! For an optional scalar, `NULL` and `NA` read as `None`. A strict
//! return must fit in an R integer without colliding with `NA_integer_`.
//!
//! `Lax<T>` accepts the additional R inputs of `#[miniextendr(coerce)]` on
//! one parameter. Use [`crate::coerce::Coerced`] to specify the source type.
//!
//! Put a marker on the whole parameter, or on the present value of
//! `Missing<Strict<T>>` or `Missing<Lax<T>>`. For checked vector elements,
//! use `Vec<Strict<T>>` or `Vec<Strict<Option<T>>>`. Each failing element
//! contributes its one-based position to the same diagnostic.
//!
//! Direct Rust code on R's main thread can use [`TryFrom`] in both
//! directions between [`crate::SEXP`] and `Strict<T>`,
//! `Strict<Option<T>>`, `Vec<Strict<T>>` or `Vec<Strict<Option<T>>>`.
//! Failures are [`crate::SexpError`] values. Direct calls have
//! no parameter name. A generated wrapper adds the R argument's name.
//!
//! ```
//! use miniextendr_api::prelude::*;
//!
//! fn checked(x: SEXP) -> Result<SEXP, miniextendr_api::SexpError> {
//!     SEXP::try_from(Vec::<Strict<i64>>::try_from(x)?)
//! }
//! ```
//!
//! The markers have no ordinary `TryFromSexp` or `IntoR` fallback. An
//! alias in a generated signature would hide the policy from validation.
//!
//! ```compile_fail,E0277
//! use miniextendr_api::prelude::*;
//! type Values = Vec<Strict<i64>>;
//!
//! #[miniextendr]
//! pub fn conflict(#[miniextendr(no_strict)] x: Values) { drop(x) }
//! ```
//!
//! ```compile_fail,E0277
//! use miniextendr_api::prelude::*;
//! type Values = Vec<Strict<i64>>;
//!
//! #[miniextendr]
//! pub fn hidden_return() -> Values { Vec::new() }
//! ```

macro_rules! conversion_marker {
    ($(#[$doc:meta])* $name:ident) => {
        $(#[$doc])*
        #[repr(transparent)]
        #[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
        pub struct $name<T>(pub T);

        impl<T> $name<T> {
            /// Wrap the given value.
            pub const fn new(value: T) -> Self {
                Self(value)
            }

            /// Take the wrapped value.
            pub fn into_inner(self) -> T {
                self.0
            }
        }

        impl<T> std::ops::Deref for $name<T> {
            type Target = T;

            fn deref(&self) -> &T {
                &self.0
            }
        }
    };
}

conversion_marker!(
    /// Use checked integer conversion for this argument or return value.
    Strict
);
conversion_marker!(
    /// Use the coercing conversion for this argument.
    Lax
);

impl<T> Strict<T> {
    /// Rebind a checked input vector to the generated signature.
    #[doc(hidden)]
    pub fn __mx_wrap_elements(values: Vec<T>) -> Vec<Self> {
        values.into_iter().map(Self).collect()
    }

    /// Hand a marked return vector to the same check as an outer marker.
    #[doc(hidden)]
    pub fn __mx_unwrap_elements(values: Vec<Self>) -> Vec<T> {
        values.into_iter().map(Self::into_inner).collect()
    }
}
