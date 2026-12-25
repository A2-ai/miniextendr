test_that("distance() is the straight-line distance", {
  expect_equal(distance(0, 0, 3, 4), 5)
  expect_equal(distance(-1, 2, -1, 2), 0)
  expect_equal(distance(1, 1, 4, 5), distance(4, 5, 1, 1))
})

test_that("distance() refuses anything but single numbers", {
  expect_error(distance("a", 0, 3, 4), "x1")
  expect_error(distance(0, 0, 3, c(4, 5)), "y2")
})
