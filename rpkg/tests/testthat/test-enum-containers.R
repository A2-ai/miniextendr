test_that("optional enum returns carry a typed NA", {
  levels <- c("Red", "Green", "Blue")
  green <- factor("Green", levels = levels)
  missing <- factor(NA_character_, levels = levels)
  expect_identical(miniextendr:::factor_color_optional(green), green)
  expect_identical(miniextendr:::factor_color_optional(NULL), missing)
  expect_identical(miniextendr:::factor_color_optional(missing), missing)
  expect_identical(miniextendr:::match_arg_mode_optional(TRUE), "Fast")
  expect_identical(miniextendr:::match_arg_mode_optional(FALSE), NA_character_)
})

test_that("factor arrays check length, levels and every code", {
  echo <- miniextendr:::factor_color_array
  levels <- c("Red", "Green", "Blue")
  input <- factor(c("Blue", "Green", "Blue"), levels = levels)
  expect_identical(echo(input), input)
  expect_error(echo(input[-1L]), "length 3")
  expect_error(echo(factor(input, levels = rev(levels))), "level 1")
  expect_error(echo(as.integer(input)), "expected a factor")
  input[c(1L, 3L)] <- NA
  err <- expect_error(echo(input), "elements 1, 3")
  expect_identical(err$index, c(1L, 3L))
})

test_that("choice arrays match labels individually and keep their length", {
  echo <- miniextendr:::match_arg_mode_array
  choices <- c("Fast", "Safe", "Debug")
  expect_identical(echo(choices), choices)
  expect_identical(echo(c("Sa", "D", "F")), choices[c(2L, 3L, 1L)])
  expect_identical(echo(factor(choices)), choices)
  expect_error(echo(NULL))
  expect_error(echo("Fast"), "length 3")
  err <- expect_error(echo(c("bad", "Safe", "bad")), "elements 1, 3")
  expect_identical(err$index, c(1L, 3L))
})

test_that("hand-written factors use their own level order for scalars and containers", {
  levels <- c("on", "off")
  x <- factor(c("off", "on", "off"), levels = levels)
  y <- factor("no", levels = c("yes", "no"))
  expect_identical(miniextendr:::factor_manual_switch(x[1L]), x[1L])
  expect_identical(miniextendr:::factor_manual_yes_no(y), y)
  expect_identical(miniextendr:::factor_manual_switch(x[2L]), x[2L])
  echo <- miniextendr:::factor_manual_values
  expect_identical(echo(x), x)
  expect_identical(echo(x[0L]), x[0L])
  expect_error(echo(factor(x, levels = rev(levels))), "level 1")
  expect_error(echo(as.character(x)), "expected a factor")
  x[c(1L, 3L)] <- NA
  expect_error(echo(x), "elements 1, 3")
  expect_identical(miniextendr:::factor_manual_optional(x), x)
})
