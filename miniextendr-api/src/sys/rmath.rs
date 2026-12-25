//! `Rmath.h`: distributions, random draws, special and helper functions.
//!
//! Re-exported from [`crate::sys`], where users find them.
//
// Unless `MATHLIB_STANDALONE` is defined, `Rmath.h` remaps the short names
// (`dnorm` -> `dnorm4` -> `Rf_dnorm4`, `dgamma` -> `Rf_dgamma`); these are the
// symbols libR exports, with the header's prototypes. `R_pow`, `R_pow_di`,
// `Rtanpi`, `wilcox_free` and `signrank_free` are not remapped.
//
// Every routine here is in the default build because it meets three
// conditions, checked with R 4.4.3, 4.5.3, 4.6.1 (macOS and Linux) and R-devel
// 4.7.0 r91079: libR exports the symbol in each, the header declares it with
// the same prototype in each, and R 4.7's `tools:::funAPI()` lists it as
// `api` while no version's `tools:::nonAPI` lists it. The linker takes this
// crate's objects whole, so a symbol missing from one libR could stop a
// package that never calls it from loading there.
//
// What `Rmath.h` mentions and this file leaves out:
//
// - `dtukey`, `pbeta_raw`, `qchisq_appr`, `rnf`, `rnt` and `rtukey` have a
//   remap line but no declaration, and libR from R 4.5 on exports none of
//   them. `rnbeta` is declared for Rcpp's sake only and never exported.
// - `cospi`, `sinpi` and `tanpi` come from the C library where it has them
//   (glibc 2.41 and later), and libR then exports none of the three. `Rtanpi`
//   is R's own on every platform.
// - `norm_rand`, `unif_rand`, `exp_rand` and `R_unif_index` are declared with
//   the RNG functions in `sys.rs`.
//
// These are the scalar C routines, not the vectorised `stats::` functions:
// arguments are passed through unchanged (the `lower_tail` / `log_p` flags
// select R's own tail and log-scale code paths), and NA, NaN and infinite
// inputs come back as R's C code computes them.

use miniextendr_macros::r_ffi_checked;

// region: Normal

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Normal density: `dnorm(x, mean = mu, sd = sigma, log = give_log)`.
    ///
    /// `Rf_dnorm4` from `Rmath.h` (the `dnorm` and `dnorm4` macros resolve
    /// to it). A non-zero `give_log` returns the log density.
    ///
    /// # R conditions
    ///
    /// An invalid `sigma` (negative) returns `NaN` without a warning: nmath
    /// does not report domain errors, and the "NaNs produced" warning that
    /// `stats::dnorm` gives comes from R's vectorised wrapper. nmath reports
    /// other problems (precision loss, non-convergence) through R's
    /// `warning()`, and under `options(warn = 2)` a warning becomes an R
    /// error, which longjmps.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with an unwind guard between this call
    /// and any Rust frame with values to drop. [`crate::rmath::dnorm`]
    /// checks the thread and supplies the guard.
    pub fn Rf_dnorm4(x: f64, mu: f64, sigma: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Normal distribution function:
    /// `pnorm(x, mean = mu, sd = sigma, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// `Rf_pnorm5` from `Rmath.h` (the `pnorm` and `pnorm5` macros resolve
    /// to it). `lower_tail = 0` computes the upper tail `P[X > x]` directly
    /// (accurate far into the tail, unlike `1 - P[X <= x]`); a non-zero
    /// `log_p` returns the log probability.
    ///
    /// # R conditions
    ///
    /// An invalid `sigma` (negative) returns `NaN` without a warning (nmath
    /// does not report domain errors). nmath reports other problems through
    /// R's `warning()`, and under `options(warn = 2)` a warning becomes an R
    /// error, which longjmps.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with an unwind guard between this call
    /// and any Rust frame with values to drop. [`crate::rmath::pnorm`]
    /// checks the thread and supplies the guard.
    pub fn Rf_pnorm5(
        x: f64,
        mu: f64,
        sigma: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Normal quantile function:
    /// `qnorm(p, mean = mu, sd = sigma, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// `Rf_qnorm5` from `Rmath.h` (the `qnorm` and `qnorm5` macros resolve
    /// to it). With a non-zero `log_p`, `p` is a log probability; with
    /// `lower_tail = 0`, `p` is an upper-tail probability. `p = 0` and
    /// `p = 1` (or `-Inf` / `0` on the log scale) return `-Inf` / `Inf` as
    /// the tail requires.
    ///
    /// # R conditions
    ///
    /// A `p` outside `[0, 1]` (outside `[-Inf, 0]` on the log scale) or a
    /// negative `sigma` at an interior probability returns `NaN` without a
    /// warning. nmath reports other problems through R's
    /// `warning()`, and under `options(warn = 2)` a warning becomes an R
    /// error, which longjmps.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with an unwind guard between this call
    /// and any Rust frame with values to drop. [`crate::rmath::qnorm`]
    /// checks the thread and supplies the guard.
    pub fn Rf_qnorm5(
        p: f64,
        mu: f64,
        sigma: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the normal distribution: `rnorm(1, mean, sd)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rnorm`].
    ///
    /// # R conditions
    ///
    /// Invalid parameters return `NaN` without a warning, as for
    /// [`Rf_dnorm4`]; `stats::rnorm` turns it into `NA` with "NAs produced".
    ///
    /// # Safety
    ///
    /// As for [`Rf_dnorm4`], and R's RNG state must be loaded:
    /// [`GetRNGstate`](super::GetRNGstate) before the first draw,
    /// [`PutRNGstate`](super::PutRNGstate) after the last. A
    /// [`RngGuard`](crate::rng::RngGuard) does both.
    pub fn Rf_rnorm(mean: f64, sd: f64) -> f64;

    /// Both tails of the standard normal distribution at `x`. `i_tail`
    /// selects what is computed: `0` stores `P[X <= x]` in `cum`, `1`
    /// stores `P[X > x]` in `ccum`, `2` stores both. A non-zero `log_p`
    /// stores log probabilities.
    ///
    /// The safe form is [`crate::rmath::pnorm_both`]. Conditions and safety
    /// as for [`Rf_dnorm4`]; `cum` and `ccum` must both be valid for a
    /// write.
    pub fn Rf_pnorm_both(
        x: f64,
        cum: *mut f64,
        ccum: *mut f64,
        i_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    );
}

// endregion

// region: Uniform

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Uniform density: `dunif(x, min, max, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dunif`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dunif(x: f64, min: f64, max: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Uniform distribution function:
    /// `punif(q, min, max, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::punif`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_punif(
        q: f64,
        min: f64,
        max: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Uniform quantile function:
    /// `qunif(p, min, max, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qunif`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qunif(
        p: f64,
        min: f64,
        max: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the uniform distribution: `runif(1, min, max)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::runif`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_runif(min: f64, max: f64) -> f64;
}

// endregion

// region: Gamma

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Gamma density: `dgamma(x, shape, scale = scale, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dgamma`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dgamma(x: f64, shape: f64, scale: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Gamma distribution function:
    /// `pgamma(q, shape, scale = scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pgamma`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pgamma(
        q: f64,
        shape: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Gamma quantile function:
    /// `qgamma(p, shape, scale = scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qgamma`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qgamma(
        p: f64,
        shape: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the gamma distribution:
    /// `rgamma(1, shape, scale = scale)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rgamma`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rgamma(shape: f64, scale: f64) -> f64;
}

// endregion

// region: Beta

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Beta density: `dbeta(x, shape1, shape2, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dbeta`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dbeta(x: f64, shape1: f64, shape2: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Beta distribution function:
    /// `pbeta(q, shape1, shape2, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pbeta`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pbeta(
        q: f64,
        shape1: f64,
        shape2: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Beta quantile function:
    /// `qbeta(p, shape1, shape2, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qbeta`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qbeta(
        p: f64,
        shape1: f64,
        shape2: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the beta distribution: `rbeta(1, shape1, shape2)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rbeta`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rbeta(shape1: f64, shape2: f64) -> f64;
}

// endregion

// region: Lognormal

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Lognormal density: `dlnorm(x, meanlog, sdlog, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dlnorm`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dlnorm(x: f64, meanlog: f64, sdlog: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Lognormal distribution function:
    /// `plnorm(q, meanlog, sdlog, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::plnorm`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_plnorm(
        q: f64,
        meanlog: f64,
        sdlog: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Lognormal quantile function:
    /// `qlnorm(p, meanlog, sdlog, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qlnorm`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qlnorm(
        p: f64,
        meanlog: f64,
        sdlog: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the lognormal distribution:
    /// `rlnorm(1, meanlog, sdlog)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rlnorm`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rlnorm(meanlog: f64, sdlog: f64) -> f64;
}

// endregion

// region: Chi-squared

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Chi-squared density: `dchisq(x, df, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dchisq`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dchisq(x: f64, df: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Chi-squared distribution function:
    /// `pchisq(q, df, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pchisq`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pchisq(
        q: f64,
        df: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Chi-squared quantile function:
    /// `qchisq(p, df, lower.tail = lower_tail, log.p = log_p)` (central only;
    /// `stats::qchisq` with `ncp` calls a different routine).
    ///
    /// `Rf_qchisq` from `Rmath.h` (the `qchisq` macro resolves to it). It is
    /// R's gamma quantile with shape `df / 2` and scale `2`. The flags have
    /// the same meaning as for [`Rf_qnorm5`].
    ///
    /// # R conditions
    ///
    /// A `p` outside the probability range or negative `df` at an interior
    /// probability returns `NaN` without a warning. The gamma
    /// quantile iterates, and nmath reports non-convergence or precision
    /// loss in it (and in the gamma distribution function it calls) through
    /// R's `warning()`; under `options(warn = 2)` that warning becomes an R
    /// error, which longjmps.
    ///
    /// # Safety
    ///
    /// Call on R's main thread with an unwind guard between this call
    /// and any Rust frame with values to drop. [`crate::rmath::qchisq`]
    /// checks the thread and supplies the guard.
    pub fn Rf_qchisq(
        p: f64,
        df: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the chi-squared distribution: `rchisq(1, df)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rchisq`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rchisq(df: f64) -> f64;
}

// endregion

// region: Non-central chi-squared

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Non-central chi-squared density:
    /// `dchisq(x, df, ncp, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dnchisq`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dnchisq(x: f64, df: f64, ncp: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Non-central chi-squared distribution function:
    /// `pchisq(q, df, ncp, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pnchisq`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pnchisq(
        q: f64,
        df: f64,
        ncp: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Non-central chi-squared quantile function:
    /// `qchisq(p, df, ncp, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qnchisq`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qnchisq(
        p: f64,
        df: f64,
        ncp: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the non-central chi-squared distribution:
    /// `rchisq(1, df, ncp)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rnchisq`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rnchisq(df: f64, ncp: f64) -> f64;
}

// endregion

// region: F

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// F density: `df(x, df1, df2, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::df`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_df(x: f64, df1: f64, df2: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// F distribution function:
    /// `pf(q, df1, df2, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pf`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_pf(
        q: f64,
        df1: f64,
        df2: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// F quantile function:
    /// `qf(p, df1, df2, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qf`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_qf(
        p: f64,
        df1: f64,
        df2: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the F distribution: `rf(1, df1, df2)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rf`]. Conditions and safety
    /// as for [`Rf_rnorm`].
    pub fn Rf_rf(df1: f64, df2: f64) -> f64;
}

// endregion

// region: Student t

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Student t density: `dt(x, df, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dt`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_dt(x: f64, df: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Student t distribution function:
    /// `pt(q, df, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pt`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_pt(
        q: f64,
        df: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Student t quantile function:
    /// `qt(p, df, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qt`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_qt(
        p: f64,
        df: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the Student t distribution: `rt(1, df)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rt`]. Conditions and safety
    /// as for [`Rf_rnorm`].
    pub fn Rf_rt(df: f64) -> f64;
}

// endregion

// region: Binomial

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// The binomial density formula without the checks of [`Rf_dbinom`],
    /// for real `x` and `n`, with `q` standing for `1 - p`.
    ///
    /// The safe form is [`crate::rmath::dbinom_raw`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_dbinom_raw(x: f64, n: f64, p: f64, q: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Binomial density: `dbinom(x, size, prob, log = give_log)`. A
    /// non-integer `x` gives density 0 with R's warning "non-integer x".
    ///
    /// The safe form is [`crate::rmath::dbinom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dbinom(x: f64, size: f64, prob: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Binomial distribution function:
    /// `pbinom(q, size, prob, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pbinom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pbinom(
        q: f64,
        size: f64,
        prob: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Binomial quantile function:
    /// `qbinom(p, size, prob, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qbinom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qbinom(
        p: f64,
        size: f64,
        prob: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the binomial distribution: `rbinom(1, size, prob)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rbinom`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rbinom(size: f64, prob: f64) -> f64;
}

// endregion

// region: Multinomial

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// One draw from the multinomial distribution: `rmultinom(1, n, prob)`.
    /// Reads the `k` probabilities in `prob` and stores the `k` counts in
    /// `rn`. An invalid `n` or probability stores `NA_integer_` at the
    /// offending position and stops there. Probabilities that don't sum to
    /// 1 (within `1e-7`) raise an R error, which longjmps;
    /// `stats::rmultinom` normalises them first.
    ///
    /// The safe form is [`crate::rng::RngGuard::rmultinom`]. Conditions and
    /// safety as for [`Rf_rnorm`]; `prob` must be readable and `rn`
    /// writable for `k` elements.
    pub fn Rf_rmultinom(
        n: ::std::os::raw::c_int,
        prob: *mut f64,
        k: ::std::os::raw::c_int,
        rn: *mut ::std::os::raw::c_int,
    );
}

// endregion

// region: Cauchy

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Cauchy density: `dcauchy(x, location, scale, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dcauchy`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dcauchy(x: f64, location: f64, scale: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Cauchy distribution function:
    /// `pcauchy(q, location, scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pcauchy`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pcauchy(
        q: f64,
        location: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Cauchy quantile function:
    /// `qcauchy(p, location, scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qcauchy`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qcauchy(
        p: f64,
        location: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the Cauchy distribution:
    /// `rcauchy(1, location, scale)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rcauchy`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rcauchy(location: f64, scale: f64) -> f64;
}

// endregion

// region: Exponential

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Exponential density: `dexp(x, rate = 1 / scale, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dexp`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dexp(x: f64, scale: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Exponential distribution function:
    /// `pexp(q, rate = 1 / scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pexp`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pexp(
        q: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Exponential quantile function:
    /// `qexp(p, rate = 1 / scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qexp`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qexp(
        p: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the exponential distribution:
    /// `rexp(1, rate = 1 / scale)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rexp`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rexp(scale: f64) -> f64;
}

// endregion

// region: Geometric

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Geometric density: `dgeom(x, prob, log = give_log)`. A non-integer
    /// `x` gives density 0 with R's warning "non-integer x".
    ///
    /// The safe form is [`crate::rmath::dgeom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dgeom(x: f64, prob: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Geometric distribution function:
    /// `pgeom(q, prob, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pgeom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pgeom(
        q: f64,
        prob: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Geometric quantile function:
    /// `qgeom(p, prob, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qgeom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qgeom(
        p: f64,
        prob: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the geometric distribution: `rgeom(1, prob)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rgeom`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rgeom(prob: f64) -> f64;
}

// endregion

// region: Hypergeometric

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Hypergeometric density: `dhyper(x, m, n, k, log = give_log)`. A
    /// non-integer `x` gives density 0 with R's warning "non-integer x".
    ///
    /// The safe form is [`crate::rmath::dhyper`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dhyper(x: f64, m: f64, n: f64, k: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Hypergeometric distribution function:
    /// `phyper(q, m, n, k, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::phyper`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_phyper(
        q: f64,
        m: f64,
        n: f64,
        k: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Hypergeometric quantile function:
    /// `qhyper(p, m, n, k, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qhyper`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qhyper(
        p: f64,
        m: f64,
        n: f64,
        k: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the hypergeometric distribution: `rhyper(1, m, n, k)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rhyper`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rhyper(m: f64, n: f64, k: f64) -> f64;
}

// endregion

// region: Negative binomial

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Negative binomial density: `dnbinom(x, size, prob, log = give_log)`.
    /// A non-integer `x` gives density 0 with R's warning "non-integer x".
    ///
    /// The safe form is [`crate::rmath::dnbinom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dnbinom(x: f64, size: f64, prob: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Negative binomial distribution function:
    /// `pnbinom(q, size, prob, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pnbinom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pnbinom(
        q: f64,
        size: f64,
        prob: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Negative binomial quantile function:
    /// `qnbinom(p, size, prob, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qnbinom`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qnbinom(
        p: f64,
        size: f64,
        prob: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the negative binomial distribution:
    /// `rnbinom(1, size, prob)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rnbinom`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rnbinom(size: f64, prob: f64) -> f64;
}

// endregion

// region: Negative binomial with a mean

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Negative binomial density:
    /// `dnbinom(x, size, mu = mu, log = give_log)`. A non-integer `x` gives
    /// density 0 with R's warning "non-integer x".
    ///
    /// The safe form is [`crate::rmath::dnbinom_mu`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_dnbinom_mu(x: f64, size: f64, mu: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Negative binomial distribution function:
    /// `pnbinom(q, size, mu = mu, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pnbinom_mu`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_pnbinom_mu(
        q: f64,
        size: f64,
        mu: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Negative binomial quantile function:
    /// `qnbinom(p, size, mu = mu, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qnbinom_mu`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_qnbinom_mu(
        p: f64,
        size: f64,
        mu: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the negative binomial distribution:
    /// `rnbinom(1, size, mu = mu)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rnbinom_mu`]. Conditions
    /// and safety as for [`Rf_rnorm`].
    pub fn Rf_rnbinom_mu(size: f64, mu: f64) -> f64;
}

// endregion

// region: Poisson

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// The Poisson density formula without the checks of [`Rf_dpois`], for
    /// real `x >= 0`.
    ///
    /// The safe form is [`crate::rmath::dpois_raw`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_dpois_raw(x: f64, lambda: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Poisson density: `dpois(x, lambda, log = give_log)`. A non-integer
    /// `x` gives density 0 with R's warning "non-integer x".
    ///
    /// The safe form is [`crate::rmath::dpois`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dpois(x: f64, lambda: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Poisson distribution function:
    /// `ppois(q, lambda, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::ppois`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_ppois(
        q: f64,
        lambda: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Poisson quantile function:
    /// `qpois(p, lambda, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qpois`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qpois(
        p: f64,
        lambda: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the Poisson distribution: `rpois(1, lambda)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rpois`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rpois(lambda: f64) -> f64;
}

// endregion

// region: Weibull

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Weibull density: `dweibull(x, shape, scale, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dweibull`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_dweibull(x: f64, shape: f64, scale: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Weibull distribution function:
    /// `pweibull(q, shape, scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pweibull`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_pweibull(
        q: f64,
        shape: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Weibull quantile function:
    /// `qweibull(p, shape, scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qweibull`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_qweibull(
        p: f64,
        shape: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the Weibull distribution: `rweibull(1, shape, scale)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rweibull`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rweibull(shape: f64, scale: f64) -> f64;
}

// endregion

// region: Logistic

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Logistic density: `dlogis(x, location, scale, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dlogis`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dlogis(x: f64, location: f64, scale: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Logistic distribution function:
    /// `plogis(q, location, scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::plogis`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_plogis(
        q: f64,
        location: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Logistic quantile function:
    /// `qlogis(p, location, scale, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qlogis`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qlogis(
        p: f64,
        location: f64,
        scale: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the logistic distribution:
    /// `rlogis(1, location, scale)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rlogis`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rlogis(location: f64, scale: f64) -> f64;
}

// endregion

// region: Non-central beta

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Non-central beta density:
    /// `dbeta(x, shape1, shape2, ncp, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dnbeta`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_dnbeta(
        x: f64,
        shape1: f64,
        shape2: f64,
        ncp: f64,
        give_log: ::std::os::raw::c_int,
    ) -> f64;

    /// Non-central beta distribution function:
    /// `pbeta(q, shape1, shape2, ncp, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pnbeta`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pnbeta(
        q: f64,
        shape1: f64,
        shape2: f64,
        ncp: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Non-central beta quantile function:
    /// `qbeta(p, shape1, shape2, ncp, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qnbeta`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_qnbeta(
        p: f64,
        shape1: f64,
        shape2: f64,
        ncp: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;
}

// endregion

// region: Non-central F

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Non-central F density: `df(x, df1, df2, ncp, log = give_log)`.
    ///
    /// The safe form is [`crate::rmath::dnf`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_dnf(x: f64, df1: f64, df2: f64, ncp: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Non-central F distribution function:
    /// `pf(q, df1, df2, ncp, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::pnf`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_pnf(
        q: f64,
        df1: f64,
        df2: f64,
        ncp: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Non-central F quantile function:
    /// `qf(p, df1, df2, ncp, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qnf`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_qnf(
        p: f64,
        df1: f64,
        df2: f64,
        ncp: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;
}

// endregion

// region: Non-central t

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Non-central t density: `dt(x, df, ncp, log = give_log)`.
    ///
    /// It doesn't check for a NaN `ncp` and may return a number for one:
    /// `stats::dt` checks first.
    ///
    /// The safe form is [`crate::rmath::dnt`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_dnt(x: f64, df: f64, ncp: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Non-central t distribution function:
    /// `pt(q, df, ncp, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// It doesn't check for NaN arguments and returns a number for them:
    /// `stats::pt` checks first.
    ///
    /// The safe form is [`crate::rmath::pnt`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_pnt(
        q: f64,
        df: f64,
        ncp: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Non-central t quantile function:
    /// `qt(p, df, ncp, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// The safe form is [`crate::rmath::qnt`]. Conditions and safety as for
    /// [`Rf_dnorm4`].
    pub fn Rf_qnt(
        p: f64,
        df: f64,
        ncp: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;
}

// endregion

// region: Studentized range

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Studentized range distribution function:
    /// `ptukey(q, nmeans, df, nranges, lower.tail = lower_tail, log.p = log_p)`.
    /// The C routine takes `nranges` first, R's function last.
    ///
    /// The safe form is [`crate::rmath::ptukey`], with R's argument order.
    /// Conditions and safety as for [`Rf_dnorm4`].
    pub fn Rf_ptukey(
        q: f64,
        nranges: f64,
        nmeans: f64,
        df: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Studentized range quantile function:
    /// `qtukey(p, nmeans, df, nranges, lower.tail = lower_tail, log.p = log_p)`.
    /// The C routine takes `nranges` first, R's function last.
    ///
    /// The safe form is [`crate::rmath::qtukey`], with R's argument order.
    /// Conditions and safety as for [`Rf_dnorm4`].
    pub fn Rf_qtukey(
        p: f64,
        nranges: f64,
        nmeans: f64,
        df: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;
}

// endregion

// region: Wilcoxon rank sum

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Wilcoxon rank sum density: `dwilcox(x, m, n, log = give_log)`.
    ///
    /// Keeps its counts allocated for the next call: call [`wilcox_free`]
    /// after every use and before another sample size. It checks for a user
    /// interrupt while it counts, and an interrupt is an R exit, which
    /// longjmps.
    ///
    /// The safe form is [`crate::rmath::dwilcox`], which frees the counts.
    /// Conditions and safety as for [`Rf_dnorm4`].
    pub fn Rf_dwilcox(x: f64, m: f64, n: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Wilcoxon rank sum distribution function:
    /// `pwilcox(q, m, n, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// Keeps its counts allocated for the next call: call [`wilcox_free`]
    /// after every use and before another sample size. It checks for a user
    /// interrupt while it counts, and an interrupt is an R exit, which
    /// longjmps.
    ///
    /// The safe form is [`crate::rmath::pwilcox`], which frees the counts.
    /// Conditions and safety as for [`Rf_dnorm4`].
    pub fn Rf_pwilcox(
        q: f64,
        m: f64,
        n: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Wilcoxon rank sum quantile function:
    /// `qwilcox(p, m, n, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// Keeps its counts allocated for the next call: call [`wilcox_free`]
    /// after every use and before another sample size. It checks for a user
    /// interrupt while it counts, and an interrupt is an R exit, which
    /// longjmps.
    ///
    /// The safe form is [`crate::rmath::qwilcox`], which frees the counts.
    /// Conditions and safety as for [`Rf_dnorm4`].
    pub fn Rf_qwilcox(
        p: f64,
        m: f64,
        n: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the Wilcoxon rank sum distribution:
    /// `rwilcox(1, m, n)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rwilcox`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rwilcox(m: f64, n: f64) -> f64;

    /// Frees the counts of the `wilcox` functions. Skipping it leaks memory,
    /// and R 4.6.1 then also answers a smaller sample from the counts of the
    /// larger one before it. Before R 4.6 it keeps the counts of samples up
    /// to 50 for the session.
    ///
    /// [`crate::rmath::pwilcox`] and its siblings call it. Raises no R
    /// condition; call it on R's main thread.
    pub fn wilcox_free();
}

// endregion

// region: Wilcoxon signed rank

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Wilcoxon signed rank density: `dsignrank(x, n, log = give_log)`.
    ///
    /// Keeps its counts allocated for the next call: call [`signrank_free`]
    /// after every use. It checks for a user interrupt while it counts, and an
    /// interrupt is an R exit, which longjmps.
    ///
    /// The safe form is [`crate::rmath::dsignrank`], which frees the counts.
    /// Conditions and safety as for [`Rf_dnorm4`].
    pub fn Rf_dsignrank(x: f64, n: f64, give_log: ::std::os::raw::c_int) -> f64;

    /// Wilcoxon signed rank distribution function:
    /// `psignrank(q, n, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// Keeps its counts allocated for the next call: call [`signrank_free`]
    /// after every use. It checks for a user interrupt while it counts, and an
    /// interrupt is an R exit, which longjmps.
    ///
    /// The safe form is [`crate::rmath::psignrank`], which frees the counts.
    /// Conditions and safety as for [`Rf_dnorm4`].
    pub fn Rf_psignrank(
        q: f64,
        n: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// Wilcoxon signed rank quantile function:
    /// `qsignrank(p, n, lower.tail = lower_tail, log.p = log_p)`.
    ///
    /// Keeps its counts allocated for the next call: call [`signrank_free`]
    /// after every use. It checks for a user interrupt while it counts, and an
    /// interrupt is an R exit, which longjmps.
    ///
    /// The safe form is [`crate::rmath::qsignrank`], which frees the counts.
    /// Conditions and safety as for [`Rf_dnorm4`].
    pub fn Rf_qsignrank(
        p: f64,
        n: f64,
        lower_tail: ::std::os::raw::c_int,
        log_p: ::std::os::raw::c_int,
    ) -> f64;

    /// One draw from the Wilcoxon signed rank distribution:
    /// `rsignrank(1, n)`.
    ///
    /// The safe form is [`crate::rng::RngGuard::rsignrank`]. Conditions and
    /// safety as for [`Rf_rnorm`].
    pub fn Rf_rsignrank(n: f64) -> f64;

    /// Frees the counts of the `signrank` functions.
    ///
    /// [`crate::rmath::psignrank`] and its siblings call it. Raises no R
    /// condition; call it on R's main thread.
    pub fn signrank_free();
}

// endregion

// region: Gamma and related functions

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// The gamma function: `gamma(x)`.
    ///
    /// The safe form is [`crate::rmath::gammafn`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_gammafn(x: f64) -> f64;

    /// Logarithm of the absolute value of the gamma function: `lgamma(x)`.
    ///
    /// The safe form is [`crate::rmath::lgammafn`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_lgammafn(x: f64) -> f64;

    /// `lgamma(x)`, storing the sign of `gamma(x)` (`1` or `-1`) in `sgn`.
    ///
    /// The safe form is [`crate::rmath::lgammafn_sign`]. Conditions and
    /// safety as for [`Rf_dnorm4`]; `sgn` must be null or valid for a
    /// write.
    pub fn Rf_lgammafn_sign(x: f64, sgn: *mut ::std::os::raw::c_int) -> f64;

    /// Scaled derivatives of the digamma function: stores
    /// `(-1)^(k + 1) / gamma(k + 1) * psigamma(x, k)` for
    /// `k = n, ..., n + m - 1` in `ans`. With `kode = 2` the `k = 0`
    /// element is `log(x) - digamma(x)`. `ierr` receives `0`, or a positive
    /// code: `1` invalid input, `2` overflow, `3` `n` too large, `4` not
    /// implemented (negative `x` with `n > 5`).
    ///
    /// There is no safe form: [`crate::rmath::psigamma`] and its shorthands
    /// cover one derivative at a time. R's routine doesn't report a NaN `x`
    /// and never stores an underflow count in `nz`, so check `x` first and
    /// don't rely on `nz`.
    ///
    /// Conditions and safety as for [`Rf_dnorm4`]; `ans` must be writable
    /// for `m` elements, `nz` and `ierr` for one.
    pub fn Rf_dpsifn(
        x: f64,
        n: ::std::os::raw::c_int,
        kode: ::std::os::raw::c_int,
        m: ::std::os::raw::c_int,
        ans: *mut f64,
        nz: *mut ::std::os::raw::c_int,
        ierr: *mut ::std::os::raw::c_int,
    );

    /// The derivative of order `deriv` of the digamma function:
    /// `psigamma(x, deriv)`. A `deriv` above 100 gives `NaN` with a
    /// warning.
    ///
    /// It doesn't check for a NaN `deriv`, which becomes some integer.
    ///
    /// The safe form is [`crate::rmath::psigamma`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_psigamma(x: f64, deriv: f64) -> f64;

    /// First derivative of `lgamma`: `digamma(x)`.
    ///
    /// The safe form is [`crate::rmath::digamma`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_digamma(x: f64) -> f64;

    /// Second derivative of `lgamma`: `trigamma(x)`.
    ///
    /// The safe form is [`crate::rmath::trigamma`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_trigamma(x: f64) -> f64;

    /// Third derivative of `lgamma`: `psigamma(x, 2)`.
    ///
    /// The safe form is [`crate::rmath::tetragamma`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_tetragamma(x: f64) -> f64;

    /// Fourth derivative of `lgamma`: `psigamma(x, 3)`.
    ///
    /// The safe form is [`crate::rmath::pentagamma`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_pentagamma(x: f64) -> f64;

    /// The beta function: `beta(a, b)`.
    ///
    /// The safe form is [`crate::rmath::beta`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_beta(a: f64, b: f64) -> f64;

    /// Logarithm of the beta function: `lbeta(a, b)`.
    ///
    /// The safe form is [`crate::rmath::lbeta`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_lbeta(a: f64, b: f64) -> f64;

    /// Binomial coefficient: `choose(n, k)`. A non-integer `k` is rounded,
    /// with a warning when it is off by more than `1e-7`.
    ///
    /// The safe form is [`crate::rmath::choose`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_choose(n: f64, k: f64) -> f64;

    /// Logarithm of the absolute value of the binomial coefficient:
    /// `lchoose(n, k)`. Rounds `k` as [`Rf_choose`] does.
    ///
    /// The safe form is [`crate::rmath::lchoose`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_lchoose(n: f64, k: f64) -> f64;
}

// endregion

// region: Bessel functions

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// Modified Bessel function of the first kind:
    /// `besselI(x, nu, expon.scaled = expo == 2)`. `expo` is `1` for the
    /// plain and `2` for the exponentially scaled value. Its workspace
    /// comes from `R_alloc` and is released before it returns.
    ///
    /// The safe form is [`crate::rmath::bessel_i`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_bessel_i(x: f64, nu: f64, expo: f64) -> f64;

    /// [`Rf_bessel_i`] with a workspace from the caller. The safe form is
    /// [`crate::rmath::bessel_i`], which needs none.
    ///
    /// Conditions and safety as for [`Rf_dnorm4`]; `work` must be writable
    /// for `floor(abs(nu)) + 1` elements.
    pub fn Rf_bessel_i_ex(x: f64, nu: f64, expo: f64, work: *mut f64) -> f64;

    /// Bessel function of the first kind: `besselJ(x, nu)`. Its workspace
    /// comes from `R_alloc` and is released before it returns.
    ///
    /// The safe form is [`crate::rmath::bessel_j`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_bessel_j(x: f64, nu: f64) -> f64;

    /// [`Rf_bessel_j`] with a workspace from the caller. The safe form is
    /// [`crate::rmath::bessel_j`], which needs none.
    ///
    /// Conditions and safety as for [`Rf_dnorm4`]; `work` must be writable
    /// for `floor(abs(nu)) + 1` elements.
    pub fn Rf_bessel_j_ex(x: f64, nu: f64, work: *mut f64) -> f64;

    /// Modified Bessel function of the third kind:
    /// `besselK(x, nu, expon.scaled = expo == 2)`. `expo` is `1` for the
    /// plain and `2` for the exponentially scaled value. Its workspace
    /// comes from `R_alloc` and is released before it returns.
    ///
    /// The safe form is [`crate::rmath::bessel_k`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_bessel_k(x: f64, nu: f64, expo: f64) -> f64;

    /// [`Rf_bessel_k`] with a workspace from the caller. The safe form is
    /// [`crate::rmath::bessel_k`], which needs none.
    ///
    /// Conditions and safety as for [`Rf_dnorm4`]; `work` must be writable
    /// for `floor(abs(nu)) + 1` elements.
    pub fn Rf_bessel_k_ex(x: f64, nu: f64, expo: f64, work: *mut f64) -> f64;

    /// Bessel function of the second kind: `besselY(x, nu)`. Its workspace
    /// comes from `R_alloc` and is released before it returns.
    ///
    /// The safe form is [`crate::rmath::bessel_y`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_bessel_y(x: f64, nu: f64) -> f64;

    /// [`Rf_bessel_y`] with a workspace from the caller. The safe form is
    /// [`crate::rmath::bessel_y`], which needs none.
    ///
    /// Conditions and safety as for [`Rf_dnorm4`]; `work` must be writable
    /// for `floor(abs(nu)) + 1` elements.
    pub fn Rf_bessel_y_ex(x: f64, nu: f64, work: *mut f64) -> f64;
}

// endregion

// region: Accurate logarithms and powers

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// `log(1 + x) - x`, accurate for small `x`.
    ///
    /// The safe form is [`crate::rmath::log1pmx`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_log1pmx(x: f64) -> f64;

    /// `log(1 + exp(x))` without overflow.
    ///
    /// The safe form is [`crate::rmath::log1pexp`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_log1pexp(x: f64) -> f64;

    /// `log(1 - exp(-x))` for `x > 0`, accurate for small and large `x`.
    ///
    /// The safe form is [`crate::rmath::log1mexp`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_log1mexp(x: f64) -> f64;

    /// `lgamma(1 + x)`, accurate for small `x`.
    ///
    /// The safe form is [`crate::rmath::lgamma1p`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn Rf_lgamma1p(x: f64) -> f64;

    /// `(1 + x)^y`, accurate for small `x`.
    ///
    /// The safe form is [`crate::rmath::pow1p`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_pow1p(x: f64, y: f64) -> f64;

    /// `log(exp(logx) + exp(logy))` without leaving the log scale.
    ///
    /// The safe form is [`crate::rmath::logspace_add`]. Conditions and
    /// safety as for [`Rf_dnorm4`].
    pub fn Rf_logspace_add(logx: f64, logy: f64) -> f64;

    /// `log(exp(logx) - exp(logy))` without leaving the log scale.
    ///
    /// The safe form is [`crate::rmath::logspace_sub`]. Conditions and
    /// safety as for [`Rf_dnorm4`].
    pub fn Rf_logspace_sub(logx: f64, logy: f64) -> f64;

    /// `log(sum(exp(logx)))` over `n` values without leaving the log scale.
    /// `-Inf` when `n` is 0.
    ///
    /// The safe form is [`crate::rmath::logspace_sum`]. Conditions and
    /// safety as for [`Rf_dnorm4`]; `logx` must be readable for `n`
    /// elements.
    pub fn Rf_logspace_sum(logx: *const f64, n: ::std::os::raw::c_int) -> f64;

    /// `x^y` with R's special cases.
    ///
    /// The safe form is [`crate::rmath::r_pow`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn R_pow(x: f64, y: f64) -> f64;

    /// `x^n` for an integer `n`. `NA_integer_` gives `NA`.
    ///
    /// The safe form is [`crate::rmath::r_pow_di`]. Conditions and safety
    /// as for [`Rf_dnorm4`].
    pub fn R_pow_di(x: f64, n: ::std::os::raw::c_int) -> f64;
}

// endregion

// region: Rounding, comparison and trigonometric helpers

#[r_ffi_checked]
unsafe extern "C-unwind" {
    /// `round(x, digits)`.
    ///
    /// The safe form is [`crate::rmath::fround`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_fround(x: f64, digits: f64) -> f64;

    /// `signif(x, digits)`.
    ///
    /// The safe form is [`crate::rmath::fprec`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_fprec(x: f64, digits: f64) -> f64;

    /// `trunc(x)`.
    ///
    /// The safe form is [`crate::rmath::ftrunc`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_ftrunc(x: f64) -> f64;

    /// `sign(x)`.
    ///
    /// The safe form is [`crate::rmath::sign`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_sign(x: f64) -> f64;

    /// `abs(x)` with the sign of `y`, taking a zero `y` as positive.
    ///
    /// The safe form is [`crate::rmath::fsign`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_fsign(x: f64, y: f64) -> f64;

    /// The larger of two doubles. A NaN argument gives NaN.
    ///
    /// The safe form is [`crate::rmath::fmax2`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_fmax2(x: f64, y: f64) -> f64;

    /// The smaller of two doubles. A NaN argument gives NaN.
    ///
    /// The safe form is [`crate::rmath::fmin2`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_fmin2(x: f64, y: f64) -> f64;

    /// The larger of two integers. `NA_integer_` is not special.
    ///
    /// The safe form is [`crate::rmath::imax2`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_imax2(x: ::std::os::raw::c_int, y: ::std::os::raw::c_int) -> ::std::os::raw::c_int;

    /// The smaller of two integers. `NA_integer_` is not special.
    ///
    /// The safe form is [`crate::rmath::imin2`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rf_imin2(x: ::std::os::raw::c_int, y: ::std::os::raw::c_int) -> ::std::os::raw::c_int;

    /// `tanpi(x)`, that is `tan(pi * x)`: exact at multiples of 1/4, NaN at
    /// the poles.
    ///
    /// The safe form is [`crate::rmath::tanpi`]. Conditions and safety as
    /// for [`Rf_dnorm4`].
    pub fn Rtanpi(x: f64) -> f64;
}

// endregion
