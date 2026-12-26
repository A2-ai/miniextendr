# AtomicElement and MaybeNa implemented by this package's own types.

test_that("a user type is the element of a named atomic vector", {
  expect_identical(
    value_trait_raise_grades(c("C", "A", "B"), c("Ann", "Bo", "Cy")),
    c(Ann = "B", Bo = "A", Cy = "A")
  )
  expect_identical(
    value_trait_raise_grades(character(), character()),
    structure(character(), names = character())
  )
  expect_error(value_trait_raise_grades("D", "Ann"), '"D" is not a grade')
})

test_that("NonNa checks a user type through MaybeNa", {
  expect_identical(value_trait_interval_width(1, 3.5), 2.5)
  expect_identical(value_trait_interval_width(NA_real_, 3), NA_real_)
  expect_identical(value_trait_interval_width(1, NaN), NA_real_)
})
