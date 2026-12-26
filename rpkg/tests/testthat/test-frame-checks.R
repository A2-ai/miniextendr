# The type and length checks the frame entry makes: right after it forces a
# formal, before it forces the next one (`miniextendr_api::frame`). A refusal
# is worded as the argument's conversion words it. Fixtures:
# src/rust/frame_wrapper_tests.rs, one function per kind of check, each with a
# second argument `later`.

check_fn <- function(name) get(paste0("frame_check_", name), envir = asNamespace("miniextendr"))

# The condition of `frame_check_<name>(x, <later>)`, and whether `later` ran.
check_outcome <- function(name, x) {
  f <- check_fn(name)
  ran <- FALSE
  cond <- tryCatch(f(x, {
    ran <- TRUE
    stop("later")
  }), error = identity)
  list(cond = cond, ran = ran)
}

expect_refused <- function(name, x, reason, expected, rust_type) {
  out <- check_outcome(name, x)
  label <- paste0(name, "(", paste(deparse(x), collapse = " "), ")")
  expect_identical(conditionMessage(out$cond), paste0("'x' must be ", expected, ": ", reason), label = label)
  expect_s3_class(out$cond, c("rust_error", "simpleError", "error", "condition"), exact = TRUE)
  expect_identical(out$cond$kind, "conversion", label = label)
  expect_identical(out$cond$param, "x", label = label)
  expect_identical(out$cond$rust_type, rust_type, label = label)
  expect_false(out$ran, label = label)
}

expect_passed <- function(name, x) {
  out <- check_outcome(name, x)
  label <- paste0(name, "(", paste(deparse(x), collapse = " "), ")")
  expect_identical(conditionMessage(out$cond), "later", label = label)
  expect_true(out$ran, label = label)
}

test_that("a wrong type or length is refused before the next argument is evaluated", {
  f <- factor("a")
  day <- as.Date("2024-01-01")
  day_class <- "got an object of class \"Date\""

  one_integer <- "a single integer"
  expect_refused("integer", "a", "got character", one_integer, "i32")
  expect_refused("integer", 1, "got numeric", one_integer, "i32")
  expect_refused("integer", NULL, "got NULL", one_integer, "i32")
  expect_refused("integer", 1:2, "got length 2", one_integer, "i32")
  expect_refused("integer", integer(), "got length 0", one_integer, "i32")
  expect_refused("integer", f, "got a factor", one_integer, "i32")
  expect_refused("integer", NA, "got logical", one_integer, "i32")
  expect_refused("integers", f, "got a factor", "integer", "&[i32]")
  expect_refused("integers", c(1, 2), "got numeric", "integer", "&[i32]")
  expect_refused("double", 1L, "got integer", "a single double", "f64")
  expect_refused("double", c(1, 2), "got length 2", "a single double", "f64")
  expect_refused("logical", 1L, "got integer", "TRUE or FALSE", "bool")
  expect_refused("string", f, "got integer", "a single string", "&str")
  expect_refused("string", c("a", "b"), "got length 2", "a single string", "&str")
  expect_refused("raw", 1L, "got integer", "a single raw value", "u8")
  expect_refused("complex", 1, "got numeric", "a single complex value", "Rcomplex")
  expect_refused("atomic", list("a"), "got list", "coercible to a single string", "AsCharacter")
  expect_refused("atomic", NULL, "got NULL", "coercible to a single string", "AsCharacter")
  expect_refused("list", 1, "got numeric", "a list", "List")
  expect_refused("list", pairlist(1), "got pairlist, convert it with as.list()", "a list", "List")
  expect_refused("function", "sum", "got character", "a function", "RFunction")

  count <- "a single non-negative number"
  expect_refused("count", "a", "got character", count, "u32")
  expect_refused("count", c(1, 2), "got length 2", count, "u32")
  expect_refused("count", f, "got a factor", count, "u32")
  expect_refused("count", day, day_class, count, "u32")
  expect_refused("wholes", list(1), "got list", "integer or whole-number numeric", "Vec<i64>")
  expect_refused("wholes", day, day_class, "integer or whole-number numeric", "Vec<i64>")
  expect_refused("flag", 1, "got numeric", "a single logical or integer", "bool")
  expect_refused("whole", day, day_class, "a single whole number", "i32")
  expect_refused("whole", c(1, 2), "got length 2", "a single whole number", "i32")
  expect_refused("strict", TRUE, "got logical", "a single whole number", "i64")
  expect_refused("strict", day, day_class, "a single whole number", "i64")
  expect_refused("strict_elements", TRUE, "got logical", "integer or whole-number numeric", "Vec<i64>")
  expect_refused("number_or_text", as.raw(1), "got raw", "a single number", "AsNumeric")
  expect_refused("number_or_text", day, day_class, "a single number", "AsNumeric")
  expect_refused("lazy", "a", "got character", "numeric", "RVector<f64>")
  expect_refused("lazy", f, "got a factor", "numeric", "RVector<f64>")

  expect_refused("optional", TRUE, "got logical", "NULL or a single integer", "Option<i32>")
  expect_refused("optional", c(NA, NA), "got logical", "NULL or a single integer", "Option<i32>")
  expect_refused("optional", 1:2, "got length 2", "NULL or a single integer", "Option<i32>")
  expect_refused("optional_vector", NA, "got logical", "NULL or integer", "Option<Vec<i32>>")
})

test_that("a value of the right type and length passes, whatever its elements", {
  expect_passed("integer", 1L)
  expect_passed("integer", NA_integer_)
  expect_passed("integers", integer())
  expect_passed("double", NaN)
  expect_passed("logical", NA)
  expect_passed("string", NA_character_)
  expect_passed("raw", as.raw(1))
  expect_passed("complex", 1i)
  expect_passed("atomic", factor("a"))
  expect_passed("atomic", 2.5)
  expect_passed("list", data.frame(a = 1))
  expect_passed("function", sum)
  expect_passed("function", `if`)
  expect_passed("function", function() 1)
  expect_passed("flag", 1L)
  expect_passed("whole", as.raw(1))
  expect_passed("strict", 1)
  expect_passed("number_or_text", "1")
  expect_passed("number_or_text", factor("1"))
  for (x in list(1:2, c(1, NA), TRUE, as.raw(1), as.Date("2024-01-01"))) {
    expect_passed("lazy", x)
  }
  expect_passed("optional", NULL)
  expect_passed("optional", NA)
  expect_passed("optional", 1L)
  expect_passed("optional_vector", NULL)
  # An integer sequence R hasn't expanded.
  expect_passed("integers", 1:100000)
})

test_that("sign, whole number and class rules of the reader come after every argument", {
  # The value is the conversion's to judge, and it runs once every argument is
  # evaluated: `later` reports first.
  expect_passed("count", -1)
  expect_passed("count", 1.5)
  expect_passed("wholes", c(1, 2.5))
  expect_passed("whole", 2.5)
  expect_passed("strict", 2.5)
  expect_passed("strict_elements", as.Date("2024-01-01"))
  expect_error(check_fn("count")(-1, NULL), "'x' must be a single non-negative number: ", fixed = TRUE)
  expect_error(check_fn("wholes")(c(1, 2.5), NULL), "(element 2)", fixed = TRUE)
})

test_that("a missing value is `None` for an optional unsigned argument", {
  # `NA >= 0` is no reason to refuse it: the sign is the conversion's to check.
  for (type in c("u16", "u32", "u64", "usize")) {
    is_some <- getFromNamespace(paste0("conv_opt_", type, "_is_some"), "miniextendr")
    for (x in list(NULL, NA, NA_integer_, NA_real_)) {
      expect_identical(is_some(x), 0L, label = paste0(type, "(", format(x), ")"))
    }
    expect_identical(is_some(0L), 1L)
    expect_error(is_some(-1L), "'x' must be NULL or a single non-negative number: ", fixed = TRUE)
  }
  counts <- check_fn("optional_counts")
  expect_equal(counts(c(1L, NA)), c(1, NA))
  expect_equal(counts(c(NA_real_, 2)), c(NA, 2))
  expect_error(counts(c(NA, -1)), "(element 2)", fixed = TRUE)
})

test_that("a refusal is the condition the C wrapper's conversion returns", {
  ns <- asNamespace("miniextendr")
  inputs <- list(
    "a", 1, 1L, TRUE, NULL, as.raw(1), 1i, 1:2, c(1, 2), c("a", "b"), character(), list(1),
    pairlist(1), sum, globalenv(), factor("a"), quote(a + b)
  )
  names <- c(
    "integer", "integers", "double", "logical", "string", "raw", "complex", "atomic", "list",
    "function", "count", "wholes", "flag", "whole", "strict", "strict_elements",
    "number_or_text", "lazy", "optional", "optional_vector"
  )
  for (name in names) {
    routine <- get(paste0("C_miniextendr_frame_check_", name), envir = ns)
    for (x in inputs) {
      out <- check_outcome(name, x)
      if (out$ran) next
      converted <- .Call(routine, NULL, x, NULL)
      label <- paste0(name, "(", paste(deparse(x), collapse = " "), ")")
      expect_s3_class(converted, "rust_condition_value")
      expect_identical(conditionMessage(out$cond), converted[[1L]], label = label)
    }
  }
})

test_that("a refusal reports the wrapper's call and the package's helper raises it", {
  f <- check_fn("integer")
  err <- tryCatch(f("a", stop("later")), error = identity)
  expect_identical(conditionCall(err), quote(f("a", stop("later"))))
  expect_identical(tryCatch(f("a", 1), rust_error = function(e) "caught"), "caught")
  # The function still works after a refusal, and so does the one that calls it.
  expect_identical(f(1L, "value"), "value")
  ten <- check_fn("ten")
  expect_identical(ten(1, 2, 3, 4, 5, 6, 7, 8, 9, 10), 55)
  err <- tryCatch(ten(1, 2, 3, 4, 5L, stop("later"), 7, 8, 9, 10), error = identity)
  expect_identical(err$param, "e")
})

test_that("an object is answered by its class's methods, found from the wrapper", {
  rlang::local_bindings(
    is.numeric.mx_yes = function(x) TRUE,
    is.numeric.mx_no = function(x) FALSE,
    is.numeric.mx_na = function(x) NA,
    is.numeric.mx_stop = function(x) stop("from the method"),
    is.numeric.mx_warn = function(x) {
      warning("from the method")
      TRUE
    },
    length.mx_two = function(x) 2L,
    length.mx_na = function(x) NA_integer_,
    length.mx_text = function(x) "one",
    is.na.mx_never = function(x) FALSE,
    .env = globalenv()
  )
  count <- "a single non-negative number"
  expect_passed("count", structure(1, class = "mx_yes"))
  expect_refused("count", structure(1, class = "mx_no"), "got an object of class \"mx_no\"", count, "u32")
  expect_refused("count", structure(1L, class = c("mx_na", "mx_other")), "got an object of class \"mx_na\", \"mx_other\"", count, "u32")
  expect_refused("integer", structure(1L, class = "mx_two"), "got length 2", "a single integer", "i32")
  expect_refused("integer", structure(1L, class = "mx_na"), "got length NA", "a single integer", "i32")
  expect_refused("integer", structure(1L, class = "mx_text"), "got length NA", "a single integer", "i32")
  # A plain NA is asked for by `is.na()`: this class says it is none.
  expect_refused("optional", structure(NA, class = "mx_never"), "got logical", "NULL or a single integer", "Option<i32>")
  expect_passed("optional", structure(NA, class = "mx_other"))

  # A method's own condition is the caller's to handle.
  f <- check_fn("count")
  err <- tryCatch(f(structure(1, class = "mx_stop"), stop("later")), error = identity)
  expect_identical(conditionMessage(err), "from the method")
  expect_identical(conditionCall(err), quote(is.numeric.mx_stop(x)))
  expect_warning(out <- f(structure(1, class = "mx_warn"), "value"), "from the method")
  expect_identical(out, "value")
  expect_identical(
    withRestarts(
      withCallingHandlers(
        f(structure(1, class = "mx_warn"), "value"),
        warning = function(w) invokeRestart("frame_leave")
      ),
      frame_leave = function() "left"
    ),
    "left"
  )
  expect_identical(f(1, "value"), "value")
})

test_that("a method that rebinds an earlier formal leaves its forced value alive", {
  # The class of `y` rebinds `x` in the wrapper's frame and collects, twice:
  # once from `is.numeric()`, once from `length()`.
  rebind <- function() {
    frame <- parent.frame(2L)
    if (exists("x", envir = frame, inherits = FALSE)) assign("x", "gone", envir = frame)
    gc()
  }
  rlang::local_bindings(
    is.numeric.mx_frame_number = function(x) {
      rebind()
      TRUE
    },
    length.mx_frame_number = function(x) {
      rebind()
      1L
    },
    .env = globalenv()
  )
  f <- getFromNamespace("gc_stress_frame_check_methods", "miniextendr")
  number <- function(x) structure(x + 0, class = "mx_frame_number")
  expect_identical(f(c(1, 2, 3) + 0, number(2)), 12)
})

test_that("the forced values survive a collection at every allocation of a method", {
  rlang::local_bindings(
    is.numeric.mx_frame_number = function(x) {
      vapply(1:3, function(i) i + 0, numeric(1))
      TRUE
    },
    length.mx_frame_number = function(x) length(unclass(x)),
    .env = globalenv()
  )
  f <- getFromNamespace("gc_stress_frame_check_methods", "miniextendr")
  expect_identical(f(), 12)
  skip_gc_stress_if_disabled()
  for (i in seq_len(5L)) {
    expect_identical(with_gc_torture(f()), 12)
    # A refusal builds its condition while the values are still protected.
    err <- with_gc_torture(tryCatch(f(y = list(1)), error = identity))
    expect_identical(err$param, "y")
    err <- with_gc_torture(tryCatch(check_fn("count")(as.Date("2024-01-01"), 1), error = identity))
    expect_identical(err$param, "x")
  }
})

test_that("a type check in front of an R-only check stays in R", {
  # The frame entry runs after the whole R body, so its check of `x` would come
  # after the NA check of `later`.
  f <- check_fn("stays_in_r")
  body_text <- paste(deparse(body(f)), collapse = "\n")
  expect_match(body_text, ".miniextendr_arg_error(\"x\", \"must be integer\")", fixed = TRUE)
  err <- tryCatch(f("a", NA), error = identity)
  expect_identical(conditionMessage(err), "'x' must be integer")
  # The last guards are the ones of `later`'s type, which the entry makes.
  expect_no_match(body_text, "must be double", fixed = TRUE)
  err <- tryCatch(f(1L, "a"), error = identity)
  expect_identical(conditionMessage(err), "'later' must be a single double: got character")
})

test_that("a wrapper whose checks all moved is its `.Call()` alone", {
  expect_identical(
    body(check_fn("integer")),
    quote({
      .Call(C_miniextendr__mx_frame_frame_check_integer, environment())
    })
  )
})
