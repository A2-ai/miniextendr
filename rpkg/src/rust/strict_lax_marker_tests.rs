//! Per-value strict and coercing conversions (#1214).

use miniextendr_api::prelude::*;

#[miniextendr(noexport, no_strict, no_coerce)]
pub fn policy_mixed(a: Lax<u16>, b: Strict<i64>, c: f64) -> bool {
    *a == 2 && *b == 3 && c > 4.0
}

#[miniextendr(noexport, strict, no_coerce)]
pub fn policy_markers(a: Lax<i32>, b: Lax<i64>, c: Checked<Strict<i64>>) -> i64 {
    i64::from(*a) + *b + **c
}

#[miniextendr(noexport, strict, coerce)]
pub fn policy_flags(
    #[miniextendr(no_strict)] x: i64,
    #[miniextendr(no_coerce, formal = "other.value")] y: i32,
    #[miniextendr(coerce)] z: i64,
) -> i64 {
    x + i64::from(y) + z
}

#[miniextendr(noexport, no_strict, no_coerce)]
pub fn policy_omitted(x: Missing<Strict<i64>>, y: Missing<Lax<i32>>) -> i64 {
    x.map(Strict::into_inner).unwrap_or(10) + i64::from(y.map(Lax::into_inner).unwrap_or(20))
}

#[miniextendr(noexport, no_strict)]
pub fn policy_optional(x: Strict<Option<i64>>) -> Strict<Option<i64>> {
    x
}

#[miniextendr(noexport, no_strict)]
pub fn policy_optional_vec(#[miniextendr(strict)] x: Vec<Option<u64>>) -> Strict<Vec<Option<u64>>> {
    Strict::new(x)
}

#[miniextendr(noexport, no_strict)]
pub fn policy_return(x: i64) -> Strict<i64> {
    Strict(x)
}

#[miniextendr(noexport, no_strict)]
pub fn policy_batch(x: Strict<Vec<i64>>) -> Strict<Vec<i64>> {
    x
}

#[derive(ExternalPtr)]
pub struct PolicyProbe;

#[miniextendr(r6, noexport, strict)]
impl PolicyProbe {
    pub fn new() -> Self {
        Self
    }

    #[miniextendr(no_strict, no_coerce, strict(x), coerce(y))]
    pub fn add(&self, x: i64, y: i32) -> Strict<i64> {
        Strict(x + i64::from(y))
    }

    #[miniextendr(coerce, no_coerce(y))]
    pub fn markers(&self, x: Lax<i64>, y: i32) -> i64 {
        *x + i64::from(y)
    }
}

#[miniextendr]
pub trait PolicyOperation {
    fn total(&self, x: i64, y: i32) -> i64;
}

#[miniextendr(r6, noexport)]
impl PolicyOperation for PolicyProbe {
    #[miniextendr(no_strict, no_coerce, strict(first), coerce(second))]
    fn total(&self, first: i64, second: i32) -> i64 {
        first + i64::from(second)
    }
}
