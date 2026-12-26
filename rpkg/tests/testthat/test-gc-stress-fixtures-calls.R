# region: targeted GC settings

test_that("nested GC torture scopes restore the caller's interval and JIT level", {
  skip_gc_stress_if_disabled()
  probe <- function() {
    # Emulate the full sweep and a non-default JIT setting. Both setters
    # return their previous value. Probe them with the expected setting.
    settings <- compiler::cmpfun(function() {
      c(gctorture2(1L), compiler::enableJIT(0L))
    })
    previous_jit <- compiler::enableJIT(1L)
    previous_step <- gctorture2(100L)
    on.exit({
      gctorture2(previous_step)
      compiler::enableJIT(previous_jit)
    })

    inside <- with_gc_torture({
      nested <- with_gc_torture(settings())
      c(nested, settings())
    })
    after_return <- c(gctorture2(100L), compiler::enableJIT(1L))
    failure <- tryCatch(
      with_gc_torture(with_gc_torture(stop("fixture failed"))),
      error = conditionMessage
    )
    after_error <- c(gctorture2(100L), compiler::enableJIT(1L))
    list(inside = inside, after_return = after_return, failure = failure, after_error = after_error)
  }

  result <- probe()
  expect_identical(result$inside, c(1L, 0L, 1L, 0L))
  expect_identical(result$after_return, c(100L, 1L))
  expect_identical(result$failure, "fixture failed")
  expect_identical(result$after_error, c(100L, 1L))
})

# endregion

# region: expression RCall builder (#430) -------------------------------------

test_that("gc_stress_expression_call survives gctorture and returns the right value", {
  skip_gc_stress_if_disabled()
  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(20L)) {
    res <- tryCatch(
      {
        out <- with_gc_torture(miniextendr:::gc_stress_expression_call())
        stopifnot(identical(out, "alpha-beta"))
        "ok"
      },
      error = function(e) conditionMessage(e)
    )
    if (identical(res, "ok")) {
      ok <- ok + 1L
    } else {
      fail <- c(fail, sprintf("iteration %d: %s", i, res))
    }
  }

  expect_equal(ok, 20L, info = paste("failures:", paste(fail, collapse = "; ")))
})

test_that("gc_stress_bound_args keeps bound RCall values rooted under gctorture (#2048)", {
  expected <- c("show(a = x, b = y, sep = s)", "alpha-beta", "alpha-beta", "fail(x, y)", "held")
  expect_identical(miniextendr:::gc_stress_bound_args(), expected)

  skip_gc_stress_if_disabled()
  for (i in seq_len(10L)) {
    expect_identical(with_gc_torture(miniextendr:::gc_stress_bound_args()), expected)
  }
})

test_that("gc_stress_eval_error keeps the caught condition rooted under gctorture (#1861)", {
  expected <- c("held", "gc_held_error", "error", "condition", "thrower", "held")
  expect_identical(miniextendr:::gc_stress_eval_error(), expected)

  skip_gc_stress_if_disabled()
  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(10L)) {
    res <- tryCatch(
      {
        out <- with_gc_torture(miniextendr:::gc_stress_eval_error())
        stopifnot(identical(out, expected))
        "ok"
      },
      error = function(e) conditionMessage(e)
    )
    if (identical(res, "ok")) {
      ok <- ok + 1L
    } else {
      fail <- c(fail, sprintf("iteration %d: %s", i, res))
    }
  }

  expect_equal(ok, 10L, info = paste("failures:", paste(fail, collapse = "; ")))
})

test_that("gc_stress_try_eval_with_handlers keeps the caught condition rooted under gctorture (#1893)", {
  expected <- c("alpha-beta", "held", "gc_held_error", "error", "condition", "thrower")
  expect_identical(miniextendr:::gc_stress_try_eval_with_handlers(), expected)

  skip_gc_stress_if_disabled()
  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(10L)) {
    res <- tryCatch(
      {
        out <- with_gc_torture(miniextendr:::gc_stress_try_eval_with_handlers())
        stopifnot(identical(out, expected))
        "ok"
      },
      error = function(e) conditionMessage(e)
    )
    if (identical(res, "ok")) {
      ok <- ok + 1L
    } else {
      fail <- c(fail, sprintf("iteration %d: %s", i, res))
    }
  }

  expect_equal(ok, 10L, info = paste("failures:", paste(fail, collapse = "; ")))
})

# endregion

# region: unforced dots (LazyDots, #1892) -------------------------------------

test_that("gc_stress_lazy_dots keeps the dots' expressions rooted under gctorture (#1892)", {
  expected <- c(
    "5", "first,a,,,bad", "false,false,true,false,false",
    "y,call:+,,call:paste0,call:stop", "10", "3", "b2", "held",
    'argument "..3" is missing, with no default'
  )
  expect_identical(miniextendr:::gc_stress_lazy_dots(), expected)

  skip_gc_stress_if_disabled()
  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(10L)) {
    res <- tryCatch(
      {
        out <- with_gc_torture(miniextendr:::gc_stress_lazy_dots())
        stopifnot(identical(out, expected))
        "ok"
      },
      error = function(e) conditionMessage(e)
    )
    if (identical(res, "ok")) {
      ok <- ok + 1L
    } else {
      fail <- c(fail, sprintf("iteration %d: %s", i, res))
    }
  }

  expect_equal(ok, 10L, info = paste("failures:", paste(fail, collapse = "; ")))
})

# endregion
