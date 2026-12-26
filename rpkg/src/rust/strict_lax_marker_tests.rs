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
    #[miniextendr(no_coerce, r_name = "other.value")] y: i32,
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

#[miniextendr(noexport)]
pub fn policy_elements(x: Vec<Strict<i64>>) -> Vec<Strict<i64>> {
    x
}

// A later argument shows which element failures stop the wrapper before it
// is evaluated (#2830).
#[miniextendr(noexport)]
pub fn policy_elements_then(x: Vec<Strict<i64>>, y: i32) -> i64 {
    x.iter().map(|v| **v).sum::<i64>() + i64::from(y)
}

// A strict reader refuses logical and raw storage whatever the value, so
// the R guard refuses it too, before the later argument `y` is evaluated.
// One fixture per spelling: the markers, the parameter attribute and the
// function's `strict` (PolicyProbe::storage has the impl's).
#[miniextendr(noexport, no_strict)]
pub fn policy_storage_marker(
    x: Strict<i64>,
    ids: Strict<Vec<u64>>,
    maybe: Strict<Option<isize>>,
    y: i32,
) -> String {
    format!("{}:{}:{:?}:{y}", *x, ids.len(), *maybe)
}

#[miniextendr(noexport, no_strict)]
pub fn policy_storage_attr(
    #[miniextendr(strict)] x: u64,
    #[miniextendr(strict)] ids: Vec<Option<i64>>,
    y: i32,
) -> String {
    format!("{x}:{}:{y}", ids.len())
}

#[miniextendr(noexport, strict)]
pub fn policy_storage_fn(x: usize, ids: Vec<isize>, y: i32) -> String {
    format!("{x}:{}:{y}", ids.len())
}

#[miniextendr(noexport, no_strict, coerce)]
pub fn policy_optional_elements(x: Vec<Strict<Option<u64>>>) -> Vec<Strict<Option<u64>>> {
    x
}

// Exercise the direct (non-wrapper) paths in the same R session.
#[miniextendr(noexport)]
pub fn policy_direct_elements(x: SEXP) -> Result<SEXP, miniextendr_api::SexpError> {
    SEXP::try_from(Vec::<Strict<i64>>::try_from(x)?)
}

#[miniextendr(noexport)]
pub fn policy_direct_optional(x: SEXP) -> Result<SEXP, miniextendr_api::SexpError> {
    SEXP::try_from(Vec::<Strict<Option<u64>>>::try_from(x)?)
}

#[miniextendr(noexport)]
pub fn policy_direct_scalar(x: SEXP) -> Result<SEXP, miniextendr_api::SexpError> {
    SEXP::try_from(Strict::<isize>::try_from(x)?)
}

#[miniextendr(noexport)]
pub fn policy_direct_optional_scalar(x: SEXP) -> Result<SEXP, miniextendr_api::SexpError> {
    SEXP::try_from(Strict::<Option<usize>>::try_from(x)?)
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

    #[miniextendr(coerce, no_strict, r_name(x = "wide.values"))]
    pub fn checked_elements(&self, x: Checked<Vec<Strict<i64>>>) -> Vec<Strict<i64>> {
        x.into_inner()
    }

    /// The impl's `strict`: logical and raw storage stop the wrapper before
    /// `y` is evaluated.
    pub fn storage(&self, x: i64, ids: Vec<u64>, y: i32) -> String {
        format!("{x}:{}:{y}", ids.len())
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
