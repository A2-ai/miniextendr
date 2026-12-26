//! S7 classes that name a class the wrappers file defines after them (#3023).
//! `S7Celsius` is in `s7_tests.rs`, a later file than this one.

use crate::s7_tests::S7Celsius;
use miniextendr_api::{ConvertFrom, ConvertTo, ExternalPtr, miniextendr};

// region: conversions

#[derive(ExternalPtr)]
pub struct EarlyKelvin {
    value: f64,
}

/// @noRd
#[miniextendr(s7, noexport)]
impl EarlyKelvin {
    pub fn new(value: f64) -> Self {
        Self { value }
    }

    pub fn early_degrees(&self) -> f64 {
        self.value
    }

    #[miniextendr(s7(convert_from = "S7Celsius"))]
    pub fn from_celsius(source: &S7Celsius) -> Self {
        Self::new(source.value() + 273.15)
    }

    #[miniextendr(s7(convert_to = "S7Celsius"))]
    pub fn to_celsius(&self) -> S7Celsius {
        S7Celsius::new(self.value - 273.15)
    }

    #[miniextendr(s7(convert_to = "EarlyRankine"))]
    pub fn to_rankine(&self) -> EarlyRankine {
        EarlyRankine::new(self.value * 1.8)
    }
}

#[derive(ExternalPtr)]
pub struct EarlyRankine {
    value: f64,
}

/// @noRd
#[miniextendr(s7, noexport)]
impl EarlyRankine {
    pub fn new(value: f64) -> Self {
        Self { value }
    }

    pub fn early_degrees(&self) -> f64 {
        self.value
    }

    pub fn from_celsius(source: &S7Celsius) -> ConvertFrom<Self> {
        ConvertFrom(Self::new((source.value() + 273.15) * 1.8))
    }

    pub fn to_celsius(&self) -> ConvertTo<S7Celsius> {
        ConvertTo(S7Celsius::new(self.value / 1.8 - 273.15))
    }

    /// The way back from `EarlyKelvin`'s conversion to this class.
    pub fn to_kelvin(&self) -> ConvertTo<EarlyKelvin> {
        ConvertTo(EarlyKelvin::new(self.value / 1.8))
    }
}
// endregion

// region: properties

/// A property of a class of a later file, one of a class with a property of
/// this one, and one of its own class.
#[derive(ExternalPtr)]
pub struct EarlyForecast {
    high: f64,
}

/// @noRd
#[miniextendr(s7, noexport)]
impl EarlyForecast {
    pub fn new(high: f64) -> Self {
        Self { high }
    }

    #[miniextendr(s7(getter))]
    pub fn high(&self) -> S7Celsius {
        S7Celsius::new(self.high)
    }

    #[miniextendr(s7(getter))]
    pub fn station(&self) -> EarlyStation {
        EarlyStation { high: self.high }
    }

    #[miniextendr(s7(getter))]
    pub fn next_day(&self) -> EarlyForecast {
        Self::new(self.high + 1.0)
    }
}

#[derive(ExternalPtr)]
pub struct EarlyStation {
    high: f64,
}

/// @noRd
#[miniextendr(s7, noexport)]
impl EarlyStation {
    pub fn new(high: f64) -> Self {
        Self { high }
    }

    #[miniextendr(s7(getter))]
    pub fn forecast(&self) -> EarlyForecast {
        EarlyForecast::new(self.high)
    }
}
// endregion
