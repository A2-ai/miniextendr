//! The ExternalPtr shorthand accepts the same attributes as the derive.
#![allow(dead_code)]

use miniextendr_api::{IntoR, TypedExternal, externalptr::RSidecar, miniextendr};

#[miniextendr]
#[externalptr(env)]
pub struct WithSidecar {
    #[r_data]
    _r: RSidecar,
    #[r_data]
    pub label: String,
}

#[miniextendr(externalptr)]
#[externalptr(s3)]
pub struct Explicit {
    pub value: i32,
}

#[miniextendr(prefer = "externalptr")]
#[externalptr(restored(class = "saved_handle"))]
pub struct Preferred {
    pub value: i32,
}

fn main() {
    fn pointer_return<T: TypedExternal + IntoR>() {}
    pointer_return::<WithSidecar>();
    pointer_return::<Explicit>();
    pointer_return::<Preferred>();
}
