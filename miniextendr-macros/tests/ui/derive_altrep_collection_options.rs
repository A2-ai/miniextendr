//! A list, set or map field is read through miniextendr's index, so options
//! that need the struct's own ALTREP methods are refused, not ignored.
use miniextendr_macros::{AltrepInteger, AltrepReal};
use std::collections::{BTreeMap, BTreeSet, LinkedList};

#[derive(AltrepInteger)]
#[altrep(serialize)]
struct Saved(BTreeSet<i32>);

#[derive(AltrepReal)]
#[altrep(duplicate = "clone")]
struct Copied(LinkedList<f64>);

#[derive(AltrepInteger)]
#[altrep(subset)]
struct Subset(BTreeMap<String, i32>);

#[derive(AltrepInteger)]
#[altrep(rust_unwind)]
struct Guarded(BTreeSet<i32>);

fn main() {}
