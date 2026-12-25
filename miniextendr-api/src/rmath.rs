//! Safe scalar functions from R's `Rmath.h`: densities, probabilities and
//! quantiles, gamma, beta and Bessel functions, and R's numerical helpers.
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
//! # Names and arguments
//!
//! The functions have the names of `Rmath.h` and take the arguments of the R
//! function in its order, all of them. `R_pow`, `R_pow_di` and `Rtanpi` are
//! [`r_pow`], [`r_pow_di`] and [`tanpi`]. Three things differ from `stats`:
//!
//! - A distribution with an optional non-centrality parameter has two
//!   functions: [`dchisq`] and [`dnchisq`] are both `stats::dchisq`. So has the
//!   negative binomial distribution: [`dnbinom`] takes `prob` and
//!   [`dnbinom_mu`] takes `mu`.
//! - The gamma and exponential distributions take `scale`, not `rate`.
//! - [`ptukey`] and [`qtukey`] need `nranges`, which is 1 by default in R.
//!
//! R's `cospi()` and `sinpi()` are missing: where the C library has these
//! functions, R doesn't export its own.
//!
//! # Random draws
//!
//! Drawing needs R's RNG state, so the `r` functions are methods of
//! [`RngGuard`], which exists only while the state is loaded.
//! `rng.rgamma(2.0, 1.5)` draws what `rgamma(1, 2, scale = 1.5)` draws.
//!
//! # R conditions
//!
//! Each call protects its Rust caller against R non-local exits. Inside a
//! `#[miniextendr]` function, R handlers see native warnings. If a handler
//! exits or `options(warn = 2)` promotes a warning to an error, Rust
//! destructors run before R resumes that exit.
//!
//! R warns about lost precision or a search that didn't converge, about a
//! non-integer `x` in a discrete density such as [`dpois`], and about a
//! negative `x` in the Bessel functions. Long computations, such as
//! [`pnchisq`], [`qnbinom`] and [`psignrank`], check for a user interrupt, which
//! is an R exit like any other. A computation too large for the memory is an
//! R error.
//!
//! # Panics
//!
//! Calling from outside R's main thread or before runtime initialization
//! panics. In a standalone embedding without a miniextendr unwind boundary,
//! an R error becomes a Rust panic.

use crate::rng::RngGuard;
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
unsafe fn scalar<T>(call: impl FnOnce() -> T + Copy) -> T {
    unsafe { call_r_callback(call) }.unwrap_or_else(|err| panic!("Rmath call failed: {err}"))
}

/// Define safe functions: `fn name(args) -> type = <call of the C routine>;`.
macro_rules! rmath {
    ($(
        $(#[$doc:meta])*
        fn $name:ident($($arg:ident: $ty:ty),* $(,)?) -> $ret:ty = $call:expr;
    )*) => {$(
        $(#[$doc])*
        pub fn $name($($arg: $ty),*) -> $ret {
            // SAFETY: the thread is checked and the callback only uses scalars.
            with_r_thread(|| unsafe { scalar(|| $call) })
        }
    )*};
}

// region: Normal distribution

rmath! {
    /// Normal density at `x`, or its natural logarithm when `give_log` is true.
    /// A negative `sd` gives NaN without warning.
    fn dnorm(x: f64, mean: f64, sd: f64, give_log: bool) -> f64
        = sys::Rf_dnorm4_unchecked(x, mean, sd, give_log.into());

    /// Normal probability `P(X <= q)`, or `P(X > q)` when `lower_tail` is false.
    /// Set `log_p` to receive the natural logarithm of the selected probability.
    /// A negative `sd` gives NaN without warning.
    fn pnorm(q: f64, mean: f64, sd: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pnorm5_unchecked(q, mean, sd, lower_tail.into(), log_p.into());

    /// Normal quantile for a lower- or upper-tail probability `p`.
    /// When `log_p` is true, supply the natural logarithm of that probability.
    /// Out-of-range probabilities give NaN without warning. R handles the
    /// endpoints first, so negative `sd` gives NaN only for interior probabilities.
    fn qnorm(p: f64, mean: f64, sd: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qnorm5_unchecked(p, mean, sd, lower_tail.into(), log_p.into());
}

/// Both tails of the standard normal distribution: `(P(X <= x), P(X > x))`,
/// or their natural logarithms when `log_p` is true. One call costs about as
/// much as one [`pnorm`].
pub fn pnorm_both(x: f64, log_p: bool) -> (f64, f64) {
    let (mut lower, mut upper) = (0.0, 0.0);
    let (cum, ccum) = (&raw mut lower, &raw mut upper);
    // SAFETY: the thread is checked, and the callback only uses scalars and
    // two pointers to locals that outlive the call. `i_tail = 2` stores both.
    with_r_thread(|| unsafe {
        scalar(|| sys::Rf_pnorm_both_unchecked(x, cum, ccum, 2, log_p.into()));
    });
    (lower, upper)
}

// endregion

// region: Uniform distribution

rmath! {
    /// Uniform density at `x`, or its natural logarithm when `give_log` is
    /// true. Needs `min < max`, otherwise the result is NaN.
    fn dunif(x: f64, min: f64, max: f64, give_log: bool) -> f64
        = sys::Rf_dunif_unchecked(x, min, max, give_log.into());

    /// Uniform probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`dunif`]. `min == max` is a point mass there.
    fn punif(q: f64, min: f64, max: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_punif_unchecked(q, min, max, lower_tail.into(), log_p.into());

    /// Uniform quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dunif`].
    fn qunif(p: f64, min: f64, max: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qunif_unchecked(p, min, max, lower_tail.into(), log_p.into());
}

// endregion

// region: Gamma distribution

rmath! {
    /// Gamma density at `x`, or its natural logarithm when `give_log` is true.
    /// `scale` is 1 / `rate` of R's functions. A negative `shape`, or a `scale`
    /// that isn't positive, gives NaN.
    fn dgamma(x: f64, shape: f64, scale: f64, give_log: bool) -> f64
        = sys::Rf_dgamma_unchecked(x, shape, scale, give_log.into());

    /// Gamma probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`dgamma`].
    fn pgamma(q: f64, shape: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pgamma_unchecked(q, shape, scale, lower_tail.into(), log_p.into());

    /// Gamma quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dgamma`].
    fn qgamma(p: f64, shape: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qgamma_unchecked(p, shape, scale, lower_tail.into(), log_p.into());
}

// endregion

// region: Beta distribution

rmath! {
    /// Beta density at `x`, or its natural logarithm when `give_log` is true. A
    /// negative shape gives NaN.
    fn dbeta(x: f64, shape1: f64, shape2: f64, give_log: bool) -> f64
        = sys::Rf_dbeta_unchecked(x, shape1, shape2, give_log.into());

    /// Beta probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`dbeta`].
    fn pbeta(q: f64, shape1: f64, shape2: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pbeta_unchecked(q, shape1, shape2, lower_tail.into(), log_p.into());

    /// Beta quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dbeta`].
    fn qbeta(p: f64, shape1: f64, shape2: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qbeta_unchecked(p, shape1, shape2, lower_tail.into(), log_p.into());
}

// endregion

// region: Lognormal distribution

rmath! {
    /// Lognormal density at `x`, or its natural logarithm when `give_log` is
    /// true. `meanlog` and `sdlog` are the mean and standard deviation of the
    /// logarithm. A negative `sdlog` gives NaN.
    fn dlnorm(x: f64, meanlog: f64, sdlog: f64, give_log: bool) -> f64
        = sys::Rf_dlnorm_unchecked(x, meanlog, sdlog, give_log.into());

    /// Lognormal probability `P(X <= q)`, with the flags of [`pnorm`]. Takes
    /// the parameters of [`dlnorm`].
    fn plnorm(q: f64, meanlog: f64, sdlog: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_plnorm_unchecked(q, meanlog, sdlog, lower_tail.into(), log_p.into());

    /// Lognormal quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dlnorm`].
    fn qlnorm(p: f64, meanlog: f64, sdlog: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qlnorm_unchecked(p, meanlog, sdlog, lower_tail.into(), log_p.into());
}

// endregion

// region: Chi-squared distribution

rmath! {
    /// Chi-squared density at `x` with `df` degrees of freedom, or its natural
    /// logarithm when `give_log` is true. A negative `df` gives NaN.
    /// [`dnchisq`] takes a non-centrality parameter.
    fn dchisq(x: f64, df: f64, give_log: bool) -> f64
        = sys::Rf_dchisq_unchecked(x, df, give_log.into());

    /// Chi-squared probability `P(X <= q)`, with the flags of [`pnorm`]. A
    /// negative `df` gives NaN.
    fn pchisq(q: f64, df: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pchisq_unchecked(q, df, lower_tail.into(), log_p.into());

    /// Central chi-squared quantile with `df` degrees of freedom. `lower_tail`
    /// and `log_p` have the same meaning as in [`qnorm`]. Out-of-range
    /// probabilities give NaN without warning. R handles the endpoints first,
    /// so negative `df` gives NaN only for interior probabilities.
    fn qchisq(p: f64, df: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qchisq_unchecked(p, df, lower_tail.into(), log_p.into());
}

// endregion

// region: Non-central chi-squared distribution

rmath! {
    /// Non-central chi-squared density at `x`, or its natural logarithm when
    /// `give_log` is true. This is R's `dchisq()` with `ncp`. A negative or
    /// infinite parameter gives NaN.
    fn dnchisq(x: f64, df: f64, ncp: f64, give_log: bool) -> f64
        = sys::Rf_dnchisq_unchecked(x, df, ncp, give_log.into());

    /// Non-central chi-squared probability `P(X <= q)`, with the flags of
    /// [`pnorm`]. Takes the parameters of [`dnchisq`].
    fn pnchisq(q: f64, df: f64, ncp: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pnchisq_unchecked(q, df, ncp, lower_tail.into(), log_p.into());

    /// Non-central chi-squared quantile, with the flags of [`qnorm`]. Takes the
    /// parameters of [`dnchisq`].
    fn qnchisq(p: f64, df: f64, ncp: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qnchisq_unchecked(p, df, ncp, lower_tail.into(), log_p.into());
}

// endregion

// region: F distribution

rmath! {
    /// F density at `x`, or its natural logarithm when `give_log` is true.
    /// Degrees of freedom that aren't positive give NaN. [`dnf`] takes a
    /// non-centrality parameter.
    fn df(x: f64, df1: f64, df2: f64, give_log: bool) -> f64
        = sys::Rf_df_unchecked(x, df1, df2, give_log.into());

    /// F probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`df`].
    fn pf(q: f64, df1: f64, df2: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pf_unchecked(q, df1, df2, lower_tail.into(), log_p.into());

    /// F quantile, with the flags of [`qnorm`]. Takes the parameters of [`df`].
    fn qf(p: f64, df1: f64, df2: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qf_unchecked(p, df1, df2, lower_tail.into(), log_p.into());
}

// endregion

// region: Non-central F distribution

rmath! {
    /// Non-central F density at `x`, or its natural logarithm when `give_log`
    /// is true. This is R's `df()` with `ncp`. Degrees of freedom that aren't
    /// positive, or a negative or infinite `ncp`, give NaN.
    fn dnf(x: f64, df1: f64, df2: f64, ncp: f64, give_log: bool) -> f64
        = sys::Rf_dnf_unchecked(x, df1, df2, ncp, give_log.into());

    /// Non-central F probability `P(X <= q)`, with the flags of [`pnorm`].
    /// Takes the parameters of [`dnf`].
    fn pnf(q: f64, df1: f64, df2: f64, ncp: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pnf_unchecked(q, df1, df2, ncp, lower_tail.into(), log_p.into());

    /// Non-central F quantile, with the flags of [`qnorm`]. Takes the
    /// parameters of [`dnf`].
    fn qnf(p: f64, df1: f64, df2: f64, ncp: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qnf_unchecked(p, df1, df2, ncp, lower_tail.into(), log_p.into());
}

// endregion

// region: Student t distribution

rmath! {
    /// Student t density at `x`, or its natural logarithm when `give_log` is
    /// true. A `df` that isn't positive gives NaN. [`dnt`] takes a
    /// non-centrality parameter.
    fn dt(x: f64, df: f64, give_log: bool) -> f64
        = sys::Rf_dt_unchecked(x, df, give_log.into());

    /// Student t probability `P(X <= q)`, with the flags of [`pnorm`]. Takes
    /// the parameters of [`dt`].
    fn pt(q: f64, df: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pt_unchecked(q, df, lower_tail.into(), log_p.into());

    /// Student t quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dt`].
    fn qt(p: f64, df: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qt_unchecked(p, df, lower_tail.into(), log_p.into());
}

// endregion

// region: Non-central t distribution

rmath! {
    /// Non-central t density at `x`, or its natural logarithm when `give_log`
    /// is true. This is R's `dt()` with `ncp`. A `df` that isn't positive gives
    /// NaN.
    fn dnt(x: f64, df: f64, ncp: f64, give_log: bool) -> f64
        // The routine leaves the check of `ncp` to its R caller and would
        // return a number.
        = if ncp.is_nan() { x + df + ncp } else {
            sys::Rf_dnt_unchecked(x, df, ncp, give_log.into())
        };

    /// Non-central t probability `P(X <= q)`, with the flags of [`pnorm`].
    /// Takes the parameters of [`dnt`].
    fn pnt(q: f64, df: f64, ncp: f64, lower_tail: bool, log_p: bool) -> f64
        // The routine leaves all three checks to its R caller.
        = if q.is_nan() || df.is_nan() || ncp.is_nan() { q + df + ncp } else {
            sys::Rf_pnt_unchecked(q, df, ncp, lower_tail.into(), log_p.into())
        };

    /// Non-central t quantile, with the flags of [`qnorm`]. Takes the
    /// parameters of [`dnt`].
    fn qnt(p: f64, df: f64, ncp: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qnt_unchecked(p, df, ncp, lower_tail.into(), log_p.into());
}

// endregion

// region: Non-central beta distribution

rmath! {
    /// Non-central beta density at `x`, or its natural logarithm when
    /// `give_log` is true. This is R's `dbeta()` with `ncp`. A shape that isn't
    /// positive, a negative `ncp` or an infinite parameter gives NaN.
    fn dnbeta(x: f64, shape1: f64, shape2: f64, ncp: f64, give_log: bool) -> f64
        = sys::Rf_dnbeta_unchecked(x, shape1, shape2, ncp, give_log.into());

    /// Non-central beta probability `P(X <= q)`, with the flags of [`pnorm`].
    /// Takes the parameters of [`dnbeta`].
    fn pnbeta(q: f64, shape1: f64, shape2: f64, ncp: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pnbeta_unchecked(q, shape1, shape2, ncp, lower_tail.into(), log_p.into());

    /// Non-central beta quantile, with the flags of [`qnorm`]. Takes the
    /// parameters of [`dnbeta`].
    fn qnbeta(p: f64, shape1: f64, shape2: f64, ncp: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qnbeta_unchecked(p, shape1, shape2, ncp, lower_tail.into(), log_p.into());
}

// endregion

// region: Binomial distribution

rmath! {
    /// Binomial density at `x`, or its natural logarithm when `give_log` is
    /// true. A `size` that isn't a whole number of at least 0, or a `prob`
    /// outside `[0, 1]`, gives NaN.
    ///
    /// A non-integer `x` gives density 0 and R's warning "non-integer x".
    fn dbinom(x: f64, size: f64, prob: f64, give_log: bool) -> f64
        = sys::Rf_dbinom_unchecked(x, size, prob, give_log.into());

    /// Binomial probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`dbinom`]. A non-integer `size` also warns.
    fn pbinom(q: f64, size: f64, prob: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pbinom_unchecked(q, size, prob, lower_tail.into(), log_p.into());

    /// Binomial quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dbinom`].
    fn qbinom(p: f64, size: f64, prob: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qbinom_unchecked(p, size, prob, lower_tail.into(), log_p.into());

    /// The binomial density formula for real `x` and `n`, with `q` standing for
    /// `1 - p`. It checks nothing: outside `0 <= x <= n` it returns 0, and `p`
    /// and `q` are used as given.
    fn dbinom_raw(x: f64, n: f64, p: f64, q: f64, give_log: bool) -> f64
        = sys::Rf_dbinom_raw_unchecked(x, n, p, q, give_log.into());
}

// endregion

// region: Cauchy distribution

rmath! {
    /// Cauchy density at `x`, or its natural logarithm when `give_log` is true.
    /// A `scale` that isn't positive gives NaN.
    fn dcauchy(x: f64, location: f64, scale: f64, give_log: bool) -> f64
        = sys::Rf_dcauchy_unchecked(x, location, scale, give_log.into());

    /// Cauchy probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`dcauchy`].
    fn pcauchy(q: f64, location: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pcauchy_unchecked(q, location, scale, lower_tail.into(), log_p.into());

    /// Cauchy quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dcauchy`]. A zero `scale` gives `location`.
    fn qcauchy(p: f64, location: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qcauchy_unchecked(p, location, scale, lower_tail.into(), log_p.into());
}

// endregion

// region: Exponential distribution

rmath! {
    /// Exponential density at `x`, or its natural logarithm when `give_log` is
    /// true. `scale` is the mean, 1 / `rate` of R's functions. A `scale` that
    /// isn't positive gives NaN.
    fn dexp(x: f64, scale: f64, give_log: bool) -> f64
        = sys::Rf_dexp_unchecked(x, scale, give_log.into());

    /// Exponential probability `P(X <= q)`, with the flags of [`pnorm`]. Takes
    /// the parameters of [`dexp`].
    fn pexp(q: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pexp_unchecked(q, scale, lower_tail.into(), log_p.into());

    /// Exponential quantile, with the flags of [`qnorm`]. Takes the parameters
    /// of [`dexp`].
    fn qexp(p: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qexp_unchecked(p, scale, lower_tail.into(), log_p.into());
}

// endregion

// region: Geometric distribution

rmath! {
    /// Geometric density at `x`, or its natural logarithm when `give_log` is
    /// true. `x` counts the failures before the first success. A `prob` outside
    /// `(0, 1]` gives NaN.
    ///
    /// A non-integer `x` gives density 0 and R's warning "non-integer x".
    fn dgeom(x: f64, prob: f64, give_log: bool) -> f64
        = sys::Rf_dgeom_unchecked(x, prob, give_log.into());

    /// Geometric probability `P(X <= q)`, with the flags of [`pnorm`]. Takes
    /// the parameters of [`dgeom`].
    fn pgeom(q: f64, prob: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pgeom_unchecked(q, prob, lower_tail.into(), log_p.into());

    /// Geometric quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dgeom`].
    fn qgeom(p: f64, prob: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qgeom_unchecked(p, prob, lower_tail.into(), log_p.into());
}

// endregion

// region: Hypergeometric distribution

rmath! {
    /// Hypergeometric density at `x`, or its natural logarithm when `give_log`
    /// is true. `x` counts the white balls among `k` drawn from an urn with `m`
    /// white and `n` black ones. A negative or non-integer parameter, or
    /// `k > m + n`, gives NaN.
    ///
    /// A non-integer `x` gives density 0 and R's warning "non-integer x".
    fn dhyper(x: f64, m: f64, n: f64, k: f64, give_log: bool) -> f64
        = sys::Rf_dhyper_unchecked(x, m, n, k, give_log.into());

    /// Hypergeometric probability `P(X <= q)`, with the flags of [`pnorm`].
    /// Takes the parameters of [`dhyper`], rounded to whole numbers.
    fn phyper(q: f64, m: f64, n: f64, k: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_phyper_unchecked(q, m, n, k, lower_tail.into(), log_p.into());

    /// Hypergeometric quantile, with the flags of [`qnorm`]. Takes the
    /// parameters of [`dhyper`], rounded to whole numbers.
    fn qhyper(p: f64, m: f64, n: f64, k: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qhyper_unchecked(p, m, n, k, lower_tail.into(), log_p.into());
}

// endregion

// region: Negative binomial distribution

rmath! {
    /// Negative binomial density at `x`, or its natural logarithm when
    /// `give_log` is true. `x` counts the failures before `size` successes. A
    /// negative `size`, or a `prob` outside `(0, 1]`, gives NaN.
    ///
    /// A non-integer `x` gives density 0 and R's warning "non-integer x".
    fn dnbinom(x: f64, size: f64, prob: f64, give_log: bool) -> f64
        = sys::Rf_dnbinom_unchecked(x, size, prob, give_log.into());

    /// Negative binomial probability `P(X <= q)`, with the flags of [`pnorm`].
    /// Takes the parameters of [`dnbinom`].
    fn pnbinom(q: f64, size: f64, prob: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pnbinom_unchecked(q, size, prob, lower_tail.into(), log_p.into());

    /// Negative binomial quantile, with the flags of [`qnorm`]. Takes the
    /// parameters of [`dnbinom`].
    fn qnbinom(p: f64, size: f64, prob: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qnbinom_unchecked(p, size, prob, lower_tail.into(), log_p.into());
}

// endregion

// region: Negative binomial distribution by its mean

rmath! {
    /// Negative binomial density at `x`, or its natural logarithm when
    /// `give_log` is true. This is R's `dnbinom()` with `mu`: `size` is the
    /// dispersion and `mu` the mean. A negative parameter gives NaN.
    ///
    /// A non-integer `x` gives density 0 and R's warning "non-integer x".
    fn dnbinom_mu(x: f64, size: f64, mu: f64, give_log: bool) -> f64
        = sys::Rf_dnbinom_mu_unchecked(x, size, mu, give_log.into());

    /// Negative binomial probability `P(X <= q)`, with the flags of [`pnorm`].
    /// Takes the parameters of [`dnbinom_mu`].
    fn pnbinom_mu(q: f64, size: f64, mu: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pnbinom_mu_unchecked(q, size, mu, lower_tail.into(), log_p.into());

    /// Negative binomial quantile, with the flags of [`qnorm`]. Takes the
    /// parameters of [`dnbinom_mu`].
    fn qnbinom_mu(p: f64, size: f64, mu: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qnbinom_mu_unchecked(p, size, mu, lower_tail.into(), log_p.into());
}

// endregion

// region: Poisson distribution

rmath! {
    /// Poisson density at `x`, or its natural logarithm when `give_log` is
    /// true. A negative `lambda` gives NaN.
    ///
    /// A non-integer `x` gives density 0 and R's warning "non-integer x".
    fn dpois(x: f64, lambda: f64, give_log: bool) -> f64
        = sys::Rf_dpois_unchecked(x, lambda, give_log.into());

    /// Poisson probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`dpois`].
    fn ppois(q: f64, lambda: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_ppois_unchecked(q, lambda, lower_tail.into(), log_p.into());

    /// Poisson quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dpois`].
    fn qpois(p: f64, lambda: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qpois_unchecked(p, lambda, lower_tail.into(), log_p.into());

    /// The Poisson density formula for real `x`, without the checks of
    /// [`dpois`]. Needs `lambda >= 0`.
    fn dpois_raw(x: f64, lambda: f64, give_log: bool) -> f64
        = sys::Rf_dpois_raw_unchecked(x, lambda, give_log.into());
}

// endregion

// region: Weibull distribution

rmath! {
    /// Weibull density at `x`, or its natural logarithm when `give_log` is
    /// true. A parameter that isn't positive gives NaN.
    fn dweibull(x: f64, shape: f64, scale: f64, give_log: bool) -> f64
        = sys::Rf_dweibull_unchecked(x, shape, scale, give_log.into());

    /// Weibull probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`dweibull`].
    fn pweibull(q: f64, shape: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_pweibull_unchecked(q, shape, scale, lower_tail.into(), log_p.into());

    /// Weibull quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dweibull`].
    fn qweibull(p: f64, shape: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qweibull_unchecked(p, shape, scale, lower_tail.into(), log_p.into());
}

// endregion

// region: Logistic distribution

rmath! {
    /// Logistic density at `x`, or its natural logarithm when `give_log` is
    /// true. A `scale` that isn't positive gives NaN.
    fn dlogis(x: f64, location: f64, scale: f64, give_log: bool) -> f64
        = sys::Rf_dlogis_unchecked(x, location, scale, give_log.into());

    /// Logistic probability `P(X <= q)`, with the flags of [`pnorm`]. Takes the
    /// parameters of [`dlogis`].
    fn plogis(q: f64, location: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_plogis_unchecked(q, location, scale, lower_tail.into(), log_p.into());

    /// Logistic quantile, with the flags of [`qnorm`]. Takes the parameters of
    /// [`dlogis`]. A zero `scale` gives `location`.
    fn qlogis(p: f64, location: f64, scale: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qlogis_unchecked(p, location, scale, lower_tail.into(), log_p.into());
}

// endregion

// region: Studentized range distribution

rmath! {
    /// Studentized range probability `P(X <= q)`, with the flags of [`pnorm`]:
    /// the largest of `nranges` ranges, each over `nmeans` means, with `df`
    /// degrees of freedom for the standard error. `nranges` is 1 for R's
    /// default. The arguments are in the order of `stats::ptukey`, not of the C
    /// routine. `nmeans < 2`, `df < 2` or `nranges < 1` gives NaN.
    fn ptukey(q: f64, nmeans: f64, df: f64, nranges: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_ptukey_unchecked(q, nranges, nmeans, df, lower_tail.into(), log_p.into());

    /// Studentized range quantile, with the flags of [`qnorm`]. Takes the
    /// parameters of [`ptukey`]. R's search stops at a tolerance of 0.0001.
    fn qtukey(p: f64, nmeans: f64, df: f64, nranges: f64, lower_tail: bool, log_p: bool) -> f64
        = sys::Rf_qtukey_unchecked(p, nranges, nmeans, df, lower_tail.into(), log_p.into());
}

// endregion

// region: Wilcoxon distributions

/// Frees R's table of counts when it drops: after a return, and while an R exit
/// (an error, an interrupt) unwinds.
///
/// The Wilcoxon functions count into memory that R allocates outside its
/// garbage collector and keeps for the next call. `stats` frees it in
/// `on.exit()`. Keeping it for a loop would be faster but isn't safe: R 4.6.1
/// answers from the counts of the previous sample when a smaller one follows
/// (`pwilcox(c(40, 8), c(9, 4), c(9, 4))` gets its second value wrong).
struct FreeCounts;

impl Drop for FreeCounts {
    fn drop(&mut self) {
        // SAFETY: the functions below make one on R's main thread. Both
        // routines only free memory: they raise no R condition.
        unsafe {
            sys::wilcox_free_unchecked();
            sys::signrank_free_unchecked();
        }
    }
}

/// Wilcoxon rank sum density at `x`, or its natural logarithm when `give_log`
/// is true. `m` and `n` are the two sample sizes, rounded to whole numbers. A
/// size below 1 gives NaN. A non-integer `x` gives density 0.
///
/// Each call counts the arrangements anew and frees the counts, as one call of
/// the R function does. For many values at one large sample size, a single
/// call of the vectorised R function counts once.
pub fn dwilcox(x: f64, m: f64, n: f64, give_log: bool) -> f64 {
    with_r_thread(|| {
        let _counts = FreeCounts;
        // SAFETY: the thread is checked and the callback only uses scalars.
        unsafe { scalar(|| sys::Rf_dwilcox_unchecked(x, m, n, give_log.into())) }
    })
}

/// Wilcoxon rank sum probability `P(X <= q)`, with the flags of [`pnorm`].
/// Takes the parameters of [`dwilcox`] and counts as it does.
pub fn pwilcox(q: f64, m: f64, n: f64, lower_tail: bool, log_p: bool) -> f64 {
    with_r_thread(|| {
        let _counts = FreeCounts;
        // SAFETY: the thread is checked and the callback only uses scalars.
        unsafe { scalar(|| sys::Rf_pwilcox_unchecked(q, m, n, lower_tail.into(), log_p.into())) }
    })
}

/// Wilcoxon rank sum quantile, with the flags of [`qnorm`]. Takes the
/// parameters of [`dwilcox`] and counts as it does.
pub fn qwilcox(p: f64, m: f64, n: f64, lower_tail: bool, log_p: bool) -> f64 {
    with_r_thread(|| {
        let _counts = FreeCounts;
        // SAFETY: the thread is checked and the callback only uses scalars.
        unsafe { scalar(|| sys::Rf_qwilcox_unchecked(p, m, n, lower_tail.into(), log_p.into())) }
    })
}

/// Wilcoxon signed rank density at `x`, or its natural logarithm when
/// `give_log` is true. `n` is the sample size, rounded to a whole number. A
/// size below 1 gives NaN. A non-integer `x` gives density 0.
///
/// Each call counts the arrangements anew and frees the counts, as one call of
/// the R function does. For many values at one large sample size, a single
/// call of the vectorised R function counts once.
pub fn dsignrank(x: f64, n: f64, give_log: bool) -> f64 {
    with_r_thread(|| {
        let _counts = FreeCounts;
        // SAFETY: the thread is checked and the callback only uses scalars.
        unsafe { scalar(|| sys::Rf_dsignrank_unchecked(x, n, give_log.into())) }
    })
}

/// Wilcoxon signed rank probability `P(X <= q)`, with the flags of [`pnorm`].
/// Takes the parameters of [`dsignrank`] and counts as it does.
pub fn psignrank(q: f64, n: f64, lower_tail: bool, log_p: bool) -> f64 {
    with_r_thread(|| {
        let _counts = FreeCounts;
        // SAFETY: the thread is checked and the callback only uses scalars.
        unsafe { scalar(|| sys::Rf_psignrank_unchecked(q, n, lower_tail.into(), log_p.into())) }
    })
}

/// Wilcoxon signed rank quantile, with the flags of [`qnorm`]. Takes the
/// parameters of [`dsignrank`] and counts as it does.
pub fn qsignrank(p: f64, n: f64, lower_tail: bool, log_p: bool) -> f64 {
    with_r_thread(|| {
        let _counts = FreeCounts;
        // SAFETY: the thread is checked and the callback only uses scalars.
        unsafe { scalar(|| sys::Rf_qsignrank_unchecked(p, n, lower_tail.into(), log_p.into())) }
    })
}

// endregion

// region: Gamma, beta and related functions

rmath! {
    /// The gamma function: R's `gamma(x)`. NaN at 0 and the negative whole
    /// numbers. Close to a negative whole number R warns that full precision
    /// may not have been achieved.
    fn gammafn(x: f64) -> f64
        = sys::Rf_gammafn_unchecked(x);

    /// Natural logarithm of the absolute value of the gamma function: R's
    /// `lgamma(x)`. Infinite at 0 and the negative whole numbers.
    /// [`lgammafn_sign`] also gives the sign.
    fn lgammafn(x: f64) -> f64
        = sys::Rf_lgammafn_unchecked(x);

    /// The derivative of order `deriv` of the [`digamma`] function: R's
    /// `psigamma(x, deriv)`. `deriv` is rounded. A negative one gives NaN, and
    /// so does one above 100, with a warning.
    fn psigamma(x: f64, deriv: f64) -> f64
        // The routine casts `deriv` to an integer, and a NaN is 0 on arm64.
        = if deriv.is_nan() { x + deriv } else { sys::Rf_psigamma_unchecked(x, deriv) };

    /// First derivative of [`lgammafn`]: R's `digamma(x)`.
    fn digamma(x: f64) -> f64
        = sys::Rf_digamma_unchecked(x);

    /// Second derivative of [`lgammafn`]: R's `trigamma(x)`.
    fn trigamma(x: f64) -> f64
        = sys::Rf_trigamma_unchecked(x);

    /// Third derivative of [`lgammafn`]: R's `psigamma(x, 2)`.
    fn tetragamma(x: f64) -> f64
        = sys::Rf_tetragamma_unchecked(x);

    /// Fourth derivative of [`lgammafn`]: R's `psigamma(x, 3)`.
    fn pentagamma(x: f64) -> f64
        = sys::Rf_pentagamma_unchecked(x);

    /// The beta function: R's `beta(a, b)`. A negative argument gives NaN.
    fn beta(a: f64, b: f64) -> f64
        = sys::Rf_beta_unchecked(a, b);

    /// Natural logarithm of the beta function: R's `lbeta(a, b)`. A negative
    /// argument gives NaN.
    fn lbeta(a: f64, b: f64) -> f64
        = sys::Rf_lbeta_unchecked(a, b);

    /// Binomial coefficient: R's `choose(n, k)`, for any real `n`. A
    /// non-integer `k` is rounded, with a warning.
    fn choose(n: f64, k: f64) -> f64
        = sys::Rf_choose_unchecked(n, k);

    /// Natural logarithm of the absolute value of [`choose`]: R's
    /// `lchoose(n, k)`.
    fn lchoose(n: f64, k: f64) -> f64
        = sys::Rf_lchoose_unchecked(n, k);
}

/// [`lgammafn`] with the sign of the gamma function: `(lgamma(x), sign)`,
/// where `sign` is 1 or -1. `gamma(x)` is `sign * exp(lgamma(x))`.
pub fn lgammafn_sign(x: f64) -> (f64, i32) {
    let mut sign = 1;
    let sgn = &raw mut sign;
    // SAFETY: the thread is checked, and the callback only uses a scalar and
    // a pointer to a local that outlives the call.
    let value = with_r_thread(|| unsafe { scalar(|| sys::Rf_lgammafn_sign_unchecked(x, sgn)) });
    (value, sign)
}

// endregion

// region: Bessel functions

rmath! {
    /// Modified Bessel function of the first kind, of order `nu`: R's
    /// `besselI(x, nu, expon_scaled)`. `expon_scaled` multiplies the result by
    /// `exp(-x)`. A negative `x` gives NaN with a warning.
    fn bessel_i(x: f64, nu: f64, expon_scaled: bool) -> f64
        = sys::Rf_bessel_i_unchecked(x, nu, if expon_scaled { 2.0 } else { 1.0 });

    /// Bessel function of the first kind, of order `nu`: R's `besselJ(x, nu)`.
    /// A negative `x` gives NaN with a warning.
    fn bessel_j(x: f64, nu: f64) -> f64
        = sys::Rf_bessel_j_unchecked(x, nu);

    /// Modified Bessel function of the third kind, of order `nu`: R's
    /// `besselK(x, nu, expon_scaled)`. `expon_scaled` multiplies the result by
    /// `exp(x)`. A negative `x` gives NaN with a warning.
    fn bessel_k(x: f64, nu: f64, expon_scaled: bool) -> f64
        = sys::Rf_bessel_k_unchecked(x, nu, if expon_scaled { 2.0 } else { 1.0 });

    /// Bessel function of the second kind, of order `nu`: R's `besselY(x, nu)`.
    /// A negative `x` gives NaN with a warning.
    fn bessel_y(x: f64, nu: f64) -> f64
        = sys::Rf_bessel_y_unchecked(x, nu);
}

// endregion

// region: Accurate logarithms and powers

rmath! {
    /// `log(1 + x) - x`, accurate for small `x`.
    fn log1pmx(x: f64) -> f64
        = sys::Rf_log1pmx_unchecked(x);

    /// `log(1 + exp(x))`, without overflow for large `x`.
    fn log1pexp(x: f64) -> f64
        = sys::Rf_log1pexp_unchecked(x);

    /// `log(1 - exp(-x))` for `x > 0`, accurate for small and large `x`. For a
    /// log probability `lp`, `log1mexp(-lp)` is the log of its complement.
    fn log1mexp(x: f64) -> f64
        = sys::Rf_log1mexp_unchecked(x);

    /// `lgamma(1 + x)`, accurate for small `x`.
    fn lgamma1p(x: f64) -> f64
        = sys::Rf_lgamma1p_unchecked(x);

    /// `(1 + x)^y`, accurate for small `x`.
    fn pow1p(x: f64, y: f64) -> f64
        = sys::Rf_pow1p_unchecked(x, y);

    /// `log(exp(logx) + exp(logy))`, without leaving the log scale.
    fn logspace_add(logx: f64, logy: f64) -> f64
        = sys::Rf_logspace_add_unchecked(logx, logy);

    /// `log(exp(logx) - exp(logy))`, without leaving the log scale. NaN when
    /// `logy > logx`.
    fn logspace_sub(logx: f64, logy: f64) -> f64
        = sys::Rf_logspace_sub_unchecked(logx, logy);

    /// `x^y` as R's `^` operator computes it: `1^y` and `x^0` are 1 even for
    /// NA.
    fn r_pow(x: f64, y: f64) -> f64
        = sys::R_pow_unchecked(x, y);

    /// `x^n` for an integer power, by repeated multiplication. `n = i32::MIN`
    /// is R's `NA_integer_` and gives NA.
    fn r_pow_di(x: f64, n: i32) -> f64
        = sys::R_pow_di_unchecked(x, n);
}

/// `log(sum(exp(logx)))`, without leaving the log scale. An empty slice gives
/// negative infinity, the log of an empty sum.
///
/// # Panics
///
/// When `logx` has more than `i32::MAX` elements.
pub fn logspace_sum(logx: &[f64]) -> f64 {
    let n = i32::try_from(logx.len()).expect("more than i32::MAX terms");
    let logx = logx.as_ptr();
    // SAFETY: the thread is checked, and `logx` is readable for `n` elements
    // for the whole call.
    with_r_thread(|| unsafe { scalar(|| sys::Rf_logspace_sum_unchecked(logx, n)) })
}

// endregion

// region: Rounding, comparison and trigonometric helpers

rmath! {
    /// R's `round(x, digits)`.
    fn fround(x: f64, digits: f64) -> f64
        = sys::Rf_fround_unchecked(x, digits);

    /// R's `signif(x, digits)`.
    fn fprec(x: f64, digits: f64) -> f64
        = sys::Rf_fprec_unchecked(x, digits);

    /// R's `trunc(x)`: towards zero.
    fn ftrunc(x: f64) -> f64
        = sys::Rf_ftrunc_unchecked(x);

    /// R's `sign(x)`: -1, 0 or 1. Unlike [`f64::signum`], zero gives 0.
    fn sign(x: f64) -> f64
        = sys::Rf_sign_unchecked(x);

    /// The absolute value of `x` with the sign of `y`. A zero `y` of either
    /// sign counts as positive, unlike in [`f64::copysign`].
    fn fsign(x: f64, y: f64) -> f64
        = sys::Rf_fsign_unchecked(x, y);

    /// The larger of `x` and `y`. NaN if either is NaN, unlike [`f64::max`].
    fn fmax2(x: f64, y: f64) -> f64
        = sys::Rf_fmax2_unchecked(x, y);

    /// The smaller of `x` and `y`. NaN if either is NaN, unlike [`f64::min`].
    fn fmin2(x: f64, y: f64) -> f64
        = sys::Rf_fmin2_unchecked(x, y);

    /// The larger of `x` and `y`. R's `NA_integer_` is not special: it is the
    /// smallest integer.
    fn imax2(x: i32, y: i32) -> i32
        = sys::Rf_imax2_unchecked(x, y);

    /// The smaller of `x` and `y`. R's `NA_integer_` is not special: it is the
    /// smallest integer.
    fn imin2(x: i32, y: i32) -> i32
        = sys::Rf_imin2_unchecked(x, y);

    /// R's `tanpi(x)`: `tan(pi * x)`, exact at multiples of 1/4 and NaN at the
    /// poles.
    fn tanpi(x: f64) -> f64
        = sys::Rtanpi_unchecked(x);
}

// endregion

// region: Random draws

/// Define draws: `fn name(&self, args) -> type = <call of the C routine>;`.
macro_rules! rmath_draws {
    ($(
        $(#[$doc:meta])*
        fn $name:ident(&self $(, $arg:ident: $ty:ty)* $(,)?) -> $ret:ty = $call:expr;
    )*) => {$(
        $(#[$doc])*
        pub fn $name(&self $(, $arg: $ty)*) -> $ret {
            // SAFETY: a guard exists only on R's main thread with the state
            // loaded, and the callback only uses scalars.
            unsafe { scalar(|| $call) }
        }
    )*};
}

/// Draws from the distributions of [`crate::rmath`].
///
/// Each draws what the R function of the same name draws for one element, so
/// `n` calls after `set.seed()` give the values of one R call with that `n`.
/// Counts come back as whole numbers in an `f64`. An invalid parameter gives
/// NaN without R's "NAs produced" warning.
#[expect(
    clippy::unused_self,
    reason = "a guard exists only while R's RNG state is loaded; its draws take &self as that proof"
)]
impl RngGuard {
    rmath_draws! {
        /// A normal draw: `rnorm(1, mean, sd)`. A negative or infinite `sd`
        /// gives NaN.
        fn rnorm(&self, mean: f64, sd: f64) -> f64
            = sys::Rf_rnorm_unchecked(mean, sd);

        /// A uniform draw on `(min, max)`: `runif(1, min, max)`. Infinite
        /// limits or `max < min` give NaN.
        fn runif(&self, min: f64, max: f64) -> f64
            = sys::Rf_runif_unchecked(min, max);

        /// A gamma draw: `rgamma(1, shape, scale = scale)`. A negative
        /// parameter gives NaN.
        fn rgamma(&self, shape: f64, scale: f64) -> f64
            = sys::Rf_rgamma_unchecked(shape, scale);

        /// A beta draw: `rbeta(1, shape1, shape2)`. A negative shape gives NaN.
        fn rbeta(&self, shape1: f64, shape2: f64) -> f64
            = sys::Rf_rbeta_unchecked(shape1, shape2);

        /// A lognormal draw: `rlnorm(1, meanlog, sdlog)`. A negative or
        /// infinite `sdlog` gives NaN.
        fn rlnorm(&self, meanlog: f64, sdlog: f64) -> f64
            = sys::Rf_rlnorm_unchecked(meanlog, sdlog);

        /// A chi-squared draw: `rchisq(1, df)`. A negative or infinite `df`
        /// gives NaN.
        fn rchisq(&self, df: f64) -> f64
            = sys::Rf_rchisq_unchecked(df);

        /// A non-central chi-squared draw: `rchisq(1, df, ncp)`. A negative
        /// parameter or an infinite `ncp` gives NaN.
        fn rnchisq(&self, df: f64, ncp: f64) -> f64
            = sys::Rf_rnchisq_unchecked(df, ncp);

        /// An F draw: `rf(1, df1, df2)`. Degrees of freedom that aren't
        /// positive give NaN.
        fn rf(&self, df1: f64, df2: f64) -> f64
            = sys::Rf_rf_unchecked(df1, df2);

        /// A Student t draw: `rt(1, df)`. A `df` that isn't positive gives NaN.
        fn rt(&self, df: f64) -> f64
            = sys::Rf_rt_unchecked(df);

        /// A binomial draw: `rbinom(1, size, prob)`. A `size` that isn't a
        /// whole number of at least 0, or a `prob` outside `[0, 1]`, gives NaN.
        fn rbinom(&self, size: f64, prob: f64) -> f64
            = sys::Rf_rbinom_unchecked(size, prob);

        /// A Cauchy draw: `rcauchy(1, location, scale)`. A negative or infinite
        /// `scale` gives NaN.
        fn rcauchy(&self, location: f64, scale: f64) -> f64
            = sys::Rf_rcauchy_unchecked(location, scale);

        /// An exponential draw with mean `scale`: `rexp(1, rate = 1 / scale)`.
        /// A negative or infinite `scale` gives NaN.
        fn rexp(&self, scale: f64) -> f64
            = sys::Rf_rexp_unchecked(scale);

        /// A geometric draw: `rgeom(1, prob)`. A `prob` outside `(0, 1]` gives
        /// NaN.
        fn rgeom(&self, prob: f64) -> f64
            = sys::Rf_rgeom_unchecked(prob);

        /// A hypergeometric draw: `rhyper(1, m, n, k)`. The parameters are
        /// rounded to whole numbers. A negative or infinite one, or
        /// `k > m + n`, gives NaN.
        fn rhyper(&self, m: f64, n: f64, k: f64) -> f64
            = sys::Rf_rhyper_unchecked(m, n, k);

        /// A negative binomial draw: `rnbinom(1, size, prob)`. A `size` that
        /// isn't positive, or a `prob` outside `(0, 1]`, gives NaN.
        fn rnbinom(&self, size: f64, prob: f64) -> f64
            = sys::Rf_rnbinom_unchecked(size, prob);

        /// A negative binomial draw by its mean: `rnbinom(1, size, mu = mu)`. A
        /// `size` that isn't positive, or a negative or infinite `mu`, gives
        /// NaN.
        fn rnbinom_mu(&self, size: f64, mu: f64) -> f64
            = sys::Rf_rnbinom_mu_unchecked(size, mu);

        /// A Poisson draw: `rpois(1, lambda)`. A negative or infinite `lambda`
        /// gives NaN.
        fn rpois(&self, lambda: f64) -> f64
            = sys::Rf_rpois_unchecked(lambda);

        /// A Weibull draw: `rweibull(1, shape, scale)`. A `shape` that isn't
        /// positive, a negative `scale` or an infinite parameter gives NaN.
        fn rweibull(&self, shape: f64, scale: f64) -> f64
            = sys::Rf_rweibull_unchecked(shape, scale);

        /// A logistic draw: `rlogis(1, location, scale)`. An infinite `scale`
        /// gives NaN.
        fn rlogis(&self, location: f64, scale: f64) -> f64
            = sys::Rf_rlogis_unchecked(location, scale);

        /// A Wilcoxon rank sum draw: `rwilcox(1, m, n)`. The sizes are rounded
        /// to whole numbers. A negative one gives NaN.
        fn rwilcox(&self, m: f64, n: f64) -> f64
            = sys::Rf_rwilcox_unchecked(m, n);

        /// A Wilcoxon signed rank draw: `rsignrank(1, n)`. The size is rounded
        /// to a whole number. A negative one gives NaN.
        fn rsignrank(&self, n: f64) -> f64
            = sys::Rf_rsignrank_unchecked(n);
    }

    /// A multinomial draw, `rmultinom(1, size, prob)`, stored in `counts`:
    /// how many of `size` objects fall into each class.
    ///
    /// `prob` must sum to 1 (within `1e-7`), otherwise R raises an error:
    /// unlike `stats::rmultinom`, this doesn't scale it. A negative `size`
    /// stores R's `NA_integer_` (`i32::MIN`) in the first count, a probability
    /// outside `[0, 1]` in its own, and leaves the counts after it unchanged.
    ///
    /// # Panics
    ///
    /// When `prob` and `counts` differ in length or have more than `i32::MAX`
    /// elements.
    pub fn rmultinom(&self, size: i32, prob: &[f64], counts: &mut [i32]) {
        assert_eq!(
            prob.len(),
            counts.len(),
            "`prob` and `counts` must have the same length"
        );
        let classes = i32::try_from(prob.len()).expect("more than i32::MAX classes");
        let (prob, counts) = (prob.as_ptr().cast_mut(), counts.as_mut_ptr());
        // SAFETY: as for the draws above. Both pointers are valid for
        // `classes` elements for the whole call, and R only reads `prob`.
        unsafe { scalar(|| sys::Rf_rmultinom_unchecked(size, prob, classes, counts)) }
    }
}

// endregion

#[cfg(test)]
mod tests;
