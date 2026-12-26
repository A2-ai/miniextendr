//! A class that classes of earlier files name.
use miniextendr_api::{ExternalPtr, miniextendr};

#[derive(ExternalPtr)]
pub struct Celsius(pub f64);

#[miniextendr(s7)]
impl Celsius {
    pub fn new(value: f64) -> Self {
        Self(value)
    }
}

#[cfg(any())]
#[derive(ExternalPtr)]
pub struct Gone(pub f64);

#[cfg(any())]
#[miniextendr(s7)]
impl Gone {
    pub fn new(value: f64) -> Self {
        Self(value)
    }
}
