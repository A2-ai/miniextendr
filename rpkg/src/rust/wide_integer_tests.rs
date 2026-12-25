//! `i128` and `u128`: decimal text to R, decimal text or whole numbers back,
//! in every shape, through the generated wrappers.

use miniextendr_api::dataframe::{BuiltDataFrame, DataFrame, FromDataFrame, IntoDataFrame};
use miniextendr_api::{DataFrameRow, IntoList, miniextendr};

// region: every shape

#[miniextendr(noexport)]
pub fn wide_integer_i128(x: i128) -> i128 {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_u128(x: u128) -> u128 {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_i128_opt(x: Option<i128>) -> Option<i128> {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_u128_opt(x: Option<u128>) -> Option<u128> {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_i128_vec(x: Vec<i128>) -> Vec<i128> {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_u128_vec(x: Vec<u128>) -> Vec<u128> {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_i128_vec_opt(x: Vec<Option<i128>>) -> Vec<Option<i128>> {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_u128_vec_opt(x: Vec<Option<u128>>) -> Vec<Option<u128>> {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_boxed(x: Box<[i128]>) -> Box<[i128]> {
    x
}

#[miniextendr(noexport)]
pub fn wide_integer_array(x: [u128; 2]) -> [u128; 2] {
    x
}

/// `i128::MIN`, `i128::MAX` and `u128::MAX`.
#[miniextendr(noexport)]
pub fn wide_integer_limits() -> (i128, i128, u128) {
    (i128::MIN, i128::MAX, u128::MAX)
}

// endregion

// region: argument options

/// `strict` leaves the type alone: it reads no logical or raw input, and
/// returns text.
#[miniextendr(strict, noexport)]
pub fn wide_integer_strict(x: i128) -> i128 {
    x
}

/// `coerce` widens `n` and leaves `x` alone.
#[miniextendr(coerce, noexport)]
pub fn wide_integer_coerce(x: Vec<i128>, n: i32) -> Vec<i128> {
    x.into_iter().map(|v| v + i128::from(n)).collect()
}

#[miniextendr(noexport)]
pub fn wide_integer_no_na(#[miniextendr(no_na)] x: Vec<Option<u128>>) -> Vec<Option<u128>> {
    x
}

// endregion

// region: data frame columns

/// Rows with 128-bit columns, one of them optional.
#[derive(Clone, Debug, PartialEq, IntoList, DataFrameRow)]
pub struct WideRow {
    pub id: u128,
    pub balance: Option<i128>,
}

#[miniextendr(noexport)]
pub fn wide_integer_rows() -> BuiltDataFrame {
    vec![
        WideRow {
            id: u128::MAX,
            balance: Some(i128::MIN),
        },
        WideRow {
            id: 0,
            balance: None,
        },
    ]
    .into_dataframe()
    .unwrap()
}

#[miniextendr(noexport)]
pub fn wide_integer_rows_roundtrip(df: DataFrame) -> BuiltDataFrame {
    Vec::<WideRow>::from_dataframe(df)
        .unwrap()
        .into_dataframe()
        .unwrap()
}

// endregion
