# `unwind_protect::call_unwinding` under a frame an unwind must not cross
# (#1946). `foreign_frame_call(f)` runs `f()` in a callback that a stand-in C
# solver calls; an R exit is caught in the callback, carried past the solver
# and continued there. The solver frame is `extern "C"`: an unwind crossing it
# would abort the process.

solver_condition <- function() {
  structure(
    class = c("mx_solver_failed", "error", "condition"),
    list(message = "diverged", call = NULL, step = 7L)
  )
}

foreign_callback_outcomes <- function() {
  cond <- solver_condition()
  list(
    caught = tryCatch(
      miniextendr:::foreign_frame_call(function() stop(cond)),
      mx_solver_failed = identity
    ),
    restarted = withRestarts(
      miniextendr:::foreign_frame_call(function() invokeRestart("mx_skip", 42L)),
      mx_skip = function(v) v
    ),
    muffled = withCallingHandlers(
      miniextendr:::foreign_frame_call(function() {
        warning("slow convergence")
        "converged"
      }),
      warning = function(w) invokeRestart("muffleWarning")
    ),
    value = miniextendr:::foreign_frame_call(function() 1:3)
  )
}

check_foreign_callback_outcomes <- function(out) {
  expect_identical(out$caught, solver_condition())
  expect_identical(out$restarted, 42L)
  expect_identical(out$muffled, "converged")
  expect_identical(out$value, 1:3)
}

test_that("a classed condition crosses the foreign frame to the caller's handler", {
  cond <- solver_condition()
  caught <- tryCatch(
    miniextendr:::foreign_frame_call(function() stop(cond)),
    mx_solver_failed = identity
  )
  expect_identical(caught, cond)
})

test_that("a restart invoked in the callback reaches withRestarts() past the frame", {
  out <- withRestarts(
    miniextendr:::foreign_frame_call(function() invokeRestart("mx_skip", 42L)),
    mx_skip = function(v) v
  )
  expect_identical(out, 42L)
})

test_that("an error the caller does not handle reaches it unchanged", {
  expect_error(
    miniextendr:::foreign_frame_call(function() stop("no root")),
    "no root",
    class = "simpleError"
  )
})

test_that("the caller's calling handlers run and the callback carries on", {
  check_foreign_callback_outcomes(foreign_callback_outcomes())
})

test_that("each path crosses the foreign frame under gctorture", {
  skip_gc_stress_if_disabled()
  out <- with_gc_torture(foreign_callback_outcomes())
  check_foreign_callback_outcomes(out)
})

test_that("a binding error drops prior arguments, converter locals and callback captures", {
  env <- new.env(parent = baseenv())
  cond <- solver_condition()
  makeActiveBinding("input", function() stop(cond), env)
  counts <- miniextendr:::checked_drop_counts
  counts()
  for (call in list(function(e) miniextendr:::checked_binding_drops(NULL, e),
                    miniextendr:::checked_callback_drops)) {
    for (i in seq_len(3L)) {
      caught <- tryCatch(call(env), mx_solver_failed = identity)
      expect_identical(caught, cond)
      expect_identical(counts(), c(2L, 2L, 0L))
    }
    call(list2env(list(input = 1L)))
    expect_identical(counts(), c(2L, 2L, 1L))
  }
})

test_that("a nested callback returns before the outer binding resumes its error", {
  inner <- list2env(list(input = 1L))
  outer <- new.env(parent = baseenv())
  cond <- solver_condition()
  makeActiveBinding("input", function() {
    miniextendr:::checked_callback_drops(inner)
    stop(cond)
  }, outer)
  probe <- function() {
    caught <- tryCatch(miniextendr:::checked_binding_drops(NULL, outer),
                       mx_solver_failed = identity)
    list(caught, miniextendr:::checked_drop_counts())
  }
  miniextendr:::checked_drop_counts()
  expect_identical(probe(), list(cond, c(4L, 4L, 1L)))
  skip_gc_stress_if_disabled()
  result <- with_gc_torture(probe())
  expect_identical(result, list(cond, c(4L, 4L, 1L)))
})

test_that("a protected collection during Drop leaves the pending R exit intact", {
  env <- new.env(parent = baseenv())
  cond <- solver_condition()
  makeActiveBinding("input", function() stop(cond), env)
  probe <- function() {
    caught <- tryCatch(miniextendr:::checked_cleanup_drops(env),
                       mx_solver_failed = identity)
    list(caught, miniextendr:::checked_drop_counts())
  }
  miniextendr:::checked_drop_counts()
  for (i in seq_len(3L)) {
    expect_identical(probe(), list(cond, c(2L, 2L, 0L)))
  }
  miniextendr:::checked_cleanup_drops(list2env(list(input = 1L)))
  expect_identical(miniextendr:::checked_drop_counts(), c(2L, 2L, 1L))
  skip_gc_stress_if_disabled()
  result <- with_gc_torture(probe())
  expect_identical(result, list(cond, c(2L, 2L, 0L)))
})

test_that("a checked R exit drops the manual RNG guard and skips the wrapper save", {
  env <- new.env(parent = baseenv())
  cond <- solver_condition()
  makeActiveBinding("input", function() stop(cond), env)
  ok <- list2env(list(input = 1L))
  counts <- miniextendr:::checked_drop_counts
  counts()
  set.seed(1507)
  draws <- runif(2L)
  for (draw in list(miniextendr:::checked_manual_rng, miniextendr:::checked_wrapper_rng)) {
    # The manual guard saves on Drop. The generated wrapper would save
    # after its inner guard returns, but the R exit bypasses that step.
    next_draw <- if (identical(draw, miniextendr:::checked_manual_rng)) draws[2L] else draws[1L]
    for (i in seq_len(3L)) {
      set.seed(1507)
      caught <- tryCatch(draw(env), mx_solver_failed = identity)
      after <- runif(1L)
      expect_identical(caught, cond)
      expect_identical(counts(), c(1L, 1L, 0L))
      expect_identical(after, next_draw)
    }
    set.seed(1507)
    pair <- c(draw(ok), runif(1L))
    expect_identical(pair, draws)
    expect_identical(counts(), c(1L, 1L, 1L))
  }
})

pointer_exit <- function(call) {
  input <- miniextendr:::checked_pointer_input()
  miniextendr:::checked_drop_counts()
  caught <- tryCatch(call(NULL, input), mx_pointer_error = identity)
  list(message = conditionMessage(caught),
       counts = miniextendr:::checked_drop_counts())
}

test_that("ALTREP pointer failures unwind earlier arguments and converter locals", {
  for (call in list(miniextendr:::checked_materialize_drops,
                    miniextendr:::checked_slice_drops,
                    miniextendr:::checked_mut_slice_drops)) {
    n <- if (identical(call, miniextendr:::checked_materialize_drops)) 2L else 1L
    writable <- identical(call, miniextendr:::checked_mut_slice_drops)
    for (i in seq_len(3L)) {
      result <- pointer_exit(call)
      expect_match(result$message,
                   if (writable) "writable=true" else "writable=false")
      expect_identical(result$counts, c(n, n, 0L))
    }
    call(NULL, 1:5)
    expect_identical(miniextendr:::checked_drop_counts(), c(n, n, 1L))
  }
})

test_that("ALTREP pointer failures preserve the condition under gctorture", {
  skip_gc_stress_if_disabled()
  result <- with_gc_torture(pointer_exit(miniextendr:::checked_materialize_drops))
  expect_match(result$message, "writable=false")
  expect_identical(result$counts, c(2L, 2L, 0L))
})
