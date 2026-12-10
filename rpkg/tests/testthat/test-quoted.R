# Arguments passed unevaluated (`Quoted`, `Quosure`) and R code evaluated from
# Rust in the caller's R context (`eval_with_handlers`, #1835; with an R error
# returned as `Err`, `try_eval_with_handlers`, #1893), and the arguments of a
# call read as pairlist entries or as quosures (#1903):
# src/rust/quoted_tests.rs.
#
# Each evaluating fixture holds a Rust value whose destructor counts its runs
# (`quoted_sentinel_drops()`), so an R exit that leaves through the Rust frames
# can be seen to drop them.

drops <- function() miniextendr:::quoted_sentinel_drops()

tbl <- data.frame(a = 1:5, b = c(2, 4, 6, 8, 10))

# region: Quoted

test_that("a Quoted argument is not evaluated and evaluates in the caller's frame", {
  x <- 10
  expect_identical(miniextendr:::quoted_eval(x + 1), 11)
  f <- function() {
    y <- 5
    miniextendr:::quoted_eval(y * 2)
  }
  expect_identical(f(), 10)
  # Never forced by the wrapper: `stop()` here would raise if it were.
  expect_identical(miniextendr:::quoted_expr(stop("not forced")), quote(stop("not forced")))
  expect_identical(miniextendr:::quoted_env(anything), environment())
  g <- function() miniextendr:::quoted_env(anything)
  env <- g()
  expect_false(identical(env, environment()))
  expect_true(is.environment(env))
})

test_that("eval_in() puts the columns in front of the caller's variables", {
  limit <- 5
  expect_identical(miniextendr:::quoted_rows(tbl, b > limit), 3:5)
  # A column shadows a caller variable of the same name.
  a <- 100
  expect_identical(miniextendr:::quoted_rows(tbl, a > 3), 4:5)
  # NA counts as FALSE.
  expect_identical(miniextendr:::quoted_rows(tbl, ifelse(a == 2, NA, a < 4)), c(1L, 3L))
  # An environment is used as is; NULL evaluates in the caller's frame.
  expect_identical(miniextendr:::quoted_rows(list2env(list(b = 1:3)), b > 1L), 2:3)
  keep <- c(TRUE, FALSE)
  expect_identical(miniextendr:::quoted_rows(NULL, keep), 1L)
  e <- tryCatch(miniextendr:::quoted_rows(1:3, a), error = identity)
  expect_match(
    conditionMessage(e),
    "`data` must be a list, a data frame, an environment or NULL, not integer",
    fixed = TRUE
  )
})

test_that("a standalone S3 subset() method takes its predicate unevaluated", {
  t <- structure(tbl, class = c("mx_quoted_tbl", "data.frame"))
  limit <- 5
  out <- subset(t, b > limit & a < 5)
  expect_s3_class(out, "mx_quoted_tbl")
  expect_identical(out$a, 3:4)
  # Through a function: the predicate's variables come from that frame.
  above <- function(x, lim) subset(x, b > lim)
  expect_identical(above(t, 7)$a, 4:5)
})

test_that("as_name() reads a symbol or a string, and nothing else", {
  expect_identical(miniextendr:::quoted_name(TIME), "TIME")
  expect_identical(miniextendr:::quoted_name("TIME"), "TIME")
  expect_identical(miniextendr:::quoted_name(f(TIME)), NA_character_)
  expect_identical(miniextendr:::quoted_name(1), NA_character_)
  expect_identical(miniextendr:::quoted_name(c("a", "b")), NA_character_)
  # A string that is not text is an error, not a panic.
  nm <- "\u00b5x"
  Encoding(nm) <- "bytes"
  expect_error(do.call(miniextendr:::quoted_name, list(nm)), "marked as bytes, not text", fixed = TRUE)
})

test_that("an omitted Quoted argument is a conversion error; Missing<Quoted> gets Absent", {
  e <- tryCatch(miniextendr:::quoted_eval(), error = identity)
  expect_s3_class(e, "rust_error")
  expect_identical(e$kind, "conversion")
  expect_identical(e$param, "expr")
  expect_identical(conditionMessage(e), "argument \"expr\" is missing, with no default")
  expect_equal(conditionCall(e), quote(miniextendr:::quoted_eval()))

  expect_identical(miniextendr:::quoted_optional(), "absent")
  expect_identical(miniextendr:::quoted_optional(NULL), "NULL")
  expect_identical(miniextendr:::quoted_optional(TIME), "symbol")
  expect_identical(miniextendr:::quoted_optional(a + b), "language")
  # A missing argument forwarded from another function is still missing.
  fwd <- function(x) miniextendr:::quoted_optional(x)
  expect_identical(fwd(), "absent")
  expect_identical(fwd(TIME), "symbol")
})

test_that("a default on Missing<Quoted> writes the formal and is never evaluated", {
  f <- miniextendr:::quoted_default
  expect_identical(names(formals(f)), "x")
  expect_identical(formals(f), as.pairlist(alist(x = NULL)))
  expect_identical(deparse(args(f))[[1L]], "function (x = NULL) ")

  expect_identical(f(), "absent")
  expect_identical(f(TIME), "symbol")
  expect_identical(f(a + b), "language")
  expect_identical(f(NULL), "NULL")
  fwd <- function(x) f(x)
  expect_identical(fwd(), "absent")

  g <- miniextendr:::quoted_default_unevaluated
  expect_identical(formals(g)[["x"]], quote(stop("the default was evaluated")))
  expect_identical(g(), "absent")
  expect_identical(g(stop("not evaluated either")), "language")

  rd_db <- tryCatch(tools::Rd_db("miniextendr"), error = function(e) NULL)
  skip_if(is.null(rd_db), "tools::Rd_db('miniextendr') unavailable — package not installed")
  rd_text <- paste(capture.output(print(rd_db[["quoted_default.Rd"]])), collapse = "\n")
  expect_match(rd_text, "quoted_default(x = NULL)", fixed = TRUE)
})

test_that("the caller's calling handlers see a warning once, and can muffle it", {
  seen <- 0L
  value <- withCallingHandlers(
    miniextendr:::quoted_eval({
      warning("from the expression")
      42
    }),
    warning = function(w) {
      seen <<- seen + 1L
      expect_identical(conditionMessage(w), "from the expression")
      invokeRestart("muffleWarning")
    }
  )
  expect_identical(value, 42)
  expect_identical(seen, 1L)

  expect_no_warning(
    expect_identical(suppressWarnings(miniextendr:::quoted_eval({
      warning("silenced")
      43
    })), 43)
  )

  heard <- 0L
  withCallingHandlers(
    miniextendr:::quoted_eval(message("hello")),
    message = function(m) {
      heard <<- heard + 1L
      invokeRestart("muffleMessage")
    }
  )
  expect_identical(heard, 1L)
})

test_that("an R error reaches tryCatch() as raised, after the Rust frames drop", {
  before <- drops()
  e <- tryCatch(
    miniextendr:::quoted_eval(stop(errorCondition(
      "boom",
      class = "mx_custom_error",
      call = quote(my_caller(x))
    ))),
    error = identity
  )
  expect_identical(class(e), c("mx_custom_error", "error", "condition"))
  expect_identical(conditionMessage(e), "boom")
  expect_equal(conditionCall(e), quote(my_caller(x)))
  expect_identical(drops() - before, 1L)

  # A plain stop() names the frame it was evaluated from, as a forced
  # promise would.
  e <- tryCatch(miniextendr:::quoted_eval(stop("plain")), error = identity)
  expect_s3_class(e, "simpleError")
  expect_equal(conditionCall(e), quote(miniextendr:::quoted_eval(stop("plain"))))

  # Through eval_in()'s data mask too.
  before <- drops()
  e <- tryCatch(miniextendr:::quoted_rows(tbl, stop("in the mask")), error = identity)
  expect_identical(conditionMessage(e), "in the mask")
  expect_identical(drops() - before, 1L)
})

test_that("an exiting handler and a restart leave through the Rust frames too", {
  before <- drops()
  w <- tryCatch(
    miniextendr:::quoted_eval({
      warning("exit")
      1
    }),
    warning = identity
  )
  expect_s3_class(w, "simpleWarning")
  expect_identical(conditionMessage(w), "exit")
  expect_identical(drops() - before, 1L)

  before <- drops()
  out <- withRestarts(
    miniextendr:::quoted_eval(invokeRestart("mx_restart", 5)),
    mx_restart = function(v) v * 2
  )
  expect_identical(out, 10)
  expect_identical(drops() - before, 1L)
})

test_that("repeated R exits leave the session usable", {
  before <- drops()
  for (i in seq_len(200L)) {
    tryCatch(miniextendr:::quoted_eval(stop("again")), error = identity)
    tryCatch(miniextendr:::quoted_eval(warning("again")), warning = identity)
  }
  expect_identical(drops() - before, 400L)
  x <- 1
  expect_identical(miniextendr:::quoted_eval(x + 1), 2)
})

test_that("an R exit caught with catch_unwind and dropped is abandoned, as after R_tryEval", {
  before <- drops()
  ran <- FALSE
  out <- tryCatch(
    miniextendr:::quoted_eval_abandoned({
      warning("caught in Rust")
      1
    }),
    warning = function(w) {
      ran <<- TRUE
      "handler"
    }
  )
  expect_true(out)
  expect_false(ran)
  expect_identical(drops() - before, 1L)

  for (i in seq_len(200L)) {
    out <- withRestarts(
      miniextendr:::quoted_eval_abandoned(invokeRestart("mx_restart", 5)),
      mx_restart = function(v) "restart ran"
    )
    expect_true(out)
  }
  expect_false(miniextendr:::quoted_eval_abandoned(1 + 1))
  x <- 1
  expect_identical(miniextendr:::quoted_eval(x + 1), 2)

  # Dropped on another thread: released by the next evaluation instead.
  for (i in seq_len(50L)) {
    expect_true(tryCatch(
      miniextendr:::quoted_eval_abandoned_elsewhere(stop("elsewhere")),
      error = function(e) "handler"
    ))
    expect_identical(miniextendr:::quoted_eval(x + i), 1 + i)
  }
})

test_that("an R exit resumed after its call returned is an error, not a jump", {
  expect_true(tryCatch(
    miniextendr:::quoted_eval_stash(stop("kept")),
    error = function(e) "handler"
  ))
  e <- tryCatch(miniextendr:::quoted_resume_stashed(), error = identity)
  expect_s3_class(e, "rust_error")
  expect_identical(e$kind, "panic")
  expect_match(conditionMessage(e), "resumed outside the call that raised it", fixed = TRUE)
  expect_false(miniextendr:::quoted_resume_stashed())
})

# endregion

# region: Quosure

test_that("a Quosure argument carries its expression and environment", {
  skip_if_not_installed("rlang")
  q <- miniextendr:::quosure_sexp(a + b)
  expect_true(rlang::is_quosure(q))
  expect_identical(miniextendr:::quosure_expr(a + b), quote(a + b))
  expect_identical(miniextendr:::quosure_env(a + b), environment())
  expect_identical(miniextendr:::quosure_expr(stop("not forced")), quote(stop("not forced")))
})

test_that("eval_tidy(): the column wins over a caller variable of the same name", {
  skip_if_not_installed("rlang")
  a <- 100
  expect_identical(miniextendr:::quosure_eval_tidy(tbl, a), 1:5)
  expect_identical(miniextendr:::quosure_eval_tidy(tbl, a * 2), c(2, 4, 6, 8, 10))
  # The pronouns pick a side.
  expect_identical(miniextendr:::quosure_eval_tidy(tbl, .env$a), 100)
  expect_identical(miniextendr:::quosure_eval_tidy(tbl, .data$a), 1:5)
})

test_that("{{ }} and !! forward an argument from a user-level function", {
  skip_if_not_installed("rlang")
  pull_col <- function(data, col) miniextendr:::quosure_eval_tidy(data, {{ col }})
  a <- 100
  expect_identical(pull_col(tbl, b), c(2, 4, 6, 8, 10))
  # The column still wins through the forwarding.
  expect_identical(pull_col(tbl, a), 1:5)
  # Captured in the user function's caller's frame, not the user function's.
  scaled <- function(data, col) {
    k <- 1000
    pull_col(data, {{ col }})
  }
  k <- 3
  expect_identical(scaled(tbl, a * k), c(3, 6, 9, 12, 15))

  nm <- rlang::sym("b")
  expect_identical(miniextendr:::quosure_eval_tidy(tbl, !!nm), c(2, 4, 6, 8, 10))
  name_of <- function(col) miniextendr:::quosure_name({{ col }})
  expect_identical(name_of(TIME), "TIME")
  expect_identical(miniextendr:::quosure_name(!!nm), "b")
})

test_that("Quosure as_name() reads a symbol or a string, and nothing else", {
  skip_if_not_installed("rlang")
  expect_identical(miniextendr:::quosure_name(TIME), "TIME")
  expect_identical(miniextendr:::quosure_name("TIME"), "TIME")
  expect_identical(miniextendr:::quosure_name(f(TIME)), NA_character_)
  # A string that is not text is an error, not a panic.
  nm <- "\u00b5x"
  Encoding(nm) <- "bytes"
  expect_error(miniextendr:::quosure_name(!!nm), "marked as bytes, not text", fixed = TRUE)
  name_of <- function(col) miniextendr:::quosure_name({{ col }})
  expect_error(name_of(!!nm), "marked as bytes, not text", fixed = TRUE)
})

test_that("an omitted Quosure argument is a conversion error; Missing<Quosure> gets Absent", {
  skip_if_not_installed("rlang")
  e <- tryCatch(miniextendr:::quosure_name(), error = identity)
  expect_identical(e$kind, "conversion")
  expect_identical(e$param, "x")
  expect_identical(conditionMessage(e), "argument \"x\" is missing, with no default")

  expect_identical(miniextendr:::quosure_optional(), "absent")
  expect_identical(miniextendr:::quosure_optional(NULL), "NULL")
  expect_identical(miniextendr:::quosure_optional(TIME), "symbol")
  # `{{ col }}` with `col` missing is missing too.
  fwd <- function(col) miniextendr:::quosure_optional({{ col }})
  expect_identical(fwd(), "absent")
  expect_identical(fwd(TIME), "symbol")
  bare <- function(col) miniextendr:::quosure_name({{ col }})
  expect_identical(tryCatch(bare(), error = function(e) e$kind), "conversion")
})

test_that("a default on Missing<Quosure> writes the formal and is never evaluated", {
  f <- miniextendr:::quosure_default
  expect_identical(formals(f), as.pairlist(alist(x = NULL)))
  expect_identical(deparse(args(f))[[1L]], "function (x = NULL) ")
  # Omitted: the wrapper passes the sentinel before it would call enquo().
  expect_identical(f(), "absent")

  skip_if_not_installed("rlang")
  expect_identical(f(TIME), "symbol")
  expect_identical(f(a + b), "language")
  fwd <- function(col) f({{ col }})
  expect_identical(fwd(), "absent")
  expect_identical(fwd(TIME), "symbol")

  rd_db <- tryCatch(tools::Rd_db("miniextendr"), error = function(e) NULL)
  skip_if(is.null(rd_db), "tools::Rd_db('miniextendr') unavailable — package not installed")
  rd_text <- paste(capture.output(print(rd_db[["quosure_default.Rd"]])), collapse = "\n")
  expect_match(rd_text, "quosure_default(x = NULL)", fixed = TRUE)
})

test_that("eval_tidy() conditions reach the caller's handlers", {
  skip_if_not_installed("rlang")
  seen <- 0L
  out <- withCallingHandlers(
    miniextendr:::quosure_eval_tidy(tbl, {
      warning("tidy warning")
      a
    }),
    warning = function(w) {
      seen <<- seen + 1L
      invokeRestart("muffleWarning")
    }
  )
  expect_identical(out, 1:5)
  expect_identical(seen, 1L)

  before <- drops()
  e <- tryCatch(
    miniextendr:::quosure_eval_tidy(tbl, rlang::abort("tidy error", class = "mx_tidy_error")),
    error = identity
  )
  expect_s3_class(e, "mx_tidy_error")
  expect_identical(drops() - before, 1L)
})

# endregion

# region: calls built in Rust (RCall::eval_with_handlers)

test_that("named arguments reach the function, a call passes as a call", {
  expect_identical(miniextendr:::quoted_call_ns("base", "paste", list("a", "b", sep = "-")), "a-b")
  expect_identical(
    miniextendr:::quoted_call_ns("base", "identity", list(quote(f(x)))),
    quote(f(x))
  )
})

test_that("a deprecation-style warning from a built call keeps its class and call", {
  cond <- warningCondition(
    "`old()` is deprecated",
    class = "lifecycle_warning_deprecated",
    call = quote(old(x))
  )
  seen <- list()
  withCallingHandlers(
    miniextendr:::quoted_call_ns("base", "warning", list(cond)),
    warning = function(w) {
      seen[[length(seen) + 1L]] <<- w
      invokeRestart("muffleWarning")
    }
  )
  expect_length(seen, 1L)
  expect_s3_class(seen[[1]], "lifecycle_warning_deprecated")
  expect_equal(conditionCall(seen[[1]]), quote(old(x)))
  expect_no_warning(suppressWarnings(miniextendr:::quoted_call_ns("base", "warning", list(cond))))
})

test_that("a classed error from a built call keeps its class and call", {
  before <- drops()
  e <- tryCatch(
    miniextendr:::quoted_call_ns("base", "stop", list(errorCondition(
      "bad input",
      class = "mx_custom_error",
      call = quote(my_caller(x))
    ))),
    error = identity
  )
  expect_identical(class(e), c("mx_custom_error", "error", "condition"))
  expect_equal(conditionCall(e), quote(my_caller(x)))
  expect_identical(drops() - before, 1L)
})

test_that("rlang's warn() and abort() through a built call with named arguments", {
  skip_if_not_installed("rlang")
  seen <- 0L
  withCallingHandlers(
    miniextendr:::quoted_call_ns("rlang", "warn", list(
      message = "`old()` is deprecated",
      class = "lifecycle_warning_deprecated"
    )),
    warning = function(w) {
      seen <<- seen + 1L
      expect_s3_class(w, "lifecycle_warning_deprecated")
      invokeRestart("muffleWarning")
    }
  )
  expect_identical(seen, 1L)

  e <- tryCatch(
    miniextendr:::quoted_call_ns("rlang", "abort", list(
      message = "bad input",
      class = "mx_custom_error",
      call = quote(my_caller(x))
    )),
    error = identity
  )
  expect_s3_class(e, "mx_custom_error")
  expect_s3_class(e, "rlang_error")
  expect_equal(conditionCall(e), quote(my_caller(x)))
})

test_that("rlang::eval_tidy() through a built call: column wins, conditions intact", {
  skip_if_not_installed("rlang")
  a <- 100
  expect_identical(
    miniextendr:::quoted_call_ns("rlang", "eval_tidy", list(expr = rlang::quo(a), data = tbl)),
    1:5
  )
  expect_identical(
    miniextendr:::quoted_call_ns("rlang", "eval_tidy", list(expr = rlang::quo(.env$a), data = tbl)),
    100
  )
  before <- drops()
  e <- tryCatch(
    miniextendr:::quoted_call_ns("rlang", "eval_tidy", list(
      expr = rlang::quo(rlang::abort("in the quosure", class = "mx_tidy_error", call = quote(tidy_caller()))),
      data = tbl
    )),
    error = identity
  )
  expect_s3_class(e, "mx_tidy_error")
  expect_equal(conditionCall(e), quote(tidy_caller()))
  expect_identical(drops() - before, 1L)
})

test_that("tidyselect::eval_select() through a built call, error_call the wrapper's call", {
  skip_if_not_installed("rlang")
  skip_if_not_installed("tidyselect")
  expect_identical(miniextendr:::quosure_select(tbl, c(b, a)), c(b = 2L, a = 1L))
  expect_length(miniextendr:::quosure_select(tbl, tidyselect::starts_with("z")), 0L)
  cols_of <- function(data, cols) miniextendr:::quosure_select(data, {{ cols }})
  expect_identical(cols_of(tbl, a), c(a = 1L))

  before <- drops()
  e <- tryCatch(miniextendr:::quosure_select(tbl, c(a, zz)), error = identity)
  expect_s3_class(e, "vctrs_error_subscript_oob")
  expect_equal(conditionCall(e), quote(miniextendr:::quosure_select(tbl, c(a, zz))))
  expect_identical(drops() - before, 1L)

  # allow_rename = FALSE reached eval_select().
  e <- tryCatch(miniextendr:::quosure_select(tbl, c(new = a)), error = identity)
  expect_s3_class(e, "rlang_error")
})

# endregion

# region: an R error returned as Err, the caller's handlers kept (try_eval_with_handlers, #1893)

warns <- function() {
  warning("from the call")
  "value"
}

test_that("try_eval_with_handlers: withCallingHandlers() and tryCatch() see a warning", {
  seen <- 0L
  res <- withCallingHandlers(
    miniextendr:::quoted_try_call(warns),
    warning = function(w) {
      seen <<- seen + 1L
      expect_identical(conditionMessage(w), "from the call")
      invokeRestart("muffleWarning")
    }
  )
  expect_identical(res, list(value = "value"))
  expect_identical(seen, 1L)

  # tryCatch()'s exiting handler leaves through the Rust frames.
  before <- drops()
  w <- tryCatch(miniextendr:::quoted_try_call(warns), warning = identity)
  expect_s3_class(w, "simpleWarning")
  expect_identical(conditionMessage(w), "from the call")
  expect_identical(drops() - before, 1L)

  # Not handled: R's default handler reports it, as for R code.
  expect_warning(res <- miniextendr:::quoted_try_call(warns), "from the call")
  expect_identical(res, list(value = "value"))
})

test_that("try_eval_with_handlers: suppressWarnings() and suppressMessages() silence the call", {
  expect_no_warning(
    expect_identical(suppressWarnings(miniextendr:::quoted_try_call(warns)), list(value = "value"))
  )
  says <- function() {
    message("hello")
    1L
  }
  expect_no_message(
    expect_identical(suppressMessages(miniextendr:::quoted_try_call(says)), list(value = 1L))
  )
})

test_that("try_eval_with_handlers: a message reaches withCallingHandlers()", {
  heard <- character()
  res <- withCallingHandlers(
    miniextendr:::quoted_try_call(function() {
      message("hello")
      1L
    }),
    message = function(m) {
      heard <<- c(heard, conditionMessage(m))
      invokeRestart("muffleMessage")
    }
  )
  expect_identical(res, list(value = 1L))
  expect_identical(heard, "hello\n")
})

test_that("try_eval_with_handlers: an R error comes back as Err, with its classes and call", {
  check_input <- function(x) {
    stop(errorCondition("bad input", class = "my_input_error", call = sys.call()))
  }
  before <- drops()
  res <- miniextendr:::quoted_try_call(function() check_input(1L))
  expect_identical(res$message, "bad input")
  expect_identical(res$classes, c("my_input_error", "error", "condition"))
  expect_identical(res$call, quote(check_input(1L)))
  expect_s3_class(res$condition, c("my_input_error", "error", "condition"), exact = TRUE)
  expect_identical(drops() - before, 1L)

  # The error is caught at the evaluation: the caller's error handlers don't
  # see it.
  seen <- 0L
  res <- withCallingHandlers(
    miniextendr:::quoted_try_call(function() stop("inner")),
    error = function(e) seen <<- seen + 1L
  )
  expect_identical(res$message, "inner")
  expect_identical(res$classes, c("simpleError", "error", "condition"))
  expect_identical(seen, 0L)
})

test_that("try_eval_with_handlers: raised as the package's own error, the warning still seen", {
  # A method forwarding to base R: the warning reaches the caller's handler,
  # the error is raised again as the package's, with R's message.
  f <- function() {
    warning("'drop' argument will be ignored")
    stop(errorCondition("undefined columns selected", class = "vctrs_error_x"))
  }
  seen <- 0L
  e <- tryCatch(
    withCallingHandlers(
      miniextendr:::quoted_try_call_raise_own(f),
      warning = function(w) {
        seen <<- seen + 1L
        invokeRestart("muffleWarning")
      }
    ),
    error = identity
  )
  expect_identical(seen, 1L)
  expect_identical(conditionMessage(e), "undefined columns selected")
  expect_identical(class(e), c("mx_reraised", "rust_error", "simpleError", "error", "condition"))
  expect_identical(miniextendr:::quoted_try_call_raise_own(function() 42L), 42L)

  # The same through base R's `[.data.frame`.
  df <- data.frame(a = 1:2, b = 3:4)
  expect_no_warning(
    out <- suppressWarnings(miniextendr:::quoted_try_call_raise_own(function() df[1, drop = FALSE]))
  )
  expect_identical(out, df[1])
  expect_identical(
    tryCatch(
      miniextendr:::quoted_try_call_raise_own(function() df[1, drop = FALSE]),
      warning = function(w) "caught"
    ),
    "caught"
  )
  e <- tryCatch(miniextendr:::quoted_try_call_raise_own(function() df[, "zz"]), error = identity)
  expect_s3_class(e, "mx_reraised")
  expect_identical(conditionMessage(e), "undefined columns selected")
})

test_that("try_eval_with_handlers: a restart and a handler's own error leave through the Rust frames", {
  before <- drops()
  out <- withRestarts(
    miniextendr:::quoted_try_call(function() invokeRestart("mx_restart", 5)),
    mx_restart = function(v) v * 2
  )
  expect_identical(out, 10)
  expect_identical(drops() - before, 1L)

  # An error the caller's warning handler raises is the caller's, not the
  # evaluation's: it reaches the caller's tryCatch() as raised.
  before <- drops()
  e <- tryCatch(
    withCallingHandlers(
      miniextendr:::quoted_try_call(warns),
      warning = function(w) stop("from the handler")
    ),
    error = identity
  )
  expect_identical(conditionMessage(e), "from the handler")
  expect_identical(class(e), c("simpleError", "error", "condition"))
  expect_identical(drops() - before, 1L)
})

test_that("try_eval_with_handlers (free function) on a Quoted expression", {
  x <- 1L
  expect_identical(miniextendr:::quoted_try_eval(x + 1L), list(value = 2L))
  # A stop() at the top of the expression has no call: R would give it the
  # call of the tryCatch() frame the evaluation runs in.
  res <- miniextendr:::quoted_try_eval(stop("top"))
  expect_identical(res$message, "top")
  expect_null(res$call)
  w <- tryCatch(miniextendr:::quoted_try_eval(warning("exit")), warning = identity)
  expect_identical(conditionMessage(w), "exit")
})

test_that("try_eval_with_handlers: repeated errors and exits leave the session usable", {
  before <- drops()
  for (i in seq_len(200L)) {
    miniextendr:::quoted_try_call(function() stop("again"))
    tryCatch(miniextendr:::quoted_try_call(warns), warning = identity)
  }
  expect_identical(drops() - before, 400L)
  expect_identical(miniextendr:::quoted_try_call(function() 1 + 1), list(value = 2))
})

test_that("try_eval_in(): the data mask of eval_in(), an R error as Err (#2163)", {
  tbl <- data.frame(a = 1:5, b = c(2, 4, 6, 8, 10))
  limit <- 5
  expect_identical(miniextendr:::quoted_try_rows(tbl, b > limit), list(value = tbl$b > limit))
  res <- miniextendr:::quoted_try_rows(tbl, missing_col > 1)
  expect_match(res$message, "missing_col")
  # R's own classes for the lookup: R 4.7 adds objectNotFoundError.
  r_err <- tryCatch(eval(quote(missing_col > 1), tbl), error = identity)
  expect_identical(res$classes, class(r_err))
  # Evaluated at the top of the mask: no call (R's would be the tryCatch() frame's).
  expect_null(res$call)
  # The caller's handlers still see a warning.
  seen <- 0L
  res <- withCallingHandlers(
    miniextendr:::quoted_try_rows(tbl, {
      warning("careful")
      a > 2
    }),
    warning = function(w) {
      seen <<- seen + 1L
      invokeRestart("muffleWarning")
    }
  )
  expect_identical(seen, 1L)
  expect_identical(res, list(value = tbl$a > 2))
  expect_error(miniextendr:::quoted_try_rows(1:3, a), "must be a list")
})

test_that("reraise() raises the caught condition as R raised it (#2163)", {
  check_input <- function(x) {
    stop(errorCondition("bad input", class = "my_input_error", data = list(x = x), call = sys.call()))
  }
  before <- drops()
  e <- tryCatch(miniextendr:::quoted_try_call_reraise_as_is(function() check_input(1L)), error = identity)
  expect_identical(class(e), c("my_input_error", "error", "condition"))
  expect_identical(conditionMessage(e), "bad input")
  expect_identical(conditionCall(e), quote(check_input(1L)))
  expect_identical(e$data, list(x = 1L))
  expect_identical(drops() - before, 1L)
  # A stop() at the top of the evaluation: no call, not R's tryCatch() frame.
  e <- tryCatch(miniextendr:::quoted_try_eval_reraise(stop("top")), error = identity)
  expect_identical(class(e), c("simpleError", "error", "condition"))
  expect_identical(conditionMessage(e), "top")
  expect_null(conditionCall(e))
  expect_error(miniextendr:::quoted_try_eval_reraise(stop("top")), "^top$")
  e <- tryCatch(miniextendr:::quoted_try_eval_reraise(check_input(4L)), error = identity)
  expect_identical(conditionCall(e), quote(check_input(4L)))
  # withCallingHandlers() sees it once, then tryCatch() catches it.
  seen <- 0L
  e <- tryCatch(
    withCallingHandlers(
      miniextendr:::quoted_try_call_reraise_as_is(function() check_input(2L)),
      my_input_error = function(e) seen <<- seen + 1L
    ),
    error = identity
  )
  expect_identical(seen, 1L)
  expect_s3_class(e, "my_input_error")
  # Uncaught, R prints it with its own call.
  expect_error(
    miniextendr:::quoted_try_call_reraise_as_is(function() check_input(3L)),
    class = "my_input_error"
  )
  expect_identical(miniextendr:::quoted_try_call_reraise_as_is(function() 42L), 42L)
})

test_that("a subset() method explains an unknown column and re-raises the rest (#2163)", {
  tbl <- data.frame(a = 1:5, b = c(2, 4, 6, 8, 10))
  limit <- 5
  expect_identical(miniextendr:::quoted_try_subset(tbl, b > limit), 3:5)
  before <- drops()
  e <- tryCatch(miniextendr:::quoted_try_subset(tbl, bb > limit), error = identity)
  expect_s3_class(e, "mx_unknown_column")
  expect_identical(conditionMessage(e), "no column `bb` in the table")
  expect_identical(drops() - before, 1L)
  e <- tryCatch(
    miniextendr:::quoted_try_subset(tbl, a > stop(errorCondition("no limit", class = "my_limit_error"))),
    error = identity
  )
  expect_identical(class(e), c("my_limit_error", "error", "condition"))
  expect_identical(drops() - before, 2L)
})

test_that("try_eval_tidy(): eval_tidy() with an R error as Err (#2163)", {
  skip_if_not_installed("rlang")
  tbl <- data.frame(a = 1:5)
  a <- 100
  expect_identical(miniextendr:::quosure_try_eval_tidy(tbl, a), list(value = 1:5))
  expect_identical(miniextendr:::quosure_try_eval_tidy(tbl, .env$a), list(value = 100))
  res <- miniextendr:::quosure_try_eval_tidy(tbl, .data$zz)
  expect_true("error" %in% res$classes)
  expect_match(res$message, "zz")
})

# endregion

# region: pairlists and quosures in a call (#1903)

test_that("args() reads a call's arguments, a pairlist's elements and NULL", {
  out <- miniextendr:::pairlist_args(quote(f(a, b = 2, NULL)))
  # The function is not an argument, and a NULL argument does not end the walk.
  expect_length(out, 3L)
  expect_identical(names(out), c("", "b", ""))
  expect_identical(out[[1L]], quote(a))
  expect_identical(out[[2L]], 2)
  expect_null(out[[3L]])

  expect_identical(miniextendr:::pairlist_args(pairlist(a = 1, 2)), list(a = 1, 2))
  expect_length(miniextendr:::pairlist_args(NULL), 0L)
  expect_length(miniextendr:::pairlist_args(quote(f())), 0L)

  e <- tryCatch(miniextendr:::pairlist_args(1:3), error = identity)
  expect_match(conditionMessage(e), "`args()` reads a call, a pairlist or NULL, not integer", fixed = TRUE)
})

test_that("set_car() on a shallow_duplicate() of a call changes the copy only", {
  call <- quote(subset(x, a > 1))
  expect_identical(
    miniextendr:::pairlist_replace_first_arg(call, quote(y)),
    quote(subset(y, a > 1))
  )
  expect_identical(call, quote(subset(x, a > 1)))
})

test_that("Quosure::from_sexp() reads a quosure, looking through nested ones", {
  skip_if_not_installed("rlang")
  q <- rlang::quo(TAD)
  expect_identical(miniextendr:::quosure_from_sexp(q), q)
  # `new_quosure()` of a quosure nests it; the inner one is what it stands for.
  expect_identical(miniextendr:::quosure_from_sexp(rlang::new_quosure(q, globalenv())), q)
  expect_null(miniextendr:::quosure_from_sexp(quote(TAD)))
  expect_null(miniextendr:::quosure_from_sexp(~TAD))
  expect_null(miniextendr:::quosure_from_sexp(NULL))
})

test_that("Quosure::new() wraps a bare expression and returns a quosure as it is", {
  skip_if_not_installed("rlang")
  env <- new.env()
  q <- miniextendr:::quosure_new(quote(a + b), env)
  expect_true(rlang::is_quosure(q))
  expect_identical(rlang::quo_get_expr(q), quote(a + b))
  expect_identical(rlang::quo_get_env(q), env)

  inner <- rlang::quo(TAD)
  expect_identical(miniextendr:::quosure_new(inner, env), inner)
  expect_identical(miniextendr:::quosure_new(rlang::new_quosure(inner, env), env), inner)

  e <- tryCatch(miniextendr:::quosure_new(quote(x), NULL), error = identity)
  expect_match(conditionMessage(e), "takes an environment as `env`, not NULL", fixed = TRUE)
})

test_that("Quosure::args() reads a call quosure entry by entry, NA and NULL kept", {
  skip_if_not_installed("rlang")
  out <- miniextendr:::quosure_args(c(time = TAD, dose = NA, NULL, wt = "WT"))
  expect_identical(names(out), c("time", "dose", "", "wt"))
  expect_true(all(vapply(out, rlang::is_quosure, logical(1L))))
  expect_identical(
    lapply(out, rlang::quo_get_expr),
    list(time = quote(TAD), dose = NA, NULL, wt = "WT")
  )
  here <- environment()
  for (q in out) expect_identical(rlang::quo_get_env(q), here)

  # Not a call: nothing to read entry by entry.
  expect_null(miniextendr:::quosure_args(TAD))
  expect_null(miniextendr:::quosure_args(NULL))
  expect_identical(miniextendr:::gc_stress_quosure_args(), 4L)
})

test_that("an embedded quosure comes back as it is, and tidyselect takes it", {
  skip_if_not_installed("rlang")
  skip_if_not_installed("tidyselect")
  df <- data.frame(TAD = 1, DOSE = 2)

  inner <- rlang::quo(TAD)
  out <- miniextendr:::quosure_args(c(time = !!inner, dose = NA))
  expect_identical(out$time, inner)

  # A wrapper forwarding with `c(time = {{ t }})` leaves a quosure in the call.
  fwd <- function(t) miniextendr:::quosure_args(c(time = {{ t }}))
  out <- fwd(TAD)
  expect_identical(rlang::quo_get_expr(out$time), quote(TAD))
  expect_identical(tidyselect::eval_select(out$time, df), c(TAD = 1L))
  # Wrapped again, it would be a formula tidyselect refuses.
  expect_error(
    tidyselect::eval_select(rlang::new_quosure(out$time, globalenv()), df),
    class = "rlang_error"
  )
})

test_that("a role map: NA and NULL entries kept, the others selected, forwarded or not", {
  skip_if_not_installed("rlang")
  skip_if_not_installed("tidyselect")
  df <- data.frame(TAD = 1, DOSE = 2, WT = 3)
  expect_identical(
    miniextendr:::quosure_roles(df, c(time = TAD, dose = NA, wt = NULL)),
    list(time = c(TAD = 1L), dose = NA, wt = NULL)
  )
  roles_of <- function(data, t) {
    miniextendr:::quosure_roles(data, c(time = {{ t }}, dose = DOSE, wt = NA))
  }
  expect_identical(
    roles_of(df, TAD),
    list(time = c(TAD = 1L), dose = c(DOSE = 2L), wt = NA)
  )
  expect_length(miniextendr:::quosure_roles(df), 0L)

  e <- tryCatch(miniextendr:::quosure_roles(df, TAD), error = identity)
  expect_match(conditionMessage(e), "`cols` must be a call", fixed = TRUE)
  e <- tryCatch(miniextendr:::quosure_roles(df, c(time = ZZ)), error = identity)
  expect_s3_class(e, "vctrs_error_subscript_oob")
})

# endregion

# region: GC stress

test_that("unevaluated arguments and R exits survive gctorture", {
  skip_gc_stress_if_disabled()
  t <- structure(tbl, class = c("mx_quoted_tbl", "data.frame"))
  limit <- 5
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  ok <- 0L
  for (i in seq_len(5L)) {
    rows <- miniextendr:::quoted_rows(tbl, b > limit)
    sub <- subset(t, b > limit)
    e <- tryCatch(miniextendr:::quoted_eval(stop("gc")), error = identity)
    w <- tryCatch(miniextendr:::quoted_eval(warning("gc")), warning = identity)
    n <- miniextendr:::quoted_name("x")
    # A restart's value through an on.exit() frame, an abandoned exit, and an
    # exit resumed after its call returned.
    via <- function(v) {
      on.exit(force(list(v)))
      miniextendr:::quoted_eval(invokeRestart("mx_gc", list(v)))
    }
    r <- withRestarts(via(i), mx_gc = function(v) v[[1L]] * 2L)
    abandoned <- tryCatch(
      miniextendr:::quoted_eval_abandoned(stop("gc")),
      error = function(e) FALSE
    )
    elsewhere <- tryCatch(
      miniextendr:::quoted_eval_abandoned_elsewhere(stop("gc")),
      error = function(e) FALSE
    )
    stashed <- tryCatch(miniextendr:::quoted_eval_stash(stop("gc")), error = function(e) FALSE)
    stray <- tryCatch(miniextendr:::quoted_resume_stashed(), error = conditionMessage)
    if (identical(rows, 3:5) && identical(sub$a, 3:5) &&
        identical(conditionMessage(e), "gc") && inherits(w, "warning") &&
        identical(n, "x") && identical(miniextendr:::gc_stress_quoted(), 66L) &&
        identical(r, i * 2L) && isTRUE(abandoned) && isTRUE(elsewhere) &&
        isTRUE(stashed) && grepl("resumed outside the call", stray, fixed = TRUE)) {
      ok <- ok + 1L
    }
  }
  gctorture2(previous_gc_step)
  expect_identical(ok, 5L)
})

test_that("try_eval_with_handlers survives gctorture", {
  skip_gc_stress_if_disabled()
  muffled <- function() {
    warning("muffled")
    "value"
  }
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  ok <- 0L
  for (i in seq_len(5L)) {
    e <- miniextendr:::quoted_try_call(function() stop(errorCondition("gc", class = "mx_gc")))
    w <- tryCatch(miniextendr:::quoted_try_call(muffled), warning = identity)
    v <- withCallingHandlers(
      miniextendr:::quoted_try_call(muffled),
      warning = function(w) invokeRestart("muffleWarning")
    )
    r <- tryCatch(miniextendr:::quoted_try_call_raise_own(function() stop("gc")), error = identity)
    top <- miniextendr:::quoted_try_eval(stop("top"))
    again <- tryCatch(
      miniextendr:::quoted_try_call_reraise_as_is(function() stop(errorCondition("gc", class = "mx_gc"))),
      error = identity
    )
    masked <- miniextendr:::quoted_try_rows(data.frame(a = 1:3), zz > 1)
    if (identical(e$message, "gc") && identical(e$classes, c("mx_gc", "error", "condition")) &&
        inherits(w, "warning") && identical(v, list(value = "value")) &&
        inherits(r, "mx_reraised") && identical(conditionMessage(r), "gc") &&
        identical(top$message, "top") && is.null(top$call) &&
        identical(class(again), c("mx_gc", "error", "condition")) &&
        grepl("zz", masked$message)) {
      ok <- ok + 1L
    }
  }
  gctorture2(previous_gc_step)
  expect_identical(ok, 5L)
})

test_that("Quosure evaluation survives gctorture", {
  skip_gc_stress_if_disabled()
  skip_if_not_installed("rlang")
  a <- 100
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  ok <- 0L
  for (i in seq_len(3L)) {
    out <- miniextendr:::quosure_eval_tidy(tbl, a * 2)
    e <- tryCatch(miniextendr:::quosure_eval_tidy(tbl, stop("gc")), error = identity)
    if (identical(out, c(2, 4, 6, 8, 10)) && identical(conditionMessage(e), "gc")) {
      ok <- ok + 1L
    }
  }
  gctorture2(previous_gc_step)
  expect_identical(ok, 3L)
})

test_that("Quosure::args() holds its quosures under gctorture", {
  skip_gc_stress_if_disabled()
  skip_if_not_installed("rlang")
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  ok <- 0L
  for (i in seq_len(3L)) {
    if (identical(miniextendr:::gc_stress_quosure_args(), 4L)) {
      ok <- ok + 1L
    }
  }
  gctorture2(previous_gc_step)
  expect_identical(ok, 3L)
})

# endregion

# region: is_bound_symbol() (#1902)

test_that("Quoted is_bound_symbol() says whether a symbol is bound, reading nothing", {
  local_var <- 1
  expect_true(miniextendr:::quoted_is_bound(local_var))
  # Through the search path.
  expect_true(miniextendr:::quoted_is_bound(mean))
  expect_false(miniextendr:::quoted_is_bound(zz_bound_nowhere))
  # Not a symbol: a string, a call, a constant.
  expect_identical(miniextendr:::quoted_is_bound("local_var"), NA)
  expect_identical(miniextendr:::quoted_is_bound(local_var + 1), NA)
  expect_identical(miniextendr:::quoted_is_bound(1), NA)
  forced <- 0L
  delayedAssign("lazy", {
    forced <<- forced + 1L
    stop("forced")
  })
  makeActiveBinding("active", function() stop("called"), environment())
  expect_true(miniextendr:::quoted_is_bound(lazy))
  expect_true(miniextendr:::quoted_is_bound(active))
  expect_identical(forced, 0L)
  # A missing argument of an enclosing function is bound, as exists() says.
  # (Passed straight in, a missing argument is refused by the wrapper, which
  # checks missing(): R follows the promise to the caller's missing formal.)
  f <- function(arg) {
    g <- function() miniextendr:::quoted_is_bound(arg)
    g()
  }
  expect_true(f())
  expect_true((function(arg) (function() exists("arg"))())())
})

test_that("Quosure is_bound_symbol() searches the environment the symbol was written in", {
  skip_if_not_installed("rlang")
  local_var <- 1
  expect_true(miniextendr:::quosure_is_bound(local_var))
  expect_false(miniextendr:::quosure_is_bound(zz_bound_nowhere))
  expect_identical(miniextendr:::quosure_is_bound(local_var + 1), NA)
  expect_identical(miniextendr:::quosure_is_bound("local_var"), NA)
  # Through {{ }}: bound only in the frame that wrote it.
  wrapper <- function(col) miniextendr:::quosure_is_bound({{ col }})
  only_here <- function() {
    hidden_var <- 2
    wrapper(hidden_var)
  }
  expect_true(only_here())
  expect_false(wrapper(zz_bound_nowhere))
})

# endregion
