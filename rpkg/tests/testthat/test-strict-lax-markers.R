test_that("markers select one input and retain conversion errors", {
  expect_true(policy_mixed(2L, 3, 4.5))
  expect_error(policy_mixed(65536L, 3, 4.5), class = "rust_error")
  err <- tryCatch(policy_mixed(2L, 1e30, 4.5), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "b")
  expect_identical(err$rust_type, "i64")
  expect_match(conditionMessage(err), "'b' must be a single whole number: value out of range")

  # The Lax inputs override strict and no_coerce. Checked still runs its
  # precondition, then Strict requires integer or double storage.
  expect_identical(policy_markers(2, TRUE, 4), 7L)
  expect_error(policy_markers(2, TRUE, TRUE), "got logical")
})

test_that("per-parameter opt-outs reach the R guards and Rust readers", {
  expect_identical(policy_flags(TRUE, 2L, TRUE), 4L)
  err <- tryCatch(policy_flags(TRUE, 2, TRUE), error = identity)
  expect_identical(err$param, "other.value")
  expect_match(conditionMessage(err), "must be integer")
  # Exercise the same policy with no wrapper precondition.
  value <- .Call(C_miniextendr_policy_flags, quote(policy_flags()), TRUE, 2, TRUE)
  expect_s3_class(value, "rust_condition_value")
  expect_identical(value$kind, "conversion")
  expect_identical(value$data$param, "other.value")
  expect_identical(value$data$rust_type, "i32")
})

test_that("omission is independent of the present value's conversion", {
  expect_equal(policy_omitted(), 30)
  expect_equal(policy_omitted(y = 2), 12)
  expect_equal(policy_omitted(1, 2), 3)
  expect_error(policy_omitted(x = TRUE), "got logical")
  expect_error(policy_omitted(x = NA_integer_), "NA")
})

test_that("strict optional integers preserve the Option contract", {
  for (x in list(NULL, NA, NA_integer_, NA_real_)) {
    expect_identical(policy_optional(x), NA_integer_)
  }
  expect_identical(policy_optional(4), 4L)
  expect_error(policy_optional(TRUE), "got logical")
  expect_error(policy_optional(2.5), "precision loss")
  expect_error(policy_optional(NaN), "NaN cannot be converted")
  expect_identical(policy_optional_vec(c(NA_real_, 4)), c(NA_integer_, 4L))
  expect_error(policy_optional_vec(c(TRUE, NA)), "got logical")
})

test_that("strict returns and vector failures keep the existing diagnostics", {
  expect_identical(policy_return(5), 5L)
  expect_error(policy_return(3e9), "strict conversion failed: i64 value 3000000000")
  expect_identical(policy_batch(c(1, 2)), 1:2)
  expect_error(policy_batch(rep(1e30, 12)), "value out of range .*and 2 more")
  expect_error(policy_batch(1e10 + 1:12), "strict conversion failed for Vec<i64>.*and 2 more")
})

test_that("strict element markers and direct TryFrom agree on values and missingness", {
  for (input in list(integer(), 1:3, c(-2, 0, 3))) {
    expect_identical(policy_elements(input), policy_batch(input))
    expect_identical(policy_direct_elements(input), policy_batch(input))
  }
  for (input in list(c(0L, NA_integer_), c(NA_real_, 4))) {
    expect_identical(policy_optional_elements(input), policy_optional_vec(input))
    expect_identical(policy_direct_optional(input), policy_optional_vec(input))
  }
  expect_identical(policy_direct_scalar(-2), -2L)
  expect_identical(policy_direct_optional_scalar(NULL), NA_integer_)
  expect_identical(policy_direct_optional_scalar(NA_real_), NA_integer_)
  expect_error(policy_direct_scalar(NA_integer_), class = "rust_error")
  expect_error(policy_direct_optional_scalar(TRUE), class = "rust_error")
  expect_error(policy_direct_scalar(-2147483648), "outside R integer range")
  expect_error(policy_elements(TRUE), class = "rust_error")
  expect_error(policy_direct_elements(TRUE), class = "rust_error")
  expect_error(policy_direct_elements(factor("a")), "factor")
})

test_that("checked elements report all positions and the R argument name", {
  bad <- c(1.5, NA_real_, 4, 1e30)
  probe <- PolicyProbe$new()
  err <- tryCatch(probe$checked_elements(bad), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "wide.values")
  expect_identical(err$rust_type, "Vec<i64>")
  reason <- "precision loss .*1.*NA is not allowed .*2.*value out of range .*4"
  expect_match(conditionMessage(err), reason)
  expect_error(policy_elements(bad), reason)
  expect_error(policy_direct_elements(bad), reason)
  for (read in list(policy_optional_elements, policy_direct_optional)) {
    expect_error(read(c(-1, NA_real_, 2.5)), "value out of range .*1.*precision loss .*3")
  }
  expect_error(policy_elements(rep(1.5, 12)), "and 2 more")
  expect_error(policy_direct_elements(rep(1.5, 12)), "and 2 more")
})

test_that("checked element returns batch range and NA-sentinel collisions", {
  bad <- c(-2147483648, 3e9)
  reason <- "-2147483648 is outside.*element 1.*3000000000 is outside.*element 2"
  expect_error(policy_elements(bad), reason)
  expect_error(policy_batch(bad), reason)
  expect_error(policy_direct_elements(bad), reason)
  expect_error(policy_optional_elements(rep(3e9, 12)), "strict conversion failed.*and 2 more")
  expect_error(policy_direct_optional(rep(3e9, 12)), "and 2 more")
})

test_that("strict elements refuse storage before later arguments are evaluated", {
  for (x in list(c("1", "2"), TRUE, as.raw(1))) {
    ran <- FALSE
    err <- tryCatch(policy_elements_then(x, {
      ran <- TRUE
      1L
    }), error = identity)
    expect_false(ran)
    expect_identical(err$param, "x")
    expect_identical(conditionMessage(err), "'x' must be integer or whole-number numeric")
  }
})

test_that("strict elements of a plain vector are reported after later arguments", {
  ran <- FALSE
  err <- tryCatch(policy_elements_then(c(1, 2.5, NA, 1e30), {
    ran <- TRUE
    1L
  }), error = identity)
  expect_true(ran)
  expect_identical(err$param, "x")
  expect_identical(err$kind, "conversion")
  expect_identical(err$rust_type, "Vec<i64>")
  expect_match(
    conditionMessage(err),
    "precision loss .*2.*NA is not allowed .*3.*value out of range .*4"
  )
  # A refusal of a later argument comes first.
  expect_identical(conditionMessage(expect_error(policy_elements_then(c(1, 2.5), stop("later")))), "later")
  expect_error(policy_elements_then(c(1, 2.5), 1), "'y' must be integer", fixed = TRUE)
  expect_identical(policy_elements_then(c(1, 2), 3L), 6L)
})

test_that("strict elements keep R's rules for objects", {
  times <- list(
    as.Date("2024-01-01"),
    as.POSIXct("2024-01-01", tz = "UTC"),
    as.difftime(3, units = "secs")
  )
  for (x in times) {
    for (f in list(policy_elements, policy_optional_elements, policy_batch)) {
      expect_error(f(x), "'x' must be integer or whole-number numeric", fixed = TRUE)
    }
  }
  probe <- PolicyProbe$new()
  expect_error(
    probe$checked_elements(as.Date("2024-01-01")),
    "'wide.values' must be integer or whole-number numeric",
    fixed = TRUE
  )
  # `is.integer()` is FALSE for a factor.
  expect_error(policy_elements(factor("a")), "'x' must be integer or whole-number numeric", fixed = TRUE)

  f <- policy_elements
  g <- policy_elements_then
  methods <- new.env(parent = environment(f))
  methods$is.numeric.mx_not_number <- function(x) FALSE
  methods$trunc.mx_fraction <- function(x, ...) stop("class trunc")
  environment(f) <- methods
  environment(g) <- methods
  expect_error(f(structure(c(1, 2), class = "mx_not_number")), "whole-number numeric", fixed = TRUE)
  expect_error(f(structure(1, class = "mx_fraction")), "class trunc", fixed = TRUE)
  # Integer storage passes before any method runs.
  expect_identical(f(structure(1:2, class = "mx_not_number")), 1:2)
  expect_identical(f(structure(c(1, 2), class = "mx_number")), 1:2)
  expect_identical(
    policy_optional_elements(structure(c(1, NA), class = "mx_number")),
    c(1L, NA_integer_)
  )
  # A fractional object is refused in R, before later arguments.
  ran <- FALSE
  err <- tryCatch(g(structure(c(1, 2.5), class = "mx_number"), {
    ran <- TRUE
    1L
  }), error = identity)
  expect_false(ran)
  expect_identical(conditionMessage(err), "'x' must be integer or whole-number numeric")
  # A plain vector skips the allocating R scan.
  methods$trunc <- function(x) stop("unexpected scan")
  expect_identical(f(c(1, 2)), 1:2)
  expect_error(f(c(1.5, 2, 3.5)), "precision loss .*1.*3")
})

test_that("strict vector readers refuse factor codes without the R guards", {
  readers <- list(
    C_miniextendr_policy_batch,
    C_miniextendr_policy_optional_vec,
    C_miniextendr_policy_elements,
    C_miniextendr_policy_optional_elements
  )
  for (reader in readers) {
    value <- .Call(reader, quote(f()), factor(c("a", "b")))
    expect_s3_class(value, "rust_condition_value")
    expect_identical(value$kind, "conversion")
    expect_match(value$error, "got a factor", fixed = TRUE)
  }
})

test_that("method policies apply by Rust name, including renamed trait parameters", {
  probe <- PolicyProbe$new()
  expect_identical(probe$add(2, 3), 5L)
  expect_error(probe$add(TRUE, 3), "got logical")
  expect_error(probe$add(3e9, 3), "strict conversion failed")
  expect_identical(probe$markers(TRUE, 2L), 3L)
  expect_error(probe$markers(TRUE, 2), "must be integer")
  expect_equal(PolicyProbe$PolicyOperation$total(probe, 2, 3), 5)
  expect_error(PolicyProbe$PolicyOperation$total(probe, TRUE, 3), "'x'.*got logical")
})
