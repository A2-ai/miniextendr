test_that("streaming integer ALTREP generates correct range", {
  v <- streaming_int_range(10L)
  expect_equal(length(v), 10L)
  expect_equal(v[1], 1L)
  expect_equal(v[10], 10L)
  for (i in 1:10) expect_equal(v[i], i)
})

test_that("streaming integer ALTREP handles large range", {
  v <- streaming_int_range(1000L)
  expect_equal(length(v), 1000L)
  expect_equal(v[1], 1L)
  expect_equal(v[500], 500L)
  expect_equal(v[1000], 1000L)
})

test_that("streaming real ALTREP generates correct squares", {
  v <- streaming_real_squares(5L)
  expect_equal(length(v), 5L)
  expect_equal(v[1], 1.0)
  expect_equal(v[2], 4.0)
  expect_equal(v[3], 9.0)
  expect_equal(v[4], 16.0)
  expect_equal(v[5], 25.0)
})

test_that("streaming real ALTREP works with sum", {
  v <- streaming_real_squares(4L)
  expect_equal(sum(v), 1 + 4 + 9 + 16)
})

test_that("owned streams reject negative lengths and preserve aliases across edits", {
  expect_error(streaming_int_range(-1L), "n must be nonnegative")
  expect_error(streaming_real_squares(-1L), "n must be nonnegative")
  expect_identical(streaming_real_squares(0L), numeric())
  for (x in list(streaming_int_range(129L), streaming_real_squares(129L))) {
    expected <- if (is.integer(x)) seq_len(129L) else seq_len(129L)^2
    alias <- x
    expect_identical(x[[65L]], expected[[65L]])
    x[[65L]] <- NA_integer_
    gc()
    expect_identical(alias, expected)
    expected[[65L]] <- NA_integer_
    expect_identical(x, expected)
    expect_identical(unserialize(serialize(x, NULL)), expected)
  }
})
