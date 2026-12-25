//! S7 classes that name the classes of `temperatures.rs`, a later file.
use miniextendr_api::{ConvertFrom, ConvertTo, ExternalPtr, SEXP, miniextendr};

use super::temperatures::Celsius;

#[derive(ExternalPtr)]
pub struct NamedKelvin(f64);

#[miniextendr(s7)]
impl NamedKelvin {
    #[miniextendr(s7(convert_from = "Celsius"))]
    pub fn from_celsius(source: &Celsius) -> Self {
        Self(source.0 + 273.15)
    }
    #[miniextendr(s7(convert_to = "Celsius"))]
    pub fn to_celsius(&self) -> Celsius {
        Celsius(self.0 - 273.15)
    }
}

#[derive(ExternalPtr)]
pub struct TypedKelvin(f64);

#[miniextendr(s7)]
impl TypedKelvin {
    pub fn from_celsius(source: &Celsius) -> ConvertFrom<Self> {
        ConvertFrom(Self(source.0 + 273.15))
    }
    pub fn to_celsius(&self) -> ConvertTo<Celsius> {
        ConvertTo(Celsius(self.0 - 273.15))
    }
}

/// Classes only a string can name: one of another package, and one whose impl
/// block isn't compiled.
#[derive(ExternalPtr)]
pub struct Adapter(f64);

#[miniextendr(s7)]
impl Adapter {
    #[miniextendr(s7(convert_from = "otherpkg::Thermometer"))]
    pub fn from_thermometer(source: SEXP) -> Self {
        let _ = source;
        Self(0.0)
    }
    #[miniextendr(s7(convert_to = "otherpkg::Thermometer"))]
    pub fn to_thermometer(&self) -> Celsius {
        Celsius(self.0)
    }
    #[miniextendr(s7(convert_from = "Gone"))]
    pub fn from_gone(source: SEXP) -> Self {
        let _ = source;
        Self(0.0)
    }
}

#[derive(ExternalPtr)]
pub struct Hot(f64);

#[miniextendr(s7)]
impl Hot {
    pub fn to_cold(&self) -> ConvertTo<Cold> {
        ConvertTo(Cold(-self.0))
    }
}

#[derive(ExternalPtr)]
pub struct Cold(f64);

#[miniextendr(s7)]
impl Cold {
    #[miniextendr(s7(convert_to = "Hot"))]
    pub fn to_hot(&self) -> Hot {
        Hot(-self.0)
    }
}

/// A class with a property of a class of a later file.
#[derive(ExternalPtr)]
pub struct Forecast(f64);

#[miniextendr(s7)]
impl Forecast {
    pub fn new(high: f64) -> Self {
        Self(high)
    }
    #[miniextendr(s7(getter))]
    pub fn high(&self) -> Celsius {
        Celsius(self.0)
    }
    #[miniextendr(s7(dispatch = "x, other"))]
    pub fn warmer(&self, other: &Celsius) -> bool {
        self.0 > other.0
    }
}

#[miniextendr]
pub trait Reading {
    fn reading(&self) -> f64;
}

#[miniextendr(s7)]
impl Reading for Forecast {
    fn reading(&self) -> f64 {
        self.0
    }
}

#[derive(ExternalPtr)]
pub struct Left(f64);

#[miniextendr(s7)]
impl Left {
    #[miniextendr(s7(getter))]
    pub fn right(&self) -> Right {
        Right(self.0)
    }
}

#[derive(ExternalPtr)]
pub struct Right(f64);

#[miniextendr(s7)]
impl Right {
    #[miniextendr(s7(getter))]
    pub fn left(&self) -> Left {
        Left(self.0)
    }
}

#[derive(ExternalPtr)]
pub struct Node(f64);

#[miniextendr(s7)]
impl Node {
    #[miniextendr(s7(getter))]
    pub fn next_node(&self) -> Node {
        Node(self.0)
    }
}
