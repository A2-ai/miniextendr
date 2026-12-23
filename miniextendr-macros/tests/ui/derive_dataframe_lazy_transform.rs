use miniextendr_api::{DataFrameRow, Lazy};

#[derive(DataFrameRow)]
struct Reading {
    label: String,
    #[dataframe(nan_as_na)]
    value: f64,
}

fn main() {
    let rows = Vec::<Reading>::new();
    let _ = Lazy::new(rows);
}
