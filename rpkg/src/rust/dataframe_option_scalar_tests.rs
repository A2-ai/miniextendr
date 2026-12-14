//! `Option<scalar>` fields in `#[derive(DataFrameRow)]` structs (#1437).
//!
//! `Option<T>` for a scalar `T` is the NA contract: `None` is written as the
//! typed `NA` (`NA_real_`, `NA_character_`, `NA`, `NA_integer_`) and read back
//! as `None`. The derive used to reject every `Option<…>` field (the #484 guard
//! against `Option<Map>` / `Option<Struct>` silently becoming a list-column);
//! that guard now applies only to non-scalar payloads.
//!
//! The pair `df_option_scalar_rows()` / `df_option_scalar_roundtrip(df)` proves
//! writer and reader agree; `df_option_scalar_none_count(df)` looks at the
//! `None`s from the Rust side so the reader's NA handling is pinned directly.

use miniextendr_api::dataframe::{BuiltDataFrame, DataFrame, FromDataFrame, IntoDataFrame};
use miniextendr_api::{DataFrameRow, IntoList, miniextendr};

/// One observation with an NA-able column per scalar kind.
#[derive(Clone, Debug, PartialEq, IntoList, DataFrameRow)]
pub struct OptObs {
    pub id: i32,
    pub weight: Option<f64>,
    pub label: Option<String>,
    pub flag: Option<bool>,
    pub count: Option<i32>,
}

fn sample_rows() -> Vec<OptObs> {
    vec![
        OptObs {
            id: 1,
            weight: Some(1.5),
            label: Some("a".into()),
            flag: Some(true),
            count: Some(10),
        },
        OptObs {
            id: 2,
            weight: None,
            label: None,
            flag: None,
            count: None,
        },
        OptObs {
            id: 3,
            weight: Some(-2.25),
            label: Some("".into()),
            flag: Some(false),
            count: Some(-7),
        },
    ]
}

/// Three rows; the middle one is `None` in every optional column.
#[miniextendr]
pub fn df_option_scalar_rows() -> BuiltDataFrame {
    sample_rows().into_dataframe().unwrap()
}

/// Read `df` into `Vec<OptObs>` with the generated reader and write it back.
///
/// @param df A data.frame with the `id`, `weight`, `label`, `flag`, `count` columns.
#[miniextendr]
pub fn df_option_scalar_roundtrip(df: DataFrame) -> BuiltDataFrame {
    Vec::<OptObs>::from_dataframe(df)
        .unwrap()
        .into_dataframe()
        .unwrap()
}

/// Number of `None` cells across the four optional columns, counted in Rust.
///
/// @param df A data.frame with the `id`, `weight`, `label`, `flag`, `count` columns.
#[miniextendr]
pub fn df_option_scalar_none_count(df: DataFrame) -> i32 {
    Vec::<OptObs>::from_dataframe(df)
        .unwrap()
        .iter()
        .map(|r| {
            i32::from(r.weight.is_none())
                + i32::from(r.label.is_none())
                + i32::from(r.flag.is_none())
                + i32::from(r.count.is_none())
        })
        .sum()
}

// region: NaN as missing data

#[derive(Clone, DataFrameRow)]
struct Measurement {
    raw: f64,
    #[dataframe(nan_as_na, rename = "clean")]
    value: f64,
    #[dataframe(nan_as_na)]
    maybe: Option<f64>,
    #[dataframe(nan_as_na)]
    pair: [f64; 2],
    #[dataframe(nan_as_na, width = 2)]
    samples: Vec<f64>,
}

#[miniextendr(noexport)]
pub fn df_nan_fields(borrowed: bool) -> BuiltDataFrame {
    let rows = [
        f64::NAN,
        miniextendr_api::altrep_traits::NA_REAL,
        1.5,
        -0.0,
        f64::INFINITY,
        f64::NEG_INFINITY,
    ]
    .into_iter()
    .map(|x| Measurement {
        raw: x,
        value: x,
        maybe: (!x.is_infinite()).then_some(x),
        pair: [x, 5.0],
        samples: vec![x],
    })
    .collect::<Vec<_>>();
    if borrowed {
        rows.as_slice().into_dataframe().unwrap()
    } else {
        rows.into_dataframe().unwrap()
    }
}

#[derive(Clone, DataFrameRow)]
#[dataframe(nan_as_na)]
struct Reading {
    id: i32,
    value: Option<f64>,
    #[dataframe(expand)]
    curve: Vec<f64>,
    original: Vec<f64>,
}

#[miniextendr(noexport)]
pub fn df_nan_all() -> BuiltDataFrame {
    let rows = vec![
        Reading {
            id: 1,
            value: Some(f64::NAN),
            curve: vec![1.0, f64::NAN],
            original: vec![f64::NAN],
        },
        Reading {
            id: 2,
            value: None,
            curve: vec![f64::NAN],
            original: vec![],
        },
    ];
    rows.as_slice().into_dataframe().unwrap()
}

#[derive(Clone, DataFrameRow)]
enum Sensor {
    A {
        #[dataframe(nan_as_na)]
        value: f64,
        #[dataframe(expand, nan_as_na)]
        curve: Vec<f64>,
    },
    B {
        value: f64,
        raw: f64,
    },
}

fn sensors() -> Vec<Sensor> {
    vec![
        Sensor::A {
            value: f64::NAN,
            curve: vec![f64::NAN],
        },
        Sensor::B {
            value: f64::NAN,
            raw: f64::NAN,
        },
    ]
}

#[miniextendr(noexport)]
pub fn df_nan_sensors() -> BuiltDataFrame {
    sensors().into_dataframe().unwrap()
}

#[miniextendr(noexport)]
pub fn df_nan_split(borrowed: bool) -> miniextendr_api::DataFrameShape {
    use miniextendr_api::IntoDataFrameSplit;
    let rows = sensors();
    if borrowed {
        rows.as_slice().into_dataframe_split()
    } else {
        rows.into_dataframe_split()
    }
}

// endregion
