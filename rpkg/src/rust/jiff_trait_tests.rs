//! jiff adapter traits (`RSpan`, `RSignedDuration`, `RDateTime`, `RTime`,
//! `RTimestamp`, `RZoned`) called through the trait, so an inherent jiff
//! method of the same name can't stand in for it.

use miniextendr_api::{
    AsNamedVector, JiffDate, JiffDateTime, JiffTime, NamedListBuilder, RDateTime, RSignedDuration,
    RSpan, RTime, RTimestamp, RZoned, SignedDuration, Span, Timestamp, Zoned, miniextendr,
};

type Parts = AsNamedVector<Vec<(&'static str, f64)>>;

/// Every component of a span.
/// @param span An ISO 8601 duration, such as `"P1Y2M3DT4H"`.
#[miniextendr]
pub fn jiff_trait_span_parts(span: &str) -> Result<Parts, String> {
    let span: Span = span.parse().map_err(|e| format!("not a span: {e}"))?;
    Ok(AsNamedVector(vec![
        ("years", RSpan::get_years(&span) as f64),
        ("months", RSpan::get_months(&span) as f64),
        ("weeks", RSpan::get_weeks(&span) as f64),
        ("days", RSpan::get_days(&span) as f64),
        ("hours", RSpan::get_hours(&span) as f64),
        ("minutes", RSpan::get_minutes(&span) as f64),
        ("seconds", RSpan::get_seconds(&span) as f64),
        ("milliseconds", RSpan::get_milliseconds(&span) as f64),
        ("microseconds", RSpan::get_microseconds(&span) as f64),
        ("nanoseconds", RSpan::get_nanoseconds(&span) as f64),
        ("zero", f64::from(u8::from(RSpan::is_zero(&span)))),
        ("negative", f64::from(u8::from(RSpan::is_negative(&span)))),
    ]))
}

/// A span negated, and its absolute value, as ISO 8601 text.
/// @param span An ISO 8601 duration.
#[miniextendr]
pub fn jiff_trait_span_signs(span: &str) -> Result<[String; 2], String> {
    let span: Span = span.parse().map_err(|e| format!("not a span: {e}"))?;
    Ok([
        RSpan::negate(&span).to_string(),
        RSpan::abs(&span).to_string(),
    ])
}

/// Every reading of a duration.
/// @param dur A difftime.
#[miniextendr]
pub fn jiff_trait_duration_parts(dur: SignedDuration) -> Parts {
    AsNamedVector(vec![
        ("seconds", RSignedDuration::as_seconds_f64(&dur)),
        (
            "milliseconds",
            RSignedDuration::as_milliseconds(&dur) as f64,
        ),
        ("whole_seconds", RSignedDuration::whole_seconds(&dur) as f64),
        ("whole_minutes", RSignedDuration::whole_minutes(&dur) as f64),
        ("whole_hours", RSignedDuration::whole_hours(&dur) as f64),
        ("whole_days", RSignedDuration::whole_days(&dur) as f64),
        (
            "subsec_nanoseconds",
            f64::from(RSignedDuration::subsec_nanoseconds(&dur)),
        ),
        (
            "negative",
            f64::from(u8::from(RSignedDuration::is_negative(&dur))),
        ),
        ("zero", f64::from(u8::from(RSignedDuration::is_zero(&dur)))),
        (
            "abs",
            RSignedDuration::as_seconds_f64(&RSignedDuration::abs(&dur)),
        ),
    ])
}

/// The components of a civil datetime, its date, its time and the instant it
/// names in a time zone.
/// @param datetime An ISO 8601 datetime without an offset.
/// @param tz An IANA time zone name.
#[miniextendr]
pub fn jiff_trait_datetime(datetime: &str, tz: &str) -> Result<NamedListBuilder, String> {
    let dt: JiffDateTime = datetime
        .parse()
        .map_err(|e| format!("not a datetime: {e}"))?;
    let parts = vec![
        RDateTime::year(&dt),
        RDateTime::month(&dt),
        RDateTime::day(&dt),
        RDateTime::hour(&dt),
        RDateTime::minute(&dt),
        RDateTime::second(&dt),
        RDateTime::subsec_nanosecond(&dt),
    ];
    let time = RDateTime::to_time(&dt);
    let time_parts = vec![
        RTime::hour(&time),
        RTime::minute(&time),
        RTime::second(&time),
        RTime::subsec_nanosecond(&time),
    ];
    let zoned = RDateTime::in_tz(&dt, tz)?;
    let mut out = NamedListBuilder::new();
    out.push("parts", parts);
    out.push("date", RDateTime::to_date(&dt));
    out.push("time", time_parts);
    out.push("zoned", zoned);
    Ok(out)
}

/// A civil time on a date, as ISO 8601 text.
/// @param time An ISO 8601 time.
/// @param date A Date.
#[miniextendr]
pub fn jiff_trait_time_on(time: &str, date: JiffDate) -> Result<String, String> {
    let time: JiffTime = time.parse().map_err(|e| format!("not a time: {e}"))?;
    Ok(RTime::on(&time, date.year(), date.month(), date.day()).to_string())
}

/// The same instant shown in another time zone, from a UTC timestamp.
/// @param ts A POSIXct.
/// @param tz An IANA time zone name.
#[miniextendr]
pub fn jiff_trait_timestamp_in(ts: Timestamp, tz: &str) -> Result<Zoned, String> {
    RTimestamp::to_zoned_in(&ts, tz)
}

/// The same instant shown in another time zone, from a zoned datetime.
/// @param ts A POSIXct with a time zone.
/// @param tz An IANA time zone name.
#[miniextendr]
pub fn jiff_trait_zoned_in(ts: Zoned, tz: &str) -> Result<Zoned, String> {
    RZoned::in_tz(&ts, tz)
}

/// The local components of a zoned datetime.
/// @param ts A POSIXct with a time zone.
#[miniextendr]
pub fn jiff_trait_zoned_parts(ts: Zoned) -> Vec<i32> {
    vec![
        RZoned::year(&ts),
        RZoned::month(&ts),
        RZoned::day(&ts),
        RZoned::hour(&ts),
        RZoned::minute(&ts),
        RZoned::second(&ts),
    ]
}
