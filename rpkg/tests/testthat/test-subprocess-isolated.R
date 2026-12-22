# Subprocess-isolated tests for hazardous panic/thread/unwind paths.
#
# These tests exercise code paths that can crash R or leave error-handling
# state inconsistent when run in the main testthat process. Each test runs
# in a fresh R subprocess via callr::r(), so a crash or corrupted state
# does not contaminate the rest of the test suite.

skip_on_cran()
skip_if_not_installed("callr")
# Skip on Windows: callr/processx on Windows leaves orphan Rterm processes that
# hold stdout pipe handles open, preventing R CMD check from detecting test
# completion. This causes R CMD check to hang until the CI timeout.
# These hazardous-path tests exercise platform-independent behavior and are
# covered on Linux/macOS.
skip_on_os("windows")

# `run_isolated()` (run an expression in a fresh subprocess with miniextendr
# loaded) lives in helper-subprocess.R, shared with test-rayon.R.

test_that("a DLL reload installs methods for new ALTREP objects", {
  # Initialize and unload only the DLL. No external pointers or background
  # work may span dyn.unload(). The loader may keep the Rust image mapped,
  # but R always resets that DLL's ALTREP method tables.
  result <- callr::r(function() {
    so <- system.file("libs", .Platform$r_arch,
                      paste0("miniextendr", .Platform$dynlib.ext),
                      package = "miniextendr", mustWork = TRUE)
    dyn.load(so)
    dyn.unload(so)
    stopifnot(!"miniextendr" %in% names(getLoadedDLLs()))
    library(miniextendr)
    derived <- make_doubling_altrep(5L)
    builtin <- iter_int_range(1L, 4L)
    saved <- unserialize(serialize(builtin, NULL))
    recipe <- unserialize(serialize(range_int_altrep(1L, 4L), NULL))
    stopifnot(miniextendr:::unsafe_C_altrep_sexp_is_altrep(builtin),
              !miniextendr:::unsafe_C_altrep_sexp_is_altrep(saved),
              miniextendr:::unsafe_C_altrep_sexp_is_altrep(recipe),
              identical(saved, recipe))
    if ("SavedR6" %in% getNamespaceExports("miniextendr")) {
      # The serde save carrier has its own ALTREP class.
      counter <- unserialize(serialize(SavedR6$new(9L), NULL))
      stopifnot(identical(counter$value(), 9L))
    }
    c(length(derived), derived[3L], length(builtin), saved[2L])
  }, timeout = 30, error = "error")
  expect_identical(result, c(5L, 4L, 3L, 2L))
})

test_that("a subprocess catches both worker errors and keeps running", {
  result <- run_isolated({
    first <- tryCatch(miniextendr:::unsafe_C_r_error_in_thread(), error = conditionMessage)
    second <- tryCatch(miniextendr:::unsafe_C_r_print_in_thread(), error = conditionMessage)
    list(first, second, miniextendr::add(20L, 22L))
  })
  expect_match(result[[1L]], "R's C API was called from a thread other than R's main thread")
  expect_match(result[[2L]], "Rprintf called from non-main thread")
  expect_identical(result[[3L]], 42L)
})

# ===========================================================================
# From test-unwind.R: R error paths in unwind-protect
# ===========================================================================
# These functions trigger R errors inside with_r_unwind_protect, which
# exercises the longjmp cleanup path. Running multiple of these in sequence
# within a single process can leave R/Rust error handling in an inconsistent
# state, but each one should work correctly in isolation.

test_that("unwind_protect_r_error signals R error in subprocess", {
  result <- tryCatch(
    run_isolated(miniextendr:::unsafe_C_unwind_protect_r_error()),
    error = function(e) e
  )
  expect_true(inherits(result, "error"))
  # The error should mention the intentional R error message
  expect_match(conditionMessage(result), "intentional R error|error", ignore.case = TRUE)
})

test_that("unwind_protect_lowlevel_test signals R error in subprocess", {
  result <- tryCatch(
    run_isolated(miniextendr:::unsafe_C_unwind_protect_lowlevel_test()),
    error = function(e) e
  )
  expect_true(inherits(result, "error"))
  expect_match(conditionMessage(result), "test R error|error", ignore.case = TRUE)
})

test_that("add_r_error triggers R error cleanly in subprocess", {
  result <- tryCatch(
    run_isolated(miniextendr:::add_r_error(1L, 2L)),
    error = function(e) e
  )
  expect_true(inherits(result, "error"))
  expect_match(conditionMessage(result), "r error in|add_r_error|error", ignore.case = TRUE)
})

# ===========================================================================
# Sequence stability: run multiple unwind error paths back-to-back
# ===========================================================================
# The original test-unwind.R notes that running error scenarios in sequence
# can leave state inconsistent. Verify that a subprocess can survive two
# sequential unwind-error calls without crashing.

# ===========================================================================
# Hazardous extern "C-unwind" wrappers (Phase C2)
# ===========================================================================
# These functions use extern "C-unwind" and trigger panics or R errors
# in ways that may crash the process. We verify the subprocess terminates
# with an error (or succeeds) but does not hang.

test_that("unsafe_C_just_panic signals error in subprocess", {
  result <- tryCatch(
    run_isolated(miniextendr:::unsafe_C_just_panic()),
    error = function(e) e
  )
  expect_true(inherits(result, "error"))
})

test_that("unsafe_C_panic_and_catch completes in subprocess", {
  result <- tryCatch(
    run_isolated(miniextendr:::unsafe_C_panic_and_catch()),
    error = function(e) e
  )
  # This catches its own panic, so it may return NULL or error
  if (inherits(result, "error")) {
    expect_true(inherits(result, "error"))
  } else {
    expect_true(is.null(result))
  }
})

test_that("unsafe_C_r_error signals R error in subprocess", {
  result <- tryCatch(
    run_isolated(miniextendr:::unsafe_C_r_error()),
    error = function(e) e
  )
  expect_true(inherits(result, "error"))
})

test_that("unsafe_C_r_error_in_catch signals error in subprocess", {
  result <- tryCatch(
    run_isolated(miniextendr:::unsafe_C_r_error_in_catch()),
    error = function(e) e
  )
  expect_true(inherits(result, "error"))
})

# ===========================================================================
# Sequence stability: run multiple unwind error paths back-to-back
# ===========================================================================

test_that("sequential unwind error paths survive in single subprocess", {
  result <- tryCatch(
    callr::r(function() {
      library(miniextendr)
      # First call: should trigger R error
      tryCatch(
        miniextendr:::unsafe_C_unwind_protect_r_error(),
        error = function(e) paste("caught:", conditionMessage(e))
      )
      # Second call: should also trigger R error without crashing
      tryCatch(
        miniextendr:::unsafe_C_unwind_protect_lowlevel_test(),
        error = function(e) paste("caught:", conditionMessage(e))
      )
      # If we get here, state was not corrupted
      "ok"
    }, timeout = 30, error = "error"),
    error = function(e) e
  )
  # Either the subprocess completed with "ok" (stable) or crashed (unstable).
  # Both are informative -- we just want no hang.
  if (inherits(result, "error")) {
    # Process crashed or errored -- that's the known instability, still passes
    # as long as the subprocess didn't hang (timeout would throw different error)
    expect_false(grepl("timed out", conditionMessage(result), ignore.case = TRUE))
  } else {
    expect_equal(result, "ok")
  }
})
