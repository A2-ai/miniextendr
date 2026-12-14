# SIGINT goes only to a child we started, after it enters the call under test.
skip_if_not_installed("callr")
skip_on_os("windows")
skip_if(grepl("emscripten", R.version$platform, fixed = TRUE), "requires subprocesses")

interrupt_child <- function(child, ready, sent = NULL) {
  on.exit(if (child$is_alive()) child$kill(), add = TRUE)
  deadline <- Sys.time() + 30
  for (i in seq_along(ready)) {
    while (!file.exists(ready[i]) && child$is_alive() && Sys.time() < deadline) Sys.sleep(0.02)
    if (!file.exists(ready[i]) || !child$is_alive()) stop("child did not reach checkpoint ", i)
    child$signal(2L)
    if (!is.null(sent)) stopifnot(file.create(sent[i]))
  }
  child$wait(10000)
  if (child$is_alive()) stop("child did not finish after SIGINT")
}

test_that("a pending interrupt reaches the first poll and respects suspension", {
  ready <- tempfile(rep("ready", 2))
  sent <- tempfile(rep("sent", 2))
  on.exit(unlink(c(ready, sent)), add = TRUE)
  child <- callr::r_bg(function(ready, sent) {
    poll <- miniextendr:::checkpoint_after_signal
    first <- tryCatch(poll(ready[1], sent[1]), interrupt = class)
    returned <- FALSE
    deferred <- tryCatch({
      suspendInterrupts({
        poll(ready[2], sent[2])
        returned <- TRUE
      })
      # Give R an interrupt check outside the suspended region.
      Sys.sleep(0.05)
    }, interrupt = class)
    list(first = first, returned = returned, deferred = deferred)
  }, args = list(ready, sent), libpath = .libPaths())
  interrupt_child(child, ready, sent)
  result <- child$get_result()
  expect_identical(result$first, c("interrupt", "condition"))
  expect_true(result$returned)
  expect_identical(result$deferred, result$first)
})

test_that("loop interrupts preserve native handlers and restarts and release the receiver", {
  ready <- tempfile(rep("ready", 5))
  on.exit(unlink(ready), add = TRUE)
  child <- callr::r_bg(function(ready) {
    counter <- miniextendr::ErrorInRCounter$new()
    watch <- function(expr, restart = FALSE) {
      seen <- NULL
      result <- withRestarts(
        tryCatch(
          withCallingHandlers(expr, interrupt = function(cnd) {
            seen <<- list(classes = class(cnd), abort = !is.null(findRestart("abort")))
            if (restart) invokeRestart("interrupted")
          }),
          interrupt = class
        ),
        interrupted = function() "restarted"
      )
      list(seen = seen, result = result)
    }
    native <- function(path) {
      file.create(path)
      Sys.sleep(30)
    }
    first <- watch(counter$wait_for_interrupt(ready[1]))
    reference <- watch(native(ready[2]))
    restarted <- watch(counter$wait_for_interrupt(ready[3]), TRUE)
    native_restart <- watch(native(ready[4]), TRUE)
    repeated <- watch(counter$wait_for_interrupt(ready[5]))
    counter$inc()
    list(first = first, reference = reference, restarted = restarted,
         native_restart = native_restart, repeated = repeated, value = counter$get())
  }, args = list(ready), libpath = .libPaths())
  interrupt_child(child, ready)
  result <- child$get_result()
  expect_identical(result$first, result$reference)
  expect_identical(result$first$seen$classes, c("interrupt", "condition"))
  expect_identical(result$first$result, result$first$seen$classes)
  expect_identical(result$restarted, result$native_restart)
  expect_identical(result$restarted$result, "restarted")
  expect_identical(result$repeated, result$reference)
  expect_identical(result$value, 4L)
})

test_that("a second interrupt can arrive in a calling handler or during R cleanup", {
  ready <- tempfile(rep("nested", 3))
  on.exit(unlink(ready), add = TRUE)
  child <- callr::r_bg(function(ready) {
    counter <- miniextendr::ErrorInRCounter$new()
    nested <- function(path) {
      tryCatch(allowInterrupts({
        file.create(path)
        Sys.sleep(30)
      }), interrupt = class)
    }
    handler <- cleanup <- NULL
    run <- function() {
      on.exit({
        # The borrow must have ended before R runs the caller's cleanup.
        counter$inc()
        cleanup <<- nested(ready[3])
      })
      withCallingHandlers(
        counter$wait_for_interrupt(ready[1]),
        interrupt = function(cnd) handler <<- nested(ready[2])
      )
    }
    event <- tryCatch(run(), interrupt = class)
    counter$inc()
    list(event = event, handler = handler, cleanup = cleanup, value = counter$get())
  }, args = list(ready), libpath = .libPaths())
  interrupt_child(child, ready)
  result <- child$get_result()
  expect_identical(result$event, c("interrupt", "condition"))
  expect_identical(result$handler, result$event)
  expect_identical(result$cleanup, result$event)
  expect_identical(result$value, 3L)
})

test_that("an unhandled checkpoint interrupt follows Rscript's options(error) policy", {
  # r_bg supplies its own exiting handlers. Use Rscript to reach the top level.
  script <- withr::local_tempfile(fileext = ".R")
  writeLines(deparse(quote({
    args <- commandArgs(trailingOnly = TRUE)
    ready <- args[2]
    options(error = function() quit(status = 42L))
    if (args[1] == "native") {
      file.create(ready)
      Sys.sleep(30)
    } else {
      miniextendr::ErrorInRCounter$new()$wait_for_interrupt(ready)
    }
    quit(status = 43L)
  })), script)
  unhandled <- function(which) {
    ready <- tempfile()
    on.exit(unlink(ready), add = TRUE)
    child <- callr::rscript_process$new(callr::rscript_process_options(
      script = script, cmdargs = c(which, ready), libpath = .libPaths(),
      stdout = "|", stderr = "|", user_profile = FALSE
    ))
    interrupt_child(child, ready)
    list(status = child$get_exit_status(), stderr = child$read_all_error())
  }
  reference <- unhandled("native")
  expect_false(identical(reference$status, 43L))
  expect_identical(unhandled("rust"), reference)
})
