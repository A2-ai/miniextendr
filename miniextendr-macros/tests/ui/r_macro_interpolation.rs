//! Invalid markers must fail before either call lowering or string fallback.

use miniextendr_macros::r;

fn main() {
    let _ = r!(f(#));
    let _ = r!(1L + f(#1));
    let _ = r!(x[#("expr")]);
    let _ = r!(# "value");
    let _ = r!(#f(1L));
}
