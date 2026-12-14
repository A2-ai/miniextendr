test_that("markers select one input and retain conversion errors", {
  expect_true(policy_mixed(2L, 3, 4.5))
  expect_error(policy_mixed(65536L, 3, 4.5), class = "rust_error")
  err <- tryCatch(policy_mixed(2L, 1e30, 4.5), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "b")
  expect_identical(err$rust_type, "i64")
  expect_match(conditionMessage(err), "'b' must be a single whole number: value out of range")

  # The Lax inputs override strict and no_coerce. Checked still runs its
  # precondition, then Strict requires integer or double storage.
  expect_identical(policy_markers(2, TRUE, 4), 7L)
  expect_error(policy_markers(2, TRUE, TRUE), "got logical")
})

test_that("per-parameter opt-outs reach the R guards and Rust readers", {
  expect_identical(policy_flags(TRUE, 2L, TRUE), 4L)
  err <- tryCatch(policy_flags(TRUE, 2, TRUE), error = identity)
  expect_identical(err$param, "other.value")
  expect_match(conditionMessage(err), "must be integer")
  # Exercise the same policy with no wrapper precondition.
  value <- .Call(C_miniextendr_policy_flags, quote(policy_flags()), TRUE, 2, TRUE)
  expect_s3_class(value, "rust_condition_value")
  expect_identical(value$kind, "conversion")
  expect_identical(value$data$param, "other.value")
  expect_identical(value$data$rust_type, "i32")
})

test_that("omission is independent of the present value's conversion", {
  expect_equal(policy_omitted(), 30)
  expect_equal(policy_omitted(y = 2), 12)
  expect_equal(policy_omitted(1, 2), 3)
  expect_error(policy_omitted(x = TRUE), "got logical")
  expect_error(policy_omitted(x = NA_integer_), "NA")
})

test_that("strict optional integers preserve the Option contract", {
  for (x in list(NULL, NA, NA_integer_, NA_real_)) {
    expect_identical(policy_optional(x), NA_integer_)
  }
  expect_identical(policy_optional(4), 4L)
  expect_error(policy_optional(TRUE), "got logical")
  expect_error(policy_optional(2.5), "precision loss")
  expect_error(policy_optional(NaN), "NaN cannot be converted")
  expect_identical(policy_optional_vec(c(NA_real_, 4)), c(NA_integer_, 4L))
  expect_error(policy_optional_vec(c(TRUE, NA)), "got logical")
})

test_that("strict returns and vector failures keep the existing diagnostics", {
  expect_identical(policy_return(5), 5L)
  expect_error(policy_return(3e9), "strict conversion failed: i64 value 3000000000")
  expect_identical(policy_batch(c(1, 2)), 1:2)
  expect_error(policy_batch(rep(1e30, 12)), "value out of range .*and 2 more")
  expect_error(policy_batch(1e10 + 1:12), "strict conversion failed for Vec<i64>.*and 2 more")
})

test_that("method policies apply by Rust name, including renamed trait parameters", {
  probe <- PolicyProbe$new()
  expect_identical(probe$add(2, 3), 5L)
  expect_error(probe$add(TRUE, 3), "got logical")
  expect_error(probe$add(3e9, 3), "strict conversion failed")
  expect_identical(probe$markers(TRUE, 2L), 3L)
  expect_error(probe$markers(TRUE, 2), "must be integer")
  expect_equal(PolicyProbe$PolicyOperation$total(probe, 2, 3), 5)
  expect_error(PolicyProbe$PolicyOperation$total(probe, TRUE, 3), "'x'.*got logical")
})
