test_that("markers select one input and retain conversion errors", {
  expect_true(policy_mixed(2L, 3, 4.5))
  expect_error(policy_mixed(65536L, 3, 4.5), class = "rust_error")
  err <- tryCatch(policy_mixed(2L, 1e30, 4.5), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "b")
  expect_identical(err$rust_type, "i64")
  expect_match(conditionMessage(err), "'b' must be a single whole number: value out of range")

  # The Lax inputs override strict and no_coerce. Strict requires integer or
  # double storage.
  expect_identical(policy_markers(2, TRUE, 4), 7L)
  expect_error(policy_markers(2, TRUE, TRUE), "'c' must be a single whole number: got logical", fixed = TRUE)
})

test_that("per-parameter opt-outs reach the type checks and Rust readers", {
  expect_identical(policy_flags(TRUE, 2L, TRUE), 4L)
  err <- tryCatch(policy_flags(TRUE, 2, TRUE), error = identity)
  expect_identical(err$param, "other.value")
  expect_match(conditionMessage(err), "must be a single integer: got numeric")
  # The same policy in the C wrapper alone.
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
  expect_error(policy_optional(TRUE), "'x' must be NULL or a single whole number: got logical", fixed = TRUE)
  expect_error(policy_optional(2.5), "'x' must be NULL or a single whole number: precision loss", fixed = TRUE)
  expect_error(policy_optional(NaN), "NaN cannot be converted")
  expect_identical(policy_optional_vec(c(NA_real_, 4)), c(NA_integer_, 4L))
  expect_error(
    policy_optional_vec(c(TRUE, NA)),
    "'x' must be non-negative integer or whole-number numeric: got logical",
    fixed = TRUE
  )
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
  # `is.integer()` is FALSE for a factor.
  for (x in list(c("1", "2"), TRUE, as.raw(1), factor("a"))) {
    ran <- FALSE
    err <- tryCatch(policy_elements_then(x, {
      ran <- TRUE
      1L
    }), error = identity)
    expect_false(ran)
    expect_identical(err$param, "x")
    got <- if (is.factor(x)) "a factor" else typeof(x)
    expect_identical(conditionMessage(err), paste("'x' must be integer or whole-number numeric: got", got))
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
  expect_error(policy_elements_then(c(1, 2.5), 1), "'y' must be a single integer: got numeric", fixed = TRUE)
  expect_identical(policy_elements_then(c(1, 2), 3L), 6L)
})

test_that("the strict element guard of a method tests storage only", {
  # A method keeps its type guards in R. This one neither dispatches nor
  # scans, so it needs no isTRUE().
  probe <- PolicyProbe$new()
  guards <- vapply(
    as.list(body(probe$checked_elements)),
    function(e) paste(deparse(e, width.cutoff = 500L), collapse = " "),
    ""
  )
  guard <- grep('.miniextendr_arg_error("wide.values"', guards, fixed = TRUE, value = TRUE)
  expect_identical(
    guard,
    paste(
      "if (!(is.integer(wide.values) || is.double(wide.values)))",
      '.miniextendr_arg_error("wide.values", "must be integer or whole-number numeric")'
    )
  )
  expect_false(grepl("isTRUE(", guard, fixed = TRUE))
  expect_false(grepl("trunc(", guard, fixed = TRUE))
})

test_that("strict readers refuse a double object that R does not call numeric", {
  times <- list(
    as.Date("2024-01-01"),
    as.POSIXct("2024-01-01", tz = "UTC"),
    as.difftime(3, units = "secs")
  )
  for (x in times) {
    got <- paste("got an object of class", paste0('"', class(x), '"', collapse = ", "))
    # The element marker's reader refuses it after every argument is
    # evaluated, with the condition of the reader's other refusals.
    ran <- FALSE
    err <- tryCatch(policy_elements_then(x, {
      ran <- TRUE
      1L
    }), error = identity)
    expect_true(ran)
    expect_s3_class(err, "rust_error")
    expect_identical(err$kind, "conversion")
    expect_identical(err$param, "x")
    expect_identical(err$rust_type, "Vec<i64>")
    expect_identical(
      conditionMessage(err),
      paste0("'x' must be integer or whole-number numeric: ", got)
    )
    err <- tryCatch(policy_optional_elements(x), error = identity)
    expect_identical(err$kind, "conversion")
    expect_identical(err$param, "x")
    expect_match(conditionMessage(err), got, fixed = TRUE)
    # So do the readers called directly. Their `SexpError` reaches R in
    # Rust's `Debug` form, which escapes the quotes. The outer marker's type
    # check refuses it first; a direct `.Call()` reaches its reader.
    for (read in list(policy_direct_elements, policy_direct_optional, policy_direct_scalar)) {
      err <- tryCatch(read(x), error = identity)
      expect_match(conditionMessage(err), "got an object of class", fixed = TRUE)
      expect_match(conditionMessage(err), class(x)[[1]], fixed = TRUE)
    }
    expect_error(policy_batch(x), "'x' must be integer or whole-number numeric", fixed = TRUE)
    value <- .Call(C_miniextendr_policy_batch, quote(f()), x)
    expect_s3_class(value, "rust_condition_value")
    expect_identical(value$kind, "conversion")
    expect_match(value$error, got, fixed = TRUE)
  }
  probe <- PolicyProbe$new()
  expect_error(
    probe$checked_elements(as.Date("2024-01-01")),
    "'wide.values' must be integer or whole-number numeric: got an object of class \"Date\"",
    fixed = TRUE
  )

  # A class's own is.numeric() method decides, and only for double storage.
  local_mocked_s3_method("is.numeric", "mx_not_number", function(x) FALSE)
  expect_error(
    policy_elements(structure(c(1, 2), class = "mx_not_number")),
    "got an object of class \"mx_not_number\"",
    fixed = TRUE
  )
  expect_identical(policy_elements(structure(1:2, class = "mx_not_number")), 1:2)
  # An error in the method is a conversion error.
  local_mocked_s3_method("is.numeric", "mx_broken", function(x) stop("broken method"))
  err <- tryCatch(policy_elements(structure(1, class = "mx_broken")), error = identity)
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "x")
  expect_match(conditionMessage(err), "is.numeric() failed: broken method", fixed = TRUE)
})

test_that("strict readers read a classed whole-number double like a plain one", {
  # No is.numeric() method: R calls it numeric, so its values are read.
  expect_identical(policy_elements(structure(c(1, 2), class = "mx_number")), 1:2)
  expect_identical(
    policy_optional_elements(structure(c(1, NA), class = "mx_number")),
    c(1L, NA_integer_)
  )
  # The reader tests the stored values, not the class's trunc(), and reports
  # every failing position.
  local_mocked_s3_method("trunc", "mx_number", function(x, ...) stop("class trunc"))
  expect_identical(policy_elements(structure(1, class = "mx_number")), 1L)
  ran <- FALSE
  err <- tryCatch(policy_elements_then(structure(c(1.5, 2, 3.5), class = "mx_number"), {
    ran <- TRUE
    1L
  }), error = identity)
  expect_true(ran)
  expect_identical(err$kind, "conversion")
  expect_match(conditionMessage(err), "precision loss (elements 1, 3)", fixed = TRUE)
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
  expect_error(probe$add(TRUE, 3), "'x' must be numeric", fixed = TRUE)
  expect_error(probe$add(3e9, 3), "strict conversion failed")
  expect_identical(probe$markers(TRUE, 2L), 3L)
  expect_error(probe$markers(TRUE, 2), "must be integer")
  expect_equal(PolicyProbe$PolicyOperation$total(probe, 2, 3), 5)
  expect_error(PolicyProbe$PolicyOperation$total(probe, TRUE, 3), "'x' must be numeric", fixed = TRUE)
})

test_that("strict parameters refuse logical and raw storage before later arguments", {
  probe <- PolicyProbe$new()
  pair <- PolicyProbe$PolicyOperation$total
  numeric <- "must be numeric"
  whole <- "must be integer or whole-number numeric"
  # A function's check says what it got; a method's R guard does not.
  number <- "must be a single whole number: got %s"
  count <- "must be a single non-negative whole number: got %s"
  cases <- list(
    # The markers.
    list("x", number, function(v, y) policy_storage_marker(v, 1, 2, y)),
    list(
      "ids", "must be non-negative integer or whole-number numeric: got %s",
      function(v, y) policy_storage_marker(1, v, 2, y)
    ),
    list(
      "maybe", "must be NULL or a single whole number: got %s",
      function(v, y) policy_storage_marker(1, 1, v, y)
    ),
    # The parameter attribute.
    list("x", count, function(v, y) policy_storage_attr(v, 1, y)),
    list("ids", paste0(whole, ": got %s"), function(v, y) policy_storage_attr(1, v, y)),
    # The function's and the impl's `strict`.
    list("x", count, function(v, y) policy_storage_fn(v, 1, y)),
    list("ids", paste0(whole, ": got %s"), function(v, y) policy_storage_fn(1, v, y)),
    list("x", numeric, function(v, y) probe$storage(v, 1, y)),
    list("ids", whole, function(v, y) probe$storage(1, v, y)),
    # A method's and a trait method's `strict(x)`.
    list("x", numeric, function(v, y) probe$add(v, y)),
    list("x", numeric, function(v, y) pair(probe, v, y))
  )
  for (case in cases) {
    inputs <- list(TRUE, c(TRUE, FALSE), as.raw(1), as.raw(c(1, 2)), logical())
    # A plain NA is an optional scalar's None.
    if (case[[1]] != "maybe") inputs <- c(inputs, NA)
    for (v in inputs) {
      ran <- FALSE
      err <- tryCatch(case[[3]](v, {
        ran <- TRUE
        1L
      }), error = identity)
      expect_false(ran)
      expect_identical(err$param, case[[1]])
      expect_identical(err$kind, "conversion")
      by_function <- grepl("%s", case[[2]], fixed = TRUE)
      expect_identical(is.null(err$rust_type), !by_function)
      requirement <- if (by_function) sprintf(case[[2]], typeof(v)) else case[[2]]
      expect_identical(conditionMessage(err), sprintf("'%s' %s", case[[1]], requirement))
    }
  }
  expect_identical(policy_storage_marker(1L, c(1, 2), NA, 3L), "1:2:None:3")
  expect_identical(policy_storage_marker(1, integer(), 4, 3L), "1:0:Some(4):3")
  expect_identical(policy_storage_attr(2, c(NA, 1L), 3L), "2:2:3")
  expect_identical(policy_storage_fn(2L, c(-1, 1), 3L), "2:2:3")
  expect_identical(probe$storage(-2, c(1, 2), 3L), "-2:2:3")
  # A value of integer or double storage is still read in Rust, after the
  # later arguments.
  ran <- FALSE
  err <- tryCatch(policy_storage_marker(1.5, 1, 2, {
    ran <- TRUE
    1L
  }), error = identity)
  expect_true(ran)
  expect_identical(err$rust_type, "i64")
  expect_match(conditionMessage(err), "precision loss", fixed = TRUE)
})
