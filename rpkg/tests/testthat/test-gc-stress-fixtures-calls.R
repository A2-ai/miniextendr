# region: expression RCall builder (#430) -------------------------------------

test_that("gc_stress_expression_call survives gctorture and returns the right value", {
  skip_gc_stress_if_disabled()
  # Load the package first, then enable gctorture — see docs/GCTORTURE_TESTING.md.
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)

  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(20L)) {
    res <- tryCatch(
      {
        stopifnot(identical(miniextendr:::gc_stress_expression_call(), "alpha-beta"))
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

test_that("gc_stress_eval_error keeps the caught condition rooted under gctorture (#1861)", {
  expected <- c("held", "gc_held_error", "error", "condition", "thrower", "held")
  expect_identical(miniextendr:::gc_stress_eval_error(), expected)

  skip_gc_stress_if_disabled()
  # Load the package first, then enable gctorture — see docs/GCTORTURE_TESTING.md.
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)

  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(10L)) {
    res <- tryCatch(
      {
        stopifnot(identical(miniextendr:::gc_stress_eval_error(), expected))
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
  gctorture2(previous_gc_step)

  expect_equal(ok, 10L, info = paste("failures:", paste(fail, collapse = "; ")))
})

test_that("gc_stress_try_eval_with_handlers keeps the caught condition rooted under gctorture (#1893)", {
  expected <- c("alpha-beta", "held", "gc_held_error", "error", "condition", "thrower")
  expect_identical(miniextendr:::gc_stress_try_eval_with_handlers(), expected)

  skip_gc_stress_if_disabled()
  # Load the package first, then enable gctorture — see docs/GCTORTURE_TESTING.md.
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)

  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(10L)) {
    res <- tryCatch(
      {
        stopifnot(identical(miniextendr:::gc_stress_try_eval_with_handlers(), expected))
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
  gctorture2(previous_gc_step)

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
  # Load the package first, then enable gctorture — see docs/GCTORTURE_TESTING.md.
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)

  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(10L)) {
    res <- tryCatch(
      {
        stopifnot(identical(miniextendr:::gc_stress_lazy_dots(), expected))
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
  gctorture2(previous_gc_step)

  expect_equal(ok, 10L, info = paste("failures:", paste(fail, collapse = "; ")))
})

# endregion
