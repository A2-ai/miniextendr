#!/usr/bin/env Rscript

# Full-suite gctorture2 sweep over rpkg's testthat suite.
#
# Surfaces the long-tail use-after-free class that the fast per-function
# gctorture(TRUE) sweep misses: any SEXP reachable through Rust state but not
# rooted in R's protect mechanism gets collected on the next allocation. The
# strict-glibc R-release runner aborts on these (`malloc(): unsorted double
# linked list corrupted`); other runtimes silently corrupt and "pass".
#
# Honors the harness ordering documented in docs/GCTORTURE_TESTING.md:
#   1. library(miniextendr) FIRST (loading under gctorture crashes on unrelated
#      CRAN-package .onLoad hooks).
#   2. Pre-attach the lazy-loaded helpers test_dir() would otherwise attach
#      mid-run (each .onLoad is a gctorture-amplified hazard — journal
#      2026-05-08-gctorture-uaf-audit.md).
#   3. gctorture2(step = 100, wait = 0, inhibit_release = FALSE).
#   4. testthat::test_dir(...) over rpkg/tests/testthat, in the package
#      namespace.
#
# The manual CI workflow runs one shard per job. For local bisects,
# select a shard or pass a larger step to collect less often.
#
# Usage:
#   Rscript scripts/gctorture-full-sweep.R [tests_dir] [step]
# Defaults: tests_dir = rpkg/tests/testthat, step = 100.
# Env: MINIEXTENDR_GCTORTURE_LIB   — extra library to prepend to .libPaths()
#      MINIEXTENDR_GCTORTURE_SHARD — "k/n" file-level shard (default: all files)

args <- commandArgs(trailingOnly = TRUE)
tests_dir <- if (length(args) >= 1L && nzchar(args[[1L]])) args[[1L]] else "rpkg/tests/testthat"
step <- if (length(args) >= 2L && nzchar(args[[2L]])) as.integer(args[[2L]]) else 100L

if (!dir.exists(tests_dir)) {
  stop(sprintf("tests dir not found: %s (run from repo root)", tests_dir))
}

# The throwaway library `just gctorture-full` installed rpkg into. Prepended
# INSIDE the session because .libPaths() as set by env vars doesn't survive
# startup in either environment: locally the repo .Rprofile (rv activation)
# replaces the path list wholesale, and in CI an R_LIBS_USER override would
# hide the runner's dependency library (where setup-r-dependencies put R6,
# S7, testthat, ...). Prepending keeps both the fresh install and the deps.
sweep_lib <- Sys.getenv("MINIEXTENDR_GCTORTURE_LIB", "")
if (nzchar(sweep_lib)) {
  .libPaths(c(sweep_lib, .libPaths()))
}

# Step=100 timings from run 48463045249. Keep weights for unchanged files
# taking at least five minutes and use a one-minute estimate for the rest.
sweep_filter <- NULL
shard_spec <- Sys.getenv("MINIEXTENDR_GCTORTURE_SHARD", "")
if (nzchar(shard_spec)) {
  parts <- suppressWarnings(as.integer(strsplit(shard_spec, "/", fixed = TRUE)[[1L]]))
  if (!grepl("^[1-9][0-9]*/[1-9][0-9]*$", shard_spec) ||
      anyNA(parts) || parts[[1L]] > parts[[2L]]) {
    stop(sprintf("malformed MINIEXTENDR_GCTORTURE_SHARD: %s (want k/n)", shard_spec))
  }
  k <- parts[[1L]]
  n <- parts[[2L]]

  files <- sort(list.files(tests_dir, pattern = "^test-.*\\.R$"), method = "radix")
  measured <- c(
    # The former gc-stress-fixtures timing predates its split across files.
    "vctrs-export-control" = 1657L,
    "saved-value" = 1134L,
    "lazy-dots" = 914L,
    "shadowed-formals" = 891L,
    "roxygen-carry" = 787L,
    "export-control" = 777L,
    "quoted" = 684L,
    "trait-abi" = 646L,
    "constructor-inference" = 557L,
    "trait-class-env" = 542L,
    "dots-position" = 474L,
    "sidecar-null-if-none" = 446L,
    "feature-adapters" = 404L,
    "externalptr-self-root" = 374L,
    "dataframe-enum-payload-matrix" = 363L,
    "split-impl-blocks" = 341L,
    "iter-to-dataframe" = 336L,
    "match-arg" = 327L,
    "param-checks" = 322L
  )
  weights <- measured[sub("^test-(.*)\\.R$", "\\1", files)]
  weights[is.na(weights)] <- 60L
  loads <- numeric(min(n, length(files)))
  shard <- integer(length(files))
  for (i in order(weights, decreasing = TRUE, method = "radix")) {
    bin <- which.min(loads)
    shard[[i]] <- bin
    loads[[bin]] <- loads[[bin]] + weights[[i]]
  }
  mine <- files[shard == k]
  if (length(mine) == 0L) {
    cat(sprintf("gctorture-full-sweep: shard %s selects no files — nothing to do.\n", shard_spec))
    quit(status = 0L, save = "no")
  }
  stems <- sub("^test-", "", sub("\\.R$", "", mine))
  # test_dir()'s filter is a regex over the stem; anchor an exact alternation.
  sweep_filter <- paste0("^(", paste(gsub("([][{}()+*^$|\\\\?.])", "\\\\\\1", stems), collapse = "|"), ")$")
  cat(sprintf(
    "gctorture-full-sweep: shard %s -> %d of %d test files\n",
    shard_spec, length(mine), length(files)
  ))
}

# --- 1. Load the package FIRST, before any gctorture. --------------------------
library(miniextendr)
library(testthat)

# --- 2. Pre-attach lazy helpers test_dir() would otherwise load mid-sweep. -----
# Each .onLoad under gctorture is a torture-amplified hazard in an unrelated
# CRAN package; attach them now so the sweep only stresses our own code paths.
for (pkg in c("rlang", "withr", "lifecycle", "cli", "vctrs", "jsonlite")) {
  suppressWarnings(suppressMessages(
    tryCatch(
      requireNamespace(pkg, quietly = TRUE),
      error = function(e) FALSE
    )
  ))
}

# Don't let R's wall-clock limits abort the (deliberately) slow run.
setTimeLimit(Inf, Inf, transient = FALSE)
options(timeout = max(unlist(options("timeout")), 1e9))

cat(sprintf(
  "gctorture-full-sweep: step=%d over %s (miniextendr %s)\n",
  step, tests_dir, as.character(utils::packageVersion("miniextendr"))
))

# --- 3. Enable full-suite torture. ---------------------------------------------
gctorture2(step = step, wait = 0L, inhibit_release = FALSE)

# --- 4. Run the (possibly sharded) suite; never stop on first failure. ---------
# `package` + `load_package = "installed"` run the tests in a child of the
# package namespace, as tests/testthat.R does under R CMD check, so the tests
# that call unexported functions find them. The package is already attached
# (step 1), so test_dir() loads nothing under torture.
res <- tryCatch(
  testthat::test_dir(
    tests_dir,
    package = "miniextendr",
    load_package = "installed",
    filter = sweep_filter,
    reporter = testthat::ProgressReporter,
    stop_on_failure = FALSE
  ),
  error = function(e) e
)

# Disable torture before reporting and check the interval the tests left in effect.
final_step <- gctorture2(step = 0L)

if (inherits(res, "condition")) {
  cat("gctorture-full-sweep: test_dir() itself errored:\n")
  cat(conditionMessage(res), "\n")
  quit(status = 1L, save = "no")
}

df <- as.data.frame(res)
failed <- df[df$failed > 0L | df$error, , drop = FALSE]

n_failed <- sum(df$failed)
n_error <- sum(df$error)

cat("\n========================================\n")
cat(sprintf(
  "gctorture-full-sweep summary: files=%d, failed assertions=%d, errored tests=%d\n",
  length(unique(df$file)), n_failed, n_error
))
cat("========================================\n")

if (nrow(failed) > 0L) {
  cat("\nOffending test files:\n")
  for (i in seq_len(nrow(failed))) {
    cat(sprintf(
      "  - %s :: %s (failed=%d error=%s)\n",
      failed$file[[i]], failed$context[[i]],
      failed$failed[[i]], as.character(failed$error[[i]])
    ))
  }
}

if (final_step != step) {
  cat(sprintf("gctorture-full-sweep: tests changed the GC interval from %d to %d\n", step, final_step))
}

if (n_failed > 0L || n_error > 0L || final_step != step) {
  quit(status = 1L, save = "no")
}

cat("gctorture-full-sweep: clean — 0 failures, 0 errors.\n")
quit(status = 0L, save = "no")
