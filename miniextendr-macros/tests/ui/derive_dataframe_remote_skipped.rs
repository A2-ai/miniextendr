//! The remote's skipped fields must still have the declared type.
use miniextendr_api::DataFrameRow;

#[derive(DataFrameRow)]
#[dataframe(remote = "std::ops::Range<i32>")]
struct Interval {
    start: i32,
    #[dataframe(skip)]
    end: f64,
}

fn main() {}
