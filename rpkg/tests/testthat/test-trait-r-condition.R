# A trait method's value whose conversion into R fails with the condition R
# raised: the implementing shim returns R's object in the tagged value's
# message slot, and the View reads it as the cause (#2437).

test_that("a View reads R's condition from a failed return conversion as the cause", {
  refuse <- function() {
    stop(errorCondition("refused by R", class = "mx_refused", row = 3L))
  }
  e <- tryCatch(miniextendr:::trait_view_calls_r(refuse), error = identity)
  expect_s3_class(e, "rust_error")
  expect_identical(conditionMessage(e), "refused by R")
  expect_s3_class(e$parent, "mx_refused")
  expect_identical(e$parent$row, 3L)
})

test_that("a View reads the value back when the conversion succeeds", {
  expect_identical(miniextendr:::trait_view_calls_r(function() 42L), 42L)
})
