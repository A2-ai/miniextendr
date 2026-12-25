//! Time adapter tests
use miniextendr_api::miniextendr;
use miniextendr_api::time;
use miniextendr_api::time_impl::{Date, OffsetDateTime};

/// Test OffsetDateTime roundtrip through R POSIXct.
/// @param dt POSIXct datetime from R.
#[miniextendr]
pub fn time_roundtrip_posixct(dt: OffsetDateTime) -> OffsetDateTime {
    dt
}

/// Test Date roundtrip through R Date.
/// @param date Date from R.
#[miniextendr]
pub fn time_roundtrip_date(date: Date) -> Date {
    date
}

/// Test extracting the year from a Date.
/// @param date Date from R.
#[miniextendr]
pub fn time_get_year(date: Date) -> i32 {
    date.year()
}

/// Test extracting the month from a Date.
/// @param date Date from R.
#[miniextendr]
pub fn time_get_month(date: Date) -> i32 {
    date.month() as i32
}

/// Test extracting the day from a Date.
/// @param date Date from R.
#[miniextendr]
pub fn time_get_day(date: Date) -> i32 {
    date.day() as i32
}

/// Test creating and roundtripping the Unix epoch date (1970-01-01).
#[miniextendr]
pub fn time_epoch_date() -> Date {
    Date::from_calendar_date(1970, time::Month::January, 1).unwrap()
}

/// Test creating and roundtripping the epoch datetime (1970-01-01 00:00:00 UTC).
#[miniextendr]
pub fn time_epoch_posixct() -> OffsetDateTime {
    OffsetDateTime::from_unix_timestamp(0).unwrap()
}

/// Test creating a date in the distant past (1900-01-01).
#[miniextendr]
pub fn time_distant_past() -> Date {
    Date::from_calendar_date(1900, time::Month::January, 1).unwrap()
}

/// Test formatting a Date as a YYYY-MM-DD string.
/// @param date Date from R.
#[miniextendr]
pub fn time_format_date(date: Date) -> String {
    use miniextendr_api::time_impl::RDateTimeFormat;

    RDateTimeFormat::format(&date, "[year]-[month]-[day]").unwrap_or_else(|e| e)
}

// region: Duration (difftime)

/// Read a `time::Duration` and return it.
/// @param x A difftime, or a number of seconds.
#[miniextendr(noexport)]
pub fn time_duration_scalar(x: time::Duration) -> time::Duration {
    x
}

/// Read `time::Duration`s with missing values and return them.
/// @param x A difftime, or numbers of seconds.
#[miniextendr(noexport)]
pub fn time_duration_option_vec(x: Vec<Option<time::Duration>>) -> Vec<Option<time::Duration>> {
    x
}

// endregion

// region: RDuration adapter trait

/// Drive `time::Duration` through the `RDuration` adapter trait (audit A7 —
/// the Date/OffsetDateTime conversions above never touch it). Calls are
/// trait-qualified so they cannot resolve to inherent `Duration` methods.
/// @param seconds Duration in (possibly fractional, possibly negative) seconds.
#[miniextendr]
pub fn time_duration_ops_via_trait(seconds: f64) -> Vec<f64> {
    use miniextendr_api::time_impl::{Duration, RDuration};

    let d = Duration::seconds_f64(seconds);
    vec![
        RDuration::as_seconds_f64(&d),
        RDuration::as_milliseconds(&d) as f64,
        RDuration::whole_days(&d) as f64,
        RDuration::whole_hours(&d) as f64,
        RDuration::whole_minutes(&d) as f64,
        RDuration::whole_seconds(&d) as f64,
        f64::from(RDuration::subsec_nanoseconds(&d)),
        f64::from(u8::from(RDuration::is_negative(&d))),
        f64::from(u8::from(RDuration::is_zero(&d))),
        RDuration::as_seconds_f64(&RDuration::abs(&d)),
    ]
}

// endregion
