//! Remote paths can carry concrete generic arguments and the definition's lifetimes.
use miniextendr_api::{DataFrameRow, Either, IntoDataFrame};

type Text<'a> = &'a str;

#[derive(DataFrameRow)]
#[dataframe(remote = "::core::ops::Range<&'a str>", name = "Labels")]
pub struct RangeDef<'a> {
    #[dataframe(rename = "from.label")]
    start: Text<'a>,
    end: &'a str,
}

#[derive(DataFrameRow)]
#[dataframe(remote = "std::num::Wrapping<i32>")]
pub struct Wrapped(#[dataframe(rename = "value")] i32);

#[derive(DataFrameRow)]
#[dataframe(remote = "Either<i32, String>", tag = "kind")]
pub enum Choice {
    Left(#[dataframe(rename = "count")] i32),
    Right(#[dataframe(rename = "label")] String),
}

// The borrowed list-cell bound must not block ownership of a non-Clone field.
#[derive(miniextendr_api::IntoList)]
pub struct Entry {
    n: i32,
}

pub struct Message {
    pub data: Entry,
}

#[derive(DataFrameRow)]
#[dataframe(remote = "Message")]
pub struct MessageDef {
    #[dataframe(as_list)]
    data: Entry,
}

pub fn write(rows: Vec<Message>) {
    let _ = rows.into_iter().collect::<MessageDefDataFrame>().into_dataframe();
}

// trybuild runs main without an R session. Exercise the types here and
// leave R calls to the embedded tests in dataframe_remote.rs.
pub fn write_examples() {
    let source = String::from("a");
    let rows = vec![source.as_str().."b"];
    let _ = RangeDef::from_remote_ref(&rows);
    let _ = rows.into_iter().collect::<Labels<'_>>().into_dataframe();
    let _ = vec![RangeDef { start: "a", end: "b" }].into_dataframe();
    let _ = WrappedDataFrame::from_iter([std::num::Wrapping(2)]).into_dataframe();
    let _ = Choice::from_remote_ref(&[Either::Left(3), Either::Right(source)]);
}

fn main() {}
