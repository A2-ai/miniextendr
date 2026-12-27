//! Fixtures for the safe `miniextendr_api::rmath` wrappers and the draws on
//! `RngGuard`.
//!
//! Most exports map one scalar routine over a numeric vector through
//! `.Call`, so the package build links the libR symbols (`Rf_dnorm4`, ...)
//! the way a downstream package would, and the testthat suite can compare
//! them with `stats::`. Arguments go to R unchanged: no `1 - p`, no
//! exponentiating log values. The Rust suite
//! (`miniextendr-api/tests/it/rmath.rs`) covers every routine; the ones here
//! are what needs an entry point: native warnings, interrupts and the state
//! an `rng` wrapper loads.

use miniextendr_api::{RngGuard, miniextendr, rmath};

/// Normal density through `Rf_dnorm4` (the C routine behind `stats::dnorm`).
/// @param x Numeric vector of quantiles.
/// @param mean Numeric scalar mean.
/// @param sd Numeric scalar standard deviation.
/// @param give_log Logical scalar: return the log density.
#[miniextendr]
pub fn rmath_dnorm(x: Vec<f64>, mean: f64, sd: f64, give_log: bool) -> Vec<f64> {
    x.into_iter()
        .map(|x| rmath::dnorm(x, mean, sd, give_log))
        .collect()
}

/// Normal distribution function through `Rf_pnorm5` (behind `stats::pnorm`).
/// @param q Numeric vector of quantiles.
/// @param mean Numeric scalar mean.
/// @param sd Numeric scalar standard deviation.
/// @param lower_tail Logical scalar: lower tail (`TRUE`) or upper tail (`FALSE`) probabilities.
/// @param log_p Logical scalar: probabilities are on the log scale.
#[miniextendr]
pub fn rmath_pnorm(q: Vec<f64>, mean: f64, sd: f64, lower_tail: bool, log_p: bool) -> Vec<f64> {
    q.into_iter()
        .map(|q| rmath::pnorm(q, mean, sd, lower_tail, log_p))
        .collect()
}

/// Normal quantile function through `Rf_qnorm5` (behind `stats::qnorm`).
/// @param p Numeric vector of probabilities (log probabilities if `log_p`).
/// @param mean Numeric scalar mean.
/// @param sd Numeric scalar standard deviation.
/// @param lower_tail Logical scalar: lower tail (`TRUE`) or upper tail (`FALSE`) probabilities.
/// @param log_p Logical scalar: probabilities are on the log scale.
#[miniextendr]
pub fn rmath_qnorm(p: Vec<f64>, mean: f64, sd: f64, lower_tail: bool, log_p: bool) -> Vec<f64> {
    p.into_iter()
        .map(|p| rmath::qnorm(p, mean, sd, lower_tail, log_p))
        .collect()
}

/// Central chi-squared quantile function through `Rf_qchisq` (behind
/// `stats::qchisq` without `ncp`).
/// @param p Numeric vector of probabilities (log probabilities if `log_p`).
/// @param df Numeric scalar degrees of freedom.
/// @param lower_tail Logical scalar: lower tail (`TRUE`) or upper tail (`FALSE`) probabilities.
/// @param log_p Logical scalar: probabilities are on the log scale.
#[miniextendr]
pub fn rmath_qchisq(p: Vec<f64>, df: f64, lower_tail: bool, log_p: bool) -> Vec<f64> {
    p.into_iter()
        .map(|p| rmath::qchisq(p, df, lower_tail, log_p))
        .collect()
}

/// Poisson density through `Rf_dpois` (behind `stats::dpois`). R warns about
/// a non-integer `x` in the C routine itself, not in the `stats` function.
/// @param x Numeric vector of counts.
/// @param lambda Numeric scalar mean.
/// @param give_log Logical scalar: return the log density.
#[miniextendr]
pub fn rmath_dpois(x: Vec<f64>, lambda: f64, give_log: bool) -> Vec<f64> {
    x.into_iter()
        .map(|x| rmath::dpois(x, lambda, give_log))
        .collect()
}

/// Gamma, binomial and Wilcoxon rank sum draws through `Rf_rgamma`,
/// `Rf_rbinom` and `Rf_rwilcox`: `n` of each, one kind after the other.
/// @param n Integer scalar number of draws of each kind.
#[miniextendr(rng)]
pub fn rmath_draws(n: i32, rng: &RngGuard) -> Vec<f64> {
    (0..n)
        .map(|_| rng.rgamma(2.5, 0.5))
        .chain((0..n).map(|_| rng.rbinom(40.0, 0.25)))
        .chain((0..n).map(|_| rng.rwilcox(6.0, 5.0)))
        .collect()
}

/// A multinomial draw through `Rf_rmultinom` (behind `stats::rmultinom`).
/// @param size Integer scalar number of objects.
/// @param prob Numeric vector of probabilities that sum to 1.
#[miniextendr(rng)]
pub fn rmath_rmultinom(size: i32, prob: Vec<f64>, rng: &RngGuard) -> Vec<i32> {
    let mut counts = vec![0; prob.len()];
    rng.rmultinom(size, &prob, &mut counts);
    counts
}

/// Writes its marker when it drops.
struct DropMarker<'a>(&'a str);

impl Drop for DropMarker<'_> {
    fn drop(&mut self) {
        std::fs::write(self.0, []).expect("create drop marker");
    }
}

// The parent sends SIGINT after we enter Rust. R checks for it while it counts,
// and the marker shows that the exit unwound this frame.
#[miniextendr(noexport)]
pub fn rmath_interrupted_psignrank(ready: &str, sent: &str, dropped: &str) -> f64 {
    let _marker = DropMarker(dropped);
    std::fs::write(ready, []).expect("create interrupt-test marker");
    let start = std::time::Instant::now();
    while !std::path::Path::new(sent).exists() {
        assert!(
            start.elapsed() < std::time::Duration::from_secs(30),
            "timed out waiting for SIGINT"
        );
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    rmath::psignrank(200.0, 40.0, true, false)
}
