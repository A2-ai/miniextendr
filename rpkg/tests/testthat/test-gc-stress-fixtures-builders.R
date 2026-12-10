# region: NamedListBuilder ---------------------------------------------------

check_named_list_builder <- function(result) {
  expect_named(result, c("values", "frame", "empty", "classed"))
  expect_identical(names(result$values), c("first", paste0("v", 1:11)))
  expect_identical(names(result$frame), c("first", paste0("c", 1:11)))
  for (i in 0:11) {
    expect_identical(result$values[[i + 1L]], rep(i, 4L))
    expect_identical(result$frame[[i + 1L]], rep(as.double(i), 3L))
  }
  expect_s3_class(result$frame, "data.frame")
  expect_identical(dim(result$frame), c(3L, 12L))
  expect_identical(.row_names_info(result$frame, 0L), c(NA_integer_, -3L))
  expect_identical(result$empty, data.frame())
  expect_identical(
    result$classed,
    structure(list(id = 7L, label = "seven"), class = c("gc_stress_result", "list"), note = c("kept", "kept"))
  )
}

test_that("NamedListBuilder finishes lists, rooted lists and rooted frames", {
  check_named_list_builder(miniextendr:::gc_stress_named_list_builder())
})

test_that("NamedListBuilder holds every finish across allocations under gctorture", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  result <- miniextendr:::gc_stress_named_list_builder()
  gctorture2(previous_gc_step)
  check_named_list_builder(result)
})

test_that("serde dispatch holds its result across allocations under gctorture", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  result <- miniextendr:::gc_stress_dispatch_to_dataframes()
  gctorture2(previous_gc_step)
  expect_named(result, c("ok", "err"))
  expect_identical(result$ok$id, setdiff(0:29, seq.int(0L, 29L, by = 3L)))
  expect_identical(result$err$id, seq.int(0L, 29L, by = 3L))
  expect_identical(result$err$reason, paste0("skip_", result$err$id))
})

test_that("gc_stress_named_df_list_builder returns a valid named list under gctorture", {
  skip_gc_stress_if_disabled()
  # Load the package first, then enable gctorture — see docs/GCTORTURE_TESTING.md.
  # Restore the caller's interval after the loop, including on failure.
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)

  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(20L)) {
    res <- tryCatch(
      { miniextendr:::gc_stress_named_df_list_builder(); "ok" },
      error = function(e) conditionMessage(e)
    )
    if (identical(res, "ok")) {
      ok <- ok + 1L
    } else {
      fail <- c(fail, sprintf("iteration %d: %s", i, res))
    }
  }

  expect_equal(ok, 20L, info = paste("failures:", paste(fail, collapse = "; ")))
})

test_that("gc_stress_named_df_list_builder returns correct structure", {
  result <- miniextendr:::gc_stress_named_df_list_builder()
  expect_type(result, "list")
  expect_named(result, c("results", "error"))
  expect_s3_class(result[["results"]], "data.frame")
  expect_s3_class(result[["error"]], "data.frame")
  expect_equal(nrow(result[["results"]]), 50L)
  expect_equal(nrow(result[["error"]]), 20L)
  expect_identical(colnames(result[["results"]]), c("id", "value"))
  expect_identical(colnames(result[["error"]]), c("id", "msg"))
})

# endregion

# region: string ALTREP element cache -----------------------------------------

test_that("gc_stress_altrep_string_cache keeps cached strings under gctorture", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  x <- miniextendr:::gc_stress_altrep_string_cache()
  x[3] <- "assigned"
  y <- x[c(1:4, 11L)]
  gctorture2(previous_gc_step)
  expect_identical(y, c("written", NA, "assigned", "cache-3", NA))
})

test_that("gc_stress_altrep_string_cache returns the written values", {
  x <- miniextendr:::gc_stress_altrep_string_cache()
  expected <- sprintf("cache-%d", 0:23)
  expected[0:23 %% 5 == 0] <- NA
  expected[1:2] <- c("written", NA)
  expect_identical(x, expected)
})

# endregion

# region: ListAccumulator (#1907) and the bounded ProtectScope ---------------

test_that("gc_stress_list_accumulator keeps every pushed value under gctorture", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  res <- miniextendr:::gc_stress_list_accumulator()
  gctorture2(previous_gc_step)
  expect_identical(lengths(res, use.names = FALSE), 1:12)
})

test_that("gc_stress_list_accumulator names every element of a named accumulator", {
  res <- miniextendr:::gc_stress_list_accumulator()
  expect_identical(
    names(res),
    c("", "", "v2", "", "", "v5", "", "", "v8", "", "", "v11")
  )
})

test_that("gc_stress_protect_scope_spill keeps values past the scope's stack entries", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  res <- miniextendr:::gc_stress_protect_scope_spill()
  gctorture2(previous_gc_step)
  expect_length(res, 264L)
  expect_identical(res[[1]], c(0L, 0L))
  expect_identical(res[[264]], c(263L, -263L))
})

# endregion
