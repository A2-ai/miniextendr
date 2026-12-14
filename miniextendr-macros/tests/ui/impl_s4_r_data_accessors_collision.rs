//! An S4 class with read-only fields already has a refusing `[[<-` (#1887).

use miniextendr_api::externalptr::RSidecar;
use miniextendr_api::miniextendr;

#[derive(miniextendr_api::ExternalPtr)]
#[externalptr(s4)]
struct Gauge {
    #[r_data]
    _r: RSidecar,
    #[r_data]
    pub level: i32,
}

#[miniextendr(s4(r_data_accessors = "read_only"))]
impl Gauge {
    pub fn new(level: i32) -> Self {
        Gauge { _r: RSidecar, level }
    }

    #[miniextendr(s4(generic = "[[<-"))]
    pub fn with_level(&self, i: &str, value: i32) -> Self {
        let _ = i;
        Gauge { _r: RSidecar, level: self.level + value }
    }
}

fn main() {}
