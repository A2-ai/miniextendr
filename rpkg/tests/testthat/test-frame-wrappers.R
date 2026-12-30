# Wrappers that pass their frame: a function whose arguments are all plain
# formals is called as `.Call(C_pkg__mx_frame_fn, environment())`. That frame
# entry forces the formals, calls the function's C wrapper with them and
# raises the condition it returns. Fixtures: src/rust/frame_wrapper_tests.rs.
# Everything here must read as it did when the wrapper passed its arguments
# and checked the value in R.

frame_fn <- function(name) get(name, envir = asNamespace("miniextendr"))

# The condition `expr` raises or signals, whichever class it has.
frame_condition <- function(expr) {
  tryCatch(expr, condition = function(c) c)
}

test_that("the wrapper passes its frame alone and checks nothing after the call", {
  body_text <- paste(deparse(body(frame_fn("frame_add"))), collapse = "\n")
  expect_match(body_text, ".Call(C_miniextendr__mx_frame_frame_add, environment())", fixed = TRUE)
  expect_no_match(body_text, "sys.call", fixed = TRUE)
  expect_no_match(body_text, "rust_condition_value", fixed = TRUE)
})

test_that("arguments reach Rust by name, position and default", {
  frame_add <- frame_fn("frame_add")
  expect_identical(frame_add(1L, 2L), 3L)
  expect_identical(frame_add(y = 10L, x = 1L), 11L)
  expect_identical(frame_fn("frame_add_opaque")(1L, 2L), 3L)
  expect_identical(frame_fn("frame_default_reads")(1L), 3L)
  expect_identical(frame_fn("frame_default_reads")(1L, 5L), 6L)
  # A frame wrapper as the argument of another.
  expect_identical(frame_add(frame_add(1L, 2L), frame_add(3L, 4L)), 10L)
  expect_identical(do.call(frame_add, list(1L, y = 2L)), 3L)
  expect_identical(vapply(1:3, frame_add, integer(1), y = 1L), 2:4)
})

test_that("arguments are forced once, in signature order", {
  frame_order <- frame_fn("frame_order")
  seen <- character()
  note <- function(name, value) {
    seen <<- c(seen, name)
    value
  }
  out <- frame_order(third = note("third", 3L), first = note("first", 1L), second = note("second", 2L))
  expect_identical(out, 1:3)
  expect_identical(seen, c("first", "second", "third"))
})

test_that("every argument is forced before any is converted, as by `.Call()`", {
  # The type of `x` says nothing about its value, so only its conversion
  # refuses it, after `y` was read. A type that does say is checked in
  # between: see test-frame-checks.R.
  frame_add <- frame_fn("frame_add_opaque")
  forced <- FALSE
  err <- frame_condition(frame_add("a", {
    forced <- TRUE
    1L
  }))
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "x")
  expect_true(forced)
  # An argument that fails while it is forced stops there.
  forced <- FALSE
  err <- frame_condition(frame_add(stop("first argument"), {
    forced <- TRUE
    1L
  }))
  expect_identical(conditionMessage(err), "first argument")
  expect_false(forced)
})

test_that("a missing argument is R's own error, on the wrapper's call", {
  frame_add <- frame_fn("frame_add")
  err <- frame_condition(frame_add(1L))
  # The classes an R function gets on this R (`missingArgError` since R 4.5).
  in_r <- function(x, y) x + y
  expect_identical(class(err), class(frame_condition(in_r(1L))))
  expect_identical(conditionMessage(err), "argument \"y\" is missing, with no default")
  expect_identical(conditionCall(err), quote(frame_add(1L)))
})

test_that("an argument that leaves through R keeps the caller's handlers and restarts", {
  frame_add <- frame_fn("frame_add")
  custom <- structure(class = c("frame_custom", "condition"), list(message = "custom", call = NULL))
  expect_identical(
    tryCatch(frame_add(signalCondition(custom), 1L), frame_custom = function(c) "caught"),
    "caught"
  )
  expect_identical(
    withRestarts(frame_add(invokeRestart("frame_skip"), 1L), frame_skip = function() "skipped"),
    "skipped"
  )
  expect_warning(out <- frame_add({
    warning("from the argument")
    1L
  }, 2L), "from the argument")
  expect_identical(out, 3L)
  # The function still works after each exit.
  expect_identical(frame_add(1L, 2L), 3L)
})

test_that("errors are raised with the wrapper's call and the usual classes", {
  frame_exit <- frame_fn("frame_exit")
  expect_identical(frame_exit(0L), 0L)

  panic <- frame_condition(frame_exit(1L))
  expect_s3_class(panic, c("rust_error", "simpleError", "error", "condition"), exact = TRUE)
  expect_identical(panic$kind, "panic")
  expect_match(conditionMessage(panic), "frame panic", fixed = TRUE)
  expect_identical(conditionCall(panic), quote(frame_exit(1L)))

  classed <- frame_condition(frame_exit(2L))
  expect_s3_class(classed, c("frame_error", "rust_error", "simpleError", "error", "condition"), exact = TRUE)
  expect_identical(conditionMessage(classed), "frame error")
  expect_identical(conditionCall(classed), quote(frame_exit(2L)))

  err <- frame_condition(frame_exit(3L))
  expect_identical(err$kind, "result_err")
  expect_identical(conditionMessage(err), "frame err")
  expect_identical(conditionCall(err), quote(frame_exit(3L)))

  expect_identical(tryCatch(frame_exit(2L), frame_error = function(e) "handled"), "handled")
  no_args <- frame_condition(frame_fn("frame_no_args")(TRUE))
  expect_identical(conditionCall(no_args), quote(frame_fn("frame_no_args")(TRUE)))
})

test_that("a conversion error names the argument and the wrapper's call", {
  frame_add <- frame_fn("frame_add")
  err <- frame_condition(frame_add(1L, "b"))
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "y")
  expect_identical(conditionCall(err), quote(frame_add(1L, "b")))
})

test_that("a warning, message or condition exit signals and returns invisible NULL", {
  frame_exit <- frame_fn("frame_exit")

  expect_s3_class(frame_condition(frame_exit(4L)), c("frame_warning", "rust_warning", "simpleWarning", "warning", "condition"), exact = TRUE)
  expect_identical(conditionCall(frame_condition(frame_exit(4L))), quote(frame_exit(4L)))
  muffled <- withVisible(withCallingHandlers(
    frame_exit(4L),
    warning = function(w) invokeRestart("muffleWarning")
  ))
  expect_identical(muffled, list(value = NULL, visible = FALSE))

  expect_s3_class(frame_condition(frame_exit(5L)), "rust_message")
  expect_message(out <- withVisible(frame_exit(5L)), "frame message")
  expect_identical(out, list(value = NULL, visible = FALSE))

  expect_s3_class(frame_condition(frame_exit(6L)), c("frame_condition", "rust_condition", "simpleCondition", "condition"), exact = TRUE)
  # Nobody handles the plain condition: the function returns as after a signal.
  expect_identical(withVisible(frame_exit(6L)), list(value = NULL, visible = FALSE))
})

test_that("a deferred warning is signalled on the wrapper's call and the value returned", {
  frame_exit <- frame_fn("frame_exit")
  seen <- NULL
  out <- withCallingHandlers(
    frame_exit(7L),
    warning = function(w) {
      seen <<- w
      invokeRestart("muffleWarning")
    }
  )
  expect_identical(out, 7L)
  expect_s3_class(seen, "frame_deferred")
  expect_identical(conditionCall(seen), quote(frame_exit(7L)))
})

test_that("visibility follows the function, not its arguments", {
  frame_add <- frame_fn("frame_add")
  expect_true(withVisible(frame_add(1L, 2L))$visible)
  expect_true(withVisible(frame_add(invisible(1L), invisible(2L)))$visible)
  expect_identical(withVisible(frame_fn("frame_unit")(1L)), list(value = NULL, visible = FALSE))
})

test_that("a value with the transport class and no marker is returned", {
  out <- frame_fn("frame_lookalike")()
  expect_identical(unclass(out), 1:2)
  expect_s3_class(out, "rust_condition_value")
})

test_that("R code can call the frame entry with a frame that binds the formals", {
  # As a function of the package would: the entry raises with the package's
  # `.miniextendr_raise_condition`, which it looks up from the frame.
  direct <- function(x, y) .Call(C_miniextendr__mx_frame_frame_add, environment())
  environment(direct) <- asNamespace("miniextendr")
  expect_identical(direct(20L, 22L), 42L)
  err <- frame_condition(direct(1L, "b"))
  expect_identical(err$param, "y")
  expect_identical(conditionCall(err), quote(direct(1L, "b")))
})

test_that("the C wrapper still takes the call and the arguments, and returns a condition as a value", {
  routine <- frame_fn("C_miniextendr_frame_add")
  expect_identical(.Call(routine, quote(f(x, y)), 20L, 22L), 42L)
  refused <- .Call(routine, quote(f(x, y)), 1L, "b")
  expect_s3_class(refused, "rust_condition_value")
  expect_true(attr(refused, "__rust_condition__"))
  expect_identical(refused$call, quote(f(x, y)))
})

test_that("a default that rebinds an earlier formal leaves its forced value alive", {
  rebinds <- frame_fn("gc_stress_frame_default_rebinds")
  expect_identical(rebinds(), 12)
  expect_identical(rebinds(c(1, 1)), 4)
  skip_gc_stress_if_disabled()
  for (i in seq_len(20L)) {
    expect_identical(with_gc_torture(rebinds()), 12)
  }
})

test_that("frame, plain and early returns require the same exact condition marker", {
  old <- options(warnPartialMatchAttr = TRUE)
  on.exit(options(old), add = TRUE)
  tag <- function(x) structure(x, class = "rust_condition_value")
  payload <- tag(list(kind = "error", error = "ordinary payload"))
  longer <- structure(payload, `__rust_condition__other` = TRUE)
  invalid <- lapply(list(FALSE, NA, 1L, c(TRUE, TRUE)), function(marker) {
    structure(longer, `__rust_condition__` = marker)
  })
  nonlist <- structure(tag(42L), `__rust_condition__` = TRUE)
  for (x in c(list(payload, longer, nonlist), invalid)) {
    expect_identical(frame_check_integer(1L, x), x)
    expect_identical(withVisible(quoted_eval(x)), list(value = x, visible = TRUE))
    expect_identical(withVisible(quoted_eval_invisible(x)), list(value = x, visible = FALSE))
  }
  for (kind in c("error", "warning")) {
    x <- structure(tag(list(kind = kind, error = "signal")), `__rust_condition__` = TRUE)
    for (call in list(quote(frame_check_integer(1L, x)), quote(quoted_eval(x)),
                      quote(quoted_eval_invisible(x)))) {
      cond <- frame_condition(eval(call))
      expect_s3_class(cond, paste0("rust_", kind))
      expect_identical(conditionCall(cond), call)
    }
  }
})

test_that("frame returns read ALTREP logical markers without losing the caller", {
  payload <- function(flag) {
    structure(list(kind = "error", error = "lazy marker"),
              class = "rust_condition_value",
              `__rust_condition__` = altrep_from_logicals(flag))
  }
  ordinary <- payload(FALSE)
  marked <- payload(TRUE)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(attr(marked, "__rust_condition__")))
  expect_identical(frame_check_integer(1L, ordinary), ordinary)
  err <- frame_condition(frame_check_integer(1L, marked))
  expect_s3_class(err, "rust_error")
  expect_identical(conditionCall(err), quote(frame_check_integer(1L, marked)))
  expect_identical(frame_check_integer(1L, ordinary), ordinary)
})
