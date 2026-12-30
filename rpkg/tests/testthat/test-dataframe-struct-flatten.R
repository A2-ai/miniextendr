# Tests for #485 — struct-in-struct flattening on top-level `DataFrameRow`.
#
# Mirrors the enum-variant struct-field flattening tests in
# test-dataframe-enum-payload-matrix.R (the #477 follow-up).
#
# DO NOT relax these assertions to make a partial fix pass. Talk to the author
# first — column names and column ordering are part of the public contract.

# region: basic — 1 row -------------------------------------------------------

test_that("edited companion lengths are reported together as a conversion error", {
  err <- tryCatch(miniextendr:::flat_unequal_companion(), error = identity)
  expect_identical(err$kind, "result_err")
  expect_match(conditionMessage(err), 'column "a" has length 1 (expected 2)', fixed = TRUE)
  expect_match(conditionMessage(err), 'column "b" has length 0 (expected 2)', fixed = TRUE)
})

test_that("struct-in-struct flatten — 1 row: prefixed inner columns", {
  df <- flat_basic_1row()
  expect_s3_class(df, "data.frame")
  expect_identical(colnames(df), c("id", "origin_x", "origin_y"))
  expect_equal(nrow(df), 1L)
  expect_equal(df$id, 1L)
  expect_equal(df$origin_x, 1.0)
  expect_equal(df$origin_y, 2.0)
})

# region: basic — N rows ------------------------------------------------------

test_that("struct-in-struct flatten — N rows: values align by row", {
  df <- flat_basic_nrow()
  expect_identical(colnames(df), c("id", "origin_x", "origin_y"))
  expect_equal(nrow(df), 3L)
  expect_equal(df$id, c(1L, 2L, 3L))
  expect_equal(df$origin_x, c(1.0, 3.0, 5.0))
  expect_equal(df$origin_y, c(2.0, 4.0, 6.0))
})

# region: basic — 0 rows ------------------------------------------------------

test_that("struct-in-struct flatten — 0 rows: column shape preserved", {
  df <- flat_basic_zero_rows()
  expect_s3_class(df, "data.frame")
  expect_identical(colnames(df), c("id", "origin_x", "origin_y"))
  expect_equal(nrow(df), 0L)
  expect_equal(length(df$id), 0L)
  expect_equal(length(df$origin_x), 0L)
  expect_equal(length(df$origin_y), 0L)
})

# region: multiple struct fields ---------------------------------------------

test_that("struct-in-struct flatten — two struct fields on the same outer", {
  df <- flat_two_struct_fields()
  expect_identical(
    colnames(df),
    c("id", "a_x", "a_y", "b_x", "b_y")
  )
  expect_equal(nrow(df), 2L)
  expect_equal(df$id, c(10L, 20L))
  expect_equal(df$a_x, c(1.0, 5.0))
  expect_equal(df$a_y, c(2.0, 6.0))
  expect_equal(df$b_x, c(3.0, 7.0))
  expect_equal(df$b_y, c(4.0, 8.0))
})

# region: mixed inner column types -------------------------------------------

test_that("struct-in-struct flatten — inner has mixed scalar types", {
  df <- flat_mixed_inner_types()
  expect_identical(colnames(df), c("id", "owner_name", "owner_age"))
  expect_equal(nrow(df), 2L)
  expect_equal(df$id, c(1L, 2L))
  expect_equal(df$owner_name, c("Ada", "Linus"))
  expect_equal(df$owner_age, c(30L, 50L))
})

# region: rename --------------------------------------------------------------

test_that("struct-in-struct flatten — `rename` controls the column prefix", {
  df <- flat_renamed_inner()
  # Should be `loc_x`/`loc_y`, NOT `origin_x`/`origin_y`.
  expect_identical(colnames(df), c("id", "loc_x", "loc_y"))
  expect_false("origin_x" %in% colnames(df))
  expect_false("origin_y" %in% colnames(df))
  expect_equal(df$loc_x, 1.0)
  expect_equal(df$loc_y, 2.0)
})

# region: skip ----------------------------------------------------------------

test_that("struct-in-struct flatten — `skip` drops the struct field entirely", {
  df <- flat_skip_inner()
  expect_identical(colnames(df), "id")
  expect_false("origin" %in% colnames(df))
  expect_false("origin_x" %in% colnames(df))
  expect_false("origin_y" %in% colnames(df))
  expect_equal(df$id, c(1L, 2L))
})

# region: as_list opt-out -----------------------------------------------------

test_that("struct-in-struct flatten — `as_list` keeps the opaque list-column", {
  df <- flat_as_list_inner()
  # `as_list` must continue to suppress flattening — this is the documented
  # workaround in the #485 issue body. Column name is the field name (`origin`),
  # not prefixed.
  expect_identical(colnames(df), c("id", "origin"))
  expect_false("origin_x" %in% colnames(df))
  expect_false("origin_y" %in% colnames(df))
  expect_true(is.list(df$origin))
  expect_equal(length(df$origin), 2L)
  # Each list cell is the R rep of FlatPoint (from IntoList derive).
  expect_equal(df$origin[[1L]]$x, 1.0)
  expect_equal(df$origin[[1L]]$y, 2.0)
  expect_equal(df$origin[[2L]]$x, 3.0)
  expect_equal(df$origin[[2L]]$y, 4.0)
})

# region: column ordering ----------------------------------------------------

test_that("struct-in-struct flatten — scalar/struct/scalar order is preserved", {
  df <- flat_mixed_order()
  # Outer field order: id, p, label. Struct field `p` expands inline.
  expect_identical(colnames(df), c("id", "p_x", "p_y", "label"))
  expect_equal(df$id, c(1L, 2L))
  expect_equal(df$p_x, c(1.0, 3.0))
  expect_equal(df$p_y, c(2.0, 4.0))
  expect_equal(df$label, c("first", "second"))
})

# region: tuple struct outer -------------------------------------------------

test_that("struct-in-struct flatten — tuple-struct outer uses `_<i>` prefixes", {
  df <- flat_tuple_struct()
  expect_identical(colnames(df), c("_0_x", "_0_y", "_1_x", "_1_y"))
  expect_equal(nrow(df), 2L)
  expect_equal(df$`_0_x`, c(1.0, 5.0))
  expect_equal(df$`_0_y`, c(2.0, 6.0))
  expect_equal(df$`_1_x`, c(3.0, 7.0))
  expect_equal(df$`_1_y`, c(4.0, 8.0))
})

# region: nested struct-in-struct --------------------------------------------

test_that("struct-in-struct flatten — recurses through nested struct fields", {
  df <- flat_nested_struct()
  # FlatNested { id, inner: FlatInner { a, sub: FlatSubInner { depth } } }
  # → id, inner_a, inner_sub_depth (cascading flatten).
  expect_identical(colnames(df), c("id", "inner_a", "inner_sub_depth"))
  expect_equal(nrow(df), 2L)
  expect_equal(df$id, c(1L, 2L))
  expect_equal(df$inner_a, c(10.0, 20.0))
  expect_equal(df$inner_sub_depth, c(100.0, 200.0))
})

# region: gctorture -----------------------------------------------------------

test_that("struct-in-struct flatten — survives gctorture (basic)", {
  # The fixture itself returns a built data.frame. gctorture is the harness's
  # job in nightly; here we at least verify the SEXP shape is sane under
  # normal GC.
  res <- miniextendr:::gc_stress_struct_flatten()
  expect_s3_class(res, "data.frame")
  expect_identical(colnames(res), c("id", "origin_x", "origin_y"))
  expect_equal(nrow(res), 32L)
  expect_equal(res$id, 0:31)
  expect_equal(res$origin_x, as.numeric(0:31))
  expect_equal(res$origin_y, as.numeric(0:31) * 2)
})

test_that("struct-in-struct flatten — survives gctorture (nested)", {
  res <- miniextendr:::gc_stress_struct_flatten_nested()
  expect_s3_class(res, "data.frame")
  expect_identical(colnames(res), c("id", "inner_a", "inner_sub_depth"))
  expect_equal(nrow(res), 16L)
  expect_equal(res$id, 0:15)
  expect_equal(res$inner_a, as.numeric(0:15))
  expect_equal(res$inner_sub_depth, as.numeric(0:15) * 10)
})

# region: multi-segment qualified path (#514) ---------------------------------

test_that("struct-in-struct flatten — multi-segment qualified path (geom::QualPoint)", {
  # Before the fix for #514, `classify_field_type` required segs.len() == 1,
  # so `geom::QualPoint` silently became a scalar (opaque list) column instead
  # of flattening. This test confirms the fix works end-to-end.
  df <- qual_located_basic()
  expect_s3_class(df, "data.frame")
  expect_identical(colnames(df), c("id", "pos_qx", "pos_qy"))
  expect_equal(nrow(df), 1L)
  expect_equal(df$id, 42L)
  expect_equal(df$pos_qx, 1.5)
  expect_equal(df$pos_qy, 2.5)
})
# region: par path (#513) — from_rows_par for struct-flatten + as_list --------
#
# flat_basic_par / flat_two_struct_fields_par / flat_as_list_par / flat_nested_par
# are only registered when the package was compiled with the `rayon` feature.
# `skip_if_not` on the function existence is the safest gate.

test_that("from_rows_par — basic struct-flatten matches sequential", {
  skip_if_not(exists("flat_basic_par", mode = "function"),
              "flat_basic_par not available (rayon feature not compiled)")
  df <- flat_basic_par()
  expect_s3_class(df, "data.frame")
  expect_identical(colnames(df), c("id", "origin_x", "origin_y"))
  expect_equal(nrow(df), 3L)
  expect_equal(df$id, c(1L, 2L, 3L))
  expect_equal(df$origin_x, c(1.0, 3.0, 5.0))
  expect_equal(df$origin_y, c(2.0, 4.0, 6.0))
})

test_that("from_rows_par — two struct fields: column shape matches sequential", {
  skip_if_not(exists("flat_two_struct_fields_par", mode = "function"),
              "flat_two_struct_fields_par not available (rayon feature not compiled)")
  df_par <- flat_two_struct_fields_par()
  df_seq <- flat_two_struct_fields()
  expect_s3_class(df_par, "data.frame")
  expect_identical(colnames(df_par), colnames(df_seq))
  expect_equal(nrow(df_par), nrow(df_seq))
  expect_equal(df_par$id, df_seq$id)
  expect_equal(df_par$a_x, df_seq$a_x)
  expect_equal(df_par$b_y, df_seq$b_y)
})

test_that("from_rows_par — as_list field: list column produced", {
  skip_if_not(exists("flat_as_list_par", mode = "function"),
              "flat_as_list_par not available (rayon feature not compiled)")
  df <- flat_as_list_par()
  expect_s3_class(df, "data.frame")
  expect_identical(colnames(df), c("id", "origin"))
  expect_equal(nrow(df), 2L)
  expect_true(is.list(df$origin))
  expect_equal(df$id, c(1L, 2L))
  expect_equal(df$origin[[1L]]$x, 1.0)
  expect_equal(df$origin[[2L]]$x, 3.0)
})

test_that("flat_nested_par produces flattened nested columns", {
  skip_if_not(exists("flat_nested_par", mode = "function"),
              "flat_nested_par not available (rayon feature not compiled)")
  df <- flat_nested_par()
  expect_s3_class(df, "data.frame")
  expect_identical(colnames(df), c("id", "inner_a", "inner_sub_depth"))
  expect_equal(nrow(df), 2L)
  expect_equal(df$id, c(1L, 2L))
  expect_equal(df$inner_a, c(10.0, 20.0))
  expect_equal(df$inner_sub_depth, c(100.0, 200.0))
})

test_that("flatten keeps inner names, outer order and unrelated siblings", {
  for (borrowed in c(FALSE, TRUE)) {
    out <- miniextendr:::flat_bare_rows(borrowed, FALSE)
    expect_identical(out, data.frame(
      id = 7L, x = 1, y = 2, label = "sample", samples_1 = 3, samples_2 = 4,
      samples_note = "ok", end_x = 5, end_y = 6
    ))
    expect_identical(miniextendr:::flat_bare_roundtrip(out), out)
    extra <- out
    extra$other <- TRUE
    expect_identical(miniextendr:::flat_bare_roundtrip(extra), out)
    empty <- miniextendr:::flat_bare_rows(borrowed, TRUE)
    expect_identical(names(empty), c("id", "x", "y", "label", "samples_note", "end_x", "end_y"))
    expect_identical(miniextendr:::flat_bare_roundtrip(empty), empty)
  }
})

test_that("flatten applies to aligned and split enum data frames", {
  out <- miniextendr:::flat_bare_events()
  expect_identical(out$x, c(4, NA))
  expect_identical(out$y, c(5, NA))
  expect_identical(miniextendr:::flat_bare_events_roundtrip(out), out)
  split <- miniextendr:::flat_bare_events_split()
  expect_identical(split$start, data.frame(x = 4, y = 5))
  expect_identical(names(split$end), "_0")
})

test_that("optional nested rows preserve typed NA, factor levels and row order", {
  expected <- data.frame(
    obs_count = c(1L, NA, 3L, 4L),
    obs_label = c("row 1", NA, NA, "row 4"),
    obs_estimate = c(1, NA, NA, 4),
    obs_valid = c(FALSE, NA, NA, FALSE),
    obs_rating = factor(c("High", NA, NA, "High"), levels = c("Low", "High")),
    obs_note = 1:4
  )
  for (borrowed in c(FALSE, TRUE)) {
    df <- miniextendr:::flat_optional_rows(4L, FALSE, borrowed)
    expect_identical(df, expected)
    expect_identical(miniextendr:::flat_optional_roundtrip(df), expected)
    expect_identical(miniextendr:::flat_optional_presence(df), c(TRUE, NA, FALSE, TRUE))

    missing <- miniextendr:::flat_optional_rows(2L, TRUE, borrowed)
    expect_identical(missing, data.frame(
      obs_count = rep(NA_integer_, 2),
      obs_label = rep(NA_character_, 2),
      obs_estimate = rep(NA_real_, 2),
      obs_valid = rep(NA, 2),
      obs_rating = factor(rep(NA_character_, 2), levels = c("Low", "High")),
      obs_note = 1:2
    ))
    expect_identical(miniextendr:::flat_optional_roundtrip(missing), missing)
    expect_identical(miniextendr:::flat_optional_presence(missing), c(NA, NA))

    empty <- miniextendr:::flat_optional_rows(0L, TRUE, borrowed)
    expect_identical(empty, expected[0, ])
    expect_identical(miniextendr:::flat_optional_roundtrip(empty), empty)
  }
  expect_identical(miniextendr:::flat_optional_empty_expansion(), data.frame(id = 1L))
})

test_that("optional readers validate later columns even when every row is present", {
  df <- miniextendr:::flat_optional_rows(1L, FALSE, TRUE)[rep(1L, 3L), ]
  rownames(df) <- NULL
  df$obs_count <- seq_len(nrow(df))
  expect_identical(miniextendr:::flat_optional_roundtrip(df), df)
  ragged <- unclass(df)
  ragged$obs_label <- "x"
  ragged$obs_estimate <- 1
  class(ragged) <- "data.frame"
  expect_error(miniextendr:::flat_optional_presence(ragged), "label.*length 1.*estimate.*length 1")
})

test_that("optional readers use only the nested columns and distinguish NaN from NA", {
  df <- miniextendr:::flat_optional_rows(3L, FALSE, FALSE)
  df$obs_extra <- TRUE
  df$obs_estimate[3] <- NaN
  expect_identical(miniextendr:::flat_optional_presence(df), c(TRUE, NA, TRUE))
  df$obs_estimate[3] <- NA_real_
  expect_identical(miniextendr:::flat_optional_presence(df), c(TRUE, NA, FALSE))
  df$obs_valid[3] <- FALSE
  expect_identical(miniextendr:::flat_optional_presence(df), c(TRUE, NA, TRUE))

  missing <- miniextendr:::flat_optional_rows(2L, TRUE, FALSE)
  missing$obs_count <- NULL
  expect_error(miniextendr:::flat_optional_presence(missing), "count")
  ragged <- unclass(df)
  ragged$obs_count <- 1L
  ragged$obs_label <- "x"
  class(ragged) <- "data.frame"
  expect_error(miniextendr:::flat_optional_presence(ragged), "count.*length 1.*label.*length 1")
})
