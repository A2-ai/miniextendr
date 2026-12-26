//! `lifecycle(...)` with details and no stage: the function names none, so
//! nothing would be documented or signalled.

use miniextendr_api::miniextendr;

#[miniextendr(lifecycle(when = "0.4.0", with = "new_fn()"))]
pub fn old_fn() -> i32 {
    42
}

fn main() {}
