//! Traits for R's `as.<class>()` coercion functions.
//!
//! A type with an R class (`#[miniextendr]` on its `impl` block) gets an
//! `as.<class>()` method in one of two forms, which write the same R method:
//!
//! ```ignore
//! use miniextendr_api::prelude::*;
//! use miniextendr_api::r_coerce::{RCoerceCharacter, RCoerceError};
//!
//! #[derive(ExternalPtr)]
//! pub struct Person { name: String, age: i32 }
//!
//! #[miniextendr(s3)]
//! impl Person {
//!     pub fn new(name: String, age: i32) -> Self {
//!         Self { name, age }
//!     }
//!
//!     /// Age in years.
//!     // The attribute, on a method of the class:
//!     #[miniextendr(as = "integer")]
//!     pub fn age(&self) -> i32 {
//!         self.age
//!     }
//! }
//!
//! // The trait, in any module:
//! #[miniextendr]
//! impl RCoerceCharacter for Person {
//!     /// Name and age as text.
//!     fn as_character(&self) -> Result<String, RCoerceError> {
//!         Ok(format!("{} (age {})", self.name, self.age))
//!     }
//! }
//! ```
//!
//! ```r
//! as.integer.Person <- function(x, ...) {
//!   .Call(C_mypkg_Person__age, .call = sys.call(), x)
//! }
//! as.character.Person <- function(x, ...) {
//!   .Call(C_mypkg_Person__RCoerceCharacter__as_character, .call = sys.call(), x)
//! }
//! ```
//!
//! | R generic | `as = "..."` | Trait | Method |
//! |-----------|--------------|-------|--------|
//! | `as.data.frame` | `"data.frame"` | [`trait@RCoerceDataFrame`] | `as_data_frame(&self)` |
//! | `as.list` | `"list"` | [`trait@RCoerceList`] | `as_list(&self)` |
//! | `as.character` | `"character"` | [`trait@RCoerceCharacter`] | `as_character(&self)` |
//! | `as.numeric` / `as.double` | `"numeric"`, `"double"` | [`trait@RCoerceNumeric`] | `as_numeric(&self)` |
//! | `as.integer` | `"integer"` | [`trait@RCoerceInteger`] | `as_integer(&self)` |
//! | `as.logical` | `"logical"` | [`trait@RCoerceLogical`] | `as_logical(&self)` |
//! | `as.matrix` | `"matrix"` | [`trait@RCoerceMatrix`] | `as_matrix(&self)` |
//! | `as.array` | `"array"` | [`trait@RCoerceArray`] | `as_array(&self)` |
//! | `as.vector` | `"vector"` | [`trait@RCoerceVector`] | `as_vector(&self)` |
//! | `as.Date` | `"Date"` | [`trait@RCoerceDate`] | `as_date(&self)` |
//! | `as.POSIXct` | `"POSIXct"` | [`trait@RCoercePOSIXct`] | `as_posixct(&self)` |
//! | `as.complex` | `"complex"` | [`trait@RCoerceComplex`] | `as_complex(&self)` |
//! | `as.raw` | `"raw"` | [`trait@RCoerceRaw`] | `as_raw(&self)` |
//! | `as.environment` | `"environment"` | [`trait@RCoerceEnvironment`] | `as_environment(&self)` |
//! | `as.function` | `"function"` | [`trait@RCoerceFunction`] | `as_function(&self)` |
//! | `stats::as.ts` | `"ts"` | [`trait@RCoerceTs`] | `as_ts(&self)` |
//! | `tibble::as_tibble` | `"tibble"` | [`trait@RCoerceTibble`] | `as_tibble(&self)` |
//! | `data.table::as.data.table` | `"data.table"` | [`trait@RCoerceDataTable`] | `as_data_table(&self)` |
//!
//! # The trait form
//!
//! - The method returns `Result<T, RCoerceError>` for any `T: IntoR`: `String`,
//!   `Vec<f64>`, `List`, `SEXP`. An `Err` is an R error with its message.
//! - The doc comment on the method is its help. The method is on the class's
//!   help page and exported or not as the class is. `#[miniextendr(noexport)]`
//!   on the impl keeps this one method out of the exports.
//! - The class's own impl block decides the class system, so the impl takes
//!   none: a plain `#[miniextendr]` works for every one but vctrs, whose
//!   objects hold no Rust value.
//! - It writes the S3 method alone. A method with the attribute is also an
//!   ordinary method of the class, such as `person$as_character()`.
//! - The method takes `&self` alone. One with further arguments, such as
//!   `as.data.frame(x, row.names = NULL)`, needs the attribute.
//! - Without `#[miniextendr]` the impl is for Rust code only. Write the return
//!   type as the trait does there, `Result<impl IntoR, RCoerceError>`: rustc
//!   warns (`refining_impl_trait`) about a more specific one.
//!
//! A method with the attribute implements the trait too, when it takes `&self`
//! alone and returns `Result<T, RCoerceError>`. Using both forms for one
//! target is then a compile error, and an install error otherwise.
//!
//! # Not the argument and return conversions
//!
//! These traits answer an R user's `as.character(x)`. They are not how
//! `#[miniextendr]` converts arguments and return values: an `RCoerceList`
//! impl does not make `fn foo(_: MyType)` accept a list from R. That is
//! [`crate::from_r::TryFromSexp`] / [`crate::into_r::IntoR`] (and
//! [`crate::coerce::Coerce`] / [`crate::strict`]).

use crate::IntoR;
use std::fmt;

// region: Error Types

/// Error type for `as.<class>()` coercion failures.
///
/// This error type provides structured information about why a coercion failed,
/// allowing for meaningful error messages in R.
#[derive(Debug, Clone)]
pub enum RCoerceError {
    /// The conversion is not supported for this type combination.
    ///
    /// Use this when a type fundamentally cannot be converted to the target type
    /// (e.g., trying to convert a non-numeric type to numeric).
    NotSupported {
        /// The source type name
        from: &'static str,
        /// The target type name
        to: &'static str,
    },

    /// The conversion failed due to invalid or malformed data.
    ///
    /// Use this when the data itself prevents conversion (e.g., mismatched
    /// lengths for data.frame columns, invalid format strings).
    InvalidData {
        /// Description of what's invalid
        message: String,
    },

    /// The conversion would result in unacceptable precision loss.
    ///
    /// Use this when numeric conversion would truncate or lose significant
    /// digits beyond acceptable limits.
    PrecisionLoss {
        /// Description of the precision loss
        message: String,
    },

    /// A custom error message.
    ///
    /// Use this for domain-specific errors that don't fit the other categories.
    Custom(String),
}

impl fmt::Display for RCoerceError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NotSupported { from, to } => {
                write!(f, "cannot coerce {} to {}", from, to)
            }
            Self::InvalidData { message } => {
                write!(f, "invalid data: {}", message)
            }
            Self::PrecisionLoss { message } => {
                write!(f, "precision loss: {}", message)
            }
            Self::Custom(msg) => write!(f, "{}", msg),
        }
    }
}

impl std::error::Error for RCoerceError {}

/// The condition an `RCoerceError` raises in R: its message, no class or
/// fields.
impl crate::condition::RConditionData for RCoerceError {
    fn message(&self) -> String {
        self.to_string()
    }
}

// Implement From<String> for convenient error creation
impl From<String> for RCoerceError {
    fn from(s: String) -> Self {
        RCoerceError::Custom(s)
    }
}

impl From<&str> for RCoerceError {
    fn from(s: &str) -> Self {
        RCoerceError::Custom(s.to_string())
    }
}
// endregion

// region: Coercion Traits

/// The `as.data.frame()` method of a type's R class.
///
/// Return a data frame: the [`BuiltDataFrame`](crate::BuiltDataFrame) of a
/// `Vec` of `#[derive(DataFrameRow)]` rows or of
/// [`DataFrame::builder`](crate::DataFrame::builder), or a
/// [`List`](crate::List) with the class `"data.frame"` and `row.names` set.
///
/// ```ignore
/// #[derive(Clone, DataFrameRow)]
/// pub struct Observation {
///     day: i32,
///     value: f64,
/// }
///
/// #[miniextendr]
/// impl RCoerceDataFrame for Series {
///     /// One row per observation.
///     fn as_data_frame(&self) -> Result<BuiltDataFrame, RCoerceError> {
///         let rows: Vec<Observation> = self.observations.clone();
///         rows.into_dataframe()
///             .map_err(|e| RCoerceError::Custom(e.to_string()))
///     }
/// }
/// ```
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.data.frame()` conversion",
    label = "`RCoerceDataFrame` is not implemented for `{Self}`"
)]
pub trait RCoerceDataFrame {
    /// Convert to an R data frame.
    fn as_data_frame(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.list()` method of a type's R class.
///
/// Return a list, such as a [`List`](crate::List) or a map of values.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.list()` conversion",
    label = "`RCoerceList` is not implemented for `{Self}`"
)]
pub trait RCoerceList {
    /// Convert to an R list.
    fn as_list(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.character()` method of a type's R class.
///
/// Return a character vector: a `String` for the object as a whole, or a
/// `Vec<String>` with one element per item.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.character()` conversion",
    label = "`RCoerceCharacter` is not implemented for `{Self}`"
)]
pub trait RCoerceCharacter {
    /// Convert to an R character vector.
    fn as_character(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.double()` method of a type's R class.
///
/// R has one generic for `as.numeric()` and `as.double()`, so this is the
/// method of both. Return doubles (`f64`, `Vec<f64>`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.double()` conversion",
    label = "`RCoerceNumeric` is not implemented for `{Self}`"
)]
pub trait RCoerceNumeric {
    /// Convert to an R double vector.
    fn as_numeric(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.integer()` method of a type's R class.
///
/// Return integers (`i32`, `Vec<i32>`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.integer()` conversion",
    label = "`RCoerceInteger` is not implemented for `{Self}`"
)]
pub trait RCoerceInteger {
    /// Convert to an R integer vector.
    fn as_integer(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.logical()` method of a type's R class.
///
/// Return logicals (`bool`, `Vec<bool>`, `Vec<Option<bool>>`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.logical()` conversion",
    label = "`RCoerceLogical` is not implemented for `{Self}`"
)]
pub trait RCoerceLogical {
    /// Convert to an R logical vector.
    fn as_logical(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.matrix()` method of a type's R class.
///
/// Return a vector with two dimensions, such as an [`RMatrix`](crate::RMatrix).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.matrix()` conversion",
    label = "`RCoerceMatrix` is not implemented for `{Self}`"
)]
pub trait RCoerceMatrix {
    /// Convert to an R matrix.
    fn as_matrix(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.array()` method of a type's R class.
///
/// Return a vector with a `dim` attribute, of any number of dimensions.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.array()` conversion",
    label = "`RCoerceArray` is not implemented for `{Self}`"
)]
pub trait RCoerceArray {
    /// Convert to an R array.
    fn as_array(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.vector()` method of a type's R class.
///
/// The most general vector coercion: return the values without attributes
/// other than names.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.vector()` conversion",
    label = "`RCoerceVector` is not implemented for `{Self}`"
)]
pub trait RCoerceVector {
    /// Convert to an R vector.
    fn as_vector(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.Date()` method of a type's R class.
///
/// Return a double vector of days since 1970-01-01 with the class `"Date"`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.Date()` conversion",
    label = "`RCoerceDate` is not implemented for `{Self}`"
)]
pub trait RCoerceDate {
    /// Convert to an R `Date`.
    fn as_date(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.POSIXct()` method of a type's R class.
///
/// Return a double vector of seconds since 1970-01-01 UTC with the classes
/// `"POSIXct"` and `"POSIXt"`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.POSIXct()` conversion",
    label = "`RCoercePOSIXct` is not implemented for `{Self}`"
)]
pub trait RCoercePOSIXct {
    /// Convert to an R `POSIXct`.
    fn as_posixct(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.complex()` method of a type's R class.
///
/// Return complex values ([`Rcomplex`](crate::Rcomplex)).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.complex()` conversion",
    label = "`RCoerceComplex` is not implemented for `{Self}`"
)]
pub trait RCoerceComplex {
    /// Convert to an R complex vector.
    fn as_complex(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.raw()` method of a type's R class.
///
/// Return bytes (`u8`, `Vec<u8>`).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.raw()` conversion",
    label = "`RCoerceRaw` is not implemented for `{Self}`"
)]
pub trait RCoerceRaw {
    /// Convert to an R raw vector.
    fn as_raw(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.environment()` method of a type's R class.
///
/// Return an environment as a [`SEXP`](crate::SEXP).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.environment()` conversion",
    label = "`RCoerceEnvironment` is not implemented for `{Self}`"
)]
pub trait RCoerceEnvironment {
    /// Convert to an R environment.
    fn as_environment(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.function()` method of a type's R class.
///
/// Return a function, as a [`SEXP`](crate::SEXP).
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.function()` conversion",
    label = "`RCoerceFunction` is not implemented for `{Self}`"
)]
pub trait RCoerceFunction {
    /// Convert to an R function.
    fn as_function(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.ts()` method of a type's R class.
///
/// The generic is in stats. Return a vector with the class `"ts"` and a
/// `tsp` attribute.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.ts()` conversion",
    label = "`RCoerceTs` is not implemented for `{Self}`"
)]
pub trait RCoerceTs {
    /// Convert to an R time series.
    fn as_ts(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as_tibble()` method of a type's R class.
///
/// The generic is in the tibble package. R registers the method when tibble
/// loads, and the package loads without it. Return a data frame with the
/// classes `"tbl_df"`, `"tbl"` and `"data.frame"`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as_tibble()` conversion",
    label = "`RCoerceTibble` is not implemented for `{Self}`"
)]
pub trait RCoerceTibble {
    /// Convert to a tibble.
    fn as_tibble(&self) -> Result<impl IntoR, RCoerceError>;
}

/// The `as.data.table()` method of a type's R class.
///
/// The generic is in the data.table package. R registers the method when
/// data.table loads, and the package loads without it. Return a data frame with
/// the classes `"data.table"` and `"data.frame"`.
#[diagnostic::on_unimplemented(
    message = "`{Self}` has no `as.data.table()` conversion",
    label = "`RCoerceDataTable` is not implemented for `{Self}`"
)]
pub trait RCoerceDataTable {
    /// Convert to a data.table.
    fn as_data_table(&self) -> Result<impl IntoR, RCoerceError>;
}

/// Export, under the name of each trait, the macro `#[miniextendr]` calls for
/// an impl of it: `use RCoerceCharacter` brings in both, under any alias. `$d`
/// is `$`, which the inner macros need for their own fragments.
macro_rules! coercion_impl_macros {
    ($d:tt $($trait_name:ident $hidden:ident;)+) => {$(
        #[doc(hidden)]
        #[macro_export]
        macro_rules! $hidden {
            (@impl { $d($d options:tt)* } { $d($d implementation:tt)* }) => {
                $crate::__mx_coercion_impl_expand! {
                    $trait_name { $d($d options)* } { $d($d implementation)* }
                }
            };
            // An empty impl: rustc names the method it misses.
            ($d self_ty:ty, $d trait_path:path, $d($d options:tt)*) => {
                impl $d trait_path for $d self_ty {}
            };
        }
        #[doc(hidden)]
        pub use $hidden as $trait_name;
    )+};
}

coercion_impl_macros! { $
    RCoerceDataFrame __mx_coerce_impl_data_frame;
    RCoerceList __mx_coerce_impl_list;
    RCoerceCharacter __mx_coerce_impl_character;
    RCoerceNumeric __mx_coerce_impl_numeric;
    RCoerceInteger __mx_coerce_impl_integer;
    RCoerceLogical __mx_coerce_impl_logical;
    RCoerceMatrix __mx_coerce_impl_matrix;
    RCoerceArray __mx_coerce_impl_array;
    RCoerceVector __mx_coerce_impl_vector;
    RCoerceDate __mx_coerce_impl_date;
    RCoercePOSIXct __mx_coerce_impl_posixct;
    RCoerceComplex __mx_coerce_impl_complex;
    RCoerceRaw __mx_coerce_impl_raw;
    RCoerceEnvironment __mx_coerce_impl_environment;
    RCoerceFunction __mx_coerce_impl_function;
    RCoerceTs __mx_coerce_impl_ts;
    RCoerceTibble __mx_coerce_impl_tibble;
    RCoerceDataTable __mx_coerce_impl_data_table;
}
// endregion

// region: Helper Functions

/// Maps an R generic name to the corresponding trait method name.
///
/// # Returns
///
/// The Rust method name that corresponds to the R generic, or `None` if the
/// generic is not supported.
pub const fn r_generic_to_method(generic: &str) -> Option<&'static str> {
    // Use a match on string slices. We can't use HashMap in const fn.
    // This is a compile-time lookup table.
    Some(match generic.as_bytes() {
        b"data.frame" => "as_data_frame",
        b"list" => "as_list",
        b"character" => "as_character",
        b"numeric" | b"double" => "as_numeric",
        b"integer" => "as_integer",
        b"logical" => "as_logical",
        b"matrix" => "as_matrix",
        b"vector" => "as_vector",
        b"Date" => "as_date",
        b"POSIXct" => "as_posixct",
        b"complex" => "as_complex",
        b"raw" => "as_raw",
        b"environment" => "as_environment",
        b"function" => "as_function",
        b"array" => "as_array",
        b"ts" => "as_ts",
        b"tibble" => "as_tibble",
        b"data.table" => "as_data_table",
        _ => return None,
    })
}

/// All supported R coercion generics.
///
/// This list can be used to validate user input or generate documentation.
pub const SUPPORTED_AS_GENERICS: &[&str] = &[
    "data.frame",
    "list",
    "character",
    "numeric",
    "double",
    "integer",
    "logical",
    "matrix",
    "vector",
    "Date",
    "POSIXct",
    "complex",
    "raw",
    "environment",
    "function",
    "array",
    "ts",
    "tibble",
    "data.table",
];

/// Check if a generic name is a supported `as.<class>()` generic.
#[inline]
pub fn is_supported_as_generic(generic: &str) -> bool {
    SUPPORTED_AS_GENERICS.contains(&generic)
}

#[cfg(test)]
mod tests;
// endregion
