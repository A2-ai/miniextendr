//! Owned streaming readers use the vector ALTREP classes directly.
use miniextendr_api::{RVector, SexpError, StreamingIntData, StreamingRealData, miniextendr};

/// Create a streaming integer ALTREP `1..=n`.
#[miniextendr]
pub fn streaming_int_range(n: i32) -> Result<RVector<i32>, SexpError> {
    let len =
        usize::try_from(n).map_err(|_| SexpError::InvalidValue("n must be nonnegative".into()))?;
    RVector::try_from(StreamingIntData::from_regions(
        len,
        64,
        move |start, dst| {
            let first = i32::try_from(start).expect("start below n");
            for (i, slot) in (first..n).zip(dst.iter_mut()) {
                *slot = i + 1;
            }
            dst.len()
        },
    ))
}

/// Create a streaming real ALTREP `1^2, 2^2, ..., n^2`.
#[miniextendr]
pub fn streaming_real_squares(n: i32) -> Result<RVector<f64>, SexpError> {
    let len =
        usize::try_from(n).map_err(|_| SexpError::InvalidValue("n must be nonnegative".into()))?;
    RVector::try_from(StreamingRealData::from_regions(
        len,
        32,
        move |start, dst| {
            let first = i32::try_from(start).expect("start below n");
            for (i, slot) in (first..n).zip(dst.iter_mut()) {
                *slot = f64::from(i + 1).powi(2);
            }
            dst.len()
        },
    ))
}
