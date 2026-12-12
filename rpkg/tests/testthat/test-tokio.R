skip_if_not("tokio" %in% miniextendr::miniextendr_enabled_features())

test_that("async wrappers preserve borrowed arguments, returns and errors", {
  expect_identical(miniextendr:::tokio_echo("héllo"), "héllo")
  expect_identical(miniextendr:::tokio_first(3:6), 3L)
  expect_identical(miniextendr:::tokio_first(integer()), NA_integer_)
  expect_error(miniextendr:::tokio_echo("error"), "async failure")
  expect_error(miniextendr:::tokio_echo("panic"), "panic after await", class = "rust_error")
  expect_identical(miniextendr:::tokio_echo("again"), "again")
})

test_that("spawned tasks cannot call R, even on its main thread", {
  # Only native R can run the blocking pool.
  native <- !grepl("emscripten", R.version$platform, fixed = TRUE)
  for (blocking in if (native) c(FALSE, TRUE) else FALSE) {
    expect_error(miniextendr:::tokio_task_r_api(blocking), "spawned Tokio task")
    expect_identical(miniextendr:::tokio_echo("ready"), "ready")
  }
})

test_that("the calling future handles progress and propagates R exits", {
  progress <- miniextendr:::tokio_progress
  expect_error(progress(1L, 42), "function")
  seen <- integer()
  expect_identical(progress(5L, function(i) seen <<- c(seen, i)), 5L)
  expect_identical(seen, 1:5)
  failure <- structure(
    list(message = "stop progress"),
    class = c("progress_error", "error", "condition")
  )
  expect_error(progress(10000L, function(i) stop(failure)), class = "progress_error")
  stopped <- withRestarts(
    progress(10000L, function(i) if (i == 3L) invokeRestart("stop_here", i)),
    stop_here = identity
  )
  expect_identical(stopped, 3L)
  expect_error(progress(5L, function(i) miniextendr:::tokio_first(i)), "nested Tokio runtime")
  expect_identical(progress(2L, identity), 2L)
})

test_that("async constructors and methods keep the same receiver", {
  counter <- miniextendr:::TokioCounter$new()
  expect_identical(counter$add(2L)$add(3L)$get(), 5L)
  expect_identical(counter$get(), 5L)
})

test_that("an R interrupt drops a pending future and releases its receiver", {
  skip_if_not_installed("callr")
  skip_on_os("windows") # This test sends a POSIX SIGINT.
  skip_if(grepl("emscripten", R.version$platform, fixed = TRUE), "requires subprocesses")
  ready <- tempfile()
  on.exit(unlink(ready), add = TRUE)
  child <- callr::r_bg(function(ready) {
    counter <- miniextendr:::TokioCounter$new()
    caught <- tryCatch(counter$wait(ready), interrupt = function(cnd) TRUE)
    list(caught = caught, value = counter$add(1L)$get())
  }, args = list(ready), libpath = .libPaths())
  on.exit(child$kill(), add = TRUE)
  deadline <- Sys.time() + 30
  while (!file.exists(ready) && child$is_alive() && Sys.time() < deadline) Sys.sleep(0.02)
  expect_true(file.exists(ready))
  child$signal(2L)
  child$wait(10000)
  expect_false(child$is_alive())
  expect_identical(child$get_result(), list(caught = TRUE, value = 2L))
})

test_that("async DataFusion calls use the active runtime", {
  skip_if_not(exists("tokio_query", asNamespace("miniextendr")))
  expect_error(miniextendr:::tokio_query(TRUE), "cannot block on DataFusion")
  expect_equal(miniextendr:::tokio_query(FALSE)$answer, 42)
})
