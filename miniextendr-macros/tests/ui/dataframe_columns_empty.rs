use miniextendr_macros::miniextendr;

#[miniextendr(dataframe(columns))]
struct Empty {}

#[miniextendr(dataframe(columns))]
struct Tuple(i32);

fn main() {}
