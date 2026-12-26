//! Test: `list_methods` adds methods to the readers of
//! `s3(r_data_accessors, lookup = "list")`, so it needs `r_data_accessors`
//! (#2896).

use miniextendr_api::externalptr::RSidecar;
use miniextendr_macros::miniextendr;

#[derive(miniextendr_api::ExternalPtr)]
#[externalptr(s3)]
struct Record {
    #[r_data]
    _r: RSidecar,
    #[r_data]
    pub level: i32,
}

#[miniextendr(s3(lookup = "list", list_methods))]
impl Record {
    pub fn new(level: i32) -> Self {
        Record { _r: RSidecar, level }
    }
}

fn main() {}
