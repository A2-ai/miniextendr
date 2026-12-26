//! Conflicting per-parameter conversions and invalid marker positions (#1214).
#![allow(dead_code)]
use miniextendr_macros::miniextendr;

#[miniextendr]
fn opposite(#[miniextendr(strict, coerce)] x: i64) {}

#[miniextendr]
fn both(#[miniextendr(strict)] #[miniextendr(no_strict)] x: i64) {}

#[miniextendr]
fn both_coerce(#[miniextendr(coerce, no_coerce)] x: i32) {}

#[miniextendr]
fn marked(#[miniextendr(no_strict)] x: Strict<i64>) {}

#[miniextendr]
fn lax(#[miniextendr(strict)] x: Lax<u64>) {}

#[miniextendr]
fn strict_coerce(#[miniextendr(coerce)] x: Strict<i64>) {}

#[miniextendr]
fn matched(#[miniextendr(strict, match_arg)] x: Mode) {}

#[miniextendr]
fn choices(#[miniextendr(strict, choices("a", "b"))] x: String) {}

#[miniextendr]
fn nested(x: Strict<Lax<i64>>) {}

#[miniextendr]
fn nested_lax(x: Lax<Strict<i64>>) {}

#[miniextendr]
fn bad_inner(x: Strict<String>) {}

#[miniextendr]
fn bad_lax(x: Lax<String>) {}

#[miniextendr]
fn dots(x: Strict<&Dots>) {}

#[miniextendr]
fn lax_dots(x: Lax<&Dots>) {}

#[miniextendr]
fn bad_return() -> Strict<f64> { todo!() }

#[miniextendr]
fn lax_return() -> Lax<u64> { todo!() }

struct Probe;

#[miniextendr]
impl Probe {
    #[miniextendr(strict(x), coerce(x))]
    fn conflicting(&self, x: i64) {}
}

#[miniextendr]
impl Probe {
    #[miniextendr(no_coerce(x))]
    fn marked(&self, x: Lax<i32>) {}
}

#[miniextendr]
impl Probe {
    #[miniextendr(strict(missing))]
    fn unknown(&self, x: i64) {}
}

#[miniextendr]
trait WrongArgument {
    fn arg(&self, x: Strict<i64>);
}

#[miniextendr]
trait WrongReturn {
    fn out(&self) -> Strict<i64>;
}

#[miniextendr]
fn converted(#[miniextendr(strict, coerce)] x: &Name) {}

#[miniextendr]
fn omission(x: Strict<Missing<i64>>) {}

#[miniextendr]
fn more_markers(x: Missing<Lax<Strict<i64>>>) {}

#[miniextendr(serialize)]
fn serialized() -> Strict<usize> { todo!() }

fn main() {}
