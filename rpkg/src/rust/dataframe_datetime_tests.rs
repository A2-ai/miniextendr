//! Datetime columns in `#[derive(DataFrameRow)]` rows.
//!
//! A `jiff` or `time` type spelled by its crate path (`jiff::Timestamp`,
//! `time::Date`, or behind `miniextendr_api::`) is one column, `Option<T>` an
//! NA-able one: POSIXct for instants, Date for civil dates, difftime for
//! `jiff::SignedDuration` and `time::Duration`. The writer and the generated
//! reader agree, so the frames round-trip.

use jiff::Timestamp;
use miniextendr_api::dataframe::{BuiltDataFrame, DataFrame, FromDataFrame, IntoDataFrame};
use miniextendr_api::{DataFrameRow, miniextendr};
use miniextendr_api::{jiff, time};
use std::collections::BTreeMap;

/// One reading with a column per datetime type.
#[derive(DataFrameRow)]
pub struct Reading {
    pub id: i32,
    pub at: jiff::Timestamp,
    pub seen: Option<jiff::Timestamp>,
    pub zoned: Option<jiff::Zoned>,
    pub day: Option<jiff::civil::Date>,
    pub lag: Option<jiff::SignedDuration>,
    pub stamp: Option<time::OffsetDateTime>,
    pub due: Option<::miniextendr_api::time::Date>,
    pub wait: Option<time::Duration>,
}

fn readings() -> Vec<Reading> {
    let at = jiff::Timestamp::from_second(0).expect("epoch");
    vec![
        Reading {
            id: 1,
            at,
            seen: Some(jiff::Timestamp::from_second(86_400).expect("one day")),
            zoned: Some(at.in_tz("Europe/Oslo").expect("bundled zone")),
            day: Some(jiff::civil::date(2024, 2, 29)),
            lag: Some(jiff::SignedDuration::from_secs(90)),
            stamp: Some(time::OffsetDateTime::from_unix_timestamp(3_600).expect("in range")),
            due: Some(
                time::Date::from_calendar_date(2024, time::Month::March, 1).expect("valid date"),
            ),
            wait: Some(time::Duration::milliseconds(-1_500)),
        },
        Reading {
            id: 2,
            at: jiff::Timestamp::from_second(60).expect("a minute"),
            seen: None,
            zoned: None,
            day: None,
            lag: None,
            stamp: None,
            due: None,
            wait: None,
        },
    ]
}

/// Two readings; the second is `None` in every optional column.
#[miniextendr(noexport)]
pub fn df_datetime_rows() -> BuiltDataFrame {
    readings().into_dataframe().unwrap()
}

/// Read `df` into `Vec<Reading>` with the generated reader and write it back.
///
/// @param df A data.frame shaped like `df_datetime_rows()`.
#[miniextendr(noexport)]
pub fn df_datetime_roundtrip(df: DataFrame) -> BuiltDataFrame {
    Vec::<Reading>::from_dataframe(df)
        .unwrap()
        .into_dataframe()
        .unwrap()
}

/// Variants spelling one datetime type two ways share one column.
#[derive(DataFrameRow)]
#[dataframe(tag = "kind")]
pub enum Shift {
    Start {
        at: jiff::Timestamp,
    },
    Stop {
        #[dataframe(datetime)]
        at: Timestamp,
        day: time::Date,
    },
}

fn shifts() -> Vec<Shift> {
    vec![
        Shift::Start {
            at: jiff::Timestamp::from_second(0).expect("epoch"),
        },
        Shift::Stop {
            at: jiff::Timestamp::from_second(7_200).expect("two hours"),
            day: time::Date::from_calendar_date(1970, time::Month::January, 2).expect("valid date"),
        },
    ]
}

/// A start and a stop; only the stop has a `day`.
#[miniextendr(noexport)]
pub fn df_datetime_enum_rows() -> BuiltDataFrame {
    shifts().into_dataframe().unwrap()
}

/// Read `df` into `Vec<Shift>` and write it back.
///
/// @param df A data.frame shaped like `df_datetime_enum_rows()`.
#[miniextendr(noexport)]
pub fn df_datetime_enum_roundtrip(df: DataFrame) -> BuiltDataFrame {
    Vec::<Shift>::from_dataframe(df)
        .unwrap()
        .into_dataframe()
        .unwrap()
}

/// Owned list, nullable list, fixed and expanded columns and both map layouts.
#[derive(DataFrameRow)]
pub struct Schedule {
    pub times: Vec<jiff::Timestamp>,
    pub windows: Option<Vec<time::Date>>,
    pub days: [time::Date; 2],
    #[dataframe(expand)]
    pub offsets: Vec<jiff::SignedDuration>,
    #[dataframe(width = 2)]
    pub due: Vec<time::OffsetDateTime>,
    pub dates: BTreeMap<String, jiff::civil::Date>,
    pub by_id: BTreeMap<i32, jiff::Timestamp>,
    pub zone: Option<jiff::Zoned>,
    pub regional: Option<Vec<jiff::Zoned>>,
    #[dataframe(datetime)]
    pub imported: Option<Timestamp>,
}

fn schedule() -> Vec<Schedule> {
    let epoch = jiff::Timestamp::from_second(0).expect("epoch");
    let day = time::Date::from_calendar_date(2024, time::Month::February, 29).unwrap();
    [None, Some("Europe/Oslo"), Some("America/New_York")]
        .into_iter()
        .enumerate()
        .map(|(i, zone)| {
            let at = jiff::Timestamp::from_second(i64::try_from(i).unwrap() * 60).unwrap();
            Schedule {
                times: vec![epoch, at],
                windows: zone.map(|_| if i == 1 { vec![] } else { vec![day] }),
                days: [day, day.next_day().unwrap()],
                offsets: vec![jiff::SignedDuration::from_secs(30); i],
                due: vec![time::OffsetDateTime::UNIX_EPOCH; i],
                dates: BTreeMap::from([("leap".to_string(), jiff::civil::date(2024, 2, 29))]),
                by_id: BTreeMap::from([(1, at)]),
                zone: zone.map(|name| at.in_tz(name).unwrap()),
                regional: zone.map(|name| vec![at.in_tz(name).unwrap()]),
                imported: zone.map(|_| at),
            }
        })
        .collect()
}

/// Exercise both writers. The input rows do not implement Clone.
#[miniextendr(noexport)]
pub fn df_datetime_collections(borrow: bool) -> BuiltDataFrame {
    let rows = schedule();
    if borrow {
        rows.as_slice().into_dataframe().unwrap()
    } else {
        rows.into_dataframe().unwrap()
    }
}

/// Read a schedule and return the reconstructed columns.
#[miniextendr(noexport)]
pub fn df_datetime_collections_roundtrip(df: DataFrame) -> BuiltDataFrame {
    Vec::<Schedule>::from_dataframe(df)
        .unwrap()
        .into_dataframe()
        .unwrap()
}

/// Variants without a collection share its NULL-padded column.
#[derive(DataFrameRow)]
#[dataframe(tag = "kind")]
pub enum Batch {
    Dates { days: Vec<time::Date> },
    Empty,
}

#[miniextendr(noexport)]
pub fn df_datetime_batches() -> BuiltDataFrame {
    let rows = vec![
        Batch::Empty,
        Batch::Dates { days: vec![] },
        Batch::Dates {
            days: vec![time::Date::from_calendar_date(2024, time::Month::February, 29).unwrap()],
        },
    ];
    let df = rows.into_dataframe().unwrap();
    Vec::<Batch>::from_dataframe(*df)
        .unwrap()
        .into_dataframe()
        .unwrap()
}
