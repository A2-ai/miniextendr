# Trait methods that take a borrowed external value or the dots (#2134). The
# consumer's View passes the producer's object, which the producer's shim
# converts and borrows, and the dots as their list.

test_that("a View passes an external argument the producer borrows", {
  skip_if_not_installed("producer.pkg")
  library(producer.pkg)

  counter <- new_counter(3L)
  weight <- new_weight(4L)
  expect_identical(weigh(counter, weight), 7L)
  load_weight(counter, weight)
  expect_identical(weight_value(weight), 7L)
  expect_identical(weigh(counter, weight), 10L)
})

test_that("a View passes the dots as their list", {
  skip_if_not_installed("producer.pkg")
  library(producer.pkg)

  counter <- new_counter(3L)
  expect_identical(count_dots(counter, 1, b = 2, 3), 3L)
  expect_identical(count_dots(counter), 0L)
})

test_that("a wrong object is the producer's argument conversion error", {
  skip_if_not_installed("producer.pkg")
  library(producer.pkg)

  base <- c("rust_error", "simpleError", "error", "condition")
  counter <- new_counter(3L)
  for (wrong in list(counter, 1L)) {
    e <- tryCatch(weigh(counter, wrong), error = function(e) e)
    expect_identical(class(e), c("producer_error_argument", "producer_error", base))
    expect_identical(e$kind, "conversion")
    expect_identical(e$param, "weight")
  }
  # The failed calls left nothing borrowed.
  weight <- new_weight(1L)
  load_weight(counter, weight)
  expect_identical(weight_value(weight), 4L)
})
