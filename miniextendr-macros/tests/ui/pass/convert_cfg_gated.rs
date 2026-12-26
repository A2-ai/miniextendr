#![allow(dead_code, unexpected_cfgs)]
use miniextendr_api::{ExternalPtr, miniextendr};
type Text = str;

// A gated parameter resolves before `coerce` is read (#2107).
#[miniextendr]
pub fn gated(
    #[cfg(feature = "nope")]
    #[miniextendr(coerce)]
    off: &Text,
    #[cfg(not(feature = "nope"))]
    #[miniextendr(coerce)]
    on: &Text,
) -> usize {
    #[cfg(feature = "nope")]
    return off.len();
    #[cfg(not(feature = "nope"))]
    on.len()
}

#[miniextendr]
pub fn gated_attr(#[cfg_attr(not(feature = "nope"), miniextendr(coerce))] value: &Text) -> usize {
    value.len()
}

#[derive(ExternalPtr)]
pub struct Host;
#[miniextendr(env)]
impl Host {
    pub fn new() -> Self { Self }
    #[cfg(not(feature = "nope"))]
    #[miniextendr(coerce(value))]
    pub fn read(&self, value: &Text) -> usize { value.len() }
}
fn main() {}
