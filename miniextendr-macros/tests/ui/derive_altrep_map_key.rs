//! R names are strings: only a map with `String` keys is a field to read.
use miniextendr_macros::{Altrep, AltrepInteger};
use std::collections::BTreeMap;

#[derive(Altrep)]
struct ByNumber(BTreeMap<u32, i32>);

#[derive(AltrepInteger)]
#[altrep(field = "counts")]
struct Selected {
    counts: BTreeMap<char, i32>,
}

fn main() {}
