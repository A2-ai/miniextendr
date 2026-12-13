# Shared test helpers (auto-sourced by testthat before tests)

# Find the local miniextendr monorepo root, or NULL if unavailable.
find_miniextendr_repo <- function() {
  # Check environment variable first (set by justfile recipes)
  env_path <- Sys.getenv("MINIEXTENDR_LOCAL_PATH", "")
  if (nzchar(env_path) && dir.exists(file.path(env_path, "miniextendr-api"))) {
    return(env_path)
  }

  # Check relative to minirextendr package source (development mode)
  # minirextendr is at miniextendr/minirextendr/, so parent is the repo
  pkg_path <- normalizePath(
    file.path(testthat::test_path(), "..", ".."),
    mustWork = FALSE
  )
  parent <- dirname(pkg_path)
  if (dir.exists(file.path(parent, "miniextendr-api"))) {
    return(parent)
  }

  NULL
}

# Skip test if local miniextendr repo is not available.
skip_if_no_local_repo <- function() {
  testthat::skip_if(
    is.null(find_miniextendr_repo()),
    "Local miniextendr repo not found (set MINIEXTENDR_LOCAL_PATH)"
  )
}

git_fixture <- function(repo, ...) {
  status <- system2("git", c("-C", shQuote(repo), "-c", "user.name=test", "-c", "user.email=test@example.com",
                             "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", ...),
                    stdout = TRUE, stderr = TRUE)
  stopifnot(is.null(attr(status, "status")))
  status
}

# A real Git dependency of a staged sibling, with no external network access.
local_bootstrap_remote <- function(env = parent.frame()) {
  repo <- normalizePath(withr::local_tempdir(.local_envir = env), winslash = "/")
  writeLines(c("[package]", 'name = "remote"', 'version = "0.1.0"', 'edition = "2021"',
               "[lib]", 'path = "lib.rs"'), file.path(repo, "Cargo.toml"))
  writeLines("pub fn value() -> i32 { 4 }", file.path(repo, "lib.rs"))
  git_fixture(repo, "init", "-q")
  git_fixture(repo, "add", "Cargo.toml", "lib.rs")
  git_fixture(repo, "commit", "-q", "-m", "fixture")
  git_fixture(repo, "branch", "feature/keep")
  git_fixture(repo, "tag", "--no-sign", "v0.1.0")
  encoded <- utils::URLencode(repo, reserved = TRUE, repeated = TRUE)
  list(url = paste0("file://", gsub("%2F", "/", encoded, fixed = TRUE)),
       revision = git_fixture(repo, "rev-parse", "HEAD"))
}

# The bootstrap probes run outside the checkout, including from a tarball.
# Keep the framework a git dependency through staging and install, pinned to
# the tested commit even when the checkout is a detached CI merge commit.
pin_bootstrap_framework <- function(manifest) {
  repo <- normalizePath(find_miniextendr_repo(), winslash = "/", mustWork = TRUE)
  revision <- system2("git", c("-C", shQuote(repo), "rev-parse", "HEAD"), stdout = TRUE)
  stopifnot(length(revision) == 1L, grepl("^[0-9a-f]{40,64}$", revision))
  encoded <- utils::URLencode(repo, reserved = TRUE, repeated = TRUE)
  url <- paste0("file://", gsub("%2F", "/", encoded, fixed = TRUE))
  source <- 'git = "https://github.com/A2-ai/miniextendr"'
  lines <- readLines(manifest)
  stopifnot(any(grepl(source, lines, fixed = TRUE)))
  writeLines(gsub(source, sprintf('git = "%s", rev = "%s"', url, revision),
                  lines, fixed = TRUE), manifest)

  status <- system2("cargo", c("generate-lockfile", "--quiet", "--manifest-path", shQuote(manifest)))
  expect_identical(status, 0L)
  lock <- readLines(file.path(dirname(manifest), "Cargo.lock"))
  expect_true(any(endsWith(lock[startsWith(lock, 'source = "git+file://')], paste0("#", revision, '"'))))
  expect_false(any(startsWith(lock, 'source = "git+https://github.com/A2-ai/miniextendr')))
}

# Standard e2e skip guards (test-templates.R, test-scaffold-smoke.R).
#
# These tests cold-compile a Rust crate, run autoconf, and (for the standalone
# round-trip) network-fetch + vendor miniextendr — minutes per run. They're
# skipped on CI by default so the per-PR `minirextendr` job stays fast.
#
# Opt-in bypass: set MINIEXTENDR_RUN_E2E=1 to run them on CI anyway (used by the
# weekly/label-gated round-trip job — see .github/workflows/ci.yml
# `r-roundtrip-e2e`). The bypass only lifts the skip_on_ci() gate; the
# tool-availability + local-repo guards below still apply, so a misconfigured
# runner skips with a clear reason instead of erroring. Local runs (where
# skip_on_ci() is already a no-op) are unaffected by the flag. See #775 / #805:
# before this, skip_on_ci() ran first and the round-trip was unreachable in CI.
skip_e2e <- function() {
  # as.logical("1") is NA in R, so accept the common truthy spellings explicitly.
  run_e2e <- tolower(Sys.getenv("MINIEXTENDR_RUN_E2E", "")) %in% c("1", "true", "yes")
  if (!run_e2e) {
    skip_on_ci()
  }
  skip_if_not(nzchar(Sys.which("autoconf")), "autoconf not available")
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
  skip_if_not(nzchar(Sys.which("R")), "R not available")
  skip_if_no_local_repo()
}
