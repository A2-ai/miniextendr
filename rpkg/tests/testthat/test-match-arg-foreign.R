# `match.arg` choices from an enum the package does not own (#1436): a newtype
# with a hand-written `MatchArg` impl behaves exactly like a derived enum.

test_that("hand-written MatchArg newtype: default, exact and partial matching", {
  expect_equal(foreign_enum_interp(), "Linear")
  expect_equal(foreign_enum_interp("cubic"), "Cubic")
  expect_equal(foreign_enum_interp("n"), "Nearest")
  expect_equal(foreign_enum_interp(factor("cubic")), "Cubic")
})

test_that("hand-written MatchArg newtype: invalid choice errors like match.arg", {
  expect_error(foreign_enum_interp("spline"), "should be one of")
  expect_error(foreign_enum_interp(1), "must be NULL or a character vector")
})

test_that("hand-written MatchArg newtype: choices are spliced into the formal default", {
  expect_equal(formals(foreign_enum_interp)$method, quote(c("linear", "cubic", "nearest")))
  expect_equal(formals(foreign_enum_interps)$methods, quote(c("linear", "cubic", "nearest")))
})

test_that("hand-written MatchArg newtype: several_ok and Vec<T> return", {
  expect_equal(foreign_enum_interps(c("cubic", "linear")), c("cubic", "linear"))
  expect_equal(foreign_enum_interps("near"), "nearest")
  # Omitted argument -> every choice, as match.arg(several.ok = TRUE) does.
  expect_equal(foreign_enum_interps(), c("linear", "cubic", "nearest"))
  # Strict several_ok (#1472): an unmatched element errors even when another
  # element matches; base match.arg(several.ok = TRUE) would have dropped it.
  expect_error(
    foreign_enum_interps(c("cubic", "spline")),
    "'methods' element 2 \\(\"spline\"\\) should be one of"
  )
  expect_error(foreign_enum_interps(c("spline", "bogus")), "should be one of")
})

test_that("hand-written MatchArg newtype: ALIASES, listed and unlisted", {
  expect_equal(foreign_enum_interp("nn"), "Nearest")
  expect_equal(foreign_enum_interp("straight"), "Linear")
  expect_equal(foreign_enum_interps(c("straight", "nn")), c("linear", "nearest"))
  # Only the listed alias is named.
  expect_error(
    foreign_enum_interp("spline"),
    "'method' should be one of \"linear\", \"cubic\", \"nearest\" (or \"nn\" for \"nearest\")",
    fixed = TRUE
  )
  # Still not part of the formal.
  expect_equal(formals(foreign_enum_interp)$method, quote(c("linear", "cubic", "nearest")))
})

test_that("hand-written MatchArg newtype: scalar return renders the choice string", {
  expect_identical(foreign_enum_default(), "cubic")
})

test_that("MatchArgIntoR returns canonical choices and an explicit reset token", {
  expect_identical(
    formals(foreign_enum_reset)$method,
    quote(c("cubic", "linear", "nearest", "auto"))
  )
  expect_identical(foreign_enum_reset(), "cubic")
  expect_identical(foreign_enum_reset(NULL), "cubic")
  expect_identical(foreign_enum_reset("l"), "linear")
  expect_identical(foreign_enum_reset("nn"), "nearest")
  expect_identical(foreign_enum_reset(factor("nearest")), "nearest")
  expect_identical(foreign_enum_reset("auto"), "auto")
  expect_identical(foreign_enum_reset("au"), "auto")
  expect_error(foreign_enum_reset("spline"), "should be one of")
})
