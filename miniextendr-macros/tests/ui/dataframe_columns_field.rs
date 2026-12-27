use miniextendr_macros::miniextendr;

#[miniextendr(dataframe(columns))]
struct NotAColumn {
    id: Vec<i32>,
}

fn main() {}
