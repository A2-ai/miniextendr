#!/usr/bin/env Rscript
# Rscript scripts/r-test.R <package_dir> [filter] [installed_library]
# Run every test, then fail on errors or failed expectations (#2119).
# Cross-package tests use the installed packages in this checkout's library.

args <- commandArgs(trailingOnly = TRUE)
if (length(args) < 1L || length(args) > 3L) {
  stop("usage: Rscript scripts/r-test.R <package_dir> [filter] [installed_library]", call. = FALSE)
}
pkg <- args[[1L]]
filter <- if (length(args) >= 2L && nzchar(args[[2L]])) args[[2L]]

counts <- Sys.getenv("MX_TEST_COUNTS")
Sys.unsetenv("MX_TEST_COUNTS")
testthat::set_max_fails(Inf)
# Collect results even on failure to report counts without scraping progress
# output. Apply testthat's stop_on_failure condition after writing the counts.
if (length(args) == 3L) {
  .libPaths(c(args[[3L]], .libPaths()))
  results <- testthat::test_local(pkg, filter = filter, load_package = "installed",
                                  stop_on_failure = FALSE)
} else {
  results <- devtools::test(pkg, filter = filter, stop_on_failure = FALSE)
}
if (is.null(results)) stop("No test results.", call. = FALSE)
tab <- as.data.frame(results)
failures <- sum(tab$failed) + sum(tab$error)
if (nzchar(counts)) {
  writeLines(sprintf("FAIL %d | WARN %d | SKIP %d | PASS %d", failures, sum(tab$warning),
                     sum(tab$skipped), sum(tab$passed)), counts)
}
if (failures > 0) stop("Test failures.", call. = FALSE)
