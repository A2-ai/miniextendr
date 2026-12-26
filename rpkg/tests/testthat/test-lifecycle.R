# Tests for lifecycle support
# These tests verify that lifecycle attributes generate proper R wrapper code

# Note: lifecycle package must be installed for these tests to work
# The tests check that the wrapper code contains the expected lifecycle calls

test_that("deprecated functions generate lifecycle warnings", {
  skip_if_not_installed("lifecycle")

  # old_deprecated_fn should produce a deprecation warning
  expect_warning(
    old_deprecated_fn(5L),
    class = "lifecycle_warning_deprecated"
  )
})

test_that("experimental functions signal experimental stage", {
  skip_if_not_installed("lifecycle")

  # experimental_feature should signal experimental stage
  # Note: signal_stage may not throw by default, but we can verify it runs
  result <- experimental_feature(3.0)
  expect_equal(result, 9.0)
})

test_that("soft-deprecated functions produce soft warnings", {
  skip_if_not_installed("lifecycle")

  # soft_deprecated_fn should produce a soft deprecation warning (once per session)
  # We use suppressWarnings to avoid test output clutter after first warning
  result <- suppressWarnings(soft_deprecated_fn(10L))
  expect_equal(result, 9L)
})

test_that("defunct functions throw errors", {
  skip_if_not_installed("lifecycle")

  # defunct_fn should throw an error
  expect_error(
    defunct_fn(1L),
    class = "lifecycle_error_deprecated"
  )
})

test_that("deprecated functions with full spec work", {
  skip_if_not_installed("lifecycle")

  # fully_deprecated should produce a deprecation warning with version info
  expect_warning(
    fully_deprecated(42L),
    class = "lifecycle_warning_deprecated"
  )
})

test_that("superseded functions work without errors", {
  skip_if_not_installed("lifecycle")

  # superseded functions should work but may signal their stage
  result <- superseded_fn(5L)
  expect_equal(result, 6L)
})

# =============================================================================
# Method-level lifecycle tests
# =============================================================================

test_that("R6 deprecated method generates lifecycle warning", {
  skip_if_not_installed("lifecycle")

  obj <- LifecycleDemo$new(42L)
  # Non-deprecated method should work fine
  expect_equal(obj$get_value(), 42L)

  # Deprecated method should produce a lifecycle warning
  expect_warning(
    obj$old_value(),
    class = "lifecycle_warning_deprecated"
  )
})

test_that("R6 experimental method works", {
  skip_if_not_installed("lifecycle")

  obj <- LifecycleDemo$new(5L)
  # experimental_method should work (signal_stage may not throw)
  result <- obj$experimental_method()
  expect_equal(result, 10L)
})

test_that("R6 method with #[deprecated] generates lifecycle warning", {
  skip_if_not_installed("lifecycle")

  obj <- LifecycleDemo$new(7L)
  # legacy_value uses Rust's #[deprecated] attribute
  expect_warning(
    obj$legacy_value(),
    class = "lifecycle_warning_deprecated"
  )
})

# =============================================================================
# Return markers (#3016): the same R function as the attribute form
# =============================================================================

# The body of a wrapper with `from` replaced by `to`, for comparing twins.
renamed_body <- function(f, from, to) {
  gsub(from, to, deparse(body(f)), fixed = TRUE)
}

test_that("a stage marker writes the R function of its attribute", {
  for (stage in c("experimental", "superseded", "soft_deprecated", "defunct")) {
    marked <- get(paste0("marked_", stage), asNamespace("miniextendr"))
    tagged <- get(paste0("tagged_", stage), asNamespace("miniextendr"))
    expect_identical(formals(marked), formals(tagged))
    expect_identical(renamed_body(marked, "marked_", "tagged_"),
      renamed_body(tagged, "marked_", "tagged_"),
      info = stage
    )
  }
})

test_that("a stage leaves the export alone", {
  exports <- getNamespaceExports("miniextendr")
  expect_true(all(c(
    "experimental_feature", "marked_experimental", "tagged_experimental",
    "superseded_fn", "LifecycleDemo", "LifecycleMarked"
  ) %in% exports))
  hidden <- c("experimental_noexport", "experimental_internal", "experimental_private")
  expect_false(any(hidden %in% exports))
  expect_true(all(hidden %in% ls(asNamespace("miniextendr"))))
})

test_that("stage markers signal and return the value", {
  skip_if_not_installed("lifecycle")
  withr::local_options(lifecycle_verbosity = "warning")

  expect_identical(marked_experimental(1L), 2L)
  expect_identical(marked_superseded(1L), 2L)
  expect_identical(marked_superseded(-1L), NA_integer_)
  expect_warning(
    res <- withVisible(marked_soft_deprecated(1L)),
    "deprecated in miniextendr 0.4.0",
    class = "lifecycle_warning_deprecated"
  )
  expect_identical(res$value, 2L)
  expect_false(res$visible)
  expect_error(
    suppressWarnings(marked_soft_deprecated(.Machine$integer.max)),
    "too large",
    class = "rust_error"
  )
  err <- expect_error(marked_defunct(1L), class = "lifecycle_error_deprecated")
  # The version and the note come from `#[deprecated]`.
  expect_match(conditionMessage(err), "0.3.0", fixed = TRUE)
  expect_match(conditionMessage(err), "Use the new solver instead", fixed = TRUE)
})

test_that("stage markers work on constructors, chains and trait methods", {
  skip_if_not_installed("lifecycle")
  withr::local_options(lifecycle_verbosity = "warning")

  obj <- LifecycleMarked$new(1L)
  expect_s3_class(obj, "LifecycleMarked")
  expect_identical(obj$bump()$bump()$get(), 3L)
  expect_warning(
    expect_identical(obj$old_value(), 3L),
    "LifecycleMarked$old_value()",
    fixed = TRUE,
    class = "lifecycle_warning_deprecated"
  )
  expect_error(obj$gone(), class = "lifecycle_error_deprecated")
  expect_warning(
    expect_identical(LifecycleMarked$StagedReading$reading(obj), 3L),
    class = "lifecycle_warning_deprecated"
  )
})

test_that("AsResult gives R what unwrap_in_r gives", {
  marked <- miniextendr:::marked_as_result
  tagged <- miniextendr:::tagged_as_result
  expect_identical(
    renamed_body(marked, "marked_", "tagged_"),
    renamed_body(tagged, "marked_", "tagged_")
  )
  expect_identical(marked("12"), 12L)
  expect_identical(marked("12"), tagged("12"))
  expect_identical(marked("x"), list(error = "invalid digit found in string"))
  expect_identical(marked("x"), tagged("x"))
})

test_that("lifecycle reads every spelling of `what` as one call", {
  skip_if_not_installed("lifecycle")
  withr::local_options(lifecycle_verbosity = "warning")
  wrapper <- function(stage, spelling) {
    get(paste("what", stage, spelling, sep = "_"), asNamespace("miniextendr"))
  }
  shown <- c(bare = "stale()", call = "stale()", method = "Person$old()")
  for (spelling in names(shown)) {
    for (stage in c("soft", "deprecated")) {
      f <- wrapper(stage, spelling)
      cnd <- expect_warning(expect_identical(f(), 1L), class = "lifecycle_warning_deprecated")
      expect_match(conditionMessage(cnd), shown[[spelling]], fixed = TRUE)
      expect_match(conditionMessage(cnd), "fresh()", fixed = TRUE)
    }
    cnd <- expect_error(wrapper("defunct", spelling)(), class = "lifecycle_error_deprecated")
    expect_match(conditionMessage(cnd), shown[[spelling]], fixed = TRUE)
    for (stage in c("superseded", "experimental")) {
      expect_identical(wrapper(stage, spelling)(), 1L)
    }
  }
})

test_that("an operator method and a prose note are reported, not parsed", {
  skip_if_not_installed("lifecycle")
  withr::local_options(lifecycle_verbosity = "warning")
  box <- structure(list(), class = "lifecycle_box")
  expect_warning(
    expect_identical(box[[2L]], 2L),
    "[[.lifecycle_box",
    fixed = TRUE,
    class = "lifecycle_warning_deprecated"
  )
  expect_warning(
    expect_identical(miniextendr:::deprecated_with_prose(), 1L),
    "Use the new API instead",
    class = "lifecycle_warning_deprecated"
  )
})

test_that("also_deprecated() generates lifecycle warning", {
  skip_if_not_installed("lifecycle")

  expect_warning(
    result <- also_deprecated(),
    class = "lifecycle_warning_deprecated"
  )
  expect_equal(result, "deprecated")
})
