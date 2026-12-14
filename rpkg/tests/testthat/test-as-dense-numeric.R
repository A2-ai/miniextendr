dense <- miniextendr:::test_as_dense_numeric_vec
dense_unchecked <- miniextendr:::test_as_dense_numeric_unchecked
dense_entry <- miniextendr:::C_miniextendr_test_as_dense_numeric_vec

test_that("a dense read writes doubles and ignores errors from unused factor levels", {
  for (x in list(double(), c(1, Inf, -Inf), 1:5, c(TRUE, FALSE),
                 c(" 2 ", "0x10", "1e2"), ordered(c("10", "2")),
                 factor(c("3", "7", "3"), levels = c("bad", "", "7", "3")))) {
    expected <- miniextendr:::test_as_numeric_vec(x)
    expect_identical(dense(x), expected)
    expect_identical(dense_unchecked(x), expected)
    expect_identical(.Call(dense_entry, NULL, x), expected)
  }
})

test_that("dense reads always refuse raw and converted NA and NaN", {
  for (x in list(NA, NA_integer_, NA_real_, NaN, NA_character_, factor(NA),
                 factor(NA, exclude = NULL), c("1", ""), " NA ", "NaN",
                 factor(c("1", "NaN")), ordered(c("NA", "2")))) {
    for (f in list(dense, dense_unchecked)) {
      err <- tryCatch(f(x), error = identity)
      expect_s3_class(err, "rust_error")
      expect_identical(conditionMessage(err), "'x' must not contain NA")
      expect_identical(err$param, "x")
      expect_null(err$rust_type)
      expect_equal(conditionCall(err), quote(f(x)))
    }
    direct <- .Call(dense_entry, quote(dense(x)), x)
    expect_identical(direct$kind, "conversion")
    expect_identical(direct$data$param, "x")
    expect_identical(direct$error, "'x' must not contain NA")
  }
})

test_that("bad values are batched before missingness introduced by conversion", {
  for (x in list(c("x", "", "y"), factor(c("x", "", "y")))) {
    text <- 'non-numeric value(s): "x", "y" (elements 1, 3)'
    expect_error(dense(x), text, fixed = TRUE)
    expect_error(dense_unchecked(x), text, fixed = TRUE)
    expect_match(.Call(dense_entry, NULL, x)$error, text, fixed = TRUE)
  }
  for (x in list(c("bad", NA_character_), factor(c("bad", NA_character_)))) {
    # The R guard sees a raw NA first. The native entry has no R guard.
    expect_error(dense(x), "'x' must not contain NA", fixed = TRUE)
    expect_match(.Call(dense_entry, NULL, x)$error, 'non-numeric value(s): "bad"', fixed = TRUE)
  }
  explicit_na_level <- factor(c("bad", NA_character_), exclude = NULL)
  expect_error(dense(explicit_na_level), 'non-numeric value(s): "bad"', fixed = TRUE)
})

test_that("only plain native storage skips R's missingness check", {
  for (f in list(dense, dense_unchecked)) {
    # Instrument the actual generated wrapper without changing a namespace.
    probe <- new.env(parent = environment(f))
    seen <- 0L
    probe$anyNA <- function(x) {
      seen <<- seen + 1L
      base::anyNA(x)
    }
    anyNA.mx_missing <- function(x, ...) TRUE
    environment(f) <- probe
    for (x in list(1, 1L, TRUE)) expect_identical(f(x), 1)
    expect_identical(seen, 0L)
    expect_identical(f("1"), 1)
    expect_identical(f(factor("5")), 5)
    expect_identical(seen, 2L)
    expect_error(f(structure(42, class = "mx_missing")), "'x' must not contain NA", fixed = TRUE)
    expect_identical(seen, 3L)
  }
})

test_that("optional dense reads keep NULL, formal name and custom no_na text", {
  f <- miniextendr:::test_as_dense_numeric_opt
  expect_null(f())
  expect_null(f(NULL))
  expect_identical(f(dose = "2"), 2)
  for (x in list(NA_real_, " ", NA_character_)) {
    err <- tryCatch(f(dose = x), error = identity)
    expect_identical(err$param, "dose")
    expect_identical(conditionMessage(err), "missing dose")
    direct <- .Call(miniextendr:::C_miniextendr_test_as_dense_numeric_opt, NULL, x)
    expect_identical(direct$data$param, "dose")
    expect_identical(direct$error, "missing dose")
  }
})

test_that("dense reads handle element-only ALTREP inputs and callback errors", {
  x <- miniextendr:::element_only_ints(1:5000)
  expect_identical(dense(x), as.double(1:5000))
  expect_identical(.Call(dense_entry, NULL, x), as.double(1:5000))
  # The same region reader supplies the ordinary optional markers.
  expect_identical(miniextendr:::test_as_numeric_vec(x), as.double(1:5000))
  expect_identical(miniextendr:::test_as_integer_vec(x), 1:5000)
  missing <- miniextendr:::element_only_ints(c(1:4096, NA_integer_))
  expect_error(dense(missing), "'x' must not contain NA", fixed = TRUE)
  bad <- miniextendr:::element_only_ints(1L, fail_length = TRUE)
  expect_error(.Call(dense_entry, NULL, bad), class = "scalar_length_error")
})

test_that("a dense read leaves compact native sequences compact", {
  compact <- function(x) any(grepl("(compact)", capture.output(.Internal(inspect(x))), fixed = TRUE))
  for (x in list(1:5000, as.double(1:5000))) {
    expect_true(compact(x))
    expect_identical(dense(x), as.double(1:5000))
    expect_true(compact(x))
  }
})
