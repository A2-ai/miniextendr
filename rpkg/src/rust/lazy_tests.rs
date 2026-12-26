//! Plain Rust returns with `prefer = "lazy"`.

use miniextendr_api::{
    DataFrame, DataFrameRow, RMatrix, RNativeType, RVector, SexpError, miniextendr,
};

// region: Vec<T>

#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_vec_f64(n: i32) -> Vec<f64> {
    (0..n).map(|i| f64::from(i).sin()).collect()
}

#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_vec_i32(n: i32) -> Vec<i32> {
    (0..n).map(|i| i * i).collect()
}

#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_optional(n: i32) -> Option<Vec<i32>> {
    (n >= 0).then(|| test_lazy_vec_i32(n))
}

// endregion

// region: the type form, `Lazy<T>`

#[derive(DataFrameRow)]
pub struct LazyMarkedRow {
    id: i32,
    label: String,
}

#[miniextendr(noexport)]
pub fn test_lazy_marker_rows(n: i32) -> Option<miniextendr_api::Lazy<Vec<LazyMarkedRow>>> {
    (n >= 0).then(|| {
        miniextendr_api::Lazy(
            (0..n)
                .map(|id| LazyMarkedRow {
                    id,
                    label: format!("r{id}"),
                })
                .collect(),
        )
    })
}

#[miniextendr(noexport)]
pub fn test_lazy_marker_vec(n: i32) -> miniextendr_api::Lazy<Vec<i32>> {
    miniextendr_api::Lazy(test_lazy_vec_i32(n))
}

// endregion

// region: Arrow arrays

#[cfg(feature = "arrow")]
use miniextendr_api::optionals::arrow_impl::{BooleanArray, Float64Array, Int32Array, StringArray};

#[cfg(feature = "arrow")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_arrow_f64(n: i32) -> Float64Array {
    let values: Vec<f64> = (0..n).map(|i| f64::from(i) * 1.5).collect();
    Float64Array::from(values)
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_arrow_i32(n: i32) -> Int32Array {
    let values: Vec<i32> = (0..n).map(|i| i * 10).collect();
    Int32Array::from(values)
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_arrow_bool(n: i32) -> BooleanArray {
    let values: Vec<bool> = (0..n).map(|i| i % 2 == 0).collect();
    BooleanArray::from(values)
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_arrow_f64_with_nulls() -> Float64Array {
    let values: Vec<Option<f64>> = vec![Some(1.0), None, Some(3.0), None, Some(5.0)];
    Float64Array::from(values)
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_arrow_string() -> StringArray {
    let values = vec!["hello", "world", "foo"];
    StringArray::from(values)
}

#[cfg(feature = "arrow")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_arrow_string_with_nulls() -> StringArray {
    let values: Vec<Option<&str>> = vec![Some("a"), None, Some("c")];
    StringArray::from(values)
}

// endregion

// region: ndarray::Array1<T>

#[cfg(feature = "ndarray")]
use miniextendr_api::optionals::ndarray_impl::Array1;

#[cfg(feature = "ndarray")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_ndarray_f64(n: i32) -> Array1<f64> {
    Array1::from_iter((0..n).map(|i| f64::from(i) * 0.5))
}

#[cfg(feature = "ndarray")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_ndarray_i32(n: i32) -> Array1<i32> {
    Array1::from_iter(0..n)
}

// endregion

// region: nalgebra::DVector<T>

#[cfg(feature = "nalgebra")]
use miniextendr_api::optionals::nalgebra_impl::DVector;

#[cfg(feature = "nalgebra")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_nalgebra_f64(n: i32) -> DVector<f64> {
    DVector::from_iterator(
        usize::try_from(n).expect("nonnegative size"),
        (0..n).map(|i| f64::from(i) * 2.0),
    )
}

#[cfg(feature = "nalgebra")]
#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_nalgebra_i32(n: i32) -> DVector<i32> {
    DVector::from_iterator(usize::try_from(n).expect("nonnegative size"), 0..n)
}

// endregion

// region: Vec<Row>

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

#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_readings(n: i32) -> Vec<LazyReading> {
    (0..n)
        .map(|id| LazyReading {
            id,
            score: (id == 0).then_some(i32::MIN),
            label: (id != 0).then(|| format!("row {id}")),
            pair: [f64::from(id), -f64::from(id)],
            quality: (id == 0).then_some(Quality::High),
        })
        .collect()
}

#[miniextendr(noexport, prefer = "lazy")]
pub fn test_lazy_checked_rows(n: i32) -> Result<Vec<LazyReading>, &'static str> {
    if n < 0 {
        return Err("negative reading count");
    }
    Ok(test_lazy_readings(n))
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
