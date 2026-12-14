//! Safe scalar distributions from R's `Rmath.h`.
//!
//! These functions call the routines linked into R and need no Cargo feature
//! or RNG state. They preserve R's handling of NA, NaN and infinities.
//! Domain errors produce the scalar routine's NaN without the "NaNs produced"
//! warning added by the vectorised `stats` functions.
//!
//! The flags select R's own tail and log-scale algorithms. For example, the
//! upper tail at 40 underflows on the probability scale, yet its log is finite.
//!
//! ```no_run
//! use miniextendr_api::rmath::{pnorm, qnorm};
//!
//! // On R's main thread, for example inside a #[miniextendr] function.
//! let log_upper = pnorm(40.0, 0.0, 1.0, false, true);
//! assert!(log_upper.is_finite() && log_upper < -800.0);
//! let x = qnorm(log_upper, 0.0, 1.0, false, true);
//! assert!((x - 40.0).abs() < 1e-12);
//! ```
//!
//! # R conditions
//!
//! Each call protects its Rust caller against R non-local exits. Inside a
//! `#[miniextendr]` function, R handlers see native warnings. If a handler
//! exits or `options(warn = 2)` promotes a warning to an error, Rust
//! destructors run before R resumes that exit.
//!
//! # Panics
//!
//! Calling from outside R's main thread or before runtime initialization
//! panics. In a standalone embedding without a miniextendr unwind boundary,
//! an R error becomes a Rust panic.

use crate::sys;
use crate::unwind_protect::call_r_callback;
use crate::with_r_thread;

/// Keep the unwind guard immediately around the scalar operation. An outer
/// entry-point guard alone would let an R exit skip the caller's destructors.
///
/// # Safety
///
/// Run on R's main thread. The callback must have no live destructors or
/// unrooted R values across the C call.
unsafe fn scalar(call: impl FnOnce() -> f64 + Copy) -> f64 {
    unsafe { call_r_callback(call) }.unwrap_or_else(|err| panic!("Rmath call failed: {err}"))
}

/// Normal density at `x`, or its natural logarithm when `give_log` is true.
/// A negative `sd` gives NaN without warning.
pub fn dnorm(x: f64, mean: f64, sd: f64, give_log: bool) -> f64 {
    // SAFETY: the thread is checked and the callback only uses scalars.
    with_r_thread(|| unsafe { scalar(|| sys::Rf_dnorm4_unchecked(x, mean, sd, give_log.into())) })
}

/// Normal probability `P(X <= q)`, or `P(X > q)` when `lower_tail` is false.
/// Set `log_p` to receive the natural logarithm of the selected probability.
/// A negative `sd` gives NaN without warning.
pub fn pnorm(q: f64, mean: f64, sd: f64, lower_tail: bool, log_p: bool) -> f64 {
    // SAFETY: the thread is checked and the callback only uses scalars.
    with_r_thread(|| unsafe {
        scalar(|| sys::Rf_pnorm5_unchecked(q, mean, sd, lower_tail.into(), log_p.into()))
    })
}

/// Normal quantile for a lower- or upper-tail probability `p`.
/// When `log_p` is true, supply the natural logarithm of that probability.
/// Out-of-range probabilities give NaN without warning. R handles the
/// endpoints first, so negative `sd` gives NaN only for interior probabilities.
pub fn qnorm(p: f64, mean: f64, sd: f64, lower_tail: bool, log_p: bool) -> f64 {
    // SAFETY: the thread is checked and the callback only uses scalars.
    with_r_thread(|| unsafe {
        scalar(|| sys::Rf_qnorm5_unchecked(p, mean, sd, lower_tail.into(), log_p.into()))
    })
}

/// Central chi-squared quantile with `df` degrees of freedom.
/// `lower_tail` and `log_p` have the same meaning as in [`qnorm`].
/// Out-of-range probabilities give NaN without warning. R handles the
/// endpoints first, so negative `df` gives NaN only for interior probabilities.
pub fn qchisq(p: f64, df: f64, lower_tail: bool, log_p: bool) -> f64 {
    // SAFETY: the thread is checked and the callback only uses scalars.
    with_r_thread(|| unsafe {
        scalar(|| sys::Rf_qchisq_unchecked(p, df, lower_tail.into(), log_p.into()))
    })
}

#[cfg(test)]
mod tests;
