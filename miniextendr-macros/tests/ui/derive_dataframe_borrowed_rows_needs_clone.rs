//! Test: the borrowed fill can flatten a child without cloning it, but a
//! child written with `as_list` still needs `Clone`. Asking for the borrowed
//! conversion names the cell type with the missing bound (#2307, #2327).
//! The same row derives and converts from an owned vector. This applies
//! to struct and enum rows. A type that does not derive `DataFrameRow`
//! gets the trait's own message.
//!
//! (`(&rows).into_dataframe()` on a `&Vec<Row>` falls through to the owned
//! `Vec<Row>` impl instead, and borrowck reports the move, E0507; borrowck does
//! not run after these type errors, so that case is documented, not tested.)

use miniextendr_api::{DataFrameRow, IntoDataFrame};

#[derive(DataFrameRow, miniextendr_api::IntoList)]
struct Inner {
    q: i32,
}

#[derive(DataFrameRow)]
struct Row {
    id: i32,
    #[dataframe(as_list)]
    inner: Inner,
}

#[derive(DataFrameRow)]
#[dataframe(tag = "kind")]
enum Event {
    A { #[dataframe(as_list)] inner: Inner },
    B { id: i32 },
}

fn owned(rows: Vec<Row>, events: Vec<Event>) {
    let _ = rows.into_dataframe();
    let _ = events.into_dataframe();
}

fn borrowed(rows: &[Row], events: &Vec<Event>, numbers: &[i32]) {
    let _ = IntoDataFrame::into_dataframe(rows);
    let _ = rows.into_dataframe();
    let _ = IntoDataFrame::into_dataframe(events);
    let _ = IntoDataFrame::into_dataframe(numbers);
}

fn main() {}
