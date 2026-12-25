//! `std::time::Duration` as a `difftime`. No feature needed.

use miniextendr_api::dataframe::{BuiltDataFrame, DataFrame, FromDataFrame, IntoDataFrame};
use miniextendr_api::{DataFrameRow, miniextendr};
use std::time::Duration;

/// Read one duration and return it.
/// @param x A difftime, or a number of seconds.
#[miniextendr(noexport)]
pub fn duration_scalar(x: Duration) -> Duration {
    x
}

/// Read an optional duration and return it.
/// @param x A difftime, a number of seconds, or NULL.
#[miniextendr(noexport)]
pub fn duration_option(x: Option<Duration>) -> Option<Duration> {
    x
}

/// Read durations without missing values and return them.
/// @param x A difftime, or numbers of seconds.
#[miniextendr(noexport)]
pub fn duration_vec(x: Vec<Duration>) -> Vec<Duration> {
    x
}

/// Read durations with missing values, in strict mode, and return them.
/// @param x A difftime, or numbers of seconds.
#[miniextendr(noexport, strict)]
pub fn duration_option_vec(x: Vec<Option<Duration>>) -> Vec<Option<Duration>> {
    x
}

/// The whole nanoseconds a duration was read as.
/// @param x A difftime, or a number of seconds.
#[miniextendr(noexport, strict)]
pub fn duration_nanos(x: Duration) -> f64 {
    x.as_nanos() as f64
}

/// One lap, with a column per way to write a duration field.
#[derive(DataFrameRow)]
pub struct Lap {
    pub id: i32,
    pub took: std::time::Duration,
    #[dataframe(datetime)]
    pub pause: Option<Duration>,
    pub splits: Vec<std::time::Duration>,
}

/// Two laps; the second has no pause and no splits.
#[miniextendr(noexport)]
pub fn duration_laps() -> BuiltDataFrame {
    vec![
        Lap {
            id: 1,
            took: Duration::from_millis(90_500),
            pause: Some(Duration::from_secs(5)),
            splits: vec![Duration::from_secs(60), Duration::from_millis(30_500)],
        },
        Lap {
            id: 2,
            took: Duration::from_secs(120),
            pause: None,
            splits: vec![],
        },
    ]
    .into_dataframe()
    .unwrap()
}

/// Read `df` into `Vec<Lap>` with the generated reader and write it back.
/// @param df A data.frame shaped like `duration_laps()`.
#[miniextendr(noexport)]
pub fn duration_laps_roundtrip(df: DataFrame) -> BuiltDataFrame {
    Vec::<Lap>::from_dataframe(df)
        .unwrap()
        .into_dataframe()
        .unwrap()
}
