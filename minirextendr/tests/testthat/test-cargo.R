# Tests for cargo wrapper functions

test_that("cargo_new validates vcs against its choices", {
  tmp <- tempfile("bad-vcs-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  # An unknown vcs errors immediately: match.arg(vcs) runs before check_rust(),
  # so the diagnostic does not depend on the Rust toolchain being installed.
  expect_error(
    cargo_new(path = tmp, name = "mycrate", vcs = "svn"),
    "should be one of"
  )

  # The default (a missing arg) still resolves to "none": the choices vector
  # lists it first, so match.arg() picks it unchanged.
  expect_identical(eval(formals(cargo_new)$vcs)[[1]], "none")
})

test_that("cargo_add(), cargo_rm() and cargo_update() take the crate first", {
  pkg <- withr::local_tempdir()
  dir.create(file.path(pkg, "src", "rust"), recursive = TRUE)
  writeLines("Package: cratefirst", file.path(pkg, "DESCRIPTION"))
  manifest <- file.path(pkg, "src", "rust", "Cargo.toml")
  writeLines(c("[package]", 'name = "cratefirst"'), manifest)
  usethis::local_project(pkg, force = TRUE, quiet = TRUE)

  ran <- NULL
  local_mocked_bindings(
    check_rust = function(...) invisible(TRUE),
    run_cargo = function(subcommand, args = character(), ...) {
      ran <<- c(subcommand, args[args != "--manifest-path" & basename(args) != "Cargo.toml"])
      stopifnot(any(basename(args) == "Cargo.toml"))
    }
  )

  # The calls of the help pages and of docs/MINIREXTENDR.md.
  suppressMessages(cargo_add("serde", features = "derive"))
  expect_identical(ran, c("add", "--features", "derive", "serde"))
  suppressMessages(cargo_add(c("serde", "serde_json")))
  expect_identical(ran, c("add", "serde", "serde_json"))
  suppressMessages(cargo_rm("serde"))
  expect_identical(ran, c("remove", "serde"))
  suppressMessages(cargo_update("serde", precise = "1.0.193"))
  expect_identical(ran, c("update", "--package", "serde", "--precise", "1.0.193"))
  suppressMessages(cargo_update())
  expect_identical(ran, "update")

  # `path` still selects another package.
  other <- withr::local_tempdir()
  dir.create(file.path(other, "src", "rust"), recursive = TRUE)
  writeLines("Package: other", file.path(other, "DESCRIPTION"))
  writeLines("[package]", file.path(other, "src", "rust", "Cargo.toml"))
  used <- NULL
  local_mocked_bindings(run_cargo = function(subcommand, args = character(), ...) {
    used <<- normalizePath(args[match("--manifest-path", args) + 1L])
  })
  suppressMessages(cargo_add("serde", path = other))
  expect_identical(used, normalizePath(file.path(other, "src", "rust", "Cargo.toml")))
})
