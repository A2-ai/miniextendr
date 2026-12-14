# Compile the actual CLI output, beyond the file checks in
# miniextendr-cli/tests/smoke.rs (#1359).
test_that("a CLI-scaffolded package installs and exports its Rust functions", {
  skip_e2e()
  cli <- Sys.getenv("MINIEXTENDR_CLI")
  skip_if(!nzchar(cli), "run just cli-scaffold-test to build the CLI")

  pkg_name <- "mxcli.smoke"
  pkg <- file.path(withr::local_tempdir(), pkg_name)
  out <- system2(cli, shQuote(c("init", "package", pkg)), stdout = TRUE, stderr = TRUE)
  expect_null(attr(out, "status"), info = paste(out, collapse = "\n"))
  # init treats autoconf failure as a warning. Check its output before the
  # build can regenerate configure and hide a CLI regression.
  configure <- file.path(pkg, "configure")
  expect_true(file.exists(configure), info = paste(out, collapse = "\n"))
  if (.Platform$OS.type == "unix") {
    expect_true(file.access(configure, 1L) == 0L)
  }

  repo <- find_miniextendr_repo()
  lib <- withr::local_tempdir()
  withr::local_libpaths(lib, action = "prefix")
  withr::local_envvar(c(CARGO_PROFILE = "dev", CARGO_PROFILE_DEV_DEBUG = "0"))
  use_local_miniextendr(repo, path = pkg)
  miniextendr_build(pkg, install = TRUE)

  # The installed code must have come from this checkout.
  rust <- file.path(pkg, "src", "rust")
  config <- readLines(file.path(rust, ".cargo", "config.toml"))
  api <- normalizePath(file.path(repo, "miniextendr-api"), winslash = "/")
  expect_true(any(grepl(api, config, fixed = TRUE)))
  lock <- readLines(file.path(rust, "Cargo.lock"))
  expect_false(any(startsWith(lock, 'source = "git+https://github.com/A2-ai/miniextendr')))
  expect_true(file.exists(file.path(rust, "wasm_registry.rs")))

  # A fresh session cannot accidentally call roxygen2's development namespace.
  values <- callr::r(function(pkg_name, lib) {
    library(pkg_name, character.only = TRUE, lib.loc = lib)
    list(add(2, 3), hello("CLI"))
  }, args = list(pkg_name = pkg_name, lib = lib))
  expect_identical(values, list(5, "Hello, CLI!"))
})
