# Class and trait method captures (#1839). Call the method from the
# checking frame itself, so we can compare the returned environment by identity.
check_method_capture <- function(obj, method = NULL) {
  caller <- environment()
  x <- 41L
  got <- if (is.null(method)) {
    obj$mx_capture(cond = stop("forced"), tidy = x + !!1L)
  } else {
    method(obj, cond = stop("forced"), tidy = x + !!1L)
  }
  expect_identical(got$expr, quote(stop("forced")))
  expect_identical(got$env, caller)
  expect_identical(rlang::quo_get_env(got$tidy), caller)
  expect_identical(rlang::eval_tidy(got$tidy), 42L)

  # The omitted tidy default would throw if evaluated.
  got <- if (is.null(method)) obj$mx_capture(x) else method(obj, x)
  expect_identical(got$expr, quote(x))
  expect_identical(eval(got$expr, got$env), x)
  expect_null(got$tidy)
  err <- tryCatch(if (is.null(method)) obj$mx_capture() else method(obj), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "cond")
}

test_that("methods preserve quoted arguments and optional quosures across dispatch", {
  check_method_capture(QuotedEnv$new())
  check_method_capture(QuotedR6$new())
  check_method_capture(new_quoteds3(), mx_capture_s3)
  check_method_capture(QuotedS4(), s4_mx_capture)
  check_method_capture(QuotedS7(), mx_capture_s7)
  check_method_capture(QuotedS7(), QuotedS7_mx_capture_s7)
})

test_that("vctrs methods capture arguments without forcing", {
  skip_if_not("vctrs" %in% miniextendr_enabled_features(), "vctrs feature is disabled")
  check_method_capture(new_quotedvector(1), quotedvector_mx_capture)
})

test_that("trait generics and shortcuts capture optional expressions and required quosures", {
  obj <- QuotedS7()
  caller <- environment()
  for (method in list(s7_trait_CaptureArgument_mx_trait_capture, QuotedS7_mx_trait_capture)) {
    env <- method(obj, stop("forced"), stop("tidy"))
    expect_identical(env, caller)
    q <- method(obj, tidy = stop("tidy"))
    expect_identical(rlang::quo_get_expr(q), quote(stop("tidy")))
    expect_identical(rlang::quo_get_env(q), caller)
    err <- tryCatch(method(obj, stop("forced")), error = identity)
    expect_identical(err$param, "tidy")
  }
})
