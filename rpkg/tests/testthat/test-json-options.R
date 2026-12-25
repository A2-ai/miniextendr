# The whole_number option of JsonOptions.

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
