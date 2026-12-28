# `range` and `finite` on number arguments, and the types `InRange` and
# `Finite`. Fixtures: src/rust/limits_tests.rs.

refused <- function(expr, param, message) {
  e <- tryCatch(expr, error = identity)
  expect_s3_class(e, "rust_error")
  expect_identical(e$kind, "conversion")
  expect_identical(e$param, param)
  expect_identical(conditionMessage(e), message)
  invisible(e)
}

test_that("a number outside its range is refused with the range", {
  f <- miniextendr:::limits_scalar
  expect_identical(f(24, 1), 25)
  expect_identical(f(1L, 0, 2), 3)
  workers <- "'workers' must be a single non-negative number, from 1 to 24: got "
  e <- refused(f(25), "workers", paste0(workers, "25"))
  expect_identical(e$rust_type, "u32")
  refused(f(0), "workers", paste0(workers, "0"))
  level <- "'conf.level' must be a single double, from 0 to 1: "
  refused(f(1, 1.5), "conf.level", paste0(level, "got 1.5"))
  refused(f(1, NaN), "conf.level", paste0(level, "got NaN"))
  refused(f(1, 1, -Inf), "lower", "'lower' must be NULL or a single double, finite: got -Inf")
})

test_that("an open range has one limit, and an omitted argument none", {
  f <- miniextendr:::limits_open
  expect_identical(f(2^53, at = c(0, NA, "0.5")), 2^53 + 3)
  refused(
    f(2^53 + 2, 1, 0), "seed",
    "'seed' must be a single non-negative number, at most 9007199254740992: got 9007199254740994"
  )
  by <- "'by' must be a single double, at least 0 and finite: got "
  refused(f(1, Inf, 0), "by", paste0(by, "Inf"))
  refused(f(1, -1, 0), "by", paste0(by, "-1"))
  e <- tryCatch(f(1, 1, c("1", "0.5", "-2", "1")), error = identity)
  expect_match(
    conditionMessage(e),
    "at least 0 and below 1: got 1 (elements 1, 4); got -2 (element 3)",
    fixed = TRUE
  )
  expect_identical(e$index, c(1L, 3L, 4L))
})

test_that("every element of a vector is checked", {
  f <- miniextendr:::limits_vector
  expect_identical(f(c(1, 2), 3L), 6)
  expect_identical(f(numeric(), integer()), 0)
  e <- tryCatch(f(c(1, Inf, NA), 1L), error = identity)
  expect_match(conditionMessage(e), "finite: got Inf (element 2); NA is not allowed (element 3)", fixed = TRUE)
  expect_identical(e$index, 2:3)
  e <- tryCatch(f(1, c(1L, 4L, 0L)), error = identity)
  expect_match(conditionMessage(e), "from 1 to 3: got 4 (element 2); got 0 (element 3)", fixed = TRUE)
})

test_that("the types refuse what the attributes refuse", {
  f <- miniextendr:::limits_typed
  expect_identical(f(24, 1, NULL, c(1, 2)), 28)
  e <- refused(
    f(25, 1, NULL, 1), "workers",
    "'workers' must be a single non-negative number, from 1 to 24: got 25"
  )
  expect_identical(e$rust_type, "u32")
  refused(f(1, -0.5, NULL, 1), "level", "'level' must be a single double, from 0 to 1: got -0.5")
  refused(f(1, 1, Inf, 1), "lower", "'lower' must be NULL or a single double, finite: got Inf")
  expect_error(f(1, 1, 1, c(1, -Inf)), "finite: got -Inf (element 2)", fixed = TRUE)
  expect_error(f(1, 1, 1, NA_real_), "NA")
})

test_that("a custom message replaces the sentence and keeps the fields", {
  f <- miniextendr:::limits_message
  expect_identical(f(0.5, 2, c(1, 2)), 5.5)
  e <- refused(f(0.5, 25, 1), "workers", "`workers` must be from 1 to 24")
  expect_identical(e$rust_type, "u32")
  e <- refused(f(0.5, 1, c(1, -1, NA)), "x", "`x` must not be negative")
  expect_identical(e$index, 2:3)
  refused(f(0.5, 1, c(1, Inf)), "x", "`x` must be finite")
  p <- miniextendr:::LimitsPool$new(2)
  expect_identical(p$stretched(1L, 2), 6)
  refused(p$stretched(0L, 1), "by", "grow by 1 or more")
  refused(p$stretched(1L, Inf), "scale", "scale by a finite number")
})

test_that("a pair of bounds leaves out its limits", {
  f <- miniextendr:::limits_message
  level <- "'level' must be a single double, above 0 and below 1: got "
  refused(f(0, 1, 1), "level", paste0(level, "0"))
  refused(f(1, 1, 1), "level", paste0(level, "1"))
})

test_that("methods and trait methods take limits", {
  pool <- miniextendr:::LimitsPool
  expect_error(pool$new(0), "'workers' must be a single non-negative number, from 1 to 24: got 0", fixed = TRUE)
  p <- pool$new(2)
  expect_identical(p$grown(1L, 2), 6)
  refused(p$grown(0L, 1), "by", "'by' must be a single integer, at least 1: got 0")
  refused(p$grown(1L, Inf), "scale", "'scale' must be a single double, finite: got Inf")
  expect_identical(p$shrunk(1L), 1L)
  refused(p$shrunk(6L), "by", "'by' must be a single integer, from 0 to 5: got 6")
  resized <- miniextendr:::LimitsPool$LimitsResize$resized
  expect_identical(resized(p, 3L), 3L)
  expect_error(resized(p, 25L), "'to' must be a single integer, from 1 to 24: got 25", fixed = TRUE)
})
