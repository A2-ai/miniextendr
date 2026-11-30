# An R exit leaving the producer's shim (an error or a restart from a
# callback, a deferred warning an exiting handler catches) unwinds the
# consumer's Rust frames around the View call, so their values drop, and
# reaches the caller as it was raised (#1507).

drops_during <- function(expr) {
  before <- frame_drops()
  force(expr)
  frame_drops() - before
}

boom <- function() stop(errorCondition("boom", class = "my_class"))

test_that("an R exit leaving a View call drops the consumer's frame values", {
  skip_if_not_installed("producer.pkg")
  library(producer.pkg)

  counter <- new_counter(1L)
  expect_identical(drops_during(add_around_holding(counter, function() NULL)), 1L)
  expect_identical(
    drops_during(tryCatch(add_around_holding(counter, boom), my_class = function(e) NULL)),
    1L
  )
  expect_identical(
    drops_during(withRestarts(
      add_around_holding(counter, function() invokeRestart("out")),
      out = function() NULL
    )),
    1L
  )
  expect_identical(
    drops_during(tryCatch(warn_and_add_holding(counter), warning = function(w) NULL)),
    1L
  )
  # Nested View calls: the inner error leaves both consumer frames.
  inner <- new_counter(1L)
  expect_identical(
    drops_during(tryCatch(
      add_around_holding(counter, function() add_around_holding(inner, boom)),
      my_class = function(e) NULL
    )),
    2L
  )
})

test_that("the caller sees the R exit as it was raised, and the object stays usable", {
  skip_if_not_installed("producer.pkg")
  library(producer.pkg)

  counter <- new_counter(1L)
  e <- tryCatch(add_around_holding(counter, boom), error = identity)
  expect_s3_class(e, "my_class")
  expect_identical(conditionMessage(e), "boom")
  expect_identical(
    withRestarts(
      add_around_holding(counter, function() invokeRestart("out", "restarted")),
      out = function(value) value
    ),
    "restarted"
  )
  w <- tryCatch(warn_and_add_holding(counter), warning = identity)
  expect_identical(conditionMessage(w), "queued by warn_and_add")
  # The interrupted calls left no borrow behind: the warning's call had
  # already added 1 when the shim signalled it.
  expect_identical(add_around_holding(counter, function() NULL), 3L)
})
