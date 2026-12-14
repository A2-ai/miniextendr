# Test coercion system (Coerce/TryCoerce traits and #[miniextendr(coerce)] attribute)

test_that("identity coercion preserves value", {
  expect_equal(miniextendr:::test_coerce_identity(42L), 42L)
  expect_equal(miniextendr:::test_coerce_identity(-100L), -100L)
  expect_equal(miniextendr:::test_coerce_identity(0L), 0L)
})

test_that("integer-to-double widening coercion works", {
  # i32 -> f64 widening
  expect_equal(miniextendr:::test_coerce_widen(42L), 42.0)
  expect_equal(miniextendr:::test_coerce_widen(-100L), -100.0)
})

test_that("Coerce Rboolean to i32 works", {
  expect_equal(miniextendr:::test_coerce_bool_to_int(TRUE), 1L)
  expect_equal(miniextendr:::test_coerce_bool_to_int(FALSE), 0L)
})

test_that("coercion via internal helper preserves value", {
  expect_equal(miniextendr:::test_coerce_via_helper(42L), 42L)
})

test_that("TryCoerce f64 to i32 works", {
  # Exact values convert fine
  expect_equal(miniextendr:::test_try_coerce_f64_to_i32(42.0), 42L)
  expect_equal(miniextendr:::test_try_coerce_f64_to_i32(-100.0), -100L)

  # Values with fractional parts return NA (PrecisionLoss error)
  expect_true(is.na(miniextendr:::test_try_coerce_f64_to_i32(42.9)))
  expect_true(is.na(miniextendr:::test_try_coerce_f64_to_i32(-3.7)))

  # Out of range values return NA (i32::MIN = NA_INTEGER in R)
  expect_true(is.na(miniextendr:::test_try_coerce_f64_to_i32(1e15)))
  expect_true(is.na(miniextendr:::test_try_coerce_f64_to_i32(-1e15)))

  # NaN returns NA
  expect_true(is.na(miniextendr:::test_try_coerce_f64_to_i32(NaN)))
})

# #[miniextendr(coerce)] attribute tests

test_that("coerce attribute works for u16", {
  expect_equal(miniextendr:::test_coerce_attr_u16(100L), 100L)
  expect_equal(miniextendr:::test_coerce_attr_u16(0L), 0L)
  expect_equal(miniextendr:::test_coerce_attr_u16(65535L), 65535L)  # max u16

  # Negative values should error (overflow)
  expect_error(miniextendr:::test_coerce_attr_u16(-1L))

  # Values > u16::MAX should error
  expect_error(miniextendr:::test_coerce_attr_u16(65536L))
})

test_that("coerce attribute works for i16", {
  expect_equal(miniextendr:::test_coerce_attr_i16(100L), 100L)
  expect_equal(miniextendr:::test_coerce_attr_i16(-100L), -100L)
  expect_equal(miniextendr:::test_coerce_attr_i16(0L), 0L)
  expect_equal(miniextendr:::test_coerce_attr_i16(32767L), 32767L)   # max i16
  expect_equal(miniextendr:::test_coerce_attr_i16(-32768L), -32768L) # min i16

  # Values > i16::MAX should error
  expect_error(miniextendr:::test_coerce_attr_i16(32768L))
  expect_error(miniextendr:::test_coerce_attr_i16(-32769L))
})

test_that("coerce attribute works for Vec<u16>", {
  expect_equal(miniextendr:::test_coerce_attr_vec_u16(c(1L, 2L, 3L)), 6L)
  expect_equal(miniextendr:::test_coerce_attr_vec_u16(c(100L, 200L, 300L)), 600L)
  expect_equal(miniextendr:::test_coerce_attr_vec_u16(integer(0)), 0L)

  # A negative element is refused in R, as for the scalar (#2290)
  expect_error(
    miniextendr:::test_coerce_attr_vec_u16(c(1L, -1L, 3L)),
    "'x' must be non-negative",
    fixed = TRUE
  )

  # Coercion preserves whole-number doubles; fractional values remain lossy.
  expect_equal(miniextendr:::test_coerce_attr_vec_u16(c(1, 2, 3)), 6L)
  expect_error(
    miniextendr:::test_coerce_attr_vec_u16(c(1.5, 2.5, 3.5)),
    "must be non-negative integer or whole-number numeric: precision loss (elements 1, 2, 3)",
    fixed = TRUE
  )
})

test_that("coerced Vec<u16> batches every failing element (issue #1217 item 1)", {
  # Regression for coerced vector parameters: it used to
  # short-circuit at the first element that failed to coerce, hiding later
  # failures. Two elements above u16 (elements 1 and 3; element 2 is valid)
  # must BOTH surface in one batched diagnostic, each reason once with its
  # 1-based positions (#1192 grammar, as R numbers the elements).
  err <- expect_error(
    miniextendr:::test_coerce_attr_vec_u16(c(70000L, 5L, 80000L))
  )
  msg <- conditionMessage(err)
  # The argument context and the batched reasons are in R terms (#1591); the
  # Rust type is in e$rust_type, not the message.
  expect_identical(
    msg,
    "'x' must be non-negative integer or whole-number numeric: value out of range (elements 1, 3)"
  )
  expect_identical(err$rust_type, "Vec<u16>")
})

test_that("coerce attribute works for f32", {
  expect_equal(miniextendr:::test_coerce_attr_f32(3.14), 3.14, tolerance = 1e-6)
  expect_equal(miniextendr:::test_coerce_attr_f32(-100.5), -100.5, tolerance = 1e-6)
  expect_equal(miniextendr:::test_coerce_attr_f32(0.0), 0.0)
})

test_that("coerced functions can return invisibly", {
  # Should work the same but return invisibly
  result <- withVisible(miniextendr:::test_coerce_attr_with_invisible(42L))
  expect_equal(result$value, 42L)
  expect_false(result$visible)
})

# Per-argument coerce tests

test_that("per-argument coerce on first arg works", {
  # First arg (u16) is coerced, second (i32) is not
  expect_equal(miniextendr:::test_per_arg_coerce_first(100L, 50L), 150L)
  expect_equal(miniextendr:::test_per_arg_coerce_first(0L, 100L), 100L)

  # First arg overflow should error
  expect_error(miniextendr:::test_per_arg_coerce_first(-1L, 50L))
})

test_that("per-argument coerce on second arg works", {
  # First arg (i32) is not coerced, second (u16) is
  expect_equal(miniextendr:::test_per_arg_coerce_second(100L, 50L), 150L)
  expect_equal(miniextendr:::test_per_arg_coerce_second(-100L, 50L), -50L)

  # Second arg overflow should error
  expect_error(miniextendr:::test_per_arg_coerce_second(100L, -1L))
})

test_that("per-argument coerce on both args works", {
  # Both args coerced (u16, i16)
  expect_equal(miniextendr:::test_per_arg_coerce_both(100L, 50L), 150L)
  expect_equal(miniextendr:::test_per_arg_coerce_both(100L, -50L), 50L)

  # First arg (u16) overflow
  expect_error(miniextendr:::test_per_arg_coerce_both(-1L, 50L))

  # Second arg (i16) overflow
  expect_error(miniextendr:::test_per_arg_coerce_both(100L, 40000L))
})

test_that("per-argument coerce with Vec works", {
  # First arg is Vec<u16>, second is i32
  expect_equal(miniextendr:::test_per_arg_coerce_vec(c(1L, 2L, 3L), 10L), 16L)
  expect_equal(miniextendr:::test_per_arg_coerce_vec(c(100L, 200L), 0L), 300L)
  expect_equal(miniextendr:::test_per_arg_coerce_vec(integer(0), 42L), 42L)

  # Vec with negative value should error
  expect_error(miniextendr:::test_per_arg_coerce_vec(c(1L, -1L), 10L))
})
