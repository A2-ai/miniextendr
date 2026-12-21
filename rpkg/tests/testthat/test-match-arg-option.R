# An option changes the source and message label of a choice, not its
# formal, matching rules, condition metadata or caller attribution (#2254).

test_that("omission and NULL consult the option without changing the formal", {
  withr::local_options(miniextendr.test.shade = NULL)
  choices <- c("blue", "red", "gray")
  expect_identical(eval(formals(match_arg_option_shade)$line.color), choices)
  expect_identical(match_arg_option_shade(), "Blue")
  expect_identical(match_arg_option_shade(NULL), "Blue")
  options(miniextendr.test.shade = factor("grey"))
  expect_identical(match_arg_option_shade(), "Gray")
  expect_identical(match_arg_option_shade(NULL), "Gray")
  options(miniextendr.test.shade = "re")
  expect_identical(match_arg_option_shade(), "Red")
  expect_identical(match_arg_option_shade(choices), "Blue")
  expect_identical(match_arg_option_shade(line.color = "grey"), "Gray")
  expect_identical(match_arg_alias_shade(), "Red")
})

test_that("an invalid option has its own label and the original condition metadata", {
  withr::local_options(miniextendr.test.shade = "absent")
  expect_identical(match_arg_option_shade("blue"), "Blue")
  explicit <- tryCatch(match_arg_option_shade("absent"), error = identity)
  from_option <- tryCatch(match_arg_option_shade(NULL), error = identity)
  expect_s3_class(from_option, "rust_error")
  expect_identical(class(from_option), class(explicit))
  expect_identical(from_option$kind, "conversion")
  expect_identical(from_option$param, "line.color")
  expect_identical(conditionCall(from_option), quote(match_arg_option_shade(NULL)))
  what <- ' should be one of "blue", "red", "gray" (or "grey" for "gray")'
  expect_identical(conditionMessage(explicit), paste0("'line.color'", what))
  expect_identical(conditionMessage(from_option), paste0("`options(miniextendr.test.shade)`", what))
  for (bad in list(NA, NA_character_, 1L, character(), c("red", "gray"))) {
    options(miniextendr.test.shade = bad)
    e <- tryCatch(match_arg_option_shade(), error = identity)
    expect_identical(e$param, "line.color")
    expect_true(startsWith(conditionMessage(e), "`options(miniextendr.test.shade)` "))
  }
})

test_that("several_ok keeps vector matching, element diagnostics and the supplied call", {
  withr::local_options(miniextendr.test.shades = c("grey", "re"))
  expect_identical(match_arg_option_shades(), "Gray,Red")
  options(miniextendr.test.shades = c("red", "bad"))
  origin <- quote(draw_palette())
  e <- tryCatch(match_arg_option_shades(.call = origin), error = identity)
  expect_identical(e$param, "colors")
  expect_identical(conditionCall(e), origin)
  expect_match(conditionMessage(e), '`options(miniextendr.test.shades)` element 2 ("bad")', fixed = TRUE)
})

test_that("an unset option leaves omission, NULL and no_default distinct", {
  withr::local_options(miniextendr.test.level = NULL, "miniextendr.test-tint" = NULL)
  expect_identical(choices_option_omitted(), "absent")
  expect_identical(choices_option_omitted(NULL), "null")
  expect_error(choices_option_checked(), "missing")
  options(miniextendr.test.level = "hi")
  expect_identical(choices_option_omitted(), "high")
  expect_identical(choices_option_omitted(NULL), "high")
  expect_identical(choices_option_omitted(NA), "null")
  # A direct full formal still counts as absent. The exact same value
  # supplied by the option is a selection, even with just one choice.
  options(miniextendr.test.level = "high")
  expect_identical(choices_option_omitted("high"), "absent")
  expect_identical(choices_option_omitted(), "high")
  expect_identical(choices_option_checked(), "high")
  options(miniextendr.test.level = NA)
  expect_error(choices_option_checked(), "`options(miniextendr.test.level)` must not be NA", fixed = TRUE)
  options(miniextendr.test.level = structure("high", class = "disallowed"))
  expect_error(choices_option_checked(), "`options(miniextendr.test.level)` must not inherit", fixed = TRUE)
})

test_that("several parameters retain their own option labels and NULL defaults", {
  withr::local_options(miniextendr.test.level = "lo", "miniextendr.test-tint" = "da")
  expect_identical(choices_option_checked(), "low dark")
  expect_identical(choices_option_checked("high", NA), "high")
  options("miniextendr.test-tint" = "bad")
  expect_error(choices_option_checked(), '`options("miniextendr.test-tint")` should be one of', fixed = TRUE)
  options(miniextendr.test.level = "bad")
  expect_error(choices_option_checked(), "`options(miniextendr.test.level)` should be one of", fixed = TRUE)
})

test_that("an earlier argument is refused before a later option's argument is evaluated", {
  withr::local_options(miniextendr.test.level = NULL, "miniextendr.test-tint" = NULL)
  later <- function() stop("forced tint")
  # Each refusal of `level` comes first: its NA guard, its class guard and
  # its choice check.
  expect_error(choices_option_checked(NA, later()), "'level' must not be NA", fixed = TRUE)
  expect_error(
    choices_option_checked(structure("high", class = "disallowed"), later()),
    "'level' must not inherit from 'disallowed'",
    fixed = TRUE
  )
  expect_error(choices_option_checked("other", later()), "'level' should be one of", fixed = TRUE)
  # So does the refusal of a value that the option of `level` supplies.
  options(miniextendr.test.level = NA)
  expect_error(
    choices_option_checked(tint = later()),
    "`options(miniextendr.test.level)` must not be NA",
    fixed = TRUE
  )
  # A valid `level` leaves `tint` to be evaluated.
  options(miniextendr.test.level = NULL)
  expect_error(choices_option_checked("high", later()), "forced tint", fixed = TRUE)
})

test_that("methods read options and leave handwritten parameter help unchanged", {
  withr::local_options(miniextendr.test.paint = "grey", miniextendr.test.grades = c("mi", "hi"))
  palette <- AliasPalette$new()
  expect_identical(palette$paint(), "Gray")
  expect_identical(palette$paint("re"), "Red")
  grades <- OmitPickEnv$new()
  expect_identical(grades$omit_grades(), "mid,high")
  expect_identical(grades$omit_grades(NULL), "mid,high")
  rd <- installed_rd_lookup()
  expect_match(rd("AliasPalette"), 'getOption("miniextendr.test.paint")', fixed = TRUE)
  expect_match(rd("match_arg_option_shade"), 'getOption("miniextendr.test.shade")', fixed = TRUE)
  expect_match(rd("choices_option_omitted"), 'getOption("miniextendr.test.level")', fixed = TRUE)
  expect_false(grepl("getOption", rd("match_arg_option_shades"), fixed = TRUE))
  expect_false(grepl("getOption", rd("OmitPickEnv"), fixed = TRUE))
})
