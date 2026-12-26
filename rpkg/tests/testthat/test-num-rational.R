# num_rational::Ratio: "p/q" text to R, that text or whole numbers from R.

message_of <- function(expr) tryCatch(expr, error = conditionMessage)

test_that("fractions go through every shape in lowest terms", {
  skip_if_missing_feature("num-rational")
  expect_identical(miniextendr:::fraction_add("1/3", "1/6"), "1/2")
  expect_identical(miniextendr:::fraction_add("1/3", 1L), "4/3")
  expect_identical(miniextendr:::fraction_add("1/2", 0.5 * 3 + 0.5), "5/2")
  expect_identical(miniextendr:::fraction_i32("6/-4"), "-3/2")
  expect_identical(miniextendr:::fraction_i32("8/4"), "2")
  expect_identical(miniextendr:::fraction_opt("2/4"), "1/2")
  expect_identical(miniextendr:::fraction_vec(c("1/2", "3", "-2/8")), c("1/2", "3", "-1/4"))
  expect_identical(miniextendr:::fraction_vec(c(1, -2)), c("1", "-2"))
  expect_identical(miniextendr:::fraction_vec(character()), character())
  expect_identical(miniextendr:::fraction_vec_opt(c(NA, "1/2")), c(NA, "1/2"))
  expect_identical(miniextendr:::fraction_vec_opt(c(NA, 2L)), c(NA, "2"))
  expect_identical(miniextendr:::fraction_boxed(c("1/2", "2/2")), c("1/2", "1"))
  expect_identical(miniextendr:::fraction_array(c("1/2", "2/2")), c("1/2", "1"))
})

test_that("Option reads NULL and every NA as missing", {
  skip_if_missing_feature("num-rational")
  for (missing in list(NULL, NA, NA_character_, NA_integer_, NA_real_)) {
    expect_identical(miniextendr:::fraction_opt(missing), NA_character_)
  }
})

test_that("a refused value says how to write the fraction", {
  skip_if_missing_feature("num-rational")
  err <- tryCatch(miniextendr:::fraction_i32(0.5), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "x")
  expect_identical(
    conditionMessage(err),
    paste0(
      "'x' must be a single whole number or \"p/q\" string: ",
      "not a whole number, write a fraction as text such as \"1/3\""
    )
  )
  expected <- "'x' must be a single whole number or \"p/q\" string: "
  one <- miniextendr:::fraction_i32
  expect_identical(
    message_of(one("1/0")),
    paste0(expected, "invalid fraction: zero denominator")
  )
  expect_identical(
    message_of(one("0.5")),
    paste0(expected, "invalid fraction: expected \"p/q\" or \"p\" with whole numbers")
  )
  expect_identical(
    message_of(one("1/-2147483648")),
    paste0(expected, "invalid fraction: value out of range")
  )
  expect_identical(message_of(one(NA)), paste0(expected, "got logical"))
  expect_identical(
    message_of(miniextendr:::fraction_vec(c("1/2", "1/0", NA, "a/b", "3/0"))),
    paste0(
      "'x' must be integer, whole-number numeric or \"p/q\" character: ",
      "invalid fraction: zero denominator (elements 2, 5); ",
      "NA is not allowed (element 3); ",
      "invalid fraction: expected \"p/q\" or \"p\" with whole numbers (element 4)"
    )
  )
  err <- tryCatch(miniextendr:::fraction_vec_opt(c(NA, 0.5, 1, 1.5)), error = identity)
  expect_identical(err$index, c(2L, 4L))
})

test_that("BigRational has no range", {
  skip_if_missing_feature("num-rational")
  skip_if_missing_feature("num-bigint")
  total <- miniextendr:::fraction_big_sum(c("1/18446744073709551616", "1/18446744073709551616", "1"))
  expect_identical(total, "9223372036854775809/9223372036854775808")
  expect_identical(miniextendr:::fraction_big_sum(2^100), "1267650600228229401496703205376")
  expect_identical(miniextendr:::fraction_big_sum(character()), NA_character_)
})
