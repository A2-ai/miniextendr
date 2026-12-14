//! Remote requires one full Rust path inside a string.
use miniextendr_api::DataFrameRow;

#[derive(DataFrameRow)]
#[dataframe(remote = "not a type")]
struct Bad(i32);

#[derive(DataFrameRow)]
#[dataframe(remote = std::ops::Range)]
struct Unquoted(i32);

#[derive(DataFrameRow)]
#[dataframe(remote = "Foo", remote = "Bar")]
struct Repeated(i32);

fn main() {}
