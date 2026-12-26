//! Only the R boundary changes. All ordinary Rust signatures stay intact.
use miniextendr_api::{DataFrameRow, ExternalPtr, Invisible, Lazy, miniextendr};

#[derive(DataFrameRow)]
pub struct Reading {
    pub id: i32,
}

type Series = Vec<i32>;

#[miniextendr(prefer = "lazy")]
pub fn series() -> Series {
    vec![7]
}

#[miniextendr(prefer = "lazy")]
pub fn rows() -> Result<Vec<Reading>, String> {
    Ok(vec![Reading { id: series()[0] }])
}

#[derive(ExternalPtr)]
pub struct Sample;

#[miniextendr(env)]
impl Sample {
    pub fn new() -> Self {
        Self
    }

    #[miniextendr(prefer = "lazy")]
    pub fn values(&self) -> Option<Vec<i32>> {
        Some(series())
    }

    #[miniextendr(prefer = "lazy")]
    pub fn readings(&self) -> Result<Vec<Reading>, String> {
        rows()
    }

    pub fn marked(&self) -> Result<Lazy<Vec<Reading>>, String> {
        rows().map(Lazy)
    }
}

/// The type form.
#[miniextendr]
pub fn marked_series() -> Lazy<Series> {
    Lazy(series())
}

#[miniextendr]
pub fn marked_rows(present: bool) -> Option<Lazy<Vec<Reading>>> {
    present.then(|| Lazy(vec![Reading { id: 1 }]))
}

#[miniextendr(prefer = "lazy")]
pub fn both_forms() -> Invisible<Lazy<Vec<i32>>> {
    Invisible(Lazy(series()))
}

fn main() {
    let x = Sample::new();
    let values: Vec<i32> = x.values().unwrap();
    let data: Vec<Reading> = x.readings().unwrap();
    assert_eq!(values, vec![data[0].id]);
}
