# GC stress fixture tests
#
# Exercises no-arg gc_stress_* fixtures under gctorture(TRUE) to verify
# PROTECT discipline for SEXP-storage-across-allocations paths.
#
# See docs/GCTORTURE_TESTING.md for background on the harness pattern.

# region: dynamic sweep — every no-arg gc_stress_* fixture --------------------

# Self-registering harness (#1026): enumerate every exported no-arg
# gc_stress_* fixture so future fixtures are exercised without editing this
# file. The explicit tests above assert result *structure*; this sweep only
# asserts survival under gctorture. Feature-gated fixtures self-solve: if not
# compiled, they are not in the namespace. Iterations stay low (5) because
# this runs in PR CI — nightly's gctorture2 sweep amplifies it.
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

  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)

  ok <- 0L
  fail <- character(0L)
  for (f in fixtures) {
    res <- "ok"
    for (i in seq_len(5L)) {
      res <- tryCatch(
        { get(f, ns)(); "ok" },
        error = function(e) conditionMessage(e)
      )
      if (!identical(res, "ok")) {
        fail <- c(fail, sprintf("%s iteration %d: %s", f, i, res))
        break
      }
    }
    if (identical(res, "ok")) ok <- ok + 1L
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
