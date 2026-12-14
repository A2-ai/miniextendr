use miniextendr_macros::DataFrameRow;

#[derive(DataFrameRow)]
#[dataframe(name = "Bad-Name")]
struct InvalidCompanion {
    x: i32,
}

#[derive(DataFrameRow)]
struct EmptyColumn {
    #[dataframe(rename = "")]
    x: i32,
}

#[derive(DataFrameRow)]
#[dataframe(tag = "row\0kind")]
enum InvalidTag {
    A,
}

fn main() {}
