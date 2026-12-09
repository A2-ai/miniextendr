use miniextendr_macros::miniextendr;

struct Record;

#[miniextendr(env, class = "my-rec")]
impl Record {}

fn main() {}
