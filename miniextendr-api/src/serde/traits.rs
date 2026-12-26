//! Adapter traits for direct R serialization/deserialization.
//!
//! These traits provide the bridge between Rust types and R objects,
//! similar to how `RSerialize`/`RDeserialize` work for JSON.

use super::de::RDeserializer;
use super::error::RSerdeError;
use super::exact::{from_r_exact, to_r_exact};
use super::ser::RSerializer;
use crate::SEXP;

/// Adapter trait for direct R serialization (Rust -> R SEXP).
///
/// This trait provides methods to serialize Rust types directly to R objects
/// without going through an intermediate format like JSON.
///
/// Native `IntoR` / `TryFromSexp` also support positional tuples with
/// 1–12 fields, `Option<tuple>`, `Vec<tuple>` and `Vec<Option<tuple>>`
/// without serde. Their representation is a list per tuple, with NULL
/// for a missing tuple; use this adapter when serde's data model is needed.
///
/// # Type Mappings
///
/// | Rust Type | R Type |
/// |-----------|--------|
/// | `bool` | `logical(1)` |
/// | `i32` | `integer(1)` |
/// | `f64` | `numeric(1)` |
/// | `String` | `character(1)` |
/// | `Option<T>::None` | `NULL` (the type's `NA` in a field under an `as_*` helper) |
/// | `Vec<primitive>` | atomic vector |
/// | `Vec<struct>` | list of lists |
/// | `HashMap<String, T>` | named list |
/// | `struct` | named list |
///
/// # Example
///
/// ```no_run
/// use miniextendr_api::{serde::RSerializeNative, SEXP};
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct Config { name: String, value: i32 }
///
/// fn encode(name: String, value: i32) -> Result<SEXP, String> {
///     Config { name, value }.to_r()
/// }
/// ```
pub trait RSerializeNative {
    /// Serialize this value to a native R object.
    ///
    /// # Returns
    ///
    /// - `Ok(SEXP)` - The serialized R object
    /// - `Err(String)` - Error message if serialization fails
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// let point = Point { x: 1.0, y: 2.0 };
    /// let sexp = point.to_r()?;
    /// // sexp is now list(x = 1.0, y = 2.0)
    /// ```
    fn to_r(&self) -> Result<SEXP, String>;
}

/// Blanket implementation for all `Serialize` types.
impl<T: serde::Serialize> RSerializeNative for T {
    fn to_r(&self) -> Result<SEXP, String> {
        RSerializer::to_sexp(self).map_err(|e| e.to_string())
    }
}

/// Adapter trait for direct R deserialization (R SEXP -> Rust).
///
/// This trait provides methods to deserialize R objects directly to Rust types
/// without going through an intermediate format like JSON.
///
/// # Type Mappings
///
/// | R Type | Rust Type |
/// |--------|-----------|
/// | `logical(1)` | `bool` |
/// | `integer(1)`, or a double without a fraction | any integer type up to 64 bits that holds the value |
/// | `numeric(1)` | `f64` |
/// | `character(1)` | `String` |
/// | NA values | `Option<T>::None` |
/// | atomic vectors | `Vec<primitive>` or `Box<[primitive]>` |
/// | lists | `Vec<T>` |
/// | named lists | struct or `HashMap<String, T>` |
/// | NULL | `()` or `Option<T>::None` |
///
/// # Example
///
/// ```no_run
/// use miniextendr_api::{serde::RDeserializeNative, SEXP};
/// use serde::Deserialize;
///
/// #[derive(Deserialize)]
/// struct Config { name: String, value: i32 }
///
/// fn read_value(list: SEXP) -> Result<i32, String> {
///     Ok(Config::from_r(list)?.value)
/// }
/// ```
pub trait RDeserializeNative: Sized {
    /// Deserialize from an R object.
    ///
    /// # Arguments
    ///
    /// * `sexp` - The R object to deserialize from
    ///
    /// # Returns
    ///
    /// - `Ok(Self)` - The deserialized Rust value
    /// - `Err(String)` - Error message if deserialization fails
    ///
    /// # Example
    ///
    /// ```rust,ignore
    /// // Given list(x = 1.0, y = 2.0) from R:
    /// let point = Point::from_r(sexp)?;
    /// assert_eq!(point.x, 1.0);
    /// assert_eq!(point.y, 2.0);
    /// ```
    fn from_r(sexp: SEXP) -> Result<Self, String>;
}

/// Blanket implementation for all `Deserialize` types.
impl<T: for<'de> serde::Deserialize<'de>> RDeserializeNative for T {
    fn from_r(sexp: SEXP) -> Result<Self, String> {
        RDeserializer::from_sexp_to(sexp).map_err(|e| e.to_string())
    }
}

/// Convenience function to serialize a value to R.
///
/// # Example
///
/// ```rust,ignore
/// use miniextendr_api::serde::to_r;
///
/// let point = Point { x: 1.0, y: 2.0 };
/// let sexp = to_r(&point)?;
/// ```
pub fn to_r<T: serde::Serialize>(value: &T) -> Result<SEXP, RSerdeError> {
    RSerializer::to_sexp(value)
}

/// Convenience function to deserialize from R.
///
/// # Example
///
/// ```rust,ignore
/// use miniextendr_api::serde::from_r;
///
/// let point: Point = from_r(sexp)?;
/// ```
pub fn from_r<T: for<'de> serde::Deserialize<'de>>(sexp: SEXP) -> Result<T, RSerdeError> {
    RDeserializer::from_sexp_to(sexp)
}

// region: AsDeserialize wrapper for TryFromSexp

/// Read a native R argument into an owned value using [`from_r`].
///
/// The input counterpart to [`AsSerialize`]. The generated wrapper converts the
/// argument before entering the function and reports an [`RSerdeError`] as an
/// argument error. Put `Option` inside the marker to read `NULL` or a scalar
/// `NA` as `None`. Use a typed [`ExternalPtr`](struct@crate::ExternalPtr) when
/// a resource must keep its identity across calls.
///
/// ```no_run
/// use miniextendr_api::{miniextendr, serde::AsDeserialize};
/// use serde::Deserialize;
/// # miniextendr_api::miniextendr_init!(serde_argument);
///
/// #[derive(Deserialize)]
/// struct Config { limit: Option<i32> }
///
/// #[miniextendr]
/// fn limit(config: AsDeserialize<Config>) -> i32 {
///     config.0.limit.unwrap_or(10)
/// }
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct AsDeserialize<T>(pub T);

impl<T: serde::de::DeserializeOwned> crate::TryFromSexp for AsDeserialize<T> {
    type Error = RSerdeError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        from_r(sexp).map(Self)
    }
}
// endregion

// region: AsSerialize wrapper for IntoR

use crate::into_r::IntoR;

/// Wrapper that converts any `Serialize` type to native R data via serde.
///
/// This is the serde analog to `AsList<T: IntoList>`. Use it when you want to
/// return a `Serialize` type from a `#[miniextendr]` function and have it
/// automatically converted to an R list.
///
/// `#[miniextendr(serialize)]` is the attribute spelling: return plain `T`
/// from the Rust body and let the boundary wrap it. An outer `Invisible<T>`
/// composes as `Invisible<AsSerialize<T>>`. Both spellings serialize a complete
/// `Result` or `Option` as data; use `Result<AsSerialize<T>, E>` to keep errors
/// at the ordinary boundary instead. Requires the `serde` feature.
///
/// # Example
///
/// ```rust,ignore
/// use miniextendr_api::serde::AsSerialize;
/// use serde::Serialize;
///
/// #[derive(Serialize)]
/// struct Point { x: f64, y: f64 }
///
/// #[miniextendr]
/// fn make_point(x: f64, y: f64) -> AsSerialize<Point> {
///     AsSerialize(Point { x, y })
/// }
/// // Returns list(x = 1.0, y = 2.0) in R
///
/// #[derive(Serialize)]
/// struct Result { success: bool, message: String }
///
/// #[miniextendr]
/// fn process() -> AsSerialize<Vec<Result>> {
///     AsSerialize(vec![
///         Result { success: true, message: "ok".into() },
///         Result { success: false, message: "error".into() },
///     ])
/// }
/// // Returns list of lists in R
/// ```
///
/// # Extracting the inner value
///
/// ```rust,ignore
/// let wrapped = AsSerialize(my_value);
/// let inner = wrapped.into_inner();  // Get T back
/// let inner_ref = wrapped.as_ref();  // Get &T
/// ```
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct AsSerialize<T: serde::Serialize>(pub T);

impl<T: serde::Serialize> AsSerialize<T> {
    /// Create a new `AsSerialize` wrapper.
    #[inline]
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Extract the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T: serde::Serialize> AsRef<T> for AsSerialize<T> {
    #[inline]
    fn as_ref(&self) -> &T {
        &self.0
    }
}

impl<T: serde::Serialize> AsMut<T> for AsSerialize<T> {
    #[inline]
    fn as_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T: serde::Serialize> From<T> for AsSerialize<T> {
    #[inline]
    fn from(value: T) -> Self {
        Self(value)
    }
}

/// A value serde refuses to serialize (a map whose keys are not strings, a
/// `Serialize` impl's own `Error::custom`) is an `Err`: returned from a
/// `#[miniextendr]` function, R gets an error of class
/// [`SERDE_ERROR_CLASS`](super::SERDE_ERROR_CLASS) with serde's message.
impl<T: serde::Serialize> IntoR for AsSerialize<T> {
    type Error = RSerdeError;
    // No `OUTLIVES_CALL`: `T` can hold a `&'static str` borrowed from an argument.

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        to_r(&self.0)
    }
}
// endregion

// region: Exact wrapper for IntoR and TryFromSexp

/// A serde value that goes to R and comes back unchanged.
///
/// [`AsSerialize`] and [`AsDeserialize`] use a mapping made for reading in R,
/// which refuses 128-bit integers and maps whose keys are not strings. `Exact`
/// uses the encoding an [`ExternalPtr`](struct@crate::ExternalPtr) to a serde
/// type is saved with. The same marker is the return type (`T: Serialize`) and
/// the argument type (`T: DeserializeOwned`):
///
/// ```no_run
/// use miniextendr_api::{miniextendr, serde::Exact};
/// use std::collections::BTreeMap;
/// # miniextendr_api::miniextendr_init!(serde_exact);
///
/// type Counts = BTreeMap<(u8, u8), u128>;
///
/// #[miniextendr]
/// fn counts() -> Exact<Counts> {
///     Exact(BTreeMap::from([((3, 5), u128::MAX)]))
/// }
///
/// #[miniextendr]
/// fn total(counts: Exact<Counts>) -> Exact<u128> {
///     Exact(counts.0.values().sum())
/// }
/// ```
///
/// # The R value
///
/// It is an R list or vector. Where R's own types would be ambiguous, the
/// attribute `serde` (one string) names the kind of value:
///
/// | Rust value | R value |
/// |---|---|
/// | an integer that fits `i32` | `integer(1)` |
/// | any other integer | its decimal digits as `character(1)`, `serde = "int"` |
/// | a sequence of integers, at least one outside `i32` | `character`, `serde = "ints"` |
/// | any other sequence of scalars of one kind, of any length but zero | that atomic vector, `serde = "seq"` |
/// | a map whose keys are not all strings | `list(keys = , values = )`, `serde = "map"` |
/// | a struct, or a map whose keys are all strings | named list |
///
/// **R code must keep these attributes** for the value to come back.
/// Assignment, `saveRDS()` and storing the value in a list keep them; `[`,
/// `c()` and `as.vector()` drop them. The reader takes only this
/// encoding: a plain `c(1, 2)` is refused for a `Vec<f64>`. Use
/// [`AsDeserialize`] for an argument R code writes by hand.
///
/// # Not `Strict`
///
/// [`Strict<T>`](struct@crate::Strict) keeps ordinary R numbers and checks them: an
/// argument must be a whole number that fits `T`, and a returned value must
/// fit an R integer. `Exact<T>` carries any serde value in its own encoding,
/// for a value R only stores and hands back. Returning 3000000000 as a
/// `Strict<i64>` is an error; as an `Exact<i64>` it is the string
/// `"3000000000"` with `serde = "int"`, which reads back as the same number.
///
/// # Limits
///
/// serde buffers the value of an untagged or internally tagged enum and of a
/// `#[serde(flatten)]` struct, and its buffer reads no 128-bit integer. An
/// `i128` or `u128` inside one of those is written, but reading it back is an
/// error.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Exact<T>(pub T);

impl<T> Exact<T> {
    /// Create a new `Exact` wrapper.
    #[inline]
    pub fn new(value: T) -> Self {
        Self(value)
    }

    /// Extract the inner value.
    #[inline]
    pub fn into_inner(self) -> T {
        self.0
    }
}

impl<T> AsRef<T> for Exact<T> {
    #[inline]
    fn as_ref(&self) -> &T {
        &self.0
    }
}

impl<T> AsMut<T> for Exact<T> {
    #[inline]
    fn as_mut(&mut self) -> &mut T {
        &mut self.0
    }
}

impl<T> From<T> for Exact<T> {
    #[inline]
    fn from(value: T) -> Self {
        Self(value)
    }
}

/// A value its own `Serialize` impl refuses is an `Err`, raised in R as for
/// [`AsSerialize`].
impl<T: serde::Serialize> IntoR for Exact<T> {
    type Error = RSerdeError;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        to_r_exact(&self.0)
    }
}

/// An R value that is not the encoding of a `T` is an [`RSerdeError`],
/// reported as an argument error.
impl<T: serde::de::DeserializeOwned> crate::TryFromSexp for Exact<T> {
    type Error = RSerdeError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        from_r_exact(sexp).map(Self)
    }
}
// endregion
