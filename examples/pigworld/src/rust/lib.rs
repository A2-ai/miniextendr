//! pigworld: a simulation of pigs on an endless plane, for R.
//!
//! This file holds the package's entry point and its first exported function.
//! The simulation itself, an R class backed by a Rust struct, is in
//! `world.rs`.

use miniextendr_api::miniextendr;

mod world;

miniextendr_api::miniextendr_init!();

/// @title Distance between two points
/// @description The length of a straight line between two points on a plane.
/// @param x1,y1 Coordinates of the first point.
/// @param x2,y2 Coordinates of the second point.
/// @return The distance, a single number.
/// @examples
/// distance(0, 0, 3, 4)
#[miniextendr]
pub fn distance(x1: f64, y1: f64, x2: f64, y2: f64) -> f64 {
    ((x1 - x2).powi(2) + (y1 - y2).powi(2)).sqrt()
}
