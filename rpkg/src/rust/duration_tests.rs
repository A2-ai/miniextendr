//! `std::time::Duration` as a `difftime`. No feature needed.

use miniextendr_api::miniextendr;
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
