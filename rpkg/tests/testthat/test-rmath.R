# Tests for the scalar miniextendr_api::rmath calls and the RngGuard draws
# through .Call fixtures. miniextendr-api/tests/it/rmath.rs compares every
# routine with R; here are the entry point's warnings, interrupts and RNG state.
#
# stats:: calls the same libR routines, so finite and infinite results must be
# identical. For NA/NaN inputs only the class is compared: stats:: normalises
# the result to NA_real_ / NaN, the C routine returns whatever NaN the
# arithmetic propagates.

x_in <- c(-Inf, -1e10, -40, -38.5, -10, -2.5, -1, -0.3, 0, 0.3, 1, 1.5, 2.5,
          8.25, 10, 38.5, 40, 1e10, Inf, NA, NaN)
p_in <- c(0, 1e-300, 1e-100, 1e-10, 0.001, 0.025, 0.3, 0.5, 0.7, 0.975, 0.999,
          1 - 1e-10, 1 - 2^-53, 1, -0.1, 1.1, NA, NaN)
lp_in <- c(-Inf, -1e5, -800, -50, -5, log(0.5), -0.01, -1e-10, -1e-300, 0, 0.5,
           NA, NaN)
normal_params <- list(c(0, 1), c(1.5, 2.5), c(-3, 0.25), c(1, 0), c(0, Inf))

expect_same_as_stats <- function(got, want) {
  na <- is.na(want)
  expect_identical(is.na(got), na)
  expect_identical(got[!na], want[!na])
}

test_that("rmath_dnorm matches stats::dnorm", {
  for (par in normal_params) {
    for (lg in c(FALSE, TRUE)) {
      want <- suppressWarnings(stats::dnorm(x_in, par[1], par[2], log = lg))
      expect_same_as_stats(rmath_dnorm(x_in, par[1], par[2], lg), want)
    }
  }
})

test_that("rmath_pnorm matches stats::pnorm in both tails and scales", {
  for (par in normal_params) {
    for (lower in c(TRUE, FALSE)) {
      for (lg in c(FALSE, TRUE)) {
        want <- suppressWarnings(
          stats::pnorm(x_in, par[1], par[2], lower.tail = lower, log.p = lg)
        )
        expect_same_as_stats(rmath_pnorm(x_in, par[1], par[2], lower, lg), want)
      }
    }
  }
})

test_that("rmath_qnorm matches stats::qnorm in both tails and scales", {
  for (par in normal_params) {
    for (lower in c(TRUE, FALSE)) {
      for (lg in c(FALSE, TRUE)) {
        p <- if (lg) lp_in else p_in
        want <- suppressWarnings(
          stats::qnorm(p, par[1], par[2], lower.tail = lower, log.p = lg)
        )
        expect_same_as_stats(rmath_qnorm(p, par[1], par[2], lower, lg), want)
      }
    }
  }
})

test_that("rmath_qchisq matches stats::qchisq in both tails and scales", {
  for (df in c(0, 0.5, 1, 2, 7.5, 100)) {
    for (lower in c(TRUE, FALSE)) {
      for (lg in c(FALSE, TRUE)) {
        p <- if (lg) lp_in else p_in
        want <- suppressWarnings(
          stats::qchisq(p, df, lower.tail = lower, log.p = lg)
        )
        expect_same_as_stats(rmath_qchisq(p, df, lower, lg), want)
      }
    }
  }
})

test_that("invalid domains give NaN; only the stats:: wrappers warn", {
  # nmath does not report domain errors; "NaNs produced" comes from the
  # vectorised stats:: wrapper, not from the C routine.
  expect_warning(stats::dnorm(1, 0, -1), "NaNs produced")
  expect_no_warning(res <- rmath_dnorm(1, 0, -1, FALSE))
  expect_true(is.nan(res))

  expect_warning(stats::pnorm(1, 0, -1), "NaNs produced")
  expect_no_warning(res <- rmath_pnorm(1, 0, -1, TRUE, FALSE))
  expect_true(is.nan(res))

  expect_no_warning(res <- rmath_qnorm(c(-0.1, 1.1, 0.5), 0, 1, TRUE, FALSE))
  expect_true(all(is.nan(res[1:2])))
  expect_identical(res[3], 0)

  expect_warning(stats::qchisq(0.5, -1), "NaNs produced")
  expect_no_warning(res <- rmath_qchisq(c(0.5, 1.5), c(-1), TRUE, FALSE))
  expect_true(all(is.nan(res)))
})

test_that("endpoint probabilities map to the ends of the support", {
  expect_identical(rmath_qnorm(c(0, 1), 0, 1, TRUE, FALSE), c(-Inf, Inf))
  expect_identical(rmath_qnorm(c(0, 1), 0, 1, FALSE, FALSE), c(Inf, -Inf))
  expect_identical(rmath_qnorm(c(-Inf, 0), 0, 1, TRUE, TRUE), c(-Inf, Inf))
  expect_identical(rmath_qchisq(c(0, 1), 3, TRUE, FALSE), c(0, Inf))
  expect_identical(rmath_pnorm(c(-Inf, Inf), 0, 1, TRUE, FALSE), c(0, 1))
  expect_identical(rmath_pnorm(c(-Inf, Inf), 0, 1, TRUE, TRUE), c(-Inf, 0))
})

test_that("identities hold without consulting stats::", {
  # Phi(0) = 1/2 in either tail.
  expect_identical(rmath_pnorm(0, 0, 1, TRUE, FALSE), 0.5)
  expect_identical(rmath_pnorm(0, 0, 1, FALSE, FALSE), 0.5)

  # Reflection pnorm(-x) = 1 - pnorm(x), through the upper-tail flag.
  x <- c(0, 0.1, 0.5, 0.67, 0.7, 1, 2.5, 5, 10, 20, 37, 38.5, 40)
  for (lg in c(FALSE, TRUE)) {
    expect_identical(
      rmath_pnorm(-x, 0, 1, TRUE, lg),
      rmath_pnorm(x, 0, 1, FALSE, lg)
    )
  }

  # df = 2: the upper-tail quantile of log probability lp is -2 * lp.
  lp <- c(-1e-8, -0.01, -0.5, -1, -5, -50, -700, -1e4)
  expect_equal(rmath_qchisq(lp, 2, FALSE, TRUE), -2 * lp, tolerance = 1e-14)
})

test_that("extreme tails stay finite on the log scale", {
  expect_identical(rmath_pnorm(-40, 0, 1, TRUE, FALSE), 0)
  lp <- rmath_pnorm(-40, 0, 1, TRUE, TRUE)
  expect_true(is.finite(lp) && lp < -800)
  q <- rmath_qnorm(-1e5, 0, 1, TRUE, TRUE)
  expect_true(is.finite(q) && q < -400)
  expect_equal(rmath_qnorm(lp, 0, 1, TRUE, TRUE), -40, tolerance = 1e-12)
})

test_that("a domain error under warn = 2 keeps every result in place", {
  old <- options(warn = 2L)
  on.exit(options(old), add = TRUE)
  expect_identical(
    rmath_qnorm(c(-1, 0.5, 2, 0, NA_real_), 0, 1, TRUE, FALSE),
    c(NaN, 0, NaN, -Inf, NA_real_)
  )
})

test_that("a warning from the C routine reaches R's handlers and leaves the result", {
  want <- suppressWarnings(stats::dpois(c(1.5, 2, NA, -1), 2))
  expect_warning(got <- rmath_dpois(c(1.5, 2, NA, -1), 2, FALSE), "non-integer x = 1.5")
  expect_same_as_stats(got, want)
  expect_no_warning(rmath_dpois(c(0, 1, 2), 2, FALSE))
})

test_that("a warning promoted by warn = 2 is an R error, and the next call works", {
  old <- options(warn = 2L)
  on.exit(options(old), add = TRUE)
  expect_error(rmath_dpois(c(0, 1.5, 2), 2, FALSE), "non-integer x = 1.5")
  expect_identical(rmath_dpois(c(0, 2), 2, TRUE), stats::dpois(c(0, 2), 2, log = TRUE))
})

test_that("draws continue R's stream under a seed", {
  set.seed(42)
  want <- c(stats::rgamma(7, 2.5, scale = 0.5), stats::rbinom(7, 40, 0.25),
            stats::rwilcox(7, 6, 5), stats::runif(1))
  set.seed(42)
  got <- c(rmath_draws(7L), stats::runif(1))
  expect_identical(got, want)
})

test_that("a multinomial draw is rmultinom()'s, and probabilities must sum to 1", {
  prob <- c(0.25, 0.5, 0.25)
  set.seed(7)
  want <- stats::rmultinom(1, 30, prob)[, 1]
  set.seed(7)
  expect_identical(rmath_rmultinom(30L, prob), want)
  expect_error(rmath_rmultinom(30L, c(0.5, 0.25)), "probability sum should be 1")
})

test_that("an interrupt while R counts unwinds Rust and leaves the session usable", {
  skip_if_not_installed("callr")
  skip_on_os("windows")
  skip_if(grepl("emscripten", R.version$platform, fixed = TRUE), "requires subprocesses")
  files <- tempfile(c("ready", "sent", "dropped"))
  on.exit(unlink(files), add = TRUE)
  child <- callr::r_bg(function(files) {
    caught <- tryCatch(
      miniextendr:::rmath_interrupted_psignrank(files[1], files[2], files[3]),
      interrupt = class
    )
    # The signal is spent and `sent` exists: this one runs to the end.
    list(caught = caught, dropped = file.exists(files[3]),
         again = miniextendr:::rmath_interrupted_psignrank(files[1], files[2], files[3]))
  }, args = list(files), libpath = .libPaths())
  on.exit(if (child$is_alive()) child$kill(), add = TRUE)
  deadline <- Sys.time() + 30
  while (!file.exists(files[1]) && child$is_alive() && Sys.time() < deadline) Sys.sleep(0.02)
  expect_true(file.exists(files[1]))
  child$signal(2L)
  file.create(files[2])
  child$wait(10000)
  result <- child$get_result()
  expect_identical(result$caught, c("interrupt", "condition"))
  expect_true(result$dropped)
  expect_identical(result$again, stats::psignrank(200, 40))
})
