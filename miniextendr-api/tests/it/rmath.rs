//! Safe `miniextendr_api::rmath` calls, the draws on `RngGuard`, and the raw
//! `sys` declarations under them.
//!
//! Each routine is compared with R's own function on the same doubles. The
//! inputs are built in R and read back, so both sides see identical bits (no
//! decimal round trip through the parser); parameters are dyadic fractions,
//! whose decimals are exact. R's function calls the same libR symbol, so
//! finite and infinite results must match exactly. For the normal and
//! chi-squared routines the safe and raw calls are compared bit for bit even
//! for NA / NaN, since the wrapper must preserve the payload from the C
//! routine. Compare only missingness against R, which normalises NA and NaN.
//!
//! The independent checks (`pnorm(0) = 1/2`, closed forms, special cases that
//! are another distribution, densities that sum to 1, round trips) don't use
//! R's results at all.

use crate::r_test_utils;

use miniextendr_api::from_r::TryFromSexp;
use miniextendr_api::sys::{Rf_dnorm4, Rf_pnorm5, Rf_qchisq, Rf_qnorm5};
use miniextendr_api::{RngGuard, r_str, rmath, with_rng};
use std::os::raw::c_int;

#[test]
fn rmath_refuses_other_threads() {
    r_test_utils::with_r_thread(|| {
        let panic = std::thread::spawn(|| rmath::pnorm(0.0, 0.0, 1.0, true, false))
            .join()
            .expect_err("Rmath must only run on R's main thread");
        let text = miniextendr_api::unwind_protect::panic_payload_to_string(&*panic);
        assert!(text.contains("R's main thread"), "{text}");
    });
}

#[test]
fn rmath_suite() {
    r_test_utils::with_r_thread(|| {
        define_inputs();
        dnorm_matches_r();
        pnorm_matches_r();
        qnorm_matches_r();
        qchisq_matches_r();
        invalid_domains_return_nan();
        endpoint_probabilities();
        pnorm_at_zero_is_half();
        pnorm_reflection_via_upper_tail();
        qchisq_df2_upper_log_quantile();
        qnorm_inverts_pnorm_in_the_tails();
    });
}

// region: helpers

/// Evaluate R code that returns a double vector and copy it out.
fn r_reals(code: &str) -> Vec<f64> {
    let sexp = r_str!(code).unwrap_or_else(|e| panic!("R failed on `{code}`: {e}"));
    Vec::<f64>::try_from_sexp(sexp).unwrap_or_else(|e| panic!("`{code}` is not double: {e:?}"))
}

/// Evaluate R code that returns a logical vector (no NA) and copy it out.
fn r_flags(code: &str) -> Vec<bool> {
    let sexp = r_str!(code).unwrap_or_else(|e| panic!("R failed on `{code}`: {e}"));
    Vec::<bool>::try_from_sexp(sexp).unwrap_or_else(|e| panic!("`{code}` is not logical: {e:?}"))
}

/// R's logical spelling of a C flag.
fn r_bool(flag: c_int) -> &'static str {
    if flag != 0 { "TRUE" } else { "FALSE" }
}

/// The R values `-Inf`, `Inf`, `NA` and `NaN` render through `format!` as
/// `-inf`, `inf` and `NaN`; spell them for R's parser instead. Parameters
/// are only ever these specials or short exact decimals.
fn r_num(x: f64) -> String {
    if x == f64::INFINITY {
        "Inf".to_string()
    } else if x == f64::NEG_INFINITY {
        "-Inf".to_string()
    } else {
        format!("{x:?}")
    }
}

/// Fill the `{}`s of an R argument list with parameters.
fn r_args(template: &str, params: &[f64]) -> String {
    let mut parts = template.split("{}");
    let mut out = parts.next().unwrap_or_default().to_string();
    for (part, &param) in parts.zip(params) {
        out += &r_num(param);
        out += part;
    }
    out
}

/// Evaluate a vectorised R call once: its values and which are NA or NaN.
fn r_values(call: &str) -> (Vec<f64>, Vec<bool>) {
    let values = r_reals(&format!(".mx_want <- as.numeric(suppressWarnings({call}))"));
    (values, r_flags("is.na(.mx_want)"))
}

/// Run `f` with R's warnings switched off: the C routines warn about
/// non-integer counts and lost precision, which R's calls hide above.
fn without_warnings(f: impl FnOnce()) {
    r_str!(".mx_old <- options(warn = -1L)").expect("switch warnings off");
    f();
    r_str!("options(.mx_old)").expect("restore warnings");
}

/// Compare one C result with R's result for the same input.
///
/// `na` / `nan` say which class R reports for that element (`is.na` and
/// `is.nan`). An NA or NaN in R must be a NaN in C; anything else must be
/// bit-for-bit the same value (`==`, so `0.0 == -0.0` is accepted).
fn assert_same(what: &str, input: f64, c_value: f64, r_value: f64, r_na: bool) {
    if r_na {
        assert!(
            c_value.is_nan(),
            "{what}: input {input:?} gives NA/NaN in R but {c_value:?} in C"
        );
    } else {
        assert!(
            c_value == r_value,
            "{what}: input {input:?} gives {r_value:?} in R but {c_value:?} in C"
        );
    }
}

/// Relative closeness with an absolute floor for values near zero.
fn assert_close(what: &str, got: f64, want: f64, rel: f64) {
    let tol = rel * want.abs().max(f64::MIN_POSITIVE);
    assert!(
        (got - want).abs() <= tol,
        "{what}: got {got:?}, want {want:?} (rel tol {rel:e})"
    );
}

/// Distribution parameters `(mean, sd)` the comparisons run over: standard,
/// shifted and scaled, narrow, degenerate (`sd = 0`), infinitely wide and invalid.
const NORMAL_PARAMS: &[(f64, f64)] = &[
    (0.0, 1.0),
    (1.5, 2.5),
    (-3.0, 0.25),
    (1.0, 0.0),
    (0.0, f64::INFINITY),
    (0.0, -1.0),
];

/// Store the input vectors in R's global environment.
///
/// `.mx_x`: quantiles from far tail to far tail, plus the specials.
/// `.mx_p`: probabilities including both endpoints, tiny and near-one values,
/// and invalid ones. `.mx_lp`: log probabilities, `-Inf` and `0` endpoints,
/// extreme lower tails and an invalid positive value.
fn define_inputs() {
    r_str!(
        ".mx_x <- c(-Inf, -1e10, -40, -38.5, -10, -2.5, -1, -0.3, 0, 0.3, 1, 1.5, \
         2.5, 8.25, 10, 38.5, 40, 1e10, Inf, NA, NaN)"
    )
    .expect("define .mx_x");
    r_str!(
        ".mx_p <- c(0, 1e-300, 1e-100, 1e-10, 0.001, 0.025, 0.3, 0.5, 0.7, 0.975, \
         0.999, 1 - 1e-10, 1 - 2^-53, 1, -0.1, 1.1, NA, NaN)"
    )
    .expect("define .mx_p");
    r_str!(
        ".mx_lp <- c(-Inf, -1e5, -800, -50, -5, log(0.5), -0.01, -1e-10, -1e-300, 0, \
         0.5, NA, NaN)"
    )
    .expect("define .mx_lp");
}

// endregion

// region: comparisons with R's stats functions

fn dnorm_matches_r() {
    let xs = r_reals(".mx_x");
    for &(mu, sigma) in NORMAL_PARAMS {
        for give_log in [0, 1] {
            let call = format!(
                "dnorm(.mx_x, {}, {}, log = {})",
                r_num(mu),
                r_num(sigma),
                r_bool(give_log)
            );
            let want = r_reals(&format!("suppressWarnings({call})"));
            let na = r_flags(&format!("is.na(suppressWarnings({call}))"));
            for (i, &x) in xs.iter().enumerate() {
                let raw = unsafe { Rf_dnorm4(x, mu, sigma, give_log) };
                let got = rmath::dnorm(x, mu, sigma, give_log != 0);
                assert_eq!(got.to_bits(), raw.to_bits(), "{call} at index {i}");
                assert_same(&call, x, got, want[i], na[i]);
            }
        }
    }
}

fn pnorm_matches_r() {
    let xs = r_reals(".mx_x");
    for &(mu, sigma) in NORMAL_PARAMS {
        for lower_tail in [1, 0] {
            for log_p in [0, 1] {
                let call = format!(
                    "pnorm(.mx_x, {}, {}, lower.tail = {}, log.p = {})",
                    r_num(mu),
                    r_num(sigma),
                    r_bool(lower_tail),
                    r_bool(log_p)
                );
                let want = r_reals(&format!("suppressWarnings({call})"));
                let na = r_flags(&format!("is.na(suppressWarnings({call}))"));
                for (i, &x) in xs.iter().enumerate() {
                    let raw = unsafe { Rf_pnorm5(x, mu, sigma, lower_tail, log_p) };
                    let got = rmath::pnorm(x, mu, sigma, lower_tail != 0, log_p != 0);
                    assert_eq!(got.to_bits(), raw.to_bits(), "{call} at index {i}");
                    assert_same(&call, x, got, want[i], na[i]);
                }
            }
        }
    }
}

fn qnorm_matches_r() {
    for &(mu, sigma) in NORMAL_PARAMS {
        for lower_tail in [1, 0] {
            for log_p in [0, 1] {
                let input = if log_p != 0 { ".mx_lp" } else { ".mx_p" };
                let ps = r_reals(input);
                let call = format!(
                    "qnorm({input}, {}, {}, lower.tail = {}, log.p = {})",
                    r_num(mu),
                    r_num(sigma),
                    r_bool(lower_tail),
                    r_bool(log_p)
                );
                let want = r_reals(&format!("suppressWarnings({call})"));
                let na = r_flags(&format!("is.na(suppressWarnings({call}))"));
                for (i, &p) in ps.iter().enumerate() {
                    let raw = unsafe { Rf_qnorm5(p, mu, sigma, lower_tail, log_p) };
                    let got = rmath::qnorm(p, mu, sigma, lower_tail != 0, log_p != 0);
                    assert_eq!(got.to_bits(), raw.to_bits(), "{call} at index {i}");
                    assert_same(&call, p, got, want[i], na[i]);
                }
            }
        }
    }
}

fn qchisq_matches_r() {
    // Include a negative df, all mass at zero, and heavy-tailed to near-normal.
    for df in [-1.0, 0.0, 0.5, 1.0, 2.0, 7.5, 100.0] {
        for lower_tail in [1, 0] {
            for log_p in [0, 1] {
                let input = if log_p != 0 { ".mx_lp" } else { ".mx_p" };
                let ps = r_reals(input);
                let call = format!(
                    "qchisq({input}, {}, lower.tail = {}, log.p = {})",
                    r_num(df),
                    r_bool(lower_tail),
                    r_bool(log_p)
                );
                let want = r_reals(&format!("suppressWarnings({call})"));
                let na = r_flags(&format!("is.na(suppressWarnings({call}))"));
                for (i, &p) in ps.iter().enumerate() {
                    let raw = unsafe { Rf_qchisq(p, df, lower_tail, log_p) };
                    let got = rmath::qchisq(p, df, lower_tail != 0, log_p != 0);
                    assert_eq!(got.to_bits(), raw.to_bits(), "{call} at index {i}");
                    assert_same(&call, p, got, want[i], na[i]);
                }
            }
        }
    }
}

// endregion

// region: domains and endpoints

/// A negative sd (or df, or a probability outside its range) returns NaN.
/// `stats::` reports "NaNs produced" for these (checked here so the
/// comparison is explicit); the C routines themselves return NaN silently,
/// which the rpkg testthat suite checks through `.Call`.
fn invalid_domains_return_nan() {
    unsafe {
        assert!(Rf_dnorm4(1.0, 0.0, -1.0, 0).is_nan());
        assert!(Rf_pnorm5(1.0, 0.0, -1.0, 1, 0).is_nan());
        assert!(Rf_qnorm5(0.5, 0.0, -1.0, 1, 0).is_nan());
        assert!(Rf_qnorm5(1.5, 0.0, 1.0, 1, 0).is_nan());
        assert!(Rf_qnorm5(0.5, 0.0, 1.0, 1, 1).is_nan());
        assert!(Rf_qchisq(0.5, -1.0, 1, 0).is_nan());
        assert!(Rf_qchisq(1.5, 2.0, 1, 0).is_nan());
    }
    let warned = r_flags(
        "c(tryCatch({ dnorm(1, 0, -1); FALSE }, warning = function(w) TRUE), \
         tryCatch({ qchisq(1.5, 2); FALSE }, warning = function(w) TRUE))",
    );
    assert_eq!(warned, vec![true, true], "stats:: warns on these domains");
}

fn endpoint_probabilities() {
    let inf = f64::INFINITY;
    unsafe {
        // Probabilities 0 and 1 map to the support's ends, per tail.
        assert_eq!(Rf_qnorm5(0.0, 0.0, 1.0, 1, 0), -inf);
        assert_eq!(Rf_qnorm5(1.0, 0.0, 1.0, 1, 0), inf);
        assert_eq!(Rf_qnorm5(0.0, 0.0, 1.0, 0, 0), inf);
        assert_eq!(Rf_qnorm5(1.0, 0.0, 1.0, 0, 0), -inf);
        // On the log scale the endpoints are -Inf and 0.
        assert_eq!(Rf_qnorm5(-inf, 0.0, 1.0, 1, 1), -inf);
        assert_eq!(Rf_qnorm5(0.0, 0.0, 1.0, 1, 1), inf);
        assert_eq!(Rf_qchisq(0.0, 3.0, 1, 0), 0.0);
        assert_eq!(Rf_qchisq(1.0, 3.0, 1, 0), inf);
        assert_eq!(Rf_qchisq(0.0, 3.0, 0, 0), inf);
        assert_eq!(Rf_qchisq(-inf, 3.0, 0, 1), inf);
        // Infinite quantiles give the limiting probabilities and density.
        assert_eq!(Rf_pnorm5(-inf, 0.0, 1.0, 1, 0), 0.0);
        assert_eq!(Rf_pnorm5(inf, 0.0, 1.0, 1, 0), 1.0);
        assert_eq!(Rf_pnorm5(inf, 0.0, 1.0, 0, 0), 0.0);
        assert_eq!(Rf_pnorm5(-inf, 0.0, 1.0, 1, 1), -inf);
        assert_eq!(Rf_pnorm5(inf, 0.0, 1.0, 1, 1), 0.0);
        assert_eq!(Rf_dnorm4(inf, 0.0, 1.0, 0), 0.0);
        assert_eq!(Rf_dnorm4(-inf, 0.0, 1.0, 1), -inf);
        // Extreme tails: the plain scale underflows, the log scale doesn't.
        assert_eq!(Rf_pnorm5(-40.0, 0.0, 1.0, 1, 0), 0.0);
        let log_tail = Rf_pnorm5(-40.0, 0.0, 1.0, 1, 1);
        assert!(log_tail.is_finite() && log_tail < -800.0, "{log_tail}");
        let deep_quantile = Rf_qnorm5(-1e5, 0.0, 1.0, 1, 1);
        assert!(
            deep_quantile.is_finite() && deep_quantile < -400.0,
            "{deep_quantile}"
        );
    }
}

// endregion

// region: identities independent of R's results

fn pnorm_at_zero_is_half() {
    assert_eq!(rmath::pnorm(0.0, 0.0, 1.0, true, false), 0.5);
    assert_eq!(rmath::pnorm(0.0, 0.0, 1.0, false, false), 0.5);
    // Same point after shifting and scaling.
    assert_eq!(rmath::pnorm(1.5, 1.5, 2.5, true, false), 0.5);
    assert_close(
        "log pnorm(0)",
        rmath::pnorm(0.0, 0.0, 1.0, true, true),
        0.5f64.ln(),
        4.0 * f64::EPSILON,
    );
}

/// `pnorm(-x) = 1 - pnorm(x)`, expressed through the upper-tail flag (never
/// by subtracting from 1): `P[X <= -x]` must equal `P[X > x]`.
fn pnorm_reflection_via_upper_tail() {
    let xs = [
        0.0, 0.1, 0.5, 0.67, 0.7, 1.0, 2.5, 5.0, 10.0, 20.0, 37.0, 38.5, 40.0,
    ];
    for x in xs {
        for log_p in [false, true] {
            let lower = rmath::pnorm(-x, 0.0, 1.0, true, log_p);
            let upper = rmath::pnorm(x, 0.0, 1.0, false, log_p);
            assert_eq!(lower, upper, "reflection at x = {x}, log_p = {log_p}");
        }
    }
}

/// For df = 2 the survival function is `exp(-q / 2)`, so the upper-tail
/// quantile of the log probability `lp` is `-2 * lp`.
fn qchisq_df2_upper_log_quantile() {
    for lp in [-1e-8, -0.01, -0.5, -1.0, -5.0, -50.0, -700.0, -1e4] {
        let q = rmath::qchisq(lp, 2.0, false, true);
        assert_close(&format!("qchisq({lp}, 2) upper/log"), q, -2.0 * lp, 1e-14);
    }
}

/// The quantile function inverts the distribution function on the log
/// scale, on the accurate side of each tail.
fn qnorm_inverts_pnorm_in_the_tails() {
    for x in [-38.0, -20.0, -5.0, -0.5, 0.0] {
        let lp = rmath::pnorm(x, 0.0, 1.0, true, true);
        let back = rmath::qnorm(lp, 0.0, 1.0, true, true);
        assert!(
            (back - x).abs() <= 1e-12 * x.abs().max(1.0),
            "{x} -> {back}"
        );
    }
    for x in [0.5, 5.0, 20.0, 38.0] {
        let lp = rmath::pnorm(x, 0.0, 1.0, false, true);
        let back = rmath::qnorm(lp, 0.0, 1.0, false, true);
        assert!(
            (back - x).abs() <= 1e-12 * x.abs().max(1.0),
            "{x} -> {back}"
        );
    }
}

// endregion

// region: every distribution against R

/// Which inputs a distribution is evaluated at.
#[derive(Clone, Copy)]
enum Support {
    /// `.mx_x`: the real line, far tails and specials.
    Real,
    /// `.mx_k`: counts, a non-integer and specials.
    Count,
}

type Density = fn(f64, &[f64], bool) -> f64;
type Tail = fn(f64, &[f64], bool, bool) -> f64;

/// The safe functions of a distribution next to the R functions they match.
struct Family {
    /// What follows `d`, `p` and `q` in R's names.
    r: &'static str,
    /// R's arguments between the first one and the flags.
    args: &'static str,
    support: Support,
    density: Option<Density>,
    probability: Tail,
    quantile: Tail,
    params: Vec<Vec<f64>>,
}

/// `family!("gamma", "{}, scale = {}", Real, dgamma pgamma qgamma (shape, scale), [..])`
macro_rules! family {
    (@functions $r:literal, $args:literal, $support:ident, $density:expr,
     $p:ident $q:ident ($($a:ident),*), $params:expr) => {
        Family {
            r: $r,
            args: $args,
            support: Support::$support,
            density: $density,
            probability: |x, v, lower, log| {
                let &[$($a),*] = v else { panic!("parameter count of {}", $r) };
                rmath::$p(x, $($a,)* lower, log)
            },
            quantile: |x, v, lower, log| {
                let &[$($a),*] = v else { panic!("parameter count of {}", $r) };
                rmath::$q(x, $($a,)* lower, log)
            },
            params: $params.iter().map(|v| v.to_vec()).collect(),
        }
    };
    ($r:literal, $args:literal, $support:ident,
     $d:ident $p:ident $q:ident ($($a:ident),*), $params:expr) => {
        family!(@functions $r, $args, $support, Some(|x, v, log| {
            let &[$($a),*] = v else { panic!("parameter count of {}", $r) };
            rmath::$d(x, $($a,)* log)
        }), $p $q ($($a),*), $params)
    };
}

fn families() -> Vec<Family> {
    const INF: f64 = f64::INFINITY;
    vec![
        family!("unif", "{}, {}", Real, dunif punif qunif (min, max),
            [[0.0, 1.0], [-2.5, 8.25], [1.0, 1.0], [1.0, 0.0], [0.0, INF]]),
        family!("gamma", "{}, scale = {}", Real, dgamma pgamma qgamma (shape, scale),
            [[2.0, 1.0], [0.25, 4.0], [100.0, 0.5], [0.0, 1.0], [-1.0, 1.0], [1.0, 0.0], [1.0, -2.0]]),
        family!("beta", "{}, {}", Real, dbeta pbeta qbeta (shape1, shape2),
            [[2.0, 3.0], [0.5, 0.5], [40.0, 0.25], [0.0, 2.0], [INF, 1.0], [-1.0, 1.0]]),
        family!("lnorm", "{}, {}", Real, dlnorm plnorm qlnorm (meanlog, sdlog),
            [[0.0, 1.0], [1.5, 0.25], [0.0, 0.0], [0.0, -1.0]]),
        family!("chisq", "{}", Real, dchisq pchisq qchisq (df),
            [[1.0], [7.5], [100.0], [0.0], [-1.0]]),
        family!("chisq", "{}, ncp = {}", Real, dnchisq pnchisq qnchisq (df, ncp),
            [[3.0, 2.0], [7.5, 0.0], [4.0, 90.0], [-1.0, 1.0], [2.0, -1.0], [2.0, INF]]),
        family!("f", "{}, {}", Real, df pf qf (df1, df2),
            [[3.0, 7.0], [1.0, 1.0], [4.0, INF], [INF, 5.0], [0.0, 3.0]]),
        family!("f", "{}, {}, ncp = {}", Real, dnf pnf qnf (df1, df2, ncp),
            [[3.0, 7.0, 1.5], [4.0, 12.0, 0.0], [3.0, 7.0, -1.0], [3.0, 7.0, INF]]),
        family!("t", "{}", Real, dt pt qt (df),
            [[1.0], [2.5], [30.0], [INF], [0.0]]),
        family!("t", "{}, ncp = {}", Real, dnt pnt qnt (df, ncp),
            [[3.0, 1.5], [12.0, -0.5], [12.0, 0.0], [0.0, 1.0]]),
        family!("beta", "{}, {}, ncp = {}", Real, dnbeta pnbeta qnbeta (shape1, shape2, ncp),
            [[2.0, 3.0, 1.5], [2.0, 3.0, 0.0], [2.0, 3.0, -1.0], [0.0, 3.0, 1.0]]),
        family!("binom", "{}, {}", Count, dbinom pbinom qbinom (size, prob),
            [[10.0, 0.25], [1000.0, 0.5], [10.0, 0.0], [10.0, 1.0], [0.0, 0.5], [2.5, 0.5], [10.0, 1.5], [-1.0, 0.5]]),
        family!("cauchy", "{}, {}", Real, dcauchy pcauchy qcauchy (location, scale),
            [[0.0, 1.0], [-1.5, 2.5], [1.0, 0.0], [0.0, -1.0]]),
        // R's functions take the rate, whose reciprocal is exact here.
        family!("exp", "rate = 1 / {}", Real, dexp pexp qexp (scale),
            [[1.0], [4.0], [0.125], [-2.0]]),
        family!("geom", "{}", Count, dgeom pgeom qgeom (prob),
            [[0.25], [0.875], [1.0], [0.0], [1.5]]),
        family!("hyper", "{}, {}, {}", Count, dhyper phyper qhyper (m, n, k),
            [[10.0, 7.0, 8.0], [50.0, 200.0, 25.0], [10.0, 7.0, 0.0], [10.0, 7.0, 18.0], [-1.0, 7.0, 3.0], [2.5, 7.0, 3.0]]),
        family!("nbinom", "{}, {}", Count, dnbinom pnbinom qnbinom (size, prob),
            [[3.0, 0.25], [0.5, 0.5], [3.0, 1.0], [0.0, 0.5], [-1.0, 0.5], [3.0, 0.0]]),
        family!("nbinom", "{}, mu = {}", Count, dnbinom_mu pnbinom_mu qnbinom_mu (size, mu),
            [[3.0, 4.5], [0.5, 100.0], [3.0, 0.0], [-1.0, 2.0], [3.0, -1.0]]),
        family!("pois", "{}", Count, dpois ppois qpois (lambda),
            [[2.5], [100.0], [0.0], [-1.0]]),
        family!("weibull", "{}, {}", Real, dweibull pweibull qweibull (shape, scale),
            [[2.0, 1.5], [0.5, 4.0], [0.0, 1.0], [1.0, -1.0]]),
        family!("logis", "{}, {}", Real, dlogis plogis qlogis (location, scale),
            [[0.0, 1.0], [2.5, 0.25], [1.0, 0.0], [0.0, -1.0]]),
        family!("wilcox", "{}, {}", Count, dwilcox pwilcox qwilcox (m, n),
            [[3.0, 4.0], [12.0, 9.0], [3.75, 4.0], [0.0, 5.0], [-1.0, 5.0]]),
        family!("signrank", "{}", Count, dsignrank psignrank qsignrank (n),
            [[1.0], [5.0], [30.0], [4.75], [0.0], [-1.0]]),
        // R's order, which is not the C routine's.
        family!(@functions "tukey", "{}, {}, {}", Real, None, ptukey qtukey (nmeans, df, nranges),
            [[3.0, 10.0, 1.0], [2.0, 4.5, 3.0], [1.0, 10.0, 1.0], [3.0, 1.0, 1.0], [3.0, 10.0, 0.5]]),
    ]
}

fn compare(call: &str, inputs: &[f64], f: impl Fn(f64) -> f64) {
    let (want, na) = r_values(call);
    assert_eq!(want.len(), inputs.len(), "{call}");
    for (i, &x) in inputs.iter().enumerate() {
        assert_same(call, x, f(x), want[i], na[i]);
    }
}

#[test]
fn distributions_match_r() {
    r_test_utils::with_r_thread(|| {
        define_inputs();
        r_str!(".mx_k <- c(-Inf, -1, 0, 1, 2, 3, 5, 10, 21, 50, 500, 1e5, 2.5, Inf, NA, NaN)")
            .expect("define .mx_k");
        // The far ends make the non-central searches slow without testing
        // more of the wrappers.
        r_str!(".mx_q <- c(0, 1e-10, 0.025, 0.5, 0.875, 1 - 1e-10, 1, -0.1, 1.1, NA, NaN)")
            .expect("define .mx_q");
        r_str!(".mx_lq <- c(-Inf, -50, -5, log(0.5), -0.01, -1e-10, 0, 0.5, NA, NaN)")
            .expect("define .mx_lq");
        without_warnings(|| {
            for family in families() {
                let Family { r, args, .. } = family;
                // R checks for missing parameters before it calls the C
                // routine, and not every routine does it again.
                let mut params = family.params.clone();
                for position in 0..params[0].len() {
                    let mut missing = params[0].clone();
                    missing[position] = f64::NAN;
                    params.push(missing);
                }
                let (input, at) = match family.support {
                    Support::Real => (".mx_x", r_reals(".mx_x")),
                    Support::Count => (".mx_k", r_reals(".mx_k")),
                };
                for params in &params {
                    let args = r_args(args, params);
                    for log in [false, true] {
                        let log_r = r_bool(log.into());
                        if let Some(density) = family.density {
                            let call = format!("d{r}({input}, {args}, log = {log_r})");
                            compare(&call, &at, |x| density(x, params, log));
                        }
                        let p_input = if log { ".mx_lq" } else { ".mx_q" };
                        let ps = r_reals(p_input);
                        for lower in [true, false] {
                            let flags =
                                format!("lower.tail = {}, log.p = {log_r}", r_bool(lower.into()));
                            let call = format!("p{r}({input}, {args}, {flags})");
                            compare(&call, &at, |x| (family.probability)(x, params, lower, log));
                            let call = format!("q{r}({p_input}, {args}, {flags})");
                            compare(&call, &ps, |p| (family.quantile)(p, params, lower, log));
                        }
                    }
                }
            }
        });
    });
}

// endregion

// region: special and helper functions against R

type One = fn(f64) -> f64;
type Two = fn(f64, f64) -> f64;

#[test]
fn special_functions_match_r() {
    r_test_utils::with_r_thread(|| {
        r_str!(
            ".mx_s <- c(-Inf, -20.5, -5.5, -2, -1, -0.75, -0.5, -0.25, -1e-5, 0, 1e-300, 1e-10, \
             0.25, 0.5, 1, 1.5, 2, 3.25, 5, 10, 49.5, 171, 172, 1e5, Inf, NA, NaN)"
        )
        .expect("define .mx_s");
        let at = r_reals(".mx_s");
        let one: [(&str, One); 10] = [
            ("gamma(.mx_s)", rmath::gammafn),
            ("lgamma(.mx_s)", rmath::lgammafn),
            ("lgamma(.mx_s)", |x| rmath::lgammafn_sign(x).0),
            ("digamma(.mx_s)", rmath::digamma),
            ("trigamma(.mx_s)", rmath::trigamma),
            ("psigamma(.mx_s, 2)", rmath::tetragamma),
            ("psigamma(.mx_s, 3)", rmath::pentagamma),
            ("trunc(.mx_s)", rmath::ftrunc),
            ("sign(.mx_s)", rmath::sign),
            ("tanpi(.mx_s)", rmath::tanpi),
        ];
        // The second argument is recycled along `.mx_s`, one value at a time.
        let two: [(&str, Two, &[f64]); 16] = [
            (
                "beta(.mx_s, {})",
                rmath::beta,
                &[0.5, 3.0, 0.0, -1.0, 200.0],
            ),
            (
                "lbeta(.mx_s, {})",
                rmath::lbeta,
                &[0.5, 3.0, 0.0, -1.0, 200.0],
            ),
            (
                "choose(.mx_s, {})",
                rmath::choose,
                &[0.0, 1.0, 4.0, 40.0, -1.0, 2.5],
            ),
            (
                "choose({}, .mx_s)",
                |k, n| rmath::choose(n, k),
                &[10.0, -3.5, 0.5],
            ),
            (
                "lchoose(.mx_s, {})",
                rmath::lchoose,
                &[0.0, 1.0, 4.0, 40.0, -1.0, 2.5],
            ),
            (
                "psigamma(.mx_s, {})",
                rmath::psigamma,
                &[0.0, 1.0, 6.0, 100.0, 101.0, -1.0, 1.75],
            ),
            ("round(.mx_s, {})", rmath::fround, &[0.0, 1.0, 3.0, -1.0]),
            ("signif(.mx_s, {})", rmath::fprec, &[1.0, 2.0, 6.0]),
            (
                ".mx_s ^ {}",
                rmath::r_pow,
                &[0.0, 1.0, 2.0, 3.0, -1.0, 0.5, f64::INFINITY],
            ),
            (
                "{} ^ .mx_s",
                |y, x| rmath::r_pow(x, y),
                &[0.0, 1.0, 2.0, 0.5],
            ),
            (
                "besselI(.mx_s, {})",
                |x, nu| rmath::bessel_i(x, nu, false),
                &[0.0, 1.0, 2.5, -0.5],
            ),
            (
                "besselI(.mx_s, {}, TRUE)",
                |x, nu| rmath::bessel_i(x, nu, true),
                &[0.0, 1.0, 2.5, -0.5],
            ),
            (
                "besselK(.mx_s, {})",
                |x, nu| rmath::bessel_k(x, nu, false),
                &[0.0, 1.0, 2.5, -0.5],
            ),
            (
                "besselK(.mx_s, {}, TRUE)",
                |x, nu| rmath::bessel_k(x, nu, true),
                &[0.0, 1.0, 2.5, -0.5],
            ),
            (
                "besselJ(.mx_s, {})",
                rmath::bessel_j,
                &[0.0, 1.0, 2.5, -0.5],
            ),
            (
                "besselY(.mx_s, {})",
                rmath::bessel_y,
                &[0.0, 1.0, 2.5, -0.5],
            ),
        ];
        without_warnings(|| {
            for (call, f) in one {
                compare(call, &at, f);
            }
            for (call, f, seconds) in two {
                for second in seconds.iter().copied().chain([f64::NAN]) {
                    compare(&r_args(call, &[second]), &at, |x| f(x, second));
                }
            }
        });
    });
}

// endregion

// region: random draws against R

/// Twenty draws of a distribution and R's for the same seed, which must also
/// leave the generator in the same state.
fn same_draws(call: &str, draw: impl Fn(&RngGuard) -> f64) {
    r_str!("set.seed(20251225)").expect("seed");
    let (want, na) = r_values(call);
    r_str!(".mx_state <- .Random.seed; set.seed(20251225)").expect("seed again");
    let got = with_rng(|rng| (0..want.len()).map(|_| draw(rng)).collect::<Vec<_>>());
    for (i, &value) in got.iter().enumerate() {
        assert_same(
            call,
            f64::from(u32::try_from(i).unwrap()),
            value,
            want[i],
            na[i],
        );
    }
    assert_eq!(
        r_flags("identical(.Random.seed, .mx_state)"),
        [true],
        "{call}: the generator's state differs from R's"
    );
}

#[test]
fn draws_match_r() {
    r_test_utils::with_r_thread(|| {
        same_draws("rnorm(20, 1.5, 2.5)", |r| r.rnorm(1.5, 2.5));
        same_draws("rnorm(20, 0, -1)", |r| r.rnorm(0.0, -1.0));
        same_draws("runif(20, -1, 3.5)", |r| r.runif(-1.0, 3.5));
        same_draws("rgamma(20, 0.5, scale = 4)", |r| r.rgamma(0.5, 4.0));
        same_draws("rgamma(20, 9, scale = 0.25)", |r| r.rgamma(9.0, 0.25));
        same_draws("rbeta(20, 0.5, 0.75)", |r| r.rbeta(0.5, 0.75));
        same_draws("rbeta(20, 3, 2)", |r| r.rbeta(3.0, 2.0));
        same_draws("rlnorm(20, 1, 0.5)", |r| r.rlnorm(1.0, 0.5));
        same_draws("rchisq(20, 3)", |r| r.rchisq(3.0));
        same_draws("rchisq(20, 3, ncp = 1.5)", |r| r.rnchisq(3.0, 1.5));
        same_draws("rf(20, 3, 8)", |r| r.rf(3.0, 8.0));
        same_draws("rt(20, 4.5)", |r| r.rt(4.5));
        same_draws("rbinom(20, 10, 0.25)", |r| r.rbinom(10.0, 0.25));
        same_draws("rbinom(20, 1000, 0.5)", |r| r.rbinom(1000.0, 0.5));
        same_draws("rbinom(20, 10, 1.5)", |r| r.rbinom(10.0, 1.5));
        same_draws("rcauchy(20, 1, 0.5)", |r| r.rcauchy(1.0, 0.5));
        same_draws("rexp(20, rate = 0.25)", |r| r.rexp(4.0));
        same_draws("rgeom(20, 0.125)", |r| r.rgeom(0.125));
        same_draws("rhyper(20, 10, 7, 8)", |r| r.rhyper(10.0, 7.0, 8.0));
        same_draws("rhyper(20, 1000, 700, 800)", |r| {
            r.rhyper(1000.0, 700.0, 800.0)
        });
        same_draws("rnbinom(20, 3, 0.25)", |r| r.rnbinom(3.0, 0.25));
        same_draws("rnbinom(20, 3, mu = 4.5)", |r| r.rnbinom_mu(3.0, 4.5));
        same_draws("rpois(20, 2.5)", |r| r.rpois(2.5));
        same_draws("rpois(20, 100)", |r| r.rpois(100.0));
        same_draws("rweibull(20, 2, 1.5)", |r| r.rweibull(2.0, 1.5));
        same_draws("rlogis(20, 1, 0.5)", |r| r.rlogis(1.0, 0.5));
        same_draws("rwilcox(20, 12, 9)", |r| r.rwilcox(12.0, 9.0));
        same_draws("rsignrank(20, 30)", |r| r.rsignrank(30.0));
    });
}

type Draw = fn(&RngGuard, f64, f64) -> f64;

/// R's vectorised functions leave this check to the C routines.
#[test]
fn draws_with_a_missing_parameter_are_nan() {
    r_test_utils::with_r_thread(|| {
        let nan = f64::NAN;
        let draws: [(&str, Draw); 20] = [
            ("rnorm", |r, a, b| r.rnorm(a, b)),
            ("runif", |r, a, b| r.runif(a, b)),
            ("rgamma", |r, a, b| r.rgamma(a, b)),
            ("rbeta", |r, a, b| r.rbeta(a, b)),
            ("rlnorm", |r, a, b| r.rlnorm(a, b)),
            ("rchisq", |r, a, b| r.rchisq(a + b)),
            ("rnchisq", |r, a, b| r.rnchisq(a, b)),
            ("rf", |r, a, b| r.rf(a, b)),
            ("rt", |r, a, b| r.rt(a + b)),
            ("rbinom", |r, a, b| r.rbinom(a, b)),
            ("rcauchy", |r, a, b| r.rcauchy(a, b)),
            ("rexp", |r, a, b| r.rexp(a + b)),
            ("rgeom", |r, a, b| r.rgeom(a + b)),
            ("rhyper", |r, a, b| r.rhyper(a, 3.0, b)),
            ("rnbinom", |r, a, b| r.rnbinom(a, b)),
            ("rnbinom_mu", |r, a, b| r.rnbinom_mu(a, b)),
            ("rpois", |r, a, b| r.rpois(a + b)),
            ("rweibull", |r, a, b| r.rweibull(a, b)),
            ("rlogis", |r, a, b| r.rlogis(a, b)),
            ("rwilcox", |r, a, b| r.rwilcox(a, b)),
        ];
        with_rng(|rng| {
            for (name, draw) in draws {
                assert!(draw(rng, nan, 1.0).is_nan(), "{name}: first parameter");
                assert!(draw(rng, 1.0, nan).is_nan(), "{name}: second parameter");
            }
            assert!(rng.rsignrank(nan).is_nan());
        });
    });
}

#[test]
fn multinomial_draws_match_r() {
    r_test_utils::with_r_thread(|| {
        r_str!("set.seed(1)").expect("seed");
        let want = r_reals("as.numeric(rmultinom(5, 12, c(0.25, 0.5, 0, 0.25)))");
        r_str!("set.seed(1)").expect("seed again");
        let mut counts = [0; 20];
        with_rng(|rng| {
            for draw in counts.chunks_mut(4) {
                rng.rmultinom(12, &[0.25, 0.5, 0.0, 0.25], draw);
            }
        });
        assert_eq!(counts.map(f64::from).to_vec(), want);

        with_rng(|rng| {
            // R marks the first thing it refuses and stops there.
            let mut counts = [7; 3];
            rng.rmultinom(-1, &[0.5, 0.25, 0.25], &mut counts);
            assert_eq!(counts, [i32::MIN, 7, 7]);
            let mut counts = [7; 3];
            rng.rmultinom(5, &[0.5, 1.5, 0.25], &mut counts);
            assert_eq!(counts, [0, i32::MIN, 7]);
            rng.rmultinom(5, &[], &mut []);

            let refused = |f: &dyn Fn()| {
                let payload = std::panic::catch_unwind(std::panic::AssertUnwindSafe(f))
                    .expect_err("refused arguments");
                miniextendr_api::unwind_protect::panic_payload_to_string(&*payload).into_owned()
            };
            let text = refused(&|| rng.rmultinom(5, &[0.5, 0.5], &mut [0; 3]));
            assert!(text.contains("same length"), "{text}");
            let text = refused(&|| rng.rmultinom(5, &[0.5, 0.25], &mut [0; 2]));
            assert!(text.contains("probability sum should be 1"), "{text}");
        });
    });
}

// endregion

// region: identities of the other routines

/// The distribution functions of a distribution that is a special case of
/// another agree with it, and closed forms hold on the log scale.
#[test]
fn distribution_identities() {
    r_test_utils::with_r_thread(|| {
        for x in [0.125, 0.5, 1.0, 2.5, 7.0, 30.0] {
            let same =
                |what: &str, a: f64, b: f64| assert_close(&format!("{what} at {x}"), a, b, 1e-12);
            // The upper tail of the exponential distribution is exp(-x / scale).
            same("pexp", rmath::pexp(x, 4.0, false, true), -x / 4.0);
            same(
                "pgamma, shape 1",
                rmath::pgamma(x, 1.0, 4.0, false, true),
                -x / 4.0,
            );
            same(
                "pweibull, shape 1",
                rmath::pweibull(x, 1.0, 4.0, false, true),
                -x / 4.0,
            );
            same(
                "pweibull",
                rmath::pweibull(x, 3.0, 2.0, false, true),
                -(x / 2.0).powi(3),
            );
            same("pchisq, df 2", rmath::pchisq(x, 2.0, false, true), -x / 2.0);
            same("dexp", rmath::dexp(x, 4.0, true), -x / 4.0 - 4f64.ln());
            same(
                "plogis",
                rmath::plogis(x, 0.0, 1.0, false, false),
                1.0 / (1.0 + x.exp()),
            );
            same(
                "plnorm",
                rmath::plnorm(x, 0.5, 2.0, true, false),
                rmath::pnorm(x.ln(), 0.5, 2.0, true, false),
            );
            // One degree of freedom is the Cauchy distribution.
            same(
                "pt, df 1",
                rmath::pt(x, 1.0, false, false),
                rmath::pcauchy(x, 0.0, 1.0, false, false),
            );
            // F(1, df) is the square of t(df).
            same(
                "pf",
                rmath::pf(x * x, 1.0, 5.0, false, false),
                2.0 * rmath::pt(x, 5.0, false, false),
            );
            // A zero non-centrality is the central distribution.
            same(
                "pnchisq",
                rmath::pnchisq(x, 3.0, 0.0, true, false),
                rmath::pchisq(x, 3.0, true, false),
            );
            same(
                "pnf",
                rmath::pnf(x, 3.0, 7.0, 0.0, true, false),
                rmath::pf(x, 3.0, 7.0, true, false),
            );
            same(
                "pnt",
                rmath::pnt(x, 5.0, 0.0, true, false),
                rmath::pt(x, 5.0, true, false),
            );
            // The range of two means is the absolute value of a t variable.
            let t = rmath::pt(x / 2f64.sqrt(), 9.0, false, false);
            let range = rmath::ptukey(x, 2.0, 9.0, 1.0, false, false);
            assert!(
                (range - 2.0 * t).abs() < 1e-8,
                "ptukey at {x}: {range} against {}",
                2.0 * t
            );
        }
        for x in [0.125, 0.5, 0.75] {
            assert_close(
                "pbeta(1, 1)",
                rmath::pbeta(x, 1.0, 1.0, true, false),
                x,
                1e-14,
            );
            assert_close("punif", rmath::punif(x, 0.0, 1.0, true, false), x, 1e-15);
            assert_close(
                "pbeta(3, 1)",
                rmath::pbeta(x, 3.0, 1.0, true, false),
                x.powi(3),
                1e-14,
            );
            let central = rmath::pbeta(x, 2.0, 3.0, true, false);
            assert_close(
                "pnbeta",
                rmath::pnbeta(x, 2.0, 3.0, 0.0, true, false),
                central,
                1e-12,
            );
        }
    });
}

/// Densities of counts sum to 1 and accumulate to the distribution function.
#[test]
fn count_densities_sum_to_one() {
    r_test_utils::with_r_thread(|| {
        let check = |what: &str, last: i32, d: &dyn Fn(f64) -> f64, p: &dyn Fn(f64) -> f64| {
            let mut total = 0.0;
            for k in 0..=last {
                total += d(f64::from(k));
                assert!((p(f64::from(k)) - total).abs() < 1e-12, "{what} at {k}");
            }
            assert!((total - 1.0).abs() < 1e-12, "{what} sums to {total}");
        };
        check(
            "binom",
            12,
            &|x| rmath::dbinom(x, 12.0, 0.375, false),
            &|q| rmath::pbinom(q, 12.0, 0.375, true, false),
        );
        check(
            "hyper",
            8,
            &|x| rmath::dhyper(x, 10.0, 7.0, 8.0, false),
            &|q| rmath::phyper(q, 10.0, 7.0, 8.0, true, false),
        );
        check("pois", 60, &|x| rmath::dpois(x, 7.5, false), &|q| {
            rmath::ppois(q, 7.5, true, false)
        });
        check("geom", 200, &|x| rmath::dgeom(x, 0.25, false), &|q| {
            rmath::pgeom(q, 0.25, true, false)
        });
        check(
            "nbinom",
            250,
            &|x| rmath::dnbinom(x, 3.0, 0.25, false),
            &|q| rmath::pnbinom(q, 3.0, 0.25, true, false),
        );
        check(
            "wilcox",
            30,
            &|x| rmath::dwilcox(x, 5.0, 6.0, false),
            &|q| rmath::pwilcox(q, 5.0, 6.0, true, false),
        );
        check("signrank", 36, &|x| rmath::dsignrank(x, 8.0, false), &|q| {
            rmath::psignrank(q, 8.0, true, false)
        });
        for k in 0..20 {
            let x = f64::from(k);
            // size (1 - prob) / prob is the mean.
            assert_close(
                "dnbinom_mu",
                rmath::dnbinom_mu(x, 3.0, 9.0, false),
                rmath::dnbinom(x, 3.0, 0.25, false),
                1e-12,
            );
            assert_close(
                "pnbinom_mu",
                rmath::pnbinom_mu(x, 3.0, 9.0, true, false),
                rmath::pnbinom(x, 3.0, 0.25, true, false),
                1e-12,
            );
            assert_eq!(
                rmath::dbinom_raw(x, 30.0, 0.25, 0.75, true),
                rmath::dbinom(x, 30.0, 0.25, true)
            );
            assert_eq!(rmath::dpois_raw(x, 2.5, true), rmath::dpois(x, 2.5, true));
        }
        // One arrangement of all, and one set of signs of all.
        assert_close(
            "dwilcox(0)",
            rmath::dwilcox(0.0, 6.0, 4.0, false),
            1.0 / 210.0,
            1e-14,
        );
        assert_close(
            "dsignrank(0)",
            rmath::dsignrank(0.0, 10.0, true),
            -10.0 * 2f64.ln(),
            1e-14,
        );
    });
}

#[test]
fn quantiles_invert_probabilities() {
    r_test_utils::with_r_thread(|| {
        for lp in [-30.0, -5.0, -0.5] {
            for lower in [true, false] {
                let back = |what: &str, got: f64| {
                    assert_close(&format!("{what} at {lp}, {lower}"), got, lp, 1e-7)
                };
                back(
                    "gamma",
                    rmath::pgamma(
                        rmath::qgamma(lp, 2.5, 4.0, lower, true),
                        2.5,
                        4.0,
                        lower,
                        true,
                    ),
                );
                back(
                    "beta",
                    rmath::pbeta(
                        rmath::qbeta(lp, 2.5, 4.0, lower, true),
                        2.5,
                        4.0,
                        lower,
                        true,
                    ),
                );
                back(
                    "t",
                    rmath::pt(rmath::qt(lp, 4.5, lower, true), 4.5, lower, true),
                );
                back(
                    "f",
                    rmath::pf(rmath::qf(lp, 3.0, 8.0, lower, true), 3.0, 8.0, lower, true),
                );
                back(
                    "unif",
                    rmath::punif(rmath::qunif(lp, 0.0, 4.0, true, true), 0.0, 4.0, true, true),
                );
                back(
                    "lnorm",
                    rmath::plnorm(
                        rmath::qlnorm(lp, 1.0, 0.5, lower, true),
                        1.0,
                        0.5,
                        lower,
                        true,
                    ),
                );
                back(
                    "cauchy",
                    rmath::pcauchy(
                        rmath::qcauchy(lp, 0.0, 2.0, lower, true),
                        0.0,
                        2.0,
                        lower,
                        true,
                    ),
                );
                back(
                    "exp",
                    rmath::pexp(rmath::qexp(lp, 2.0, lower, true), 2.0, lower, true),
                );
                back(
                    "weibull",
                    rmath::pweibull(
                        rmath::qweibull(lp, 2.0, 3.0, lower, true),
                        2.0,
                        3.0,
                        lower,
                        true,
                    ),
                );
                back(
                    "logis",
                    rmath::plogis(
                        rmath::qlogis(lp, 0.0, 3.0, lower, true),
                        0.0,
                        3.0,
                        lower,
                        true,
                    ),
                );
            }
        }
        for k in 1..12 {
            let k = f64::from(k);
            assert_eq!(
                rmath::qbinom(
                    rmath::pbinom(k, 20.0, 0.25, true, false),
                    20.0,
                    0.25,
                    true,
                    false
                ),
                k
            );
            assert_eq!(
                rmath::qpois(rmath::ppois(k, 4.0, true, false), 4.0, true, false),
                k
            );
            assert_eq!(
                rmath::qwilcox(
                    rmath::pwilcox(k, 6.0, 7.0, true, false),
                    6.0,
                    7.0,
                    true,
                    false
                ),
                k
            );
            assert_eq!(
                rmath::qsignrank(rmath::psignrank(k, 9.0, true, false), 9.0, true, false),
                k
            );
        }
        // R's search for this quantile stops at 1e-4.
        let q = rmath::qtukey(0.95, 3.0, 10.0, 1.0, true, false);
        assert!((rmath::ptukey(q, 3.0, 10.0, 1.0, true, false) - 0.95).abs() < 1e-4);
    });
}

#[test]
fn special_function_identities() {
    r_test_utils::with_r_thread(|| {
        let inf = f64::INFINITY;
        let ln2 = std::f64::consts::LN_2;
        assert_eq!(rmath::gammafn(5.0), 24.0);
        assert_close(
            "gamma(1/2)",
            rmath::gammafn(0.5),
            std::f64::consts::PI.sqrt(),
            1e-15,
        );
        assert_close(
            "digamma(2) - digamma(1)",
            rmath::digamma(2.0) - rmath::digamma(1.0),
            1.0,
            1e-14,
        );
        assert_close(
            "trigamma(1)",
            rmath::trigamma(1.0),
            std::f64::consts::PI.powi(2) / 6.0,
            1e-14,
        );
        assert_close("beta(2, 3)", rmath::beta(2.0, 3.0), 1.0 / 12.0, 1e-14);
        assert_close("lbeta(2, 3)", rmath::lbeta(2.0, 3.0), -(12f64.ln()), 1e-14);
        assert_eq!(rmath::choose(10.0, 3.0), 120.0);
        assert_close("lchoose", rmath::lchoose(10.0, 3.0), 120f64.ln(), 1e-13);

        // The sign of gamma alternates between the poles.
        for (x, sign) in [
            (2.5, 1),
            (0.5, 1),
            (-0.5, -1),
            (-1.5, 1),
            (-2.5, -1),
            (-20.5, -1),
        ] {
            let (value, got) = rmath::lgammafn_sign(x);
            assert_eq!(got, sign, "sign of gamma({x})");
            assert_close(
                "lgammafn_sign",
                f64::from(got) * value.exp(),
                rmath::gammafn(x),
                1e-12,
            );
        }
        assert_eq!(rmath::lgammafn_sign(-2.0).0, inf);

        // Half orders are elementary functions.
        for x in [0.5f64, 2.0, 9.0] {
            let scale = (2.0 / (std::f64::consts::PI * x)).sqrt();
            assert_close("bessel_j", rmath::bessel_j(x, 0.5), scale * x.sin(), 1e-12);
            assert_close("bessel_y", rmath::bessel_y(x, 0.5), -scale * x.cos(), 1e-12);
            assert_close(
                "bessel_i",
                rmath::bessel_i(x, 0.5, false),
                scale * x.sinh(),
                1e-12,
            );
            assert_close(
                "scaled bessel_i",
                rmath::bessel_i(x, 0.5, true),
                scale * x.sinh() * (-x).exp(),
                1e-12,
            );
            let k = (std::f64::consts::PI / (2.0 * x)).sqrt();
            assert_close(
                "bessel_k",
                rmath::bessel_k(x, 0.5, false),
                k * (-x).exp(),
                1e-12,
            );
            assert_close("scaled bessel_k", rmath::bessel_k(x, 0.5, true), k, 1e-12);
        }

        // Accurate forms: a plain formula where it is good, a series where not.
        assert_close(
            "log1pmx(0.75)",
            rmath::log1pmx(0.75),
            0.75f64.ln_1p() - 0.75,
            1e-13,
        );
        assert_close("log1pmx(1e-9)", rmath::log1pmx(1e-9), -5e-19, 1e-8);
        assert_close("log1pexp(0)", rmath::log1pexp(0.0), ln2, 1e-15);
        assert_eq!(rmath::log1pexp(800.0), 800.0);
        assert_close("log1mexp(log 2)", rmath::log1mexp(ln2), -ln2, 1e-15);
        assert_close(
            "log1mexp(1e-300)",
            rmath::log1mexp(1e-300),
            1e-300f64.ln(),
            1e-15,
        );
        assert_close(
            "lgamma1p",
            rmath::lgamma1p(0.25),
            rmath::lgammafn(1.25),
            1e-13,
        );
        assert_close(
            "lgamma1p near 0",
            rmath::lgamma1p(1e-12),
            -0.577_215_664_901_532_9e-12,
            1e-11,
        );
        assert_close("pow1p", rmath::pow1p(0.5, 3.0), 3.375, 1e-15);
        assert_close(
            "pow1p near 0",
            rmath::pow1p(1e-18, 1e18),
            std::f64::consts::E,
            1e-15,
        );
        assert_close(
            "logspace_add",
            rmath::logspace_add(-1000.0, -1000.0),
            ln2 - 1000.0,
            1e-15,
        );
        assert_close(
            "logspace_sub",
            rmath::logspace_sub(1000.0 + ln2, 1000.0),
            1000.0,
            1e-15,
        );
        assert_eq!(rmath::logspace_sub(3.0, 3.0), -inf);
        assert_eq!(rmath::logspace_sum(&[]), -inf);
        assert_eq!(rmath::logspace_sum(&[-5.5]), -5.5);
        assert_close(
            "logspace_sum",
            rmath::logspace_sum(&[-1000.0; 4]),
            2.0 * ln2 - 1000.0,
            1e-15,
        );

        assert_eq!(rmath::r_pow_di(3.0, 4), 81.0);
        assert_eq!(rmath::r_pow_di(2.0, -3), 0.125);
        assert_eq!(rmath::r_pow_di(f64::NEG_INFINITY, 3), -inf);
        assert!(rmath::r_pow_di(2.0, i32::MIN).is_nan());
        assert_eq!(rmath::r_pow(f64::NAN, 0.0), 1.0);

        // Where these differ from std's functions.
        assert_eq!(rmath::sign(0.0), 0.0);
        assert_eq!(rmath::fsign(-3.0, -0.0), 3.0);
        assert_eq!(rmath::fsign(3.0, -1.0), -3.0);
        assert!(rmath::fmax2(1.0, f64::NAN).is_nan() && rmath::fmin2(f64::NAN, 1.0).is_nan());
        assert_eq!((rmath::fmax2(1.0, 2.0), rmath::fmin2(1.0, 2.0)), (2.0, 1.0));
        assert_eq!(
            (rmath::imax2(-1, 2), rmath::imin2(i32::MIN, 2)),
            (2, i32::MIN)
        );
        assert_eq!(rmath::tanpi(0.25), 1.0);
        assert!(rmath::tanpi(0.5).is_nan());
    });
}

#[test]
fn both_tails_match_pnorm() {
    r_test_utils::with_r_thread(|| {
        for x in [
            f64::NEG_INFINITY,
            -40.0,
            -5.5,
            -0.5,
            0.0,
            0.3,
            2.5,
            38.5,
            f64::INFINITY,
        ] {
            for log_p in [false, true] {
                let want = (
                    rmath::pnorm(x, 0.0, 1.0, true, log_p),
                    rmath::pnorm(x, 0.0, 1.0, false, log_p),
                );
                assert_eq!(
                    rmath::pnorm_both(x, log_p),
                    want,
                    "x = {x}, log_p = {log_p}"
                );
            }
        }
        let (lower, upper) = rmath::pnorm_both(f64::NAN, false);
        assert!(lower.is_nan() && upper.is_nan());
    });
}

/// Each call counts for its own sample sizes. Without freeing the counts in
/// between, R 4.6.1 answers the smaller sample from those of the larger one.
#[test]
fn wilcoxon_counts_follow_the_sample_size() {
    r_test_utils::with_r_thread(|| {
        let large = rmath::pwilcox(40.0, 9.0, 9.0, true, false);
        // Half of the 70 arrangements, and those of the middle value 8.
        assert_close(
            "pwilcox(8, 4, 4)",
            rmath::pwilcox(8.0, 4.0, 4.0, true, false),
            39.0 / 70.0,
            1e-14,
        );
        assert_eq!(rmath::pwilcox(40.0, 9.0, 9.0, true, false), large);
        assert_eq!(rmath::qwilcox(0.5, 4.0, 4.0, true, false), 8.0);
        let large = rmath::psignrank(100.0, 25.0, true, false);
        assert_close(
            "psignrank(2, 3)",
            rmath::psignrank(2.0, 3.0, true, false),
            3.0 / 8.0,
            1e-14,
        );
        assert_eq!(rmath::psignrank(100.0, 25.0, true, false), large);
    });
}

// endregion
