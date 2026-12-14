test_that("nested_panic propagates panic", {
  expect_error(nested_panic())
})

test_that("unsafe_C_r_error variants signal errors", {
  expect_error(miniextendr:::unsafe_C_r_error(), "arg1")
  expect_error(miniextendr:::unsafe_C_r_error_in_catch(), "arg1")
})

test_that("joined workers return their checked R API errors to the caller", {
  expect_error(miniextendr:::unsafe_C_r_error_in_thread(), "R's C API was called from a thread other than R's main thread")
  expect_error(miniextendr:::unsafe_C_r_print_in_thread(), "Rprintf called from non-main thread")
  expect_identical(add(20L, 22L), 42L)
})

test_that("check_interrupt functions complete without error when no interrupt is pending", {
  skip_on_cran()
  expect_null(miniextendr:::unsafe_C_check_interupt_after())
  expect_null(miniextendr:::unsafe_C_check_interupt_unwind())
})

test_that("SEXP equality distinguishes pointer identity from value equality", {
  x <- c(1L, 2L)
  res1 <- miniextendr:::unsafe_C_test_sexp_equality(x, x)
  expect_true(res1$pointer_eq)
  expect_true(res1$semantic_eq)

  res2 <- miniextendr:::unsafe_C_test_sexp_equality(c(1L,2L), c(1L,2L))
  expect_false(res2$pointer_eq)
  expect_true(res2$semantic_eq)
})
