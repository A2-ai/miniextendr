use miniextendr_api::SEXP;
use miniextendr_api::{DataFrame, DataFrameError, FromDataFrame, IntoDataFrame};
use miniextendr_api::{DataFrameRow, IntoList, miniextendr};

#[derive(Clone, Debug, PartialEq, IntoList, DataFrameRow)]
pub struct ParPoint {
    pub x: f64,
    pub y: f64,
    pub label: String,
}

/// Create a large parallel points data frame.
///
/// @param n Number of rows to create.
/// @export
#[miniextendr]
pub fn create_large_par_points(n: i32) -> DataFrame {
    let rows: Vec<ParPoint> = (0..n)
        .map(|i| ParPoint {
            x: i as f64,
            y: (i * 2) as f64,
            label: format!("pt_{i}"),
        })
        .collect();
    rows.as_slice().into_dataframe_par().unwrap()
}

/// Read a `ParPoint` data.frame in parallel and return a checksum.
///
/// Exercises the parallel from-R reader `Vec::<ParPoint>::from_dataframe_par`:
/// columns are pulled out of R on the R thread, rows are assembled off-thread
/// via rayon, then we recompute a checksum to prove the rows materialised
/// correctly.
///
/// @param df A data.frame with numeric `x`, `y` and character `label` columns.
/// @export
#[miniextendr]
pub fn par_read_points_checksum(df: SEXP) -> Result<f64, DataFrameError> {
    let df = DataFrame::from_sexp(df)?;
    let rows = Vec::<ParPoint>::from_dataframe_par(&df)?;
    Ok(rows.iter().map(|r| r.x + r.y + r.label.len() as f64).sum())
}

/// Sequential counterpart to the parallel reader, for cross-checking.
///
/// @param df A data.frame with numeric `x`, `y` and character `label` columns.
/// @export
#[miniextendr]
pub fn seq_read_points_checksum(df: SEXP) -> Result<f64, DataFrameError> {
    let df = DataFrame::from_sexp(df)?;
    let rows = Vec::<ParPoint>::from_dataframe(&df)?;
    Ok(rows.iter().map(|r| r.x + r.y + r.label.len() as f64).sum())
}

#[derive(Clone, Debug, DataFrameRow)]
#[dataframe(tag = "_kind")]
pub enum ParEvent {
    A { id: i32, value: f64 },
    B { id: i32, name: String },
}

/// Create a large parallel events data frame.
///
/// @param n Number of rows to create.
/// @export
#[miniextendr]
pub fn create_large_par_events(n: i32) -> DataFrame {
    let rows: Vec<ParEvent> = (0..n)
        .map(|i| {
            if i % 2 == 0 {
                ParEvent::A {
                    id: i,
                    value: i as f64 * 0.5,
                }
            } else {
                ParEvent::B {
                    id: i,
                    name: format!("evt_{i}"),
                }
            }
        })
        .collect();
    (&rows).into_dataframe_par().unwrap()
}

// The rows of `create_large_par_events`, moved into the owned sequential or
// parallel fill.
#[miniextendr(noexport)]
pub fn create_large_owned_events(n: i32, parallel: bool) -> DataFrame {
    let rows: Vec<ParEvent> = (0..n)
        .map(|i| {
            if i % 2 == 0 {
                ParEvent::A {
                    id: i,
                    value: i as f64 * 0.5,
                }
            } else {
                ParEvent::B {
                    id: i,
                    name: format!("evt_{i}"),
                }
            }
        })
        .collect();
    if parallel {
        rows.into_dataframe_par().unwrap()
    } else {
        rows.into_dataframe().unwrap()
    }
}

// BorrowedObs has a skipped Rc and must fall back. BorrowedEvent shares
// its rows and fills all aligned columns before flattening the children.
#[miniextendr(noexport)]
pub fn df_borrowed_par(case: &str, events: bool) -> DataFrame {
    use crate::dataframe_borrowed_rows_tests::{sample_events, sample_obs};

    if events {
        sample_events(case).as_slice().into_dataframe_par().unwrap()
    } else {
        (&sample_obs(case)).into_dataframe_par().unwrap()
    }
}

/// GC-stress fixture for the parallel from-R reader (`from_dataframe_par`).
///
/// No-arg so the fast `gctorture(TRUE)` sweep over `rpkg`'s exports exercises it.
/// Synthesises a `ParPoint` data.frame SEXP internally, then drives the parallel
/// reader. The SEXP-touching part is the per-column extraction (each
/// `DataFrame::column` call allocates an owned `Vec` and may trigger GC); the
/// parallel region itself makes no R API calls. Driving this under gctorture
/// proves the extraction step's PROTECT discipline holds before rayon takes over.
///
#[miniextendr(noexport)]
pub fn gc_stress_dataframe_par_reader() {
    let rows: Vec<ParPoint> = (0..128)
        .map(|i| ParPoint {
            x: f64::from(i),
            y: f64::from(i * 3),
            label: format!("pt_{i}"),
        })
        .collect();
    crate::dataframe_reader_roundtrip_test::assert_reader_roundtrip(rows);
}
