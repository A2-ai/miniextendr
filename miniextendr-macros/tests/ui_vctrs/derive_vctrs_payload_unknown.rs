//! Test: without `base`, or without the `ptype` of a list, the field needs a
//! type that always becomes the same R vector.

use miniextendr_api::List;
use miniextendr_macros::Vctrs;

#[derive(Vctrs)]
#[vctrs(class = "by_value")]
struct ByValue {
    #[vctrs(data)]
    values: Vec<i64>,
}

#[derive(Vctrs)]
#[vctrs(class = "any_list", base = "list")]
struct AnyList {
    #[vctrs(data)]
    values: List,
}

fn main() {}
