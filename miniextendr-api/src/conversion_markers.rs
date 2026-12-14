//! Choose the conversion of one value in a `#[miniextendr]` signature.
//!
//! | Marker | Position | Scalar types |
//! |---|---|---|
//! | `Strict` | Input or return | `i64`, `u64`, `isize`, `usize` |
//! | `Lax` | Input | The same four integers plus `i8`, `i16`, `u16`, `i32`, `u32`, `f32`, `f64`, `bool` |
//!
//! Both accept `T`, `Vec<T>`, `Option<T>` and `Vec<Option<T>>`. `Lax` also
//! accepts `Nullable<T>`. A strict input accepts integers and whole-valued
//! doubles. For an optional scalar, `NULL` and `NA` read as `None`. A strict
//! return must fit in an R integer without colliding with `NA_integer_`.
//!
//! `Lax<T>` accepts the additional R inputs of `#[miniextendr(coerce)]` on
//! one parameter. Use [`crate::coerce::Coerced`] to specify the source type.
//!
//! Put a marker on the whole parameter, or on the present value of
//! `Missing<Strict<T>>` or `Missing<Lax<T>>`. The macro reads the inner
//! value and wraps it for the call. These markers have no independent
//! `TryFromSexp` implementation.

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
