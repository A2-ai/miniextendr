//! A field-level opt-in must produce an f64 column.

use miniextendr_macros::DataFrameRow;

#[derive(DataFrameRow)]
struct Count {
    #[dataframe(nan_as_na)]
    value: i32,
}

#[derive(DataFrameRow)]
struct List {
    #[dataframe(nan_as_na)]
    values: Vec<f64>,
}

#[derive(DataFrameRow)]
enum Skipped {
    Row(#[dataframe(skip, nan_as_na)] f64),
}

fn main() {}
