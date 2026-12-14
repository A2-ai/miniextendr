//! A field added by the dependency must not quietly disappear.
use miniextendr_api::DataFrameRow;

#[derive(DataFrameRow)]
#[dataframe(remote = "std::ops::Range<i32>")]
struct Interval {
    start: i32,
}

fn main() {}
