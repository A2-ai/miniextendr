# R vectors over Rust iterators, from src/rust/altrep_iterator_tests.rs.

is_altrep <- function(x) miniextendr:::unsafe_C_altrep_sexp_is_altrep(x)

test_that("AltrepIteratorExt makes an integer vector from an endless iterator", {
  x <- iterator_primes(100L)
  expect_true(is_altrep(x))
  expect_type(x, "integer")
  expect_length(x, 100L)
  expect_identical(x[5L], 11L)
  # Reading back and forth gives the same values: the prefix is cached.
  expect_identical(x[c(100L, 1L, 5L)], c(541L, 2L, 11L))
  expect_identical(head(x, 6L), c(2L, 3L, 5L, 7L, 11L, 13L))
  expect_identical(sum(x), 24133L)
  expect_identical(iterator_primes(0L)[], integer())
})

test_that("a windowed vector reads from front to back", {
  x <- windowed_roots(1000L, 8L)
  expect_true(is_altrep(x))
  expect_identical(x[2L], sqrt(2))
  expect_identical(x[1L], 1)
  expect_identical(x[500L], sqrt(500))
  # Element 1 is gone, and the error says so.
  expect_error(x[1L], "element 1 left the window")
  # The refusal leaves the vector usable.
  expect_identical(x[1000L], sqrt(1000))
})

test_that("one pass over a windowed vector sees every element", {
  expect_equal(sum(windowed_roots(1000L, 8L)), sum(sqrt(1:1000)))
  expect_identical(windowed_roots(3L, 8L)[], sqrt(1:3))
})
