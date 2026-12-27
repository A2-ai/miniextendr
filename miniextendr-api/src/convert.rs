//! Choose the R representation of a Rust value.
//!
//! For a single export, put the policy on the function. Rust callers still
//! receive the declared type. For example, `prefer = "list"` selects
//! [`IntoList`] instead of the default `IntoR` conversion:
//!
//! ```no_run
//! use miniextendr_api::{IntoList, miniextendr};
//!
//! #[derive(IntoList)]
//! pub struct Point { pub x: f64, pub y: f64 }
//!
//! #[miniextendr(prefer = "list")]
//! pub fn origin() -> Point { Point { x: 0.0, y: 0.0 } }
//! ```
//!
//! To choose the default for a type, use `#[miniextendr(list)]` for list
//! arguments and results, or `#[derive(IntoList, PreferList)]` for output
//! alone. `#[derive(ExternalPtr)]` defaults to an external pointer, and
//! `#[derive(RNativeType, PreferRNativeType)]` to a native scalar.
//!
//! For an explicit value, use a tuple constructor or `From`. Each of
//! [`AsList`], [`AsExternalPtr`], [`AsRNative`], [`AsDataFrame`] and the
//! feature-gated `AsVctrs` implements `From<T>` for its supported types.
//! [`AsResult<T, E>`] returns an `Err` to R as a value instead of raising it.
//!
//! ```
//! use miniextendr_api::{AsList, IntoList};
//!
//! #[derive(IntoList)]
//! struct Point { x: f64, y: f64 }
//!
//! let point = Point { x: 1.0, y: 2.0 };
//! let as_list: AsList<Point> = point.into();
//! assert_eq!(as_list.0.x, 1.0);
//! ```
//!
//! For an iterator, collect directly into a rooted [`RVector`](crate::RVector).
//! The item type selects the R storage, including missing values and strings.
//!
//! ```no_run
//! use miniextendr_api::{RVector, miniextendr};
//!
//! #[miniextendr]
//! pub fn squares(n: i32) -> RVector<f64> {
//!     (0..n).map(|i| f64::from(i).powi(2)).collect()
//! }
//! ```
//!
//! A derived native newtype collects directly. Generic code that only knows
//! [`RNativeType`] can instead collect its physical slots, without requiring
//! a custom reader or a temporary `Vec`:
//!
//! ```no_run
//! use miniextendr_api::{RNativeType, RVector};
//!
//! fn slots<T: RNativeType>(values: impl IntoIterator<Item = T>) -> RVector<T::Storage> {
//!     values.into_iter().map(RNativeType::into_storage).collect()
//! }
//! ```

/// `IntoR` for `Option<marker>` of a reading marker: `Some` converts the
/// marker, `None` gives `NULL`, as for the other containers. The marker's
/// `Option` `TryFromSexp` reads `NULL` back as `None`.
macro_rules! impl_option_into_r_null {
    ($t:ty) => {
        impl $crate::into_r::IntoR for Option<$t> {
            type Error = <$t as $crate::into_r::IntoR>::Error;
            #[inline]
            fn try_into_sexp(self) -> Result<$crate::SEXP, Self::Error> {
                match self {
                    Some(v) => v.try_into_sexp(),
                    None => Ok($crate::SEXP::nil()),
                }
            }
            #[inline]
            unsafe fn try_into_sexp_unchecked(self) -> Result<$crate::SEXP, Self::Error> {
                match self {
                    Some(v) => unsafe { v.try_into_sexp_unchecked() },
                    None => Ok($crate::SEXP::nil()),
                }
            }
            #[inline]
            fn into_sexp(self) -> $crate::SEXP {
                match self {
                    Some(v) => v.into_sexp(),
                    None => $crate::SEXP::nil(),
                }
            }
            #[inline]
            unsafe fn into_sexp_unchecked(self) -> $crate::SEXP {
                match self {
                    Some(v) => unsafe { v.into_sexp_unchecked() },
                    None => $crate::SEXP::nil(),
                }
            }
        }
    };
}

mod as_character;
mod as_integer;
mod as_numeric;
pub(crate) use as_character::read_character;
pub use as_character::{AsCharacter, AsCharacterVec};
pub use as_integer::{AsInteger, AsIntegerVec};
pub use as_numeric::{AsDenseNumericVec, AsNumeric, AsNumericVec};

use crate::RNativeType;
use crate::externalptr::{ExternalPtr, TypedExternal};
use crate::into_r::IntoR;
use crate::list::IntoList;

/// Wrap a value and convert it to an R list via [`IntoList`] when returned from Rust.
///
/// Use this wrapper when you want to convert a single value to an R list without
/// making that the default behavior for the type.
///
/// # Example
///
/// ```ignore
/// #[derive(IntoList)]
/// struct Point { x: f64, y: f64 }
///
/// #[miniextendr]
/// fn make_point() -> AsList<Point> {
///     AsList(Point { x: 1.0, y: 2.0 })
/// }
/// // In R: make_point() returns list(x = 1.0, y = 2.0)
/// ```
#[derive(Debug, Clone, Copy)]
pub struct AsList<T: IntoList>(pub T);

impl<T: IntoList> From<T> for AsList<T> {
    fn from(value: T) -> Self {
        AsList(value)
    }
}

impl<T: IntoList> IntoR for AsList<T> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = T::OUTLIVES_CALL;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }

    #[inline]
    fn into_sexp(self) -> crate::SEXP {
        self.0.into_list().into_sexp()
    }
}

// The historical public `convert::IntoDataFrame` (`-> List`) is retired. Its row→List engine
// now lives in `crate::dataframe::ColumnSource` (an internal `#[doc(hidden)]` trait that the
// enum-flatten codegen and the new public `dataframe::IntoDataFrame` both delegate to). The
// public verb surface is `dataframe::{IntoDataFrame, FromDataFrame}` (returning
// `Result<DataFrame, DataFrameError>`), which mirrors `IntoR` / `TryFromSexp`.
pub use crate::dataframe::ColumnSource;

// region: Column gather/scatter helpers

/// Scatter a typed column SEXP from a dense inner data frame into a new
/// SEXP of length `n_rows`, placing `NA`/`NULL` at rows not in `present_idx`.
///
/// This is called by `DataFrameRow`-derived enum code to flatten struct-typed
/// variant fields into prefixed columns of the parent data frame.
///
/// The output type mirrors the input:
/// - REALSXP → REALSXP (NA_real_ fill)
/// - INTSXP  → INTSXP  (NA_integer_ fill)
/// - LGLSXP  → LGLSXP  (NA_logical fill)
/// - RAWSXP  → RAWSXP  (`0x00` fill — R raw has no NA)
/// - CPLXSXP → CPLXSXP (NA complex fill: both parts NA_real_)
/// - STRSXP  → STRSXP  (NA_character_ fill)
/// - VECSXP  → VECSXP  (R_NilValue fill)
/// - anything else → VECSXP (R_NilValue fill)
///
/// Contiguous primitive columns (real/integer/logical/raw/complex) scatter as a
/// flat slice write via `scatter_native`.
/// String and list columns stay element-by-element because
/// they are write-barriered arrays of `SEXP` pointers, not flat buffers.
///
/// When the output type mirrors the input, the column keeps every attribute
/// except names/dim/dimnames, as `DataFrame::select_rows` does on the way back:
/// a factor keeps its `levels` and `class` (absent rows are `NA`), a `Date` or
/// `POSIXct` column its `class` and `tzone`.
///
/// # Safety
///
/// Must be called on the R main thread. `src` must be a valid SEXP of length
/// `>= present_idx.len()`, kept reachable by the caller across this call.
/// `n_rows` must equal the total row count of the parent data frame and fit
/// in an R vector length. Every destination in `present_idx` must be below it.
#[doc(hidden)]
pub unsafe fn scatter_column(
    src: crate::SEXP,
    present_idx: &[usize],
    n_rows: usize,
) -> crate::SEXP {
    // SAFETY: caller guarantees R main thread; src is valid; n_rows is correct.
    #[allow(unused_unsafe)]
    unsafe {
        use crate::{RLogical, Rcomplex, SEXPTYPE, SexpExt as _};

        let out = match src.type_of() {
            SEXPTYPE::REALSXP => scatter_native::<f64>(src, present_idx, n_rows),
            SEXPTYPE::INTSXP => scatter_native::<i32>(src, present_idx, n_rows),
            SEXPTYPE::LGLSXP => scatter_native::<RLogical>(src, present_idx, n_rows),
            SEXPTYPE::RAWSXP => scatter_native::<u8>(src, present_idx, n_rows),
            SEXPTYPE::CPLXSXP => scatter_native::<Rcomplex>(src, present_idx, n_rows),
            SEXPTYPE::STRSXP => {
                // ALTREP element reads can allocate while the result is being filled.
                let out = crate::OwnedProtect::new(crate::SEXP::alloc_strsxp(n_rows as isize));
                for i in 0..(n_rows as isize) {
                    out.set_string_elt(i, crate::SEXP::na_string());
                }
                for (pi, &row_i) in present_idx.iter().enumerate() {
                    out.set_string_elt(row_i as isize, src.string_elt(pi as isize));
                }
                *out
            }
            _ => {
                // VECSXP starts filled with R_NilValue. An ALTREP list can
                // allocate a fresh value on every read, just like ALTSTRING.
                let out = crate::OwnedProtect::new(crate::SEXP::alloc_list(n_rows as isize));
                for (pi, &row_i) in present_idx.iter().enumerate() {
                    out.set_vector_elt(row_i as isize, src.vector_elt(pi as isize));
                }
                if src.type_of() != SEXPTYPE::VECSXP {
                    // The fallback list does not inherit the source attributes.
                    return *out;
                }
                *out
            }
        };
        // Copying the attributes allocates, so root `out` until it returns.
        let out = crate::OwnedProtect::new(out);
        out.copy_most_attrib(src);
        *out
    }
}

/// Scatter a dense typed column into a fresh SEXP of length `n_rows`, placing the
/// `j`-th source value at row `present_idx[j]` and the per-type NA sentinel
/// ([`RNativeType::R_NA`]) at every absent row.
///
/// Place dense values in a sparse column. Generic over the R element
/// type: `f64`/`i32`/`RLogical`/`u8`/`Rcomplex` each resolve to the correct
/// storage via their `RNativeType` impl, so the whole copy is a flat slice write
/// with no per-element FFI call. Raw (`u8`) has no R NA, so absent positions
/// become `0x00`.
///
/// # Safety
///
/// R main thread; `src` must be a `T::SEXP_TYPE` vector with at least
/// `present_idx.len()` elements, and every index in `present_idx` must be
/// `< n_rows`. The returned SEXP is unprotected (see [`scatter_column`]). No
/// allocation occurs between allocating `out` and filling it, so `out` cannot be
/// reaped mid-scatter.
#[inline]
unsafe fn scatter_native<T: RNativeType + Copy>(
    src: crate::SEXP,
    present_idx: &[usize],
    n_rows: usize,
) -> crate::SEXP {
    unsafe {
        use crate::SexpExt as _;
        let src_vals: &[T] = src.as_slice::<T>();
        let (out, slots) = crate::into_r::alloc_r_vector::<T>(n_rows);
        // NA-fill the whole output, then place present values. No allocation
        // between alloc and fill — `out` is GC-safe.
        for slot in slots.iter_mut() {
            slot.write(T::R_NA);
        }
        for (pi, &row_i) in present_idx.iter().enumerate() {
            slots[row_i].write(src_vals[pi]);
        }
        out
    }
}

// endregion

/// Wrap a value and convert it to an R external pointer when returned from Rust.
///
/// Use this wrapper when you want to return a Rust value as an opaque pointer
/// that R code can pass back to Rust functions later. It needs only
/// [`TypedExternal`], so it also applies to a type whose default `IntoR` is
/// something else (`#[externalptr(no_into_r)]`).
///
/// # Example
///
/// ```ignore
/// #[derive(ExternalPtr)]
/// struct Connection { handle: u64 }
///
/// #[miniextendr]
/// fn open_connection(path: &str) -> AsExternalPtr<Connection> {
///     AsExternalPtr(Connection { handle: 42 })
/// }
/// // In R: open_connection("foo") returns an external pointer
/// ```
#[derive(Debug, Clone, Copy)]
pub struct AsExternalPtr<T: TypedExternal>(pub T);

impl<T: TypedExternal> From<T> for AsExternalPtr<T> {
    fn from(value: T) -> Self {
        AsExternalPtr(value)
    }
}

impl<T: TypedExternal> IntoR for AsExternalPtr<T> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = true;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }

    #[inline]
    fn into_sexp(self) -> crate::SEXP {
        ExternalPtr::new(self.0).into_sexp()
    }
}

/// Wrap a scalar [`RNativeType`] and force native R vector conversion.
///
/// This creates a length-1 R vector containing the scalar value. Use this when
/// you want to ensure a value is converted to its native R representation (e.g.,
/// `i32` → integer vector, `f64` → numeric vector) rather than another path
/// like `IntoExternalPtr`.
///
/// # Example
///
/// ```ignore
/// #[repr(transparent)]
/// #[derive(Clone, Copy, RNativeType)]
/// struct Meters(f64);
///
/// #[miniextendr]
/// fn distance() -> AsRNative<Meters> {
///     AsRNative(Meters(42.5))
/// }
/// // In R: distance() returns 42.5 (numeric vector of length 1)
/// ```
///
/// # Performance
///
/// This wrapper directly allocates an R vector and writes the value,
/// avoiding intermediate Rust allocations.
#[derive(Debug, Clone, Copy)]
pub struct AsRNative<T: RNativeType>(pub T);

impl<T: RNativeType> From<T> for AsRNative<T> {
    fn from(value: T) -> Self {
        AsRNative(value)
    }
}

impl<T: RNativeType> IntoR for AsRNative<T> {
    type Error = std::convert::Infallible;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.into_sexp_unchecked() })
    }

    #[inline]
    fn into_sexp(self) -> crate::SEXP {
        // Directly allocate a length-1 R vector and write the scalar value.
        // This avoids the intermediate Rust Vec allocation.
        unsafe {
            let sexp = crate::sys::Rf_allocVector(T::SEXP_TYPE, 1);
            let ptr = T::dataptr_mut(sexp);
            std::ptr::write(ptr, self.0);
            sexp
        }
    }

    #[inline]
    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        unsafe {
            let sexp = crate::sys::Rf_allocVector_unchecked(T::SEXP_TYPE, 1);
            let ptr = T::dataptr_mut(sexp);
            std::ptr::write(ptr, self.0);
            sexp
        }
    }
}

/// Hand a whole [`Result`] to R as a value, instead of raising its `Err`.
///
/// `Ok(value)` is `value` itself, and `Err(e)` is `list(error = "<message>")`
/// with `e`'s `Display` text, so R code tests the result where it would
/// otherwise need `tryCatch()`. `Err(())` is `NULL`, as it is without the
/// wrapper. This is the return-type form of `#[miniextendr(unwrap_in_r)]`, and
/// both write the same R function.
///
/// # `?` in the body
///
/// The function returns an `AsResult`, not a `Result`, so `?` has nothing to
/// return an error to. Put the fallible work in a function that returns
/// `Result` and wrap its result:
///
/// ```
/// use miniextendr_api::AsResult;
/// use std::num::ParseIntError;
///
/// fn parse_sum(a: &str, b: &str) -> Result<i32, ParseIntError> {
///     Ok(a.parse::<i32>()? + b.parse::<i32>()?)
/// }
///
/// // With `#[miniextendr]` in front, R gets 3L from `safe_sum("1", "2")` and
/// // list(error = "invalid digit found in string") from `safe_sum("1", "x")`.
/// pub fn safe_sum(a: String, b: String) -> AsResult<i32, ParseIntError> {
///     AsResult(parse_sum(&a, &b))
/// }
///
/// assert_eq!(*safe_sum("1".into(), "2".into()), Ok(3));
/// assert!(safe_sum("1".into(), "x".into()).is_err());
/// ```
///
/// A function whose own body needs `?` can keep `Result` as its return type
/// and take the attribute instead.
///
/// # Position
///
/// `AsResult<T, E>` is the whole return type, or the whole type inside a
/// visibility or lifecycle marker (`Invisible<AsResult<T, E>>`). It can't be
/// combined with `serialize` or `serde_error(...)`, as the attribute can't.
#[must_use = "this holds a `Result`, whose `Err` should be handled"]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct AsResult<T, E>(pub Result<T, E>);

impl<T, E> AsResult<T, E> {
    /// The `Result` itself, for `?` and the other uses that need to own it.
    #[inline]
    pub fn into_inner(self) -> Result<T, E> {
        self.0
    }
}

impl<T, E> From<Result<T, E>> for AsResult<T, E> {
    #[inline]
    fn from(value: Result<T, E>) -> Self {
        AsResult(value)
    }
}

impl<T, E> std::ops::Deref for AsResult<T, E> {
    type Target = Result<T, E>;

    #[inline]
    fn deref(&self) -> &Result<T, E> {
        &self.0
    }
}

impl<T, E> crate::return_marker::ReturnMarker for AsResult<T, E> {
    type Value = Result<T, E>;

    #[inline]
    fn __mx_into_value(self) -> Result<T, E> {
        self.0
    }
}

/// The conversion of a `Result` as a value, for an `AsResult` the macro can't
/// see (behind a type alias).
impl<T, E> IntoR for AsResult<T, E>
where
    Result<T, E>: IntoR,
{
    type Error = <Result<T, E> as IntoR>::Error;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        self.0.try_into_sexp()
    }
}
// endregion

// region: DataFrame / Vctrs representation wrappers

/// Wrap a value and convert it to an R `data.frame` via [`IntoDataFrame`](crate::dataframe::IntoDataFrame) when returned.
///
/// The inner `T` is typically a `Vec<Row>` where `Row` derives
/// [`DataFrameRow`](crate::dataframe::DataFrameRow). To return a frame directly,
/// return the generated `{Row}DataFrame` companion or build a
/// [`DataFrame`](crate::dataframe::DataFrame) with `IntoDataFrame`.
///
/// A failed conversion ([`DataFrameError`](crate::dataframe::DataFrameError)) surfaces in R as
/// an error condition.
///
/// # Example
///
/// ```ignore
/// #[derive(DataFrameRow)]
/// struct Point { x: f64, y: f64 }
///
/// #[miniextendr]
/// fn grid() -> AsDataFrame<Vec<Point>> {
///     AsDataFrame(vec![Point { x: 0.0, y: 0.0 }, Point { x: 1.0, y: 1.0 }])
/// }
/// // In R: grid() returns a data.frame with columns x, y
/// ```
#[derive(Debug, Clone)]
pub struct AsDataFrame<T: crate::dataframe::IntoDataFrame>(pub T);

impl<T: crate::dataframe::IntoDataFrame> From<T> for AsDataFrame<T> {
    fn from(value: T) -> Self {
        AsDataFrame(value)
    }
}

impl<T: crate::dataframe::IntoDataFrame> IntoR for AsDataFrame<T> {
    type Error = crate::dataframe::DataFrameError;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.0.into_dataframe()?.into_sexp())
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
}

/// Wrap a value and convert it to a **vctrs** S3 vector via [`IntoVctrs`](crate::vctrs::IntoVctrs)
/// when returned.
///
/// Use this at a call site to return a `#[derive(Vctrs)]` type as its R vctrs object without the
/// manual `value.into_vctrs().map_err(...)` boilerplate. For a type that should *always* convert
/// this way, use `#[derive(Vctrs, PreferVctrs)]` instead.
///
/// A failed build ([`VctrsBuildError`](crate::vctrs::VctrsBuildError)) surfaces in R as an error
/// condition.
///
/// # Example
///
/// ```ignore
/// #[derive(Vctrs)]
/// #[vctrs(class = "percent", base = "double")]
/// struct Percent { #[vctrs(data)] values: Vec<f64> }
///
/// #[miniextendr]
/// fn percent(x: Vec<f64>) -> AsVctrs<Percent> {
///     AsVctrs(Percent { values: x })
/// }
/// ```
#[cfg(feature = "vctrs")]
#[derive(Debug, Clone)]
pub struct AsVctrs<T: crate::vctrs::IntoVctrs>(pub T);

#[cfg(feature = "vctrs")]
impl<T: crate::vctrs::IntoVctrs> From<T> for AsVctrs<T> {
    fn from(value: T) -> Self {
        AsVctrs(value)
    }
}

#[cfg(feature = "vctrs")]
impl<T: crate::vctrs::IntoVctrs> IntoR for AsVctrs<T> {
    type Error = crate::vctrs::VctrsBuildError;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        self.0.into_vctrs()
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        self.try_into_sexp()
    }
}
// endregion

// region: Display/FromStr trait adapters

/// Wrap a `T: Display` and convert it to an R character scalar.
///
/// Any type implementing `std::fmt::Display` can be returned to R as a string
/// without implementing miniextendr traits.
///
/// # Example
///
/// ```ignore
/// use std::net::IpAddr;
///
/// #[miniextendr]
/// fn format_ip(ip: &str) -> AsDisplay<IpAddr> {
///     AsDisplay(ip.parse().unwrap())
/// }
/// // R gets: "192.168.1.1"
/// ```
#[derive(Debug, Clone, Copy)]
pub struct AsDisplay<T>(pub T);

impl<T: std::fmt::Display> IntoR for AsDisplay<T> {
    type Error = std::convert::Infallible;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        Ok(self.0.to_string().into_sexp())
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        Ok(unsafe { self.0.to_string().into_sexp_unchecked() })
    }
}

/// Wrap a `Vec<T: Display>` and convert it to an R character vector.
///
/// # Example
///
/// ```ignore
/// #[miniextendr]
/// fn format_errors(errors: Vec<std::io::Error>) -> AsDisplayVec<std::io::Error> {
///     AsDisplayVec(errors)
/// }
/// ```
#[derive(Debug, Clone)]
pub struct AsDisplayVec<T>(pub Vec<T>);

impl<T: std::fmt::Display> IntoR for AsDisplayVec<T> {
    type Error = std::convert::Infallible;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        let strings: Vec<String> = self.0.into_iter().map(|x| x.to_string()).collect();
        Ok(strings.into_sexp())
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        let strings: Vec<String> = self.0.into_iter().map(|x| x.to_string()).collect();
        Ok(unsafe { strings.into_sexp_unchecked() })
    }
}

/// Wrap a parsed `T: FromStr` from an R character scalar.
///
/// Pass an R character scalar and it will be parsed into `T` via `str::parse()`.
/// `NA_character_` is refused with [`SexpError::Na`](crate::from_r::SexpError::Na)
/// rather than parsed as `""`. A parse failure quotes the value:
/// `"not-an-ip": invalid IP address syntax`.
///
/// For numbers read like R's `as.numeric()` (from character, factor labels, or
/// numbers, with `NA` as `None`), use [`AsNumeric`] instead.
///
/// # Example
///
/// ```ignore
/// use std::net::IpAddr;
///
/// #[miniextendr]
/// fn check_ip(addr: AsFromStr<IpAddr>) -> bool {
///     addr.0.is_loopback()
/// }
/// // R: check_ip("127.0.0.1") → TRUE
/// ```
#[derive(Debug, Clone)]
pub struct AsFromStr<T>(pub T);

impl<T: std::str::FromStr> crate::from_r::TryFromSexp for AsFromStr<T>
where
    T::Err: std::fmt::Display,
{
    type Error = crate::from_r::SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        let charsxp = crate::from_r::scalar_charsxp(sexp)?;
        if charsxp == crate::SEXP::na_string() {
            return Err(crate::from_r::SexpNaError {
                sexp_type: crate::SEXPTYPE::STRSXP,
            }
            .into());
        }
        // SAFETY: a non-NA CHARSXP from a live STRSXP argument.
        let s = unsafe { crate::from_r::try_charsxp_to_str(charsxp) }?;
        s.parse::<T>()
            .map(AsFromStr)
            .map_err(|e| crate::from_r::SexpError::InvalidValue(format!("{s:?}: {e}")))
    }
}

/// The value's `Display` text as a character scalar, which the marker parses
/// back. A trait's View passes an `AsFromStr` argument this way, so the value
/// crosses unchanged when `T::from_str(&t.to_string()) == t` (the std
/// numbers, `IpAddr`, `Uuid`, ...). This `IntoR` exists for the trait ABI; to
/// return text from a function, use [`AsDisplay`].
impl<T: std::fmt::Display> IntoR for AsFromStr<T> {
    type Error = <String as IntoR>::Error;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        self.0.to_string().try_into_sexp()
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        unsafe { self.0.to_string().try_into_sexp_unchecked() }
    }

    #[inline]
    fn into_sexp(self) -> crate::SEXP {
        self.0.to_string().into_sexp()
    }

    #[inline]
    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        unsafe { self.0.to_string().into_sexp_unchecked() }
    }
}

/// Wrap a `Vec<T: FromStr>` parsed from an R character vector.
///
/// Each element of the R character vector is parsed into `T`. Every failure is
/// collected into one error (the first 10 listed, then `"and N more"`), each
/// with its quoted value and 1-based position (`"n/a": invalid digit found in
/// string (element 2)`). An `NA_character_` element is refused
/// (`NA is not allowed (element 3)`), not parsed as `""`.
///
/// For numbers read like R's `as.numeric()`, with `NA` as `None`, use
/// [`AsNumericVec`] instead.
///
/// # Example
///
/// ```ignore
/// use std::net::IpAddr;
///
/// #[miniextendr]
/// fn parse_ips(addrs: AsFromStrVec<IpAddr>) -> Vec<bool> {
///     addrs.0.into_iter().map(|ip| ip.is_loopback()).collect()
/// }
/// // R: parse_ips(c("127.0.0.1", "8.8.8.8")) → c(TRUE, FALSE)
/// ```
#[derive(Debug, Clone)]
pub struct AsFromStrVec<T>(pub Vec<T>);

impl<T: std::str::FromStr> crate::from_r::TryFromSexp for AsFromStrVec<T>
where
    T::Err: std::fmt::Display,
{
    type Error = crate::from_r::SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: crate::SEXP) -> Result<Self, Self::Error> {
        // Keep transient ALTSTRING values rooted through user-defined parsing.
        let scope = unsafe { crate::ProtectScope::new() };
        let strings: Vec<Option<&str>> =
            crate::TryFromRoot::try_from_root(unsafe { scope.protect(sexp) })?;
        let mut result = Vec::with_capacity(strings.len());
        let mut errors = crate::from_r::BatchedErrors::default();
        for (i, s) in strings.into_iter().enumerate() {
            match s {
                None => errors.push(i, || "NA is not allowed".to_string()),
                Some(s) => match s.parse::<T>() {
                    Ok(v) => result.push(v),
                    Err(e) => errors.push(i, || format!("{s:?}: {e}")),
                },
            }
        }
        if errors.is_empty() {
            Ok(AsFromStrVec(result))
        } else {
            Err(errors.into_element_error())
        }
    }
}

/// Each value's `Display` text as a character vector, which the marker parses
/// back element by element (see [`AsFromStr`]'s `IntoR`).
impl<T: std::fmt::Display> IntoR for AsFromStrVec<T> {
    type Error = <Vec<String> as IntoR>::Error;

    #[inline]
    fn try_into_sexp(self) -> Result<crate::SEXP, Self::Error> {
        display_strings(self.0).try_into_sexp()
    }

    #[inline]
    unsafe fn try_into_sexp_unchecked(self) -> Result<crate::SEXP, Self::Error> {
        unsafe { display_strings(self.0).try_into_sexp_unchecked() }
    }

    #[inline]
    fn into_sexp(self) -> crate::SEXP {
        display_strings(self.0).into_sexp()
    }

    #[inline]
    unsafe fn into_sexp_unchecked(self) -> crate::SEXP {
        unsafe { display_strings(self.0).into_sexp_unchecked() }
    }
}

fn display_strings<T: std::fmt::Display>(values: Vec<T>) -> Vec<String> {
    values.into_iter().map(|v| v.to_string()).collect()
}
// endregion

#[cfg(test)]
mod tests;
