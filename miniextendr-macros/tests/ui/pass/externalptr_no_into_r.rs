//! `#[externalptr(no_into_r)]` lets `#[derive(ExternalPtr)]` sit beside another
//! `IntoR`: a Prefer derive or the `prefer = "native"` shorthand, which expands
//! to the first form here (#1283). `AsExternalPtr` and a function-level
//! `prefer = "externalptr"` still return such a type as an external pointer.

#![allow(dead_code)]

use miniextendr_api::AsExternalPtr;
use miniextendr_api::{
    ExternalPtr, IntoList, IntoR, PreferList, PreferRNativeType, RNativeType, TypedExternal,
    miniextendr,
};

#[derive(ExternalPtr, PreferRNativeType, Clone, Copy, RNativeType)]
#[externalptr(no_into_r)]
#[repr(transparent)]
pub struct Meters(pub f64);

#[derive(ExternalPtr, IntoList, PreferList)]
#[externalptr(no_into_r)]
pub struct Config {
    pub name: String,
    pub value: f64,
}

// The shorthand adds its own `no_into_r` to the user's options.
#[miniextendr(prefer = "native")]
#[externalptr(s3, no_into_r)]
#[repr(transparent)]
#[derive(Copy, Clone, RNativeType)]
pub struct Seconds(pub f64);

#[miniextendr]
pub fn meters_native() -> Meters {
    Meters(1.0)
}

#[miniextendr(prefer = "externalptr")]
pub fn meters_pointer() -> Meters {
    Meters(1.0)
}

#[miniextendr(prefer = "externalptr")]
pub fn config_pointer() -> Config {
    Config {
        name: "a".into(),
        value: 1.0,
    }
}

fn main() {
    fn returns<T: TypedExternal + IntoR>() {}
    returns::<Meters>();
    returns::<Config>();
    let _: AsExternalPtr<Config> = config_pointer().into();
    returns::<Seconds>();
}
