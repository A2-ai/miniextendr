# GC stress fixture tests
#
# Exercises no-arg gc_stress_* fixtures under gctorture(TRUE) to verify
# PROTECT discipline for SEXP-storage-across-allocations paths.
#
# See docs/GCTORTURE_TESTING.md for background on the harness pattern.

# region: dynamic sweep — every no-arg gc_stress_* fixture --------------------

# Every compiled no-arg fixture runs once and then again with caches warm.
# Keep forced collection around each fixture call. Restore the caller's
# interval for the next lookup, error reporting and testthat assertions.
call_under_gc_torture <- function(fixture) {
  previous_step <- gctorture2(1L)
  on.exit(gctorture2(previous_step))
  fixture()
  invisible(NULL)
}

test_that("every no-arg gc_stress_* fixture survives gctorture", {
  skip_gc_stress_if_disabled()
  ns <- getNamespace("miniextendr")
  fixtures <- ls(ns, pattern = "^gc_stress_")
  fixtures <- Filter(function(f) length(formals(get(f, ns))) == 0L, fixtures)
  # Builds a custom connection: R >= 4.6 or nonapi only (helper-connections.R).
  if (getRversion() < "4.6.0" && !miniextendr_has_feature("nonapi")) {
    fixtures <- setdiff(fixtures, "gc_stress_deferred_connection_open")
  }
  # CI's r-stress-tests job splits this sweep across parallel shards via
  # MINIEXTENDR_STRESS_SHARD=k/n (helper-gc-stress.R); locally the env var
  # is unset and the full fixture list runs.
  fixtures <- gc_stress_shard_subset(fixtures)
  expect_gt(length(fixtures), 0L)

  ok <- 0L
  fail <- character(0L)
  for (name in fixtures) {
    fixture <- get(name, envir = ns, inherits = FALSE)
    for (i in seq_len(2L)) {
      error <- tryCatch(call_under_gc_torture(fixture), error = conditionMessage)
      if (!is.null(error)) {
        fail <- c(fail, sprintf("%s iteration %d: %s", name, i, error))
        break
      }
    }
    if (is.null(error)) ok <- ok + 1L
  }

  expect_equal(
    ok, length(fixtures),
    info = sprintf(
      "%d of %d fixtures survived; failures: %s",
      ok, length(fixtures), paste(fail, collapse = "; ")
    )
  )
})

# endregion
