# The state of each element of the unforced dots, `LazyDots::state` (#1898):
# src/rust/lazy_dots_tests.rs ("element states") and
# src/rust/gc_stress_fixtures.rs (`gc_stress_lazy_dots_state`).
#
# `state` reads R 4.6's dots C API, so these fixtures exist only in a build
# against R >= 4.6 and every test here skips on older R. Literal constants
# are passed only by an explicitly byte-compiled caller or with the JIT off:
# whether a constant arrives as a value or as a promise depends on whether R
# compiled the calling function.

skip_without_dot_state <- function() {
  skip_if(getRversion() < "4.6.0", "LazyDots::state needs a build against R >= 4.6")
}

test_that("state() reports empty slots and unforced promises, forcing nothing", {
  skip_without_dot_state()
  expect_identical(miniextendr:::lazy_dots_states(), character(0))
  expect_identical(
    miniextendr:::lazy_dots_states(a = , stop("forced"), x + 1, b = ),
    c("missing", "delayed", "delayed", "missing")
  )
  # An argument that evaluates to the empty symbol is a promise.
  empty <- quote(expr = )
  expect_identical(miniextendr:::lazy_dots_states(empty), "delayed")
  # So is an element forwarded from a missing argument.
  k <- function(a) miniextendr:::lazy_dots_states(a)
  expect_identical(k(), "delayed")
})

test_that("a byte-compiled caller passes a constant as a value", {
  skip_without_dot_state()
  f <- compiler::cmpfun(function() miniextendr:::lazy_dots_states(1, "a", , y + 1))
  expect_identical(f(), c("value", "value", "missing", "delayed"))
  # expr() of a value is the value itself.
  g <- compiler::cmpfun(function() miniextendr:::lazy_dots_exprs(1, "a"))
  expect_identical(g(), list(1, "a"))
})

test_that("with the JIT off, an uncompiled caller passes a constant as a promise on every call", {
  skip_without_dot_state()
  # Value against Delayed follows R's compiler, not what was written: at the
  # default JIT level this closure would pass `1` as a value from its second
  # call on. With the JIT off it is never compiled.
  old <- compiler::enableJIT(0)
  on.exit(compiler::enableJIT(old), add = TRUE)
  w <- function() miniextendr:::lazy_dots_states(1)
  expect_identical(w(), "delayed")
  expect_identical(w(), "delayed")
  expect_identical(w(), "delayed")
  # What was written is the same either way.
  e <- function() miniextendr:::lazy_dots_exprs(1)
  expect_identical(e(), list(1))
  expect_identical(compiler::cmpfun(e)(), list(1))
})

test_that("an element is forced after force(), and when its caller forced it", {
  skip_without_dot_state()
  y <- 2
  expect_identical(
    miniextendr:::lazy_dots_force_states(y + 1, , z = y * 3),
    c("delayed>forced", "missing>missing", "delayed>forced")
  )
  # A forwarded element reports its innermost promise, which the forwarding
  # function forced here.
  fwd <- function(...) {
    ..1
    miniextendr:::lazy_dots_states(...)
  }
  expect_identical(fwd(y + 1, y + 2), c("forced", "delayed"))
})

test_that("a forwarded element gives its innermost promise's environment and expression", {
  skip_without_dot_state()
  outer_frame <- NULL
  inner <- function(...) miniextendr:::lazy_dots_envs(...)
  outer <- function(...) {
    w <- 1
    outer_frame <<- environment()
    inner(w + 1, ...)
  }
  caller <- function() {
    z <- 3
    list(frame = environment(), envs = outer(z + 1))
  }
  res <- caller()
  expect_identical(res$envs[[1]], outer_frame)
  # Forwarded through `outer` and `inner`: the environment is the caller's
  # frame, where `z + 1` was written.
  expect_identical(res$envs[[2]], res$frame)

  inner_exprs <- function(...) miniextendr:::lazy_dots_exprs(...)
  outer_exprs <- function(...) inner_exprs(w + 1, ...)
  expect_identical(outer_exprs(z + 1), list(quote(w + 1), quote(z + 1)))
})

test_that("expr() evaluates in a data mask over the element's environment", {
  skip_without_dot_state()
  y <- 5
  expect_identical(miniextendr:::lazy_dots_eval_masked(list(x = 10), x + y), 15)
  # The mask comes first, then the element's environment.
  expect_identical(miniextendr:::lazy_dots_eval_masked(data.frame(y = 1:2), y * 2L), c(2L, 4L))
  # Forwarded: the mask's parent is where the element was written, not the
  # forwarding frame, and the element stays unforced.
  fwd <- function(...) {
    y <- 1000
    value <- miniextendr:::lazy_dots_eval_masked(list(x = 1), ...)
    list(value, miniextendr:::lazy_dots_states(...))
  }
  expect_identical(fwd(x + y), list(6, "delayed"))
})

test_that("state() past the end panics before any R code runs", {
  skip_without_dot_state()
  e <- tryCatch(miniextendr:::lazy_dots_eval_masked(list()), error = identity)
  expect_s3_class(e, "rust_error")
  expect_match(
    conditionMessage(e),
    "index out of bounds: `...` has 0 elements but the index is 0",
    fixed = TRUE
  )
})

test_that("state() keeps each environment it reported after forcing, under gctorture", {
  skip_without_dot_state()
  expected <- c(
    "delayed,delayed,missing,delayed",
    "forced,forced,missing,forced",
    "6,43,84",
    "6,43,84"
  )
  expect_identical(miniextendr:::gc_stress_lazy_dots_state(), expected)

  skip_gc_stress_if_disabled()
  # Load the package first, then enable gctorture — see docs/GCTORTURE_TESTING.md.
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(5L)) {
    res <- tryCatch(
      {
        stopifnot(identical(miniextendr:::gc_stress_lazy_dots_state(), expected))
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
  expect_equal(ok, 5L, info = paste("failures:", paste(fail, collapse = "; ")))
})
