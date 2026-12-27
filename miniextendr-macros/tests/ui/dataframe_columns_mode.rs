use miniextendr_macros::miniextendr;

#[miniextendr(dataframe(exact))]
struct NoColumns {}

#[miniextendr(dataframe, dataframe(columns))]
struct TwoModes {}

#[miniextendr(dataframe(columns, strict))]
struct Unknown {}

fn main() {}
