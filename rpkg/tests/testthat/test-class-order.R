# S7 classes that name a class the wrappers file defines after them (#3023): R
# evaluates both when the package loads, so this package loading is half the test.

test_that("a class converts from and to a class defined later", {
  skip_if_not_installed("S7")

  for (class in list(EarlyKelvin, EarlyRankine)) {
    converted <- S7::convert(S7Celsius(26.85), class)
    expect_true(S7::S7_inherits(converted, class))
    back <- S7::convert(converted, S7Celsius)
    expect_true(S7::S7_inherits(back, S7Celsius))
    expect_equal(value(back), 26.85)
  }
  expect_equal(early_degrees(S7::convert(S7Celsius(26.85), EarlyKelvin)), 300)
  expect_equal(early_degrees(S7::convert(S7Celsius(26.85), EarlyRankine)), 540)
})

test_that("two classes convert to each other", {
  skip_if_not_installed("S7")

  rankine <- S7::convert(EarlyKelvin(300), EarlyRankine)
  expect_true(S7::S7_inherits(rankine, EarlyRankine))
  expect_equal(early_degrees(rankine), 540)
  kelvin <- S7::convert(rankine, EarlyKelvin)
  expect_true(S7::S7_inherits(kelvin, EarlyKelvin))
  expect_equal(early_degrees(kelvin), 300)
})

test_that("a property keeps the class of a later file as its constraint", {
  skip_if_not_installed("S7")

  forecast <- EarlyForecast@properties
  expect_identical(forecast$high$class, S7Celsius)
  # No order fits a class with a property of its own type, or two classes with
  # a property of each other: one property of each cycle takes any class.
  expect_identical(forecast$next_day$class, S7::class_any)
  expect_identical(forecast$station$class, S7::class_any)
  expect_identical(EarlyStation@properties$forecast$class, EarlyForecast)
})
