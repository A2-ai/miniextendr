use miniextendr_api::{DataFrameRow, miniextendr};

#[derive(DataFrameRow)]
struct Reading {
    label: String,
    #[dataframe(nan_as_na)]
    value: f64,
}

#[miniextendr(prefer = "lazy")]
fn readings() -> Vec<Reading> {
    Vec::new()
}

fn main() {}
