//! A bare name can hide a borrow. A reader must never invent its lifetime.
use miniextendr_macros::DataFrameRow;

type Text = &'static str;
type Values = &'static [i32];

#[derive(DataFrameRow)]
pub struct Row {
    #[dataframe(datetime)]
    pub text: Text,
    #[dataframe(datetime)]
    pub values: Values,
}

fn main() {}
