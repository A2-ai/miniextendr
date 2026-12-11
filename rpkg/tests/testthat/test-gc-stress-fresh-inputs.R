fresh_eval_inputs <- function() {
  list(miniextendr:::gc_stress_fresh_eval_inputs(),
       miniextendr:::gc_stress_fresh_s4_slots())
}

test_that("environment and S4 helpers accept freshly allocated inputs", {
  expect_identical(fresh_eval_inputs(), list(NULL, NULL))
})

test_that("quoted expressions and quosures accept newly constructed masks", {
  skip_if_not_installed("rlang")
  expect_null(miniextendr:::gc_stress_fresh_masks(x, x))
})

test_that("environment and S4 helpers keep their inputs during GC", {
  skip_gc_stress_if_disabled()
  gctorture(TRUE)
  on.exit(gctorture(FALSE), add = TRUE)
  result <- fresh_eval_inputs()
  gctorture(FALSE)
  expect_identical(result, list(NULL, NULL))
})

test_that("quoted expressions and quosures keep their masks during GC", {
  skip_gc_stress_if_disabled()
  skip_if_not_installed("rlang")
  loadNamespace("rlang")
  gctorture(TRUE)
  on.exit(gctorture(FALSE), add = TRUE)
  result <- miniextendr:::gc_stress_fresh_masks(x, x)
  gctorture(FALSE)
  expect_null(result)
})
