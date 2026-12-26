# ParCollectR::collect_r(), from src/rust/par_collect_tests.rs.

skip_if_missing_feature("rayon")

test_that("a parallel iterator fills an R vector in order", {
  # Long enough for several workers.
  x <- as.numeric(1:200000)
  expect_identical(par_collect_sqrt(x), sqrt(x))
  expect_identical(par_collect_sqrt(c(NA, NaN, Inf, 0)), sqrt(c(NA, NaN, Inf, 0)))
  expect_identical(par_collect_sqrt(numeric()), numeric())
  expect_identical(par_collect_weighted(200000:1), (200000:1) * as.numeric(1:200000))
})
