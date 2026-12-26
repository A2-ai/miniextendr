# The whole_number and factor options of JsonOptions.

# region: Whole numbers

test_that("whole doubles become JSON integers with the option", {
  skip_if_missing_feature("serde_json")
  expect_identical(json_options_whole_number(5), "5")
  expect_identical(json_options_whole_number(-5), "-5")
  expect_identical(json_options_whole_number(5L), "5")
  expect_identical(json_options_whole_number(c(1, 2.5, NA)), "[1,2.5,null]")
  expect_identical(
    json_options_whole_number(list(a = list(1, list(b = c(1, 2))))),
    '{"a":[1,{"b":[1,2]}]}'
  )
  expect_identical(json_options_whole_number(-0), "-0.0")
  expect_identical(json_options_whole_number(2^53 - 1), "9007199254740991")
  expect_identical(json_options_whole_number(2^53), "9007199254740992.0")
  # The other options write a float.
  expect_identical(json_options_strict(c(1, 2)), "[1.0,2.0]")
  expect_identical(json_options_permissive(5), "5.0")
})

test_that("whole numbers in data frames, dates and times", {
  skip_if_missing_feature("serde_json")
  expect_identical(
    json_options_whole_number(data.frame(x = c(1, 2.5))),
    '{"x":[1,2.5]}'
  )
  # A column is an array for one row too, as is a vector in I().
  expect_identical(json_options_whole_number(data.frame(x = 5)), '{"x":[5]}')
  expect_identical(json_options_whole_number(list(a = I(5), b = 5)), '{"a":[5],"b":5}')
  expect_identical(json_options_whole_number(as.Date("2024-01-01")), "19723")
  expect_identical(
    json_options_whole_number(.POSIXct(c(1, 1.5), tz = "UTC")),
    "[1,1.5]"
  )
})

test_that("a struct with integer fields reads plain R numbers", {
  skip_if_missing_feature("serde_json")
  expect_identical(
    json_run_settings(list(seed = 42, tries = 3, sizes = c(10, 20))),
    "seed 42, tries 3, sizes [10, 20]"
  )
  expect_error(
    json_run_settings(list(seed = 42.5, tries = 3, sizes = c(10, 20))),
    "floating point `42.5`"
  )
  expect_error(json_run_settings(list(42)), "got a list without names")
})

# endregion

# region: Factors

test_that("a factor becomes its labels or its codes", {
  skip_if_missing_feature("serde_json")
  f <- factor(c("low", NA, "high", "low"), levels = c("low", "high"))
  expect_identical(
    json_options_factor(f, index = FALSE),
    '["low",null,"high","low"]'
  )
  expect_identical(json_options_factor(f, index = TRUE), "[1,null,2,1]")

  # Scalars, factors inside a list, and an ordered factor.
  expect_identical(json_options_factor(f[3], index = FALSE), '"high"')
  expect_identical(json_options_factor(f[3], index = TRUE), "2")
  nested <- list(g = f[1:2], o = factor("b", c("a", "b"), ordered = TRUE))
  expect_identical(
    json_options_factor(nested, index = FALSE),
    '{"g":["low",null],"o":"b"}'
  )
  expect_identical(
    json_options_factor(nested, index = TRUE),
    '{"g":[1,null],"o":2}'
  )
  expect_identical(json_options_factor(factor(character()), index = TRUE), "[]")
})

# endregion
