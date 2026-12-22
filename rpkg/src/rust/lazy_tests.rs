//! Test fixtures for `Lazy<T>` ALTREP wrappers.

use miniextendr_api::{
    DataFrame, DataFrameRow, Lazy, RMatrix, RNativeType, RVector, SexpError, miniextendr,
};

// region: Lazy<Vec<T>> (already supported)

#[miniextendr(noexport)]
pub fn test_lazy_vec_f64(n: i32) -> Lazy<Vec<f64>> {
    Lazy::new((0..n).map(|i| f64::from(i).sin()).collect())
}

#[miniextendr(noexport)]
pub fn test_lazy_vec_i32(n: i32) -> Lazy<Vec<i32>> {
    Lazy::new((0..n).map(|i| i * i).collect())
}

// endregion

// region: Lazy<Arrow arrays>

#[cfg(feature = "arrow")]
use miniextendr_api::optionals::arrow_impl::{BooleanArray, Float64Array, Int32Array, StringArray};

#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn test_lazy_arrow_f64(n: i32) -> Lazy<Float64Array> {
    let values: Vec<f64> = (0..n).map(|i| f64::from(i) * 1.5).collect();
    Lazy::new(Float64Array::from(values))
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn test_lazy_arrow_i32(n: i32) -> Lazy<Int32Array> {
    let values: Vec<i32> = (0..n).map(|i| i * 10).collect();
    Lazy::new(Int32Array::from(values))
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn test_lazy_arrow_bool(n: i32) -> Lazy<BooleanArray> {
    let values: Vec<bool> = (0..n).map(|i| i % 2 == 0).collect();
    Lazy::new(BooleanArray::from(values))
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn test_lazy_arrow_f64_with_nulls() -> Lazy<Float64Array> {
    let values: Vec<Option<f64>> = vec![Some(1.0), None, Some(3.0), None, Some(5.0)];
    Lazy::new(Float64Array::from(values))
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn test_lazy_arrow_string() -> Lazy<StringArray> {
    let values = vec!["hello", "world", "foo"];
    Lazy::new(StringArray::from(values))
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport)]
pub fn test_lazy_arrow_string_with_nulls() -> Lazy<StringArray> {
    let values: Vec<Option<&str>> = vec![Some("a"), None, Some("c")];
    Lazy::new(StringArray::from(values))
}

// endregion

// region: Lazy<ndarray::Array1<T>>

#[cfg(feature = "ndarray")]
use miniextendr_api::optionals::ndarray_impl::Array1;

#[cfg(feature = "ndarray")]
#[miniextendr(noexport)]
pub fn test_lazy_ndarray_f64(n: i32) -> Lazy<Array1<f64>> {
    Lazy::new(Array1::from_iter((0..n).map(|i| f64::from(i) * 0.5)))
}

#[cfg(feature = "ndarray")]
#[miniextendr(noexport)]
pub fn test_lazy_ndarray_i32(n: i32) -> Lazy<Array1<i32>> {
    Lazy::new(Array1::from_iter(0..n))
}

// endregion

// region: Lazy<nalgebra::DVector<T>>

#[cfg(feature = "nalgebra")]
use miniextendr_api::optionals::nalgebra_impl::DVector;

#[cfg(feature = "nalgebra")]
#[miniextendr(noexport)]
pub fn test_lazy_nalgebra_f64(n: i32) -> Lazy<DVector<f64>> {
    Lazy::new(DVector::from_iterator(
        usize::try_from(n).expect("nonnegative size"),
        (0..n).map(|i| f64::from(i) * 2.0),
    ))
}

#[cfg(feature = "nalgebra")]
#[miniextendr(noexport)]
pub fn test_lazy_nalgebra_i32(n: i32) -> Lazy<DVector<i32>> {
    Lazy::new(DVector::from_iterator(
        usize::try_from(n).expect("nonnegative size"),
        0..n,
    ))
}

// endregion

// region: Lazy<Vec<Row>>

#[derive(DataFrameRow)]
pub enum Quality {
    Low,
    High,
}

#[derive(DataFrameRow)]
pub struct LazyReading {
    #[dataframe(rename = "record.id")]
    id: i32,
    score: Option<i32>,
    label: Option<String>,
    pair: [f64; 2],
    #[dataframe(as_factor)]
    quality: Option<Quality>,
}

#[miniextendr(noexport)]
pub fn test_lazy_readings(n: i32) -> Lazy<Vec<LazyReading>> {
    Lazy::new(
        (0..n)
            .map(|id| LazyReading {
                id,
                score: (id == 0).then_some(i32::MIN),
                label: (id != 0).then(|| format!("row {id}")),
                pair: [f64::from(id), -f64::from(id)],
                quality: (id == 0).then_some(Quality::High),
            })
            .collect(),
    )
}

/// Keep only the selected projections alive while generating a fresh matrix.
#[miniextendr(noexport)]
pub fn test_lazy_measurements(frame: DataFrame) -> Result<RMatrix<f64>, SexpError> {
    let score = frame
        .column::<RVector<Option<i32>>>("score")?
        .ok_or("missing score")?;
    let value = frame
        .column::<RVector<f64>>("pair_1")?
        .ok_or("missing pair_1")?;
    let n = frame.nrow();
    drop(frame);
    RMatrix::try_from_fn([n, 2], |[row, col]| match col {
        0 => Ok(score.get(row)?.map_or(f64::R_NA, f64::from)),
        _ => value.get(row),
    })
}

// endregion
