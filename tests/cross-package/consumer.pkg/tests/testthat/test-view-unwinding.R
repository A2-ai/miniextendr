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

test_that("a native R interrupt crosses both packages and releases the borrow", {
  skip_if_not_installed("producer.pkg")
  skip_if_not_installed("callr")
  skip_on_os("windows") # This test sends a POSIX SIGINT.
  skip_if(grepl("emscripten", R.version$platform, fixed = TRUE), "requires subprocesses")

  ready <- tempfile()
  on.exit(unlink(ready), add = TRUE)
  child <- callr::r_bg(function(ready) {
    counter <- producer.pkg::new_counter(1L)
    before <- consumer.pkg::frame_drops()
    caught <- tryCatch(
      consumer.pkg::add_around_holding(counter, function() {
        file.create(ready)
        Sys.sleep(30)
      }),
      interrupt = class
    )
    drops <- consumer.pkg::frame_drops() - before
    value <- consumer.pkg::add_around_holding(counter, function() NULL)
    list(caught = caught, drops = drops, value = value)
  }, args = list(ready), libpath = .libPaths())
  on.exit(if (child$is_alive()) child$kill(), add = TRUE)
  deadline <- Sys.time() + 30
  while (!file.exists(ready) && child$is_alive() && Sys.time() < deadline) Sys.sleep(0.02)
  if (!file.exists(ready) || !child$is_alive()) stop("producer did not enter the R callback")
  child$signal(2L)
  child$wait(10000)
  if (child$is_alive()) stop("child did not finish after SIGINT")
  result <- child$get_result()
  expect_identical(result$caught, c("interrupt", "condition"))
  expect_identical(result$drops, 1L)
  expect_identical(result$value, 2L)
})
