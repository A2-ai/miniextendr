# RArray3D<T>: the number of dimensions is part of the type.

test_that("a three-dimensional array keeps its values and attributes", {
  x <- array(1:24, c(2, 3, 4), dimnames = list(c("a", "b"), NULL, NULL))
  expect_identical(rarray3d_roundtrip(x), x)
  expect_identical(rarray3d_len(array(0, c(2, 3, 4))), 24L)
  expect_identical(rarray3d_len(array(0, c(2, 0, 4))), 0L)
})

test_that("another number of dimensions or element type is an argument error", {
  for (bad in list(1:24, matrix(1:24, 4), array(1:24, c(2, 3, 4, 1)))) {
    err <- tryCatch(rarray3d_roundtrip(bad), error = identity)
    expect_identical(err$kind, "conversion")
    expect_identical(err$param, "x")
    expect_match(conditionMessage(err), "expected length 3, got length (1|2|4)")
  }
  expect_error(rarray3d_len(array(1:24, c(2, 3, 4))), "expected numeric, got integer")
})
