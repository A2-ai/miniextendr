//! Fixtures for the `#[miniextendr(dataframe(columns))]` macro (#698).
//!
//! Declares a `TheophDf`-style typed wrapper for an R data.frame and exposes
//! `#[miniextendr]` entry points that exercise the rooted fields plus
//! the validating `TryFromSexp` impl.

use miniextendr_api::{RVector, SexpError, miniextendr};

#[miniextendr(dataframe(columns))]
/// Theophylline PK observation shape.
///
/// Required columns: `subject` (integer), `weight` (numeric),
/// `dose` (numeric), `time` (numeric), `conc` (numeric). The optional
/// `flag` column, when present, must be integer.
pub struct TheophDf {
    /// Subject ID (integer).
    pub subject: RVector<i32>,
    /// Subject weight in kg.
    pub weight: RVector<f64>,
    /// Administered dose.
    pub dose: RVector<f64>,
    /// Sample time in hours.
    pub time: RVector<f64>,
    /// Measured concentration.
    pub conc: RVector<f64>,
    /// Optional per-row flag (e.g. censoring marker).
    pub flag: Option<RVector<i32>>,
}

/// Number of rows in a Theoph-shaped data.frame.
///
/// @param df A data.frame with columns `subject`, `weight`, `dose`, `time`,
///   `conc`, and optionally `flag`. Type mismatches and missing required
///   columns are batched into a single error.
/// @return Integer scalar — the row count.
/// @export
#[miniextendr]
pub fn typed_df_theoph_nrow(df: TheophDf) -> usize {
    df.nrow()
}

/// Return the declared columns in schema order.
#[miniextendr(noexport)]
pub fn typed_df_project(df: TheophDf) -> TheophDf {
    df
}

/// Sum the `conc` column of a Theoph-shaped data.frame.
///
/// @param df A data.frame matching the `TheophDf` shape.
/// @return Numeric scalar — `sum(df$conc)`.
/// @export
#[miniextendr]
pub fn typed_df_theoph_sum_conc(df: TheophDf) -> Result<f64, SexpError> {
    df.conc.try_fold(0.0, |sum, x| Ok(sum + x))
}

/// Whether the optional `flag` column was present.
///
/// @param df A data.frame matching the `TheophDf` shape.
/// @return Logical scalar.
/// @export
#[miniextendr]
pub fn typed_df_theoph_has_flag(df: TheophDf) -> bool {
    df.flag.is_some()
}

/// Sum of the optional `flag` column, or `-1` if absent.
///
/// @param df A data.frame matching the `TheophDf` shape; `flag` is optional.
/// @return Integer scalar.
/// @export
#[miniextendr]
pub fn typed_df_theoph_flag_sum(df: TheophDf) -> Result<i32, SexpError> {
    match df.flag {
        Some(flag) => flag.try_fold(0, |sum, x| Ok(sum + x)),
        None => Ok(-1),
    }
}

// Strict-mode (no extra columns) variant for exercising `dataframe(columns, exact)`.
#[miniextendr(dataframe(columns, exact))]
/// Strict variant — no columns beyond `x` are allowed.
pub struct TypedDfStrict {
    pub x: RVector<i32>,
}

/// Sum of the `x` column under strict-mode validation.
///
/// @param df A data.frame containing exactly one integer column `x`.
/// @return Integer scalar.
/// @export
#[miniextendr]
pub fn typed_df_strict_sum_x(df: TypedDfStrict) -> Result<i32, SexpError> {
    df.x.try_fold(0, |sum, x| Ok(sum + x))
}
