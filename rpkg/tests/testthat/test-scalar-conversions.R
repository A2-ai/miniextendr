# Test scalar input/output conversions

test_that("i32 scalar conversions work", {
  expect_equal(miniextendr:::test_i32_identity(42L), 42L)
  expect_equal(miniextendr:::test_i32_add_one(41L), 42L)
  expect_equal(miniextendr:::test_i32_sum(1L, 2L, 3L), 6L)
  expect_equal(miniextendr:::test_i32_sum(-10L, 5L, 5L), 0L)
})

test_that("f64 scalar conversions work", {
  expect_equal(miniextendr:::test_f64_identity(3.14), 3.14)
  expect_equal(miniextendr:::test_f64_add_one(2.5), 3.5)
  expect_equal(miniextendr:::test_f64_multiply(2.0, 3.0), 6.0)
  expect_equal(miniextendr:::test_f64_multiply(-2.5, 4.0), -10.0)
})

test_that("u8 (raw) scalar conversions work", {
  expect_equal(miniextendr:::test_u8_identity(as.raw(42)), as.raw(42))
  expect_equal(miniextendr:::test_u8_add_one(as.raw(41)), as.raw(42))
  expect_equal(miniextendr:::test_u8_add_one(as.raw(255)), as.raw(0))  # wrapping
})

test_that("logical scalar conversions work", {
  expect_true(miniextendr:::test_logical_identity(TRUE))
  expect_false(miniextendr:::test_logical_identity(FALSE))
  expect_false(miniextendr:::test_logical_not(TRUE))
  expect_true(miniextendr:::test_logical_not(FALSE))
  expect_true(miniextendr:::test_logical_and(TRUE, TRUE))
  expect_false(miniextendr:::test_logical_and(TRUE, FALSE))
  expect_false(miniextendr:::test_logical_and(FALSE, TRUE))
  expect_false(miniextendr:::test_logical_and(FALSE, FALSE))
})

test_that("mixed type conversions work", {
  expect_equal(miniextendr:::test_i32_to_f64(42L), 42.0)
  expect_equal(miniextendr:::test_i32_to_f64(-10L), -10.0)
  expect_equal(miniextendr:::test_f64_to_i32(42.9), 42L)
  expect_equal(miniextendr:::test_f64_to_i32(-3.7), -3L)
})

test_that("strict i64 conversion succeeds for in-range values", {
  expect_equal(strict_echo_i64(42L), 42L)
  expect_equal(strict_echo_i64(0L), 0L)
  expect_equal(strict_echo_i64(-1L), -1L)
})

test_that("strict i64 conversion errors for out-of-range values", {
  # i64 value outside i32 range should produce R error
  expect_error(strict_echo_i64(2^31), "strict conversion failed")
  expect_error(strict_echo_i64(-2^31), "strict conversion failed")
})

test_that("strict Vec<i64> conversion succeeds for in-range values", {
  expect_equal(strict_echo_vec_i64(c(1L, 2L, 3L)), c(1L, 2L, 3L))
})

test_that("strict Vec<i64> conversion errors for out-of-range values", {
  expect_error(strict_echo_vec_i64(c(1, 2^31)), "strict conversion failed")
})

# Strict input validation - rejects RAWSXP and LGLSXP
test_that("strict input rejects logical for i64", {
  # The strict reader refuses every logical, so the type check does, with the
  # same argument error (#1594).
  e <- tryCatch(strict_echo_i64(TRUE), error = identity)
  expect_identical(class(e), c("rust_error", "simpleError", "error", "condition"))
  expect_identical(e$kind, "conversion")
  expect_identical(e$param, "x")
  expect_identical(e$rust_type, "i64")
  expect_identical(conditionMessage(e), "'x' must be a single whole number: got logical")
  # The reader refuses it in a direct `.Call()`.
  value <- .Call(miniextendr:::C_miniextendr_strict_echo_i64, quote(f()), TRUE)
  expect_identical(value$data$rust_type, "i64")
  expect_identical(value$error, "'x' must be a single whole number: got logical")
})

test_that("strict input rejects raw for i64", {
  expect_error(strict_echo_i64(as.raw(1)), "'x' must be a single whole number: got raw", fixed = TRUE)
})

test_that("strict input accepts integer for i64", {
  expect_equal(strict_echo_i64(42L), 42L)
})

test_that("strict input accepts whole double for i64", {
  expect_equal(strict_echo_i64(42), 42L)
})

test_that("strict input rejects fractional double for i64", {
  expect_error(
    strict_echo_i64(3.14),
    "'x' must be a single whole number: precision loss",
    fixed = TRUE
  )
})

test_that("strict input Vec rejects logical vector", {
  e <- tryCatch(strict_echo_vec_i64(c(TRUE, FALSE)), error = identity)
  expect_identical(e$rust_type, "Vec<i64>")
  expect_identical(conditionMessage(e), "'x' must be integer or whole-number numeric: got logical")
})

test_that("strict input Vec accepts integer vector", {
  expect_equal(strict_echo_vec_i64(c(1L, 2L, 3L)), c(1L, 2L, 3L))
})

test_that("strict input Vec accepts whole-number double vector", {
  # `c(1, 2, 3)` is a DOUBLE vector in R, but whole-number → lossless to integer.
  # The type check lets it through to the strict reader, which accepts in-range
  # whole doubles (issue #616).
  expect_equal(strict_echo_vec_i64(c(1, 2, 3)), c(1L, 2L, 3L))
})

test_that("strict input Vec rejects fractional double vector", {
  # The strict reader checks fractions during conversion, like the scalar.
  expect_error(
    strict_echo_vec_i64(c(1.5, 2.5)),
    "must be integer or whole-number numeric: precision loss (elements 1, 2)",
    fixed = TRUE
  )
})

test_that("strict R6 constructor rejects logical for i64 param", {
  e <- tryCatch(StrictCounter$new(TRUE), error = identity)
  expect_identical(e$kind, "conversion")
  expect_identical(e$param, "value")
  expect_identical(conditionMessage(e), "'value' must be numeric")
})

test_that("strict R6 method rejects logical for i64 param", {
  counter <- StrictCounter$new(0L)
  expect_error(counter$add(TRUE), "'x' must be numeric", fixed = TRUE, class = "rust_error")
})

# Strict mode on impl methods (R6)
test_that("strict R6 method succeeds for in-range i64", {
  counter <- StrictCounter$new(42L)
  expect_equal(counter$get_value(), 42L)
  expect_equal(counter$add(1L), 43L)
})

test_that("strict R6 method errors for out-of-range i64", {
  counter <- StrictCounter$new(0L)
  # 2^31 as double can't fit in i32, so strict conversion should error
  expect_error(counter$add(2^31), "strict conversion failed")
})

# Strict Vec<Option<i64>> tests
test_that("strict Vec<Option<i64>> succeeds for in-range values", {
  result <- strict_echo_vec_option_i64(c(1L, NA_integer_, 3L))
  expect_true(is.integer(result))
  expect_equal(result, c(1L, NA_integer_, 3L))
})

test_that("strict Vec<Option<i64>> errors for out-of-range values", {
  expect_error(strict_echo_vec_option_i64(c(1, 2^31)), "strict conversion failed")
})

test_that("strict Vec<Option<i64>> handles all-NA input", {
  result <- strict_echo_vec_option_i64(c(NA_integer_, NA_integer_))
  expect_true(all(is.na(result)))
  expect_equal(length(result), 2L)
})

test_that("strict Vec<Option<i64>> rejects logical input (audit A6)", {
  # Strict mode for Vec<Option<i64>> applies the same input-SEXP-type gate
  # as Vec<i64> (strict): only INTSXP/REALSXP are accepted, LGLSXP is
  # rejected, by the type check and by the reader.
  expect_error(
    strict_echo_vec_option_i64(c(TRUE, FALSE)),
    "'x' must be integer or whole-number numeric",
    fixed = TRUE
  )
  value <- .Call(miniextendr:::C_miniextendr_strict_echo_vec_option_i64, quote(f()), c(TRUE, FALSE))
  expect_identical(value$error, "'x' must be integer or whole-number numeric: got logical")
})

test_that("strict Vec<Option<i64>> rejects raw input", {
  expect_error(
    strict_echo_vec_option_i64(as.raw(c(1, 2))),
    "'x' must be integer or whole-number numeric",
    fixed = TRUE
  )
  value <- .Call(miniextendr:::C_miniextendr_strict_echo_vec_option_i64, quote(f()), as.raw(c(1, 2)))
  expect_identical(value$error, "'x' must be integer or whole-number numeric: got raw")
})
