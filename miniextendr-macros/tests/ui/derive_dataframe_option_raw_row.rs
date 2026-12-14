//! An optional row cannot fill a raw column with NA, even through a nested field.
use miniextendr_macros::DataFrameRow;

#[derive(DataFrameRow)]
struct Pixel {
    channels: [u8; 3],
}

#[derive(DataFrameRow)]
struct Sample {
    pixel: Pixel,
}

#[derive(DataFrameRow)]
struct Row {
    sample: Option<Sample>,
}

fn main() {}
