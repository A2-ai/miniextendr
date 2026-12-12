# Tests for the condition macro system and AsRError

test_that("a plain wrapper returns lookalikes and signals only a marked condition", {
  for (value in list(NULL, structure(1L, class = "ordinary"),
                     structure(list(), class = "rust_condition_value"),
                     structure(list(), `__rust_condition__` = TRUE))) {
    expect_identical(withVisible(conv_sexp_arg(value)), list(value = value, visible = TRUE))
  }

  value <- structure(list(error = "test warning", kind = "warning"),
                     class = "rust_condition_value", `__rust_condition__` = TRUE)
  seen <- NULL
  result <- withCallingHandlers(withVisible(conv_sexp_arg(value)), warning = function(w) {
    seen <<- w
    invokeRestart("muffleWarning")
  })
  expect_s3_class(seen, "rust_warning")
  expect_identical(conditionCall(seen), quote(conv_sexp_arg(value)))
  expect_identical(result, list(value = NULL, visible = FALSE))
})

# region: AsRError structured error adapter (legacy path)

test_that("AsRError propagates parse error", {
  expect_error(miniextendr:::test_condition_parse_int("not_a_number"), "invalid digit")
})

test_that("AsRError passes through on success", {
  expect_equal(miniextendr:::test_condition_ok(), 42L)
})

test_that("AsRError includes cause chain in error message", {
  err <- tryCatch(miniextendr:::test_condition_chained("abc"), error = function(e) e)
  expect_true(grepl("config error", err$message))
  expect_true(grepl("caused by", err$message))
  expect_true(grepl("invalid digit", err$message))
})

test_that("AsRError chained succeeds on valid input", {
  expect_equal(miniextendr:::test_condition_chained("8"), 8L)
})

# endregion

# region: error!() macro

test_that("error!() raises rust_error class", {
  e <- tryCatch(demo_error("boom"), error = function(e) e)
  expect_true(inherits(e, "rust_error"))
  expect_true(inherits(e, "simpleError"))
  expect_true(inherits(e, "error"))
  expect_true(inherits(e, "condition"))
})

test_that("error!() message is preserved", {
  e <- tryCatch(demo_error("hello world"), error = function(e) e)
  expect_equal(conditionMessage(e), "hello world")
})

test_that("error!() class vector is c(rust_error, simpleError, error, condition)", {
  e <- tryCatch(demo_error("x"), error = function(e) e)
  expect_equal(class(e), c("rust_error", "simpleError", "error", "condition"))
})

test_that("error!() with custom class prepends to layered vector", {
  e <- tryCatch(demo_error_custom_class("my_error", "typed"), error = function(e) e)
  expect_equal(class(e)[1], "my_error")
  expect_true(inherits(e, "rust_error"))
  expect_true(inherits(e, "error"))
})

test_that("tryCatch(rust_error = h) catches error!()", {
  result <- tryCatch(
    demo_error("test"),
    rust_error = function(e) "caught_rust",
    error = function(e) "caught_generic"
  )
  expect_equal(result, "caught_rust")
})

test_that("tryCatch(custom_class = h) catches error!(class = 'custom_class', ...)", {
  result <- tryCatch(
    demo_error_custom_class("my_error", "msg"),
    my_error = function(e) "caught_custom",
    error = function(e) "caught_generic"
  )
  expect_equal(result, "caught_custom")
})

# endregion

# region: warning!() macro

test_that("warning!() raises rust_warning class", {
  w <- tryCatch(demo_warning("watch out"), warning = function(w) w)
  expect_true(inherits(w, "rust_warning"))
  expect_true(inherits(w, "simpleWarning"))
  expect_true(inherits(w, "warning"))
  expect_true(inherits(w, "condition"))
})

test_that("warning!() class vector is c(rust_warning, simpleWarning, warning, condition)", {
  w <- tryCatch(demo_warning("x"), warning = function(w) w)
  expect_equal(class(w), c("rust_warning", "simpleWarning", "warning", "condition"))
})

test_that("tryCatch(rust_warning = h) catches warning!()", {
  result <- tryCatch(
    demo_warning("oops"),
    rust_warning = function(w) "caught_rust_warning",
    warning = function(w) "caught_generic"
  )
  expect_equal(result, "caught_rust_warning")
})

test_that("withCallingHandlers continues execution after warning!()", {
  saw_warning <- FALSE
  result <- withCallingHandlers(
    {
      demo_warning("warn")
      42L
    },
    warning = function(w) {
      saw_warning <<- TRUE
      invokeRestart("muffleWarning")
    }
  )
  expect_true(saw_warning)
  expect_equal(result, 42L)
})

test_that("warning!() with custom class prepends to layered vector", {
  w <- tryCatch(
    demo_warning_custom_class("my_warning", "typed"),
    warning = function(w) w
  )
  expect_equal(class(w)[1], "my_warning")
  expect_true(inherits(w, "rust_warning"))
})

# endregion

# region: message!() macro

test_that("message!() raises rust_message class", {
  m <- tryCatch(demo_message("info"), message = function(m) m)
  expect_true(inherits(m, "rust_message"))
  expect_true(inherits(m, "simpleMessage"))
  expect_true(inherits(m, "message"))
  expect_true(inherits(m, "condition"))
})

test_that("message!() class vector is c(rust_message, simpleMessage, message, condition)", {
  m <- tryCatch(demo_message("x"), message = function(m) m)
  expect_equal(class(m), c("rust_message", "simpleMessage", "message", "condition"))
})

test_that("suppressMessages() muffles message!()", {
  # If message!() works correctly, suppressMessages should swallow it silently.
  expect_no_condition(suppressMessages(demo_message("silenced")))
})

# endregion

# region: condition!() macro

test_that("condition!() raises rust_condition class", {
  # withCallingHandlers does not unwind; use tryCatch to capture the signalled condition.
  c_val <- tryCatch(
    demo_condition("signal"),
    rust_condition = function(c) c
  )
  expect_true(inherits(c_val, "rust_condition"))
  expect_true(inherits(c_val, "simpleCondition"))
  expect_true(inherits(c_val, "condition"))
})

test_that("condition!() class vector is c(rust_condition, simpleCondition, condition)", {
  c_val <- tryCatch(
    demo_condition("x"),
    rust_condition = function(c) c
  )
  expect_equal(class(c_val), c("rust_condition", "simpleCondition", "condition"))
})

test_that("tryCatch(condition = h) catches condition!()", {
  result <- tryCatch(
    demo_condition("a signal"),
    condition = function(c) conditionMessage(c)
  )
  expect_equal(result, "a signal")
})

test_that("condition!() without handler is a no-op (returns NULL)", {
  # signalCondition with no handler → returns NULL invisibly
  result <- demo_condition("silent")
  expect_null(result)
})

test_that("condition!() with custom class catches via that class", {
  result <- tryCatch(
    demo_condition_custom_class("my_progress", "step 1"),
    my_progress = function(c) conditionMessage(c)
  )
  expect_equal(result, "step 1")
})

# endregion

# region: data = ... structured payloads (#346)

test_that("error!(data = (..)) exposes the field as e$<name>", {
  e <- tryCatch(demo_error_data_scalar(150L), range_error = function(e) e)
  expect_equal(e$value, 150L)
  expect_equal(class(e)[1], "range_error")
  expect_true(inherits(e, "rust_error"))
  expect_equal(conditionMessage(e), "value 150 out of range")
})

test_that("error!(data = [..]) carries multiple heterogeneous fields", {
  e <- tryCatch(
    demo_error_data_multi(2.5, 7L, "lhs"),
    validation_error = function(e) e
  )
  expect_identical(e$value, 2.5)
  expect_identical(e$code, 7L)
  expect_identical(e$label, "lhs")
  expect_identical(e$fatal, TRUE)
})

test_that("error! data fields support vectors", {
  e <- tryCatch(
    demo_error_data_vector(c(101L, 205L)),
    batch_error = function(e) e
  )
  expect_identical(e$offending, c(101L, 205L))
})

test_that("data fields do not clobber message/call/kind", {
  e <- tryCatch(demo_error_data_scalar(150L), error = function(e) e)
  expect_equal(conditionMessage(e), "value 150 out of range")
  expect_equal(e$kind, "error")
  expect_false(is.null(conditionCall(e)))
})

test_that("handlers can route on data values for programmatic recovery", {
  recover <- function(value) {
    tryCatch(
      demo_error_data_scalar(value),
      range_error = function(e) min(max(e$value, 0L), 100L)
    )
  }
  expect_equal(recover(150L), 100L)
  expect_equal(recover(-3L), 0L)
})

test_that("warning!(data = ..) exposes fields on the warning condition", {
  w <- tryCatch(demo_warning_data(3L), truncation_warning = function(w) w)
  expect_identical(w$dropped, 3L)
  expect_true(inherits(w, "rust_warning"))
})

test_that("message!(data = ..) exposes fields on the message condition", {
  m <- tryCatch(demo_message_data(2L), message = function(m) m)
  expect_identical(m$step, 2L)
  expect_true(inherits(m, "rust_message"))
})

test_that("condition!(data = ..) exposes fields on the signalled condition", {
  c_val <- tryCatch(demo_condition_data(10L), progress = function(c) c)
  expect_identical(c_val$processed, 10L)
  expect_true(inherits(c_val, "rust_condition"))
})

test_that("conditions without data still have NULL extra fields", {
  e <- tryCatch(demo_error("plain"), error = function(e) e)
  expect_null(e$value)
  expect_null(e$data)
})

# endregion

# region: data = ... richer value types + keyed builder (#995)

test_that("Option fields round-trip: present is the value, missing is NA", {
  e_present <- tryCatch(
    demo_error_data_option(7L, TRUE),
    option_error = function(e) e
  )
  expect_identical(e_present$present, 7L)
  # has_value = TRUE so `missing` carries the value, not NA
  expect_identical(e_present$missing, 7L)

  e_missing <- tryCatch(
    demo_error_data_option(7L, FALSE),
    option_error = function(e) e
  )
  expect_identical(e_missing$present, 7L)
  # The field is *present* on the condition but its value is NA_integer_.
  expect_true("missing" %in% names(e_missing))
  expect_identical(e_missing$missing, NA_integer_)
})

test_that("Vec<Option<i32>> field carries embedded NA elements", {
  e <- tryCatch(demo_error_data_na_vector(), na_vector_error = function(e) e)
  expect_identical(e$codes, c(1L, NA_integer_, 3L))
})

test_that("i64 field within i32 range materialises as integer", {
  e <- tryCatch(demo_error_data_long(42), long_error = function(e) e)
  expect_identical(e$big, 42L)
})

test_that("i64 field beyond i32 range materialises as double", {
  e <- tryCatch(demo_error_data_long(5e9), long_error = function(e) e)
  expect_identical(e$big, 5e9)
  expect_type(e$big, "double")
})

test_that("nested named-list field is an R list readable as e$details$min", {
  e <- tryCatch(demo_error_data_nested(0L, 100L), nested_error = function(e) e)
  expect_true(is.list(e$details))
  expect_identical(e$details$min, 0L)
  expect_identical(e$details$max, 100L)
})

test_that("Debug-stringify fallback rides along as a character scalar", {
  e <- tryCatch(demo_error_data_debug(0L, 100L), debug_error = function(e) e)
  expect_identical(e$range, "0..=100")
})

test_that("keyed builder sugar produces the same fields as a pair list", {
  e <- tryCatch(demo_error_data_keyed(42L, 7L), keyed_error = function(e) e)
  expect_identical(e$value, 42L)
  expect_identical(e$code, 7L)
  expect_equal(class(e)[1], "keyed_error")
})

test_that("tuple field is an unnamed list (#2015)", {
  e <- tryCatch(demo_error_data_tuple(3L, "x"), tuple_error = function(e) e)
  expect_identical(e$pair, list(3L, "x"))
})

test_that("gc_stress_condition_data drives the richer payload path without error", {
  expect_null(miniextendr:::gc_stress_condition_data())
})

# endregion

# region: NA-scalar regression pin (issue #1103)
#
# #1103 described a v1 limitation of the old `ConditionDataValue` type (no
# `Option`-bearing variants): an NA field in `data = (...)` would be silently
# dropped rather than round-tripped as `NA`. That type was folded into
# `RValue` (#995 / #1044, #1050 / #1051) before #1103 was ever acted on;
# `RValue`'s scalar variants are `Option`-aware, so this was already fixed by
# the time the issue was filed. This test pins the issue's own example shape
# directly: `e$count` must be present and `NA`, not absent.

test_that("issue #1103: NA scalar field is present as NA, not dropped", {
  e <- tryCatch(demo_error_data_na_scalar(), na_scalar_error = function(e) e)
  expect_true(inherits(e, "na_scalar_error"))
  expect_true("count" %in% names(e))
  expect_identical(e$count, NA_integer_)
})

# endregion

# region: Cause chains (RCondition::with_parent)

test_that("with_parent puts the cause in e$parent, unsignalled and with its own classes", {
  expect_identical(miniextendr:::test_condition_with_parent("12"), 12L)
  e <- tryCatch(miniextendr:::test_condition_with_parent("x"), pkg_error_load = function(e) e)
  expect_identical(conditionMessage(e), "could not load the setting")
  expect_false(inherits(e, "pkg_error_parse"))
  expect_identical(
    class(e$parent),
    c("pkg_error_parse", "rust_error", "simpleError", "error", "condition")
  )
  expect_identical(conditionMessage(e$parent), "not a number: x")
  expect_identical(e$parent$line, "x")
  expect_identical(conditionCall(e$parent), conditionCall(e))
  # A handler for the cause's class doesn't catch the raised condition.
  expect_error(
    tryCatch(miniextendr:::test_condition_with_parent("x"), pkg_error_parse = function(e) "caught"),
    class = "pkg_error_load"
  )
})

test_that("a cause can be any kind, report no call, and have its own parent", {
  e <- tryCatch(miniextendr:::test_condition_with_parent_chain(), pkg_top = function(e) e)
  expect_identical(conditionMessage(e), "top")
  # The second with_parent replaced the first and the `parent` data field.
  middle <- e$parent
  expect_s3_class(middle, c("pkg_middle", "warning"))
  expect_identical(conditionMessage(middle), "middle")
  expect_null(conditionCall(middle))
  expect_identical(middle$step, 2L)
  expect_null(middle[[".mx_parent"]])
  root <- middle$parent
  expect_s3_class(root, c("pkg_root", "message"))
  # A message condition ends in a newline, as base R's message() writes it.
  expect_identical(conditionMessage(root), "root\n")
  expect_null(root$parent)
})

test_that("a cause R raised is e$parent as it is", {
  e <- tryCatch(miniextendr:::test_condition_with_r_parent(), pkg_error_read = function(e) e)
  expect_identical(conditionMessage(e), "could not read the table")
  expect_false(inherits(e, "pkg_r_cause"))
  expect_identical(
    e$parent,
    tryCatch(
      stop(errorCondition("bad row", class = "pkg_r_cause", row = 3L, call = quote(read_row(3L)))),
      error = identity
    )
  )
  expect_identical(conditionCall(e$parent), quote(read_row(3L)))
})

test_that("a supplied condition is retained without evaluating or signalling it", {
  called <- FALSE
  rlang::local_bindings(
    conditionMessage.mx_supplied = function(c) {
      called <<- TRUE
      stop("must not dispatch")
    },
    .env = globalenv()
  )
  token <- new.env(parent = emptyenv())
  cause <- errorCondition("original", class = "mx_supplied", token = token,
                          call = quote(doTryCatch(x)))
  observed <- character()
  capture <- function(x) {
    tryCatch(
      withCallingHandlers(
        miniextendr:::test_condition_supplied_parent(x),
        error = function(e) observed <<- c(observed, class(e)[[1L]])
      ),
      pkg_error_read = identity
    )
  }
  e <- capture(cause)
  expect_identical(e$parent, cause)
  expect_identical(e$parent$token, token)
  expect_identical(conditionCall(e$parent), quote(doTryCatch(x)))
  language <- structure(quote(stop("must not evaluate")), class = class(cause))
  expect_identical(capture(language)$parent, language)
  expect_identical(observed, rep("pkg_error_read", 2L))
  expect_false(called)
  expect_error(miniextendr:::test_condition_supplied_parent(list()), "an R condition")
})

test_that("a supplied parent releases its cycle after the outer condition drops", {
  released <- FALSE
  finalize <- function(x) released <<- TRUE
  make_error <- function() {
    token <- new.env(parent = emptyenv())
    reg.finalizer(token, finalize)
    cause <- errorCondition("cause", token = token)
    token$cause <- cause
    tryCatch(miniextendr:::test_condition_supplied_parent(cause), error = identity)
  }
  outer <- make_error()
  gc()
  expect_false(released)
  expect_identical(outer$parent$token$cause, outer$parent)
  outer <- NULL
  gc()
  expect_true(released)
})

test_that("from_data of an R error has R's message and R's condition as its parent", {
  e <- tryCatch(miniextendr:::test_condition_from_data_r_parent(), error = identity)
  expect_s3_class(e, "rust_error")
  expect_false(inherits(e, "pkg_r_cause"))
  expect_identical(conditionMessage(e), "bad row")
  expect_identical(class(e$parent), c("pkg_r_cause", "error", "condition"))
  expect_identical(e$parent$row, 3L)
})

test_that("an argument conversion that evaluates R keeps R's error as the cause", {
  expect_identical(miniextendr:::test_condition_checked_row(2L), 2L)
  e <- tryCatch(miniextendr:::test_condition_checked_row(3L), error = identity)
  expect_identical(e$param, "row")
  expect_match(conditionMessage(e), "row out of range", fixed = TRUE)
  expect_false(inherits(e, "pkg_row_error"))
  expect_identical(
    e$parent,
    tryCatch(
      stop(errorCondition("row out of range", class = "pkg_row_error", row = 3L)),
      error = identity
    )
  )
})

test_that("a cause given its own call reports it", {
  e <- tryCatch(miniextendr:::test_condition_parent_given_call(), error = identity)
  expect_identical(conditionMessage(e$parent), "no such file")
  expect_identical(conditionCall(e$parent), quote(read_setting(path)))
  expect_false(identical(conditionCall(e), conditionCall(e$parent)))
})

test_that("a cause chain stays intact under gctorture", {
  skip_gc_stress_if_disabled()
  with_gc_torture({
    ok <- 0L
    for (i in seq_len(5L)) {
      e <- tryCatch(miniextendr:::test_condition_with_r_parent(), error = identity)
      cond <- miniextendr:::gc_stress_condition_parent()
      miniextendr:::gc_stress_supplied_parent()
      if (identical(class(e$parent), c("pkg_r_cause", "error", "condition")) &&
          identical(e$parent$row, 3L) &&
          identical(class(cond), c("mx_gc_cause", "error", "condition")) &&
          identical(cond$row, 3L)) {
        ok <- ok + 1L
      }
    }
  })
  expect_equal(ok, 5L)
})

# endregion
