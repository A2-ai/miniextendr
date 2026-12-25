# i128 / u128: decimal text to R, decimal text or whole numbers from R.

i128_min <- "-170141183460469231731687303715884105728"
i128_max <- "170141183460469231731687303715884105727"
u128_max <- "340282366920938463463374607431768211455"

test_that("text goes through every shape at the limits", {
  expect_identical(
    miniextendr:::wide_integer_limits(),
    list(i128_min, i128_max, u128_max)
  )
  expect_identical(miniextendr:::wide_integer_i128(i128_min), i128_min)
  expect_identical(miniextendr:::wide_integer_i128(i128_max), i128_max)
  expect_identical(miniextendr:::wide_integer_u128(u128_max), u128_max)
  expect_identical(miniextendr:::wide_integer_i128_opt(i128_min), i128_min)
  expect_identical(miniextendr:::wide_integer_u128_opt(u128_max), u128_max)
  ints <- c(i128_min, "-1", "0", i128_max)
  expect_identical(miniextendr:::wide_integer_i128_vec(ints), ints)
  expect_identical(miniextendr:::wide_integer_boxed(ints), ints)
  expect_identical(miniextendr:::wide_integer_i128_vec_opt(c(NA, ints)), c(NA, ints))
  expect_identical(miniextendr:::wide_integer_u128_vec(c("0", u128_max)), c("0", u128_max))
  expect_identical(miniextendr:::wide_integer_u128_vec_opt(c(u128_max, NA)), c(u128_max, NA))
  expect_identical(miniextendr:::wide_integer_array(c("1", u128_max)), c("1", u128_max))
  expect_identical(miniextendr:::wide_integer_i128_vec(character()), character())
  expect_identical(miniextendr:::wide_integer_u128_vec_opt(character()), character())
})

test_that("integer and whole double input reads as itself", {
  expect_identical(miniextendr:::wide_integer_i128(-7L), "-7")
  expect_identical(miniextendr:::wide_integer_i128(-2^53), "-9007199254740992")
  expect_identical(miniextendr:::wide_integer_u128(2^53), "9007199254740992")
  expect_identical(
    miniextendr:::wide_integer_i128_vec(c(2^53 - 1, 2^53, 2^53 + 2)),
    c("9007199254740991", "9007199254740992", "9007199254740994")
  )
  expect_identical(miniextendr:::wide_integer_u128_vec(1:3), c("1", "2", "3"))
  expect_identical(miniextendr:::wide_integer_i128_vec_opt(c(1, NA)), c("1", NA))
  expect_identical(miniextendr:::wide_integer_u128_vec_opt(c(NA, 5L)), c(NA, "5"))
  expect_identical(miniextendr:::wide_integer_array(c(1, 2)), c("1", "2"))
  expect_identical(miniextendr:::wide_integer_i128_vec(integer()), character())
})

test_that("Option reads NULL and every NA as missing", {
  for (missing in list(NULL, NA, NA_character_, NA_integer_, NA_real_)) {
    expect_identical(miniextendr:::wide_integer_i128_opt(missing), NA_character_)
    expect_identical(miniextendr:::wide_integer_u128_opt(missing), NA_character_)
  }
})

test_that("a refused scalar is an argument error that says what is wanted", {
  err <- tryCatch(miniextendr:::wide_integer_i128(1.5), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "x")
  expect_identical(err$rust_type, "i128")
  expect_identical(
    conditionMessage(err),
    "'x' must be a single whole number or integer string: precision loss"
  )

  message_of <- function(expr) tryCatch(expr, error = conditionMessage)
  whole <- "'x' must be a single whole number or integer string: "
  non_negative <- "'x' must be a single non-negative whole number or integer string: "
  i128 <- miniextendr:::wide_integer_i128
  u128 <- miniextendr:::wide_integer_u128
  expect_identical(message_of(i128(TRUE)), paste0(whole, "got logical"))
  expect_identical(message_of(i128(NULL)), paste0(whole, "got NULL"))
  expect_identical(message_of(i128(NA_character_)), paste0(whole, "NA is not allowed"))
  expect_identical(message_of(i128(c("1", "2"))), paste0(whole, "got length 2"))
  expect_identical(message_of(i128(2^127)), paste0(whole, "value out of range"))
  expect_identical(
    message_of(i128("1.0")),
    paste0(whole, "invalid integer: invalid digit found in string")
  )
  expect_identical(
    message_of(i128("")),
    paste0(whole, "invalid integer: cannot parse integer from empty string")
  )
  expect_identical(
    message_of(i128(u128_max)),
    paste0(whole, "invalid integer: number too large to fit in target type")
  )
  expect_identical(
    message_of(i128(as.Date("2026-01-01"))),
    paste0(whole, "got an object of class \"Date\"")
  )
  expect_identical(message_of(u128(-1L)), paste0(non_negative, "value out of range"))
  expect_identical(
    message_of(u128("-1")),
    paste0(non_negative, "invalid non-negative integer: invalid digit found in string")
  )
  expect_identical(
    message_of(miniextendr:::wide_integer_u128_opt("x")),
    paste0(
      "'x' must be NULL or a single non-negative whole number or integer string: ",
      "invalid non-negative integer: invalid digit found in string"
    )
  )
})

test_that("a refused vector names every bad position", {
  message_of <- function(expr) tryCatch(expr, error = conditionMessage)
  expect_identical(
    message_of(miniextendr:::wide_integer_i128_vec(c("1", "x", NA, "2.5"))),
    paste0(
      "'x' must be integer, whole-number numeric or character: ",
      "invalid integer: invalid digit found in string (elements 2, 4); ",
      "NA is not allowed (element 3)"
    )
  )
  expect_identical(
    message_of(miniextendr:::wide_integer_u128_vec(c(1, -1, 2.5, NA, -2))),
    paste0(
      "'x' must be non-negative integer, whole-number numeric or character: ",
      "value out of range (elements 2, 5); precision loss (element 3); ",
      "NA is not allowed (element 4)"
    )
  )
  err <- tryCatch(
    miniextendr:::wide_integer_u128_vec_opt(c(NA, "-1", "1", "")),
    error = identity
  )
  expect_identical(err$index, c(2L, 4L))
  expect_error(miniextendr:::wide_integer_i128_vec(TRUE), "got logical", fixed = TRUE)
  expect_error(miniextendr:::wide_integer_i128_vec(factor("1")), "got a factor", fixed = TRUE)
  expect_error(miniextendr:::wide_integer_array(c("1", "2", "3")), "got length 3|length 3")
})

test_that("strict, coerce and no_na treat the types as documented", {
  expect_identical(miniextendr:::wide_integer_strict(i128_min), i128_min)
  expect_identical(miniextendr:::wide_integer_strict(5), "5")
  expect_error(miniextendr:::wide_integer_strict(TRUE), "got logical", fixed = TRUE)
  expect_identical(miniextendr:::wide_integer_coerce(c("1", "-2"), 1), c("2", "-1"))
  expect_identical(miniextendr:::wide_integer_no_na(c("1", "2")), c("1", "2"))
  expect_error(
    miniextendr:::wide_integer_no_na(c("1", NA)),
    "'x' must not contain NA",
    fixed = TRUE
  )
})

test_that("a data frame column is character and reads back", {
  rows <- miniextendr:::wide_integer_rows()
  expect_identical(rows$id, c(u128_max, "0"))
  expect_identical(rows$balance, c(i128_min, NA))
  expect_identical(miniextendr:::wide_integer_rows_roundtrip(rows), rows)
  numeric <- data.frame(id = c(1, 2), balance = c(-3L, NA))
  expect_identical(
    as.list(miniextendr:::wide_integer_rows_roundtrip(numeric)),
    list(id = c("1", "2"), balance = c("-3", NA))
  )
})
