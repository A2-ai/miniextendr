//! Fixtures for the limits of number arguments: `range` and `finite`, on
//! functions, methods and trait methods, and the `InRange` / `Finite` types.

use std::ops::Bound::Excluded;

use miniextendr_api::convert::AsNumericVec;
use miniextendr_api::{Finite, InRange, Missing, NonNa, miniextendr};

const MAX_WORKERS: u32 = 24;

/// @param workers,level,lower Numbers with limits.
#[miniextendr(noexport)]
pub fn limits_scalar(
    #[miniextendr(range = 1..=MAX_WORKERS)] workers: u32,
    #[miniextendr(range = 0.0..=1.0, r_name = "conf.level", default = "0.95")] level: f64,
    #[miniextendr(finite, default = "NULL")] lower: Option<f64>,
) -> f64 {
    f64::from(workers) + level + lower.unwrap_or(0.0)
}

/// @param seed,by,at Numbers with limits.
#[miniextendr(noexport)]
pub fn limits_open(
    #[miniextendr(range = ..=9_007_199_254_740_992)] seed: u64,
    #[miniextendr(range = 0.0.., finite)] by: Missing<f64>,
    #[miniextendr(range = 0.0..1.0)] at: AsNumericVec,
) -> f64 {
    seed as f64 + by.unwrap_or(0.0) + at.0.len() as f64
}

/// @param xs,n Numbers with limits.
#[miniextendr(noexport)]
pub fn limits_vector(
    #[miniextendr(finite)] xs: &[f64],
    #[miniextendr(range = 1..=3)] n: Vec<i32>,
) -> f64 {
    xs.iter().sum::<f64>() + f64::from(n.iter().sum::<i32>())
}

/// @param workers,level,lower,xs Numbers with limits.
#[miniextendr(noexport)]
pub fn limits_typed(
    workers: InRange<u32, 1, 24>,
    level: InRange<f64, 0, 1>,
    lower: Finite<Option<f64>>,
    xs: NonNa<Finite<Vec<f64>>>,
) -> f64 {
    f64::from(*workers) + *level + lower.unwrap_or(0.0) + xs.iter().sum::<f64>()
}

/// @param level,workers,x Numbers with limits, some with their own message.
#[miniextendr(noexport)]
pub fn limits_message(
    #[miniextendr(range = (Excluded(0.0), Excluded(1.0)))] level: f64,
    #[miniextendr(range(1..=MAX_WORKERS, message = "`workers` must be from 1 to 24"))] workers: u32,
    #[miniextendr(
        range(0.0.., message = "`x` must not be negative"),
        finite(message = "`x` must be finite")
    )]
    x: Vec<f64>,
) -> f64 {
    level + f64::from(workers) + x.iter().sum::<f64>()
}

/// Limits on methods.
#[derive(miniextendr_api::ExternalPtr)]
pub struct LimitsPool {
    workers: u32,
}

#[miniextendr(r6, noexport)]
impl LimitsPool {
    /// @param workers How many.
    #[miniextendr(range(workers = 1..=24))]
    pub fn new(workers: u32) -> Self {
        Self { workers }
    }

    /// @param by,scale Numbers with limits.
    #[miniextendr(range(by = 1..), finite(scale))]
    pub fn grown(&self, by: i32, scale: f64) -> f64 {
        (f64::from(self.workers) + f64::from(by)) * scale
    }

    /// @param by,scale Numbers with limits and their own messages.
    #[miniextendr(
        range(by(1.., message = "grow by 1 or more")),
        finite(scale(message = "scale by a finite number"))
    )]
    pub fn stretched(&self, by: i32, scale: f64) -> f64 {
        self.grown(by, scale)
    }

    /// @param by A number with limits.
    pub fn shrunk(&self, by: InRange<i32, 0, 5>) -> i32 {
        i32::try_from(self.workers).unwrap_or(i32::MAX) - *by
    }
}

/// Limits on a trait's method.
#[miniextendr]
pub trait LimitsResize {
    /// The size after a resize.
    fn resized(&self, to: i32) -> i32;
}

#[miniextendr(r6, noexport)]
impl LimitsResize for LimitsPool {
    #[miniextendr(range(to = 1..=24))]
    fn resized(&self, to: i32) -> i32 {
        to
    }
}
