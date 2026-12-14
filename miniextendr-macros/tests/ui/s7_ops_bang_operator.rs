//! Test: S7's `!` generic is unary, so a right operand would never be supplied.

use miniextendr_macros::miniextendr;

struct Flag {
    on: bool,
}

#[miniextendr(s7)]
impl Flag {
    #[miniextendr(r_name = "!")]
    fn not(&self, e2: bool) -> bool {
        !self.on && e2
    }
}

fn main() {}
