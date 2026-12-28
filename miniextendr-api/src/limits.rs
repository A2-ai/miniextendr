//! Limits on number arguments: `range` and `finite`.
//!
//! A `#[miniextendr]` parameter that is a number, or holds numbers, can say
//! which values it takes. The generated wrapper checks the converted value and
//! refuses the argument before the body runs:
//!
//! ```ignore
//! use miniextendr_api::miniextendr;
//!
//! #[miniextendr]
//! pub fn run(
//!     #[miniextendr(range = 1..=24)] workers: u32,
//!     #[miniextendr(range = 0.0..=1.0)] level: f64,
//!     #[miniextendr(finite)] lower: Option<f64>,
//! ) -> f64 { .. }
//! // run(25, 0.5, NULL)    'workers' must be a single non-negative number, from 1 to 24: got 25
//! ```
//!
//! On a method, name the parameters: `#[miniextendr(range(workers = 1..=24),
//! finite(lower))]`.
//!
//! # What is checked
//!
//! - `range` takes any [`RangeBounds`] expression of the parameter's number
//!   type: `1..=24`, `0.0..1.0`, `0.0..`, `1..=MAX_WORKERS`, or a pair of
//!   [`Bound`]s to leave out the lower limit: `(Excluded(0.0), Excluded(1.0))`.
//!   A whole number needs no option of its own: an integer type refuses a
//!   fraction.
//! - `finite` refuses `Inf`, `-Inf` and `NaN`.
//! - `range(1..=24, message = "...")` and `finite(message = "...")` fail with
//!   your message.
//! - `NA` and `NaN` are outside every range. `None` (a `NULL`, or an `NA` that
//!   the type reads as `None`) and an omitted `Missing` are not checked.
//! - A vector is checked whole: the error lists every element outside.
//!
//! # In the type
//!
//! [`InRange<T, MIN, MAX>`](InRange) and [`Finite<T>`](Finite) are the same
//! checks written in the parameter's type. The body receives a value that says
//! what was checked. The limits of `InRange` are whole numbers, also for a
//! double: `InRange<f64, 0, 1>`. A type holds no message, no fraction and no
//! limit to leave out; write the attribute for those.

use std::ops::{Bound, Deref, RangeBounds, RangeInclusive};

use crate::IsNA;
use crate::convert::{AsDenseNumericVec, AsInteger, AsIntegerVec, AsNumeric, AsNumericVec};
use crate::from_r::{BatchedErrors, SexpError};
use crate::{Checked, Lax, Missing, NonNa, Nullable, Strict, Unchecked};

/// A number that a limit can compare.
pub trait Number: Copy + PartialOrd {
    /// Whether this is R's `NA`.
    #[doc(hidden)]
    fn __mx_is_na(self) -> bool {
        false
    }
    /// Whether this is neither infinite nor `NaN`.
    #[doc(hidden)]
    fn __mx_is_finite(self) -> bool {
        true
    }
    /// The number as R prints it.
    #[doc(hidden)]
    fn __mx_text(self) -> String;
    /// A limit of [`InRange`].
    #[doc(hidden)]
    fn __mx_limit(limit: i64) -> Self;
}

/// The nearest value of the type: a limit that the type cannot hold allows
/// everything on its side.
macro_rules! integer {
    ($($ty:ty),+) => {$(
        impl Number for $ty {
            fn __mx_text(self) -> String {
                self.to_string()
            }
            fn __mx_limit(limit: i64) -> Self {
                <$ty>::try_from(limit)
                    .unwrap_or(if limit < 0 { <$ty>::MIN } else { <$ty>::MAX })
            }
        }
    )+};
}
integer!(i8, i16, i64, i128, isize, u8, u16, u32, u64, u128, usize);

impl Number for i32 {
    fn __mx_is_na(self) -> bool {
        self.is_na()
    }
    fn __mx_text(self) -> String {
        self.to_string()
    }
    fn __mx_limit(limit: i64) -> Self {
        i32::try_from(limit).unwrap_or(if limit < 0 { i32::MIN } else { i32::MAX })
    }
}

impl Number for f64 {
    fn __mx_is_na(self) -> bool {
        self.is_na()
    }
    fn __mx_is_finite(self) -> bool {
        self.is_finite()
    }
    fn __mx_text(self) -> String {
        double_text(self)
    }
    fn __mx_limit(limit: i64) -> Self {
        limit as f64
    }
}

impl Number for f32 {
    fn __mx_is_finite(self) -> bool {
        self.is_finite()
    }
    fn __mx_text(self) -> String {
        double_text(f64::from(self))
    }
    fn __mx_limit(limit: i64) -> Self {
        limit as f32
    }
}

fn double_text(x: f64) -> String {
    match x {
        _ if x.is_nan() => "NaN".into(),
        _ if x.is_infinite() => if x > 0.0 { "Inf" } else { "-Inf" }.into(),
        // Long numbers read better as R writes them, `1e+20`.
        _ if x != 0.0 && !(1e-5..1e15).contains(&x.abs()) => {
            let text = format!("{x:e}");
            match text.split_once('e') {
                Some((digits, power)) if !power.starts_with('-') => format!("{digits}e+{power}"),
                _ => text,
            }
        }
        _ => x.to_string(),
    }
}

/// A value holding numbers that a limit can check: a number, or an optional,
/// omittable or vector form of one.
///
/// Implement it for a type of your own to use it with `range` and `finite`.
#[diagnostic::on_unimplemented(
    message = "`range` and `finite` check numbers, and `{Self}` holds none that they can read",
    note = "they apply to integers and floats, to `Option`, `Nullable`, `Missing`, `Vec` and slices \
            of them, and to `AsNumeric` / `AsInteger` and their vectors",
    note = "an `RVector` is not checked: reading every element would undo that it is lazy"
)]
pub trait Numbers {
    /// The type of the numbers, which is also the type of the limits.
    type Number: Number;
    /// Whether an error gives the position of a number.
    const VECTOR: bool = false;

    /// Call `see` with each number and its position, from 0. A missing value
    /// that the type reads as `None` has none.
    fn each_number(&self, see: &mut impl FnMut(usize, Self::Number));
}

macro_rules! one_number {
    ($($ty:ty),+) => {$(
        impl Numbers for $ty {
            type Number = $ty;
            #[inline]
            fn each_number(&self, see: &mut impl FnMut(usize, $ty)) {
                see(0, *self);
            }
        }
    )+};
}
one_number!(
    i8, i16, i32, i64, i128, isize, u8, u16, u32, u64, u128, usize, f32, f64
);

/// The numbers of the value inside, if there is one.
macro_rules! forwarded {
    ($([$($generics:tt)*] $ty:ty, $number:ty, $vector:expr, $this:ident => $inner:expr;)+) => {$(
        impl<$($generics)*> Numbers for $ty {
            type Number = $number;
            const VECTOR: bool = $vector;
            #[inline]
            fn each_number(&self, see: &mut impl FnMut(usize, $number)) {
                let $this = self;
                if let Some(value) = $inner {
                    value.each_number(see);
                }
            }
        }
    )+};
}
forwarded! {
    [T: Numbers] Option<T>, T::Number, T::VECTOR, this => this.as_ref();
    [T: Numbers] Nullable<T>, T::Number, T::VECTOR, this => this.0.as_ref();
    [T: Numbers] Missing<T>, T::Number, T::VECTOR, this => match this {
        Missing::Present(value) => Some(value),
        Missing::Absent => None,
    };
    [T: Numbers + ?Sized] &T, T::Number, T::VECTOR, this => Some(&**this);
    [T: Numbers + ?Sized] &mut T, T::Number, T::VECTOR, this => Some(&**this);
    [T: Numbers] Vec<T>, T::Number, true, this => Some(this.as_slice());
    [T: Numbers] Box<[T]>, T::Number, true, this => Some(this.as_ref());
    [T: Numbers, const N: usize] [T; N], T::Number, true, this => Some(this.as_slice());
    [T: Numbers] NonNa<T>, T::Number, T::VECTOR, this => Some(&**this);
    [T: Numbers] Checked<T>, T::Number, T::VECTOR, this => Some(&this.0);
    [T: Numbers] Unchecked<T>, T::Number, T::VECTOR, this => Some(&this.0);
    [T: Numbers] Strict<T>, T::Number, T::VECTOR, this => Some(&this.0);
    [T: Numbers] Lax<T>, T::Number, T::VECTOR, this => Some(&this.0);
    [] AsNumeric, f64, false, this => Some(&this.0);
    [] AsInteger, i32, false, this => Some(&this.0);
    [] AsNumericVec, f64, true, this => Some(&this.0);
    [] AsIntegerVec, i32, true, this => Some(&this.0);
    [] AsDenseNumericVec, f64, true, this => Some(&this.0);
}

impl<T: Numbers> Numbers for [T] {
    type Number = T::Number;
    const VECTOR: bool = true;
    fn each_number(&self, see: &mut impl FnMut(usize, T::Number)) {
        for (i, value) in self.iter().enumerate() {
            value.each_number(&mut |_, number| see(i, number));
        }
    }
}

/// The error for the numbers of `value` outside `range`, and with `finite`
/// for those that are not. Called by generated code; not public API.
#[doc(hidden)]
#[inline]
pub fn __mx_outside<V: Numbers + ?Sized>(
    value: &V,
    range: &impl RangeBounds<V::Number>,
    finite: bool,
) -> Option<SexpError> {
    let mut errors = BatchedErrors::default();
    let mut single = None;
    value.each_number(&mut |i, number| {
        // A range without ends contains `NaN` and `NA` too.
        if number.__mx_is_na() || !range.contains(&number) || (finite && !number.__mx_is_finite()) {
            let reason = || {
                if number.__mx_is_na() {
                    "NA is not allowed".into()
                } else {
                    format!("got {}", number.__mx_text())
                }
            };
            if V::VECTOR {
                errors.push(i, reason);
            } else {
                single = Some(SexpError::InvalidValue(reason()));
            }
        }
    });
    if errors.is_empty() {
        single
    } else {
        Some(errors.into_element_error())
    }
}

/// What an argument with these limits must be: `expected` and the limits.
/// Called by generated code; not public API.
#[doc(hidden)]
#[cold]
pub fn __mx_expected<V: Numbers + ?Sized>(
    _: &V,
    expected: &str,
    range: &impl RangeBounds<V::Number>,
    finite: bool,
) -> String {
    let limits = limits_text(range);
    let finite = if finite { "finite" } else { "" };
    let and = if limits.is_empty() || finite.is_empty() {
        ""
    } else {
        " and "
    };
    let comma = if expected.is_empty() { "" } else { ", " };
    format!("{expected}{comma}{limits}{and}{finite}")
}

fn limits_text<N: Number>(range: &impl RangeBounds<N>) -> String {
    use Bound::{Excluded, Included, Unbounded};
    let text = |n: &N| n.__mx_text();
    match (range.start_bound(), range.end_bound()) {
        (Included(a), Included(b)) => format!("from {} to {}", text(a), text(b)),
        (Included(a), Excluded(b)) => format!("at least {} and below {}", text(a), text(b)),
        (Excluded(a), Included(b)) => format!("above {} and at most {}", text(a), text(b)),
        (Excluded(a), Excluded(b)) => format!("above {} and below {}", text(a), text(b)),
        (Included(a), Unbounded) => format!("at least {}", text(a)),
        (Excluded(a), Unbounded) => format!("above {}", text(a)),
        (Unbounded, Included(b)) => format!("at most {}", text(b)),
        (Unbounded, Excluded(b)) => format!("below {}", text(b)),
        (Unbounded, Unbounded) => String::new(),
    }
}

// region: the type forms

/// A number, or a vector of them, from `MIN` to `MAX`, both included: a
/// `#[miniextendr]` parameter with `range = MIN..=MAX` written in its type.
///
/// ```ignore
/// #[miniextendr]
/// pub fn run(workers: InRange<u32, 1, 24>, level: InRange<f64, 0, 1>) { .. }
/// ```
///
/// Read the value with `*` or [`into_inner`](Self::into_inner). For other
/// limits, write `#[miniextendr(range = 0.5..0.9)]` on the parameter.
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct InRange<T, const MIN: i64, const MAX: i64>(T);

/// A number, or a vector of them, that is neither infinite nor `NaN`: a
/// `#[miniextendr]` parameter with `finite` written in its type.
///
/// Read the value with `*` or [`into_inner`](Self::into_inner).
#[repr(transparent)]
#[derive(Debug, Clone, Copy, PartialEq, PartialOrd)]
pub struct Finite<T>(T);

macro_rules! limited {
    ($name:ident [$(const $c:ident),*], $value:ident => $range:expr, $finite:expr) => {
        impl<T: Numbers $(, const $c: i64)*> $name<T $(, $c)*> {
            /// `value`, or `None` when a number in it is outside the limits.
            pub fn new(value: T) -> Option<Self> {
                let limited = Self(value);
                limited.__mx_outside().is_none().then_some(limited)
            }

            /// Called by generated code; not public API.
            #[doc(hidden)]
            #[inline]
            pub fn __mx_outside(&self) -> Option<SexpError> {
                let $value = &self.0;
                __mx_outside($value, &$range, $finite)
            }

            /// Called by generated code; not public API.
            #[doc(hidden)]
            pub fn __mx_expected(&self, expected: &str) -> String {
                let $value = &self.0;
                __mx_expected($value, expected, &$range, $finite)
            }
        }

        impl<T $(, const $c: i64)*> $name<T $(, $c)*> {
            /// Wrap a value before generated code checks it; not public API.
            #[doc(hidden)]
            #[inline]
            pub fn __mx_unchecked(value: T) -> Self {
                Self(value)
            }

            /// The value.
            #[inline]
            pub fn into_inner(self) -> T {
                self.0
            }
        }

        impl<T $(, const $c: i64)*> Deref for $name<T $(, $c)*> {
            type Target = T;

            #[inline]
            fn deref(&self) -> &T {
                &self.0
            }
        }
    };
}
limited!(InRange [const MIN, const MAX], value => between(value, MIN, MAX), false);
limited!(Finite [], value => .., true);

/// The limits of an [`InRange`] in the number type of `V`.
fn between<V: Numbers>(_: &V, min: i64, max: i64) -> RangeInclusive<V::Number> {
    V::Number::__mx_limit(min)..=V::Number::__mx_limit(max)
}

// endregion

#[cfg(test)]
mod tests;
