//! Registered snapshot carriers outside `#[derive(ExternalPtr)]` (#2243).

use miniextendr_api::externalptr::{ExternalPtr, TypedExternal};
use miniextendr_api::serde_crate::{Deserialize, Serialize};
use miniextendr_api::{impl_typed_external, miniextendr, register_external_snapshot};

// Both vectors have the same std::Vec diagnostic ID.
register_external_snapshot!(Vec<f64>);
register_external_snapshot!(std::vec::Vec<i32>);
register_external_snapshot!(String);

#[derive(Serialize, Deserialize)]
#[serde(crate = "miniextendr_api::serde_crate")]
pub struct Packet<T>(T);

impl_typed_external!(Packet<i32>);
impl_typed_external!(Packet<String>);

#[derive(Serialize, Deserialize)]
#[serde(crate = "miniextendr_api::serde_crate")]
pub struct RegisteredManual(i32);

impl TypedExternal for RegisteredManual {
    const TYPE_NAME: &'static str = "RegisteredManual";
    const TYPE_NAME_CSTR: &'static [u8] = b"RegisteredManual\0";
    const TYPE_ID_CSTR: &'static [u8] = b"manual::RegisteredManual\0";
}

type SavedManual = RegisteredManual;
register_external_snapshot!(SavedManual);

// No serde traits, so the probe still selects the refusal.
pub struct RegisteredPlain(i32);
impl_typed_external!(RegisteredPlain);

macro_rules! fixture {
    ($make:ident, $read:ident, $ty:ty, $value:expr, $out:ty, |$x:ident| $get:expr) => {
        #[miniextendr(noexport)]
        pub fn $make() -> ExternalPtr<$ty> {
            ExternalPtr::new($value)
        }

        #[miniextendr(noexport)]
        pub fn $read(x: ExternalPtr<$ty>) -> $out {
            let $x = x.borrow();
            $get
        }
    };
}

fixture!(
    registered_floats,
    registered_floats_get,
    Vec<f64>,
    vec![2.5, 3.5],
    Vec<f64>,
    |v| v.clone()
);
fixture!(
    registered_ints,
    registered_ints_get,
    Vec<i32>,
    vec![1, 2],
    Vec<i32>,
    |v| v.clone()
);
fixture!(
    registered_text,
    registered_text_get,
    String,
    "hello".to_owned(),
    String,
    |v| v.clone()
);
fixture!(
    registered_packet,
    registered_packet_get,
    Packet<i32>,
    Packet(42),
    i32,
    |v| v.0
);
fixture!(
    registered_packet_text,
    registered_packet_text_get,
    Packet<String>,
    Packet("world".to_owned()),
    String,
    |v| v.0.clone()
);
fixture!(
    registered_manual,
    registered_manual_get,
    RegisteredManual,
    RegisteredManual(7),
    i32,
    |v| v.0
);
fixture!(
    registered_plain,
    registered_plain_get,
    RegisteredPlain,
    RegisteredPlain(8),
    i32,
    |v| v.0
);
// A serde monomorphization without registration still has no carrier.
fixture!(
    unregistered_bytes,
    unregistered_bytes_get,
    Vec<u8>,
    vec![3],
    Vec<u8>,
    |v| v.clone()
);
