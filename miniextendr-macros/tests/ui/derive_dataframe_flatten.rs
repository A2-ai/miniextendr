//! Flattened columns must be distinct across all contributing fields.
use miniextendr_macros::DataFrameRow;

#[derive(Clone, DataFrameRow)]
struct Point {
    #[dataframe(rename = "lon")]
    x: f64,
    y: f64,
}

#[derive(DataFrameRow)]
struct Sibling {
    lon: f64,
    #[dataframe(flatten)]
    point: Point,
}

#[derive(DataFrameRow)]
struct Peers(#[dataframe(flatten)] Point, #[dataframe(flatten)] Point);

#[derive(Clone, DataFrameRow)]
struct Nested {
    point: Point,
}

#[derive(DataFrameRow)]
struct Prefix {
    point: Point,
    #[dataframe(flatten)]
    other: Nested,
}

#[derive(DataFrameRow)]
#[dataframe(tag = "lon")]
enum Tagged {
    Move(#[dataframe(flatten)] Point),
}

#[derive(Clone, DataFrameRow)]
struct Trace {
    #[dataframe(expand)]
    values: Vec<f64>,
}

#[derive(DataFrameRow)]
struct VariableWidth {
    values_12: f64,
    #[dataframe(flatten)]
    trace: Trace,
}

#[derive(DataFrameRow)]
enum Inconsistent {
    A { #[dataframe(flatten)] point: Point },
    B { point: Point },
}

#[derive(DataFrameRow)]
struct Scalar(#[dataframe(flatten)] f64);

#[derive(DataFrameRow)]
struct Conflicting(#[dataframe(flatten, rename = "xy")] Point);

fn main() {}
