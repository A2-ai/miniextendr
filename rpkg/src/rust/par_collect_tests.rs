//! `ParCollectR::collect_r`: a parallel iterator written straight into a new
//! R vector.

use miniextendr_api::rayon_bridge::{ParCollectR, rayon::prelude::*};
use miniextendr_api::{SEXP, miniextendr};

/// Square roots, computed in parallel.
/// @param x A double vector.
#[miniextendr]
pub fn par_collect_sqrt(x: &[f64]) -> SEXP {
    x.par_iter().map(|v| v.sqrt()).collect_r()
}

/// `x` paired with its 1-based positions, computed in parallel: `x[i] * i`.
/// @param x An integer vector.
#[miniextendr]
pub fn par_collect_weighted(x: &[i32]) -> SEXP {
    x.par_iter()
        .enumerate()
        .map(|(i, &v)| f64::from(v) * (i + 1) as f64)
        .collect_r()
}
