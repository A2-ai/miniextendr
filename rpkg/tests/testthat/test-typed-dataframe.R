# =============================================================================
# dataframe(columns) macro tests (#698)
# =============================================================================

theoph_full <- function(n = 6L) {
  data.frame(
    subject = seq_len(n),
    weight = 60 + as.numeric(seq_len(n)),
    dose = rep(320.0, n),
    time = (seq_len(n) - 1L) * 0.5,
    conc = 1.0 + (seq_len(n) - 1L) * 0.1
  )
}

theoph_with_flag <- function(n = 6L) {
  df <- theoph_full(n)
  df$flag <- as.integer(seq_len(n) %% 2L)
  df
}

test_that("typed_df_theoph_nrow returns row count for a valid data.frame", {
  df <- theoph_full(8L)
  expect_identical(typed_df_theoph_nrow(df), 8L)

  df0 <- theoph_full(0L)
  expect_identical(typed_df_theoph_nrow(df0), 0L)
})

test_that("typed projections count matrix and array rows, not their cells", {
  df <- theoph_full(2L)
  df$subject <- matrix(1:6, 2L, 3L)
  df$flag <- I(array(1:8, c(2L, 2L, 2L)))
  expect_identical(typed_df_theoph_nrow(df), 2L)
  out <- miniextendr:::typed_df_project(df)
  expect_identical(out$subject, df$subject)
  expect_identical(out$flag, df$flag)
  expect_identical(nrow(out), 2L)
  expect_identical(typed_df_strict_sum_x(structure(
    list(x = matrix(1:4, 2L, 2L)), class = "data.frame", row.names = 1:2
  )), 10L)

  bad <- unclass(theoph_full(4L))
  bad$subject <- matrix(1:4, 2L, 2L)
  bad$flag <- matrix(1:4, 1L, 4L)
  class(bad) <- "data.frame"
  msg <- conditionMessage(expect_error(typed_df_theoph_nrow(bad)))
  expect_match(msg, "column `subject`: expected 4 rows, got 2", fixed = TRUE)
  expect_match(msg, "column `flag`: expected 4 rows, got 1", fixed = TRUE)
})

test_that("typed_df_theoph_sum_conc folds the numeric column", {
  df <- theoph_full(5L)
  expect_equal(
    typed_df_theoph_sum_conc(df),
    sum(df$conc),
    tolerance = 1e-12
  )
})

test_that("typed_df_theoph_has_flag respects optional column presence", {
  expect_false(typed_df_theoph_has_flag(theoph_full(3L)))
  expect_true(typed_df_theoph_has_flag(theoph_with_flag(3L)))
})

test_that("typed_df_theoph_flag_sum returns -1 when absent, sum when present", {
  expect_equal(typed_df_theoph_flag_sum(theoph_full(4L)), -1L)
  df <- theoph_with_flag(6L)
  expect_equal(typed_df_theoph_flag_sum(df), as.integer(sum(df$flag)))
})

test_that("dataframe(columns) rejects non-data.frame inputs", {
  expect_error(
    typed_df_theoph_nrow(list(subject = 1L, weight = 60)),
    "'df' must be a data frame: got list"
  )
  expect_error(
    typed_df_theoph_nrow(1:10),
    "'df' must be a data frame: got integer"
  )
})

test_that("dataframe(columns) batches multiple missing-column errors", {
  # Missing `dose`, `time`, and `conc` — batched into one error.
  df_bad <- data.frame(
    subject = 1:3,
    weight = c(60, 65, 70)
  )
  err <- expect_error(typed_df_theoph_nrow(df_bad))
  msg <- conditionMessage(err)
  expect_match(msg, "missing required column `dose`")
  expect_match(msg, "missing required column `time`")
  expect_match(msg, "missing required column `conc`")
})

test_that("dataframe(columns) reports wrong column types", {
  df <- theoph_full(3L)
  # subject should be integer but make it character
  df$subject <- as.character(df$subject)
  err <- expect_error(typed_df_theoph_nrow(df))
  expect_match(conditionMessage(err), "column `subject`")
})

test_that("dataframe(columns) reports wrong type for optional column", {
  df <- theoph_full(3L)
  df$flag <- c("a", "b", "c") # should be i32 / INTSXP
  err <- expect_error(typed_df_theoph_has_flag(df))
  expect_match(conditionMessage(err), "column `flag`")
})

test_that("dataframe(columns) tolerates extra columns by default", {
  df <- theoph_full(4L)
  df$extra_col <- letters[1:4]
  expect_equal(typed_df_theoph_nrow(df), 4L)
})

test_that("dataframe(columns, exact) rejects extra columns", {
  df_ok <- data.frame(x = 1:5)
  expect_equal(typed_df_strict_sum_x(df_ok), as.integer(sum(df_ok$x)))

  df_extra <- data.frame(x = 1:5, y = 6:10)
  err <- expect_error(typed_df_strict_sum_x(df_extra))
  expect_match(conditionMessage(err), "extra columns")
  expect_match(conditionMessage(err), "y")
})

test_that("exact projections keep column errors alongside bad names and extras", {
  bad <- rawToChar(as.raw(255))
  Encoding(bad) <- "bytes"
  df <- structure(list("wrong", 1L, 1L, 1L), class = "data.frame", row.names = 1L,
                  names = c("x", bad, "extra", bad))
  msg <- conditionMessage(expect_error(typed_df_strict_sum_x(df)))
  expect_match(msg, "column `x`", fixed = TRUE)
  expect_match(msg, "marked as bytes, not text (elements 2, 4)", fixed = TRUE)
  expect_match(msg, 'unexpected extra columns: ["extra"]', fixed = TRUE)

  names(df)[1] <- "other"
  msg <- conditionMessage(expect_error(typed_df_strict_sum_x(df)))
  expect_match(msg, "missing required column `x`", fixed = TRUE)
  expect_match(msg, 'unexpected extra columns: ["other", "extra"]', fixed = TRUE)

  names(df) <- c("x", "x", NA_character_, "")
  msg <- conditionMessage(expect_error(typed_df_strict_sum_x(df)))
  expect_match(msg, 'duplicate name in list: "x"', fixed = TRUE)
  expect_match(msg, "column `x`", fixed = TRUE)
  expect_match(msg, 'unexpected extra columns: ["", ""]', fixed = TRUE)
})

test_that("open projections ignore unrelated labels but report all duplicate fields", {
  df <- theoph_full(3L)
  df$extra <- df$other <- 1:3
  bad <- rawToChar(as.raw(255))
  Encoding(bad) <- "bytes"
  names(df)[6:7] <- c(bad, bad)
  expect_identical(typed_df_theoph_nrow(df), 3L)
  names(df)[6:7] <- c("subject", "weight")
  names(df)[3] <- "other"
  msg <- conditionMessage(expect_error(typed_df_theoph_nrow(df)))
  expect_match(msg, 'duplicate name in list: "subject"', fixed = TRUE)
  expect_match(msg, 'duplicate name in list: "weight"', fixed = TRUE)
  expect_match(msg, "missing required column `dose`", fixed = TRUE)
})

test_that("tibbles work (inherit from data.frame)", {
  skip_if_not_installed("tibble")
  tb <- tibble::tibble(
    subject = 1:4,
    weight = c(60, 70, 80, 90),
    dose = rep(160.0, 4L),
    time = c(0, 0.5, 1, 1.5),
    conc = c(1.0, 2.0, 3.0, 4.0)
  )
  expect_equal(typed_df_theoph_nrow(tb), 4L)
  expect_equal(typed_df_theoph_sum_conc(tb), 10.0, tolerance = 1e-12)
})

test_that("gc_stress_typed_dataframe runs without error", {
  # Smoke test — the gctorture nightly sweep exercises this under
  # gctorture(TRUE).
  expect_null(miniextendr:::gc_stress_typed_dataframe())
})

test_that("typed projections keep column order, optional values and independent edits", {
  for (df in list(theoph_full(0L), theoph_full(), theoph_with_flag())) {
    input <- df[rev(names(df))]
    input$extra <- seq_len(nrow(input))
    out <- miniextendr:::typed_df_project(input)
    expect_identical(out, df)
    if (nrow(out)) {
      out$subject[1L] <- 42L
      expect_identical(input$subject, df$subject)
    }
  }
})

test_that("typed projections batch bad lengths, types and missing columns", {
  bad <- structure(list(subject = 1:2, weight = letters[1:3], flag = 1L),
                   row.names = 1:3, class = "data.frame")
  msg <- conditionMessage(expect_error(typed_df_theoph_nrow(bad)))
  expect_match(msg, "column `subject`: expected 3 rows, got 2")
  expect_match(msg, "column `weight`")
  expect_match(msg, "missing required column `conc`")
  expect_match(msg, "column `flag`: expected 3 rows, got 1")
})

test_that("optional projection names stay private across changes in width", {
  narrow <- theoph_full(3L)
  wide <- theoph_with_flag(3L)
  first <- miniextendr:::typed_df_project(wide)
  names(first)[1L] <- "edited"
  expect_identical(miniextendr:::typed_df_project(narrow), narrow)
  expect_identical(miniextendr:::typed_df_project(wide), wide)
})
