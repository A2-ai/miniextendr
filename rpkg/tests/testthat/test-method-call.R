test_that("a call-less method omits its call on both sides of the boundary", {
  caught <- function(expr) tryCatch(expr, error = identity)
  e <- caught(CallScore$new(1.5))
  expect_identical(e$param, "score")
  expect_null(conditionCall(e))

  x <- CallScore$new(3L)
  e <- caught(x$choose("invalid"))
  expect_identical(e$param, "side")
  expect_null(conditionCall(e))
  e <- caught(x$choose("left"))
  expect_s3_class(e, "rust_error")
  expect_match(conditionMessage(e), "left unavailable", fixed = TRUE)
  expect_null(conditionCall(e))
  w <- tryCatch(x$choose("right"), warning = identity)
  expect_s3_class(w, "rust_warning")
  expect_null(conditionCall(w))
  expect_identical(suppressWarnings(x$choose("right")), 3L)

  # The setter has its own policy even though the getter has none.
  e <- caught(x$score <- NA_integer_)
  expect_identical(e$param, "value")
  expect_null(conditionCall(e))
  e <- caught(x$score <- -1L)
  expect_s3_class(e, "rust_error")
  expect_match(conditionMessage(e), "negative score", fixed = TRUE)
  expect_null(conditionCall(e))
  expect_identical(x$score, 3L)
  expect_identical(conditionCall(caught(x$checked())), quote(x$checked()))
})

test_that("trait blocks suppress calls on written, inherited and registered methods", {
  x <- CallScore$new(3L)
  for (method in list(CallScore$ScoreCheck$check,
                      CallScore$ScoreCheck$check_default,
                      CallScore$ScoreLimit$limit)) {
    expect_identical(method(x, 5L), 3L)
    e <- tryCatch(method(x, NA_integer_), error = identity)
    expect_identical(e$param, "value")
    expect_null(conditionCall(e))
  }
})
