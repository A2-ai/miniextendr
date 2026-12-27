//! The parent classes.
use miniextendr_api::{ExternalPtr, miniextendr};

#[derive(ExternalPtr)]
pub struct Shape;

pub type Alias = Shape;

#[miniextendr(s7(abstract), class = "RShape")]
impl Shape {
    pub fn new() -> Self {
        Self
    }
}

#[derive(ExternalPtr)]
pub struct Animal(f64);

/// An animal.
/// @param times How often.
#[miniextendr(r6, class = "RAnimal")]
impl Animal {
    pub fn new(volume: f64) -> Self {
        Self(volume)
    }
    /// Speak.
    pub fn speak(&self, times: f64) -> f64 {
        self.0 * times
    }
}
