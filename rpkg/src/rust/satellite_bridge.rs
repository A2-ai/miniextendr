//! R bridge for the plain Rust [`satellite`] crate. Its types derive Serde
//! with the satellite's own dependency. The package supplies the R entry
//! points and owns [`LiveReading`] when callers need shared, mutable state.

use miniextendr_api::serde::{
    AsDeserialize, AsSerialize, RSerdeError, ResultShape, SerdeRows, SplitShape, dataframe_to_vec,
    from_r, hashmap_to_dataframe, map_to_dataframe, result_to_dataframe, vec_to_dataframe,
    vec_to_dataframe_split,
};
#[cfg(feature = "serde_json")]
use miniextendr_api::serde::{AsJson, FromJson};
use miniextendr_api::{
    BuiltDataFrame, DataFrame, DataFrameError, DataFrameShape, ExternalPtr, FromDataFrame,
    MatchArg, SEXP, miniextendr,
};

/// Rust → R, columnar: `Vec<Reading>` becomes a native data.frame, one atomic
/// column per field. `note: Option<String>` carries NA.
#[miniextendr]
pub fn satellite_readings_df() -> Result<BuiltDataFrame, String> {
    vec_to_dataframe(&satellite::sample_readings()).map_err(|e| e.to_string())
}

/// Nested-struct flatten: `Station.site` flattens to `site_lat` / `site_lon`.
/// Also probes i64 → numeric (`readings_taken`).
#[miniextendr]
pub fn satellite_stations_df() -> Result<BuiltDataFrame, String> {
    vec_to_dataframe(&satellite::sample_stations()).map_err(|e| e.to_string())
}

/// Rust → R, row-oriented: same data as a list-of-lists via `AsSerialize`.
#[miniextendr]
pub fn satellite_readings_list() -> AsSerialize<Vec<satellite::Reading>> {
    AsSerialize(satellite::sample_readings())
}

/// Enum split: `Vec<Event>` partitioned into one data.frame per variant.
#[miniextendr]
pub fn satellite_events_split() -> Result<DataFrameShape, String> {
    vec_to_dataframe_split(&satellite::sample_events(), SplitShape::PerVariantList)
        .map_err(|e| e.to_string())
}

/// R → Rust → R round-trip: deserialize an R list into `satellite::Reading`,
/// then serialize it straight back. Proves the satellite type is bidirectional
/// through the bridge with no hand-written conversion.
#[miniextendr]
pub fn satellite_echo_reading(x: SEXP) -> Result<AsSerialize<satellite::Reading>, String> {
    let r: satellite::Reading = from_r(x).map_err(|e| e.to_string())?;
    Ok(AsSerialize(r))
}

// region: reading rows and partitions

#[miniextendr(noexport)]
pub fn satellite_reading_rows(
    df: DataFrame,
) -> Result<AsSerialize<Vec<satellite::Reading>>, RSerdeError> {
    dataframe_to_vec(df.as_sexp()).map(AsSerialize)
}

#[derive(Copy, Clone, MatchArg)]
#[match_arg(rename_all = "snake_case")]
pub enum ReadingResultShape {
    Auto,
    Split,
    Collated,
}

// Keep the original reading on either side, so failed measurements can be
// inspected or retried. The partition policy belongs to the package.
#[miniextendr(noexport)]
pub fn satellite_reading_results(
    df: DataFrame,
    #[miniextendr(match_arg)] shape: ReadingResultShape,
) -> Result<DataFrameShape, DataFrameError> {
    let readings = SerdeRows::<satellite::Reading>::from_dataframe(df)?;
    let results: Vec<_> = readings
        .into_inner()
        .into_iter()
        .map(|r| if r.ok { Ok(r) } else { Err(r) })
        .collect();
    let shape = match shape {
        ReadingResultShape::Auto => ResultShape::Auto {
            empty_ok_sentinel: (),
        },
        ReadingResultShape::Split => ResultShape::Split {
            empty_ok_sentinel: (),
        },
        ReadingResultShape::Collated => ResultShape::Collated,
    };
    result_to_dataframe(&results, shape).map_err(Into::into)
}

#[cfg(feature = "rayon")]
#[miniextendr(noexport)]
pub fn satellite_readings_parallel() -> Result<BuiltDataFrame, RSerdeError> {
    miniextendr_api::serde::par_iter_to_dataframe(satellite::sample_readings(), None)
}

// endregion

// region: keyed sites and tagged events

fn station_sites() -> impl Iterator<Item = (i32, satellite::Site)> {
    satellite::sample_stations()
        .into_iter()
        .map(|s| (s.id, s.site))
}

#[miniextendr(noexport)]
pub fn satellite_sites_btree() -> Result<BuiltDataFrame, RSerdeError> {
    map_to_dataframe(&station_sites().collect(), "id")
}

#[miniextendr(noexport)]
pub fn satellite_sites_hashmap() -> Result<BuiltDataFrame, RSerdeError> {
    hashmap_to_dataframe(&station_sites().collect(), "id")
}

#[miniextendr(noexport)]
pub fn satellite_events_tagged() -> Result<DataFrameShape, RSerdeError> {
    vec_to_dataframe_split(
        &satellite::sample_events(),
        SplitShape::PerVariantListWithTag {
            column: "event".into(),
        },
    )
}

#[miniextendr(noexport)]
pub fn satellite_events_collated() -> Result<DataFrameShape, RSerdeError> {
    vec_to_dataframe_split(
        &satellite::sample_events(),
        SplitShape::Collated {
            column: "event".into(),
        },
    )
}

// endregion

// region: JSON interchange

#[cfg(feature = "serde_json")]
#[miniextendr(noexport)]
pub fn satellite_readings_json() -> AsJson<Vec<satellite::Reading>> {
    AsJson(satellite::sample_readings())
}

#[cfg(feature = "serde_json")]
#[miniextendr(noexport)]
pub fn satellite_readings_from_json(
    json: FromJson<Vec<satellite::Reading>>,
) -> AsSerialize<Vec<satellite::Reading>> {
    AsSerialize(json.0)
}

// endregion

// region: a live handle and its independent data snapshots

#[derive(ExternalPtr)]
pub struct LiveReading(satellite::Reading);

#[miniextendr(noexport)]
pub fn satellite_reading_new(row: AsDeserialize<satellite::Reading>) -> ExternalPtr<LiveReading> {
    ExternalPtr::new(LiveReading(row.0))
}

#[miniextendr(noexport)]
pub fn satellite_reading_set_value(handle: &mut LiveReading, value: f64) {
    handle.0.value = value;
}

#[miniextendr(noexport)]
pub fn satellite_reading_snapshot(handle: &LiveReading) -> AsSerialize<satellite::Reading> {
    AsSerialize(handle.0.clone())
}

// endregion
