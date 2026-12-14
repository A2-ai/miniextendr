test_that("a local floor check compiles the package and API with the same R cfgs", {
  skip_e2e()
  repo <- normalizePath(find_miniextendr_repo(), winslash = "/")
  repo <- sub("^//\\?/", "", repo)
  pkg <- withr::local_tempdir()
  rust <- file.path(pkg, "src", "rust")
  dir.create(rust, recursive = TRUE)
  writeLines(c(
    "[package]", 'name = "floorprobe"', 'version = "0.1.0"', 'edition = "2024"',
    "[workspace]", "[lib]", 'path = "lib.rs"',
    "[features]", 'connections = ["miniextendr-api/connections"]',
    'nonapi = ["miniextendr-api/nonapi"]',
    "[dependencies]", sprintf('miniextendr-api = { path = "%s/miniextendr-api" }', repo),
    "[build-dependencies]", sprintf('miniextendr-lint = { path = "%s/miniextendr-lint" }', repo)
  ), file.path(rust, "Cargo.toml"))
  writeLines("fn main() { miniextendr_lint::build_script(); }", file.path(rust, "build.rs"))
  # cargo check never links. Supply a known development header on every host.
  dir.create(file.path(pkg, "include"))
  writeLines(c('#define R_MAJOR "4"', '#define R_MINOR "6.0"'),
             file.path(pkg, "include", "Rversion.h"))
  withr::local_envvar(c(R_HOME = pkg, MINIEXTENDR_LINT = "0"))
  # Assert Rust diagnostics, including ones before the last 20 lines.
  local_mocked_bindings(
    check_result = function(result, context) {
      if (!result$success) stop(paste(result$output, collapse = "\n"))
    },
    .package = "minirextendr"
  )

  set_floor <- function(v) {
    writeLines(c("Package: floorprobe", paste0("Depends: R (>= ", v, ")")),
               file.path(pkg, "DESCRIPTION"))
  }
  check <- function(floor = TRUE, features = "connections") {
    suppressMessages(cargo_check(pkg, features = features, quiet = TRUE, r_floor = floor))
  }
  lib <- file.path(rust, "lib.rs")
  lookup <- "pub use miniextendr_api::sys::R_getVarEx as lookup;"
  newer <- c(DotState = "pub use miniextendr_api::DotState;",
             get_connection = "pub use miniextendr_api::connection::get_connection;",
             state = "pub fn dots(d: &miniextendr_api::LazyDots<'_>) { let _ = d.state(0); }")
  custom <- c("use miniextendr_api::connection::{RConnectionImpl, RCustomConnection};",
              "struct Source; impl RConnectionImpl for Source {}",
              "pub fn build() { RCustomConnection::new().build(Source); }")
  io <- c("use miniextendr_api::connection::RConnectionIo;",
          "pub fn read() { RConnectionIo::new(std::io::empty()).build_read(); }")

  set_floor("4.4")
  writeLines(lookup, lib)
  expect_error(check(), "R_getVarEx")
  set_floor("4.5")
  expect_true(check())
  for (item in names(newer)) {
    writeLines(newer[[item]], lib)
    expect_error(check(), item)
  }
  for (item in list(custom, io)) {
    writeLines(item, lib)
    expect_error(check(), "custom connections need R")
  }
  writeLines(c(custom, io), lib)
  expect_true(check(features = c("connections", "nonapi")))

  set_floor("4.4")
  writeLines(c("#[cfg(r_4_5)]", lookup,
               "#[cfg(r_4_6)] mod newer {", newer, custom, io, "}",
               "#[cfg(not(r_4_6))] pub fn state() {}"), lib)
  expect_true(check())
  writeLines(c('#[cfg(not(all(r_4_5, r_4_6)))] compile_error!("missing package cfgs");',
               lookup, newer, custom, io), lib)
  expect_true(check(floor = FALSE))
  set_floor("4.6")
  expect_true(check())
  set_floor("4.7")
  expect_error(check(), "older than the package's R floor")
})
