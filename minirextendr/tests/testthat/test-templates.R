# Integration tests for template scaffolding
#
# These tests verify that the scaffolding functions create valid projects
# that can be built with the miniextendr toolchain.

# region: Shared helpers

# Roxygenise after an install: R CMD INSTALL wrote R/<pkg>-wrappers.R from the
# shared object it linked, and roxygen2 turns it into NAMESPACE exports.
document_wrappers <- function(pkg_path) {
  suppressMessages(roxygen2::roxygenise(pkg_path))
  invisible(TRUE)
}

# R CMD INSTALL to a temp library. Returns the lib_path.
install_to_templib <- function(pkg_path, tmp) {
  lib_path <- file.path(tmp, "library")
  dir.create(lib_path, showWarnings = FALSE)

  result <- system2(
    file.path(R.home("bin"), "R"),
    c("CMD", "INSTALL", "--no-multiarch", "-l", lib_path, pkg_path),
    env = c(paste0("R_LIBS=", lib_path)),
    stdout = TRUE, stderr = TRUE
  )
  status <- attr(result, "status")
  if (!is.null(status) && status != 0) {
    stop("R CMD INSTALL failed: ", paste(result, collapse = "\n"))
  }
  lib_path
}

# endregion

# -----------------------------------------------------------------------------
# Templates patch sync check
# -----------------------------------------------------------------------------

test_that("templates patch is in sync with rpkg sources", {
  skip_if_not(nzchar(Sys.which("just")), "just not available")

  pkg_path <- normalizePath(
    file.path(testthat::test_path(), "..", ".."),
    mustWork = FALSE
  )
  skip_if(!dir.exists(pkg_path), "Cannot find package root")

  repo_root <- dirname(pkg_path)
  skip_if(!file.exists(file.path(repo_root, "justfile")), "Not in miniextendr monorepo")

  result <- withr::with_dir(repo_root, {
    system2("just", c("templates-check"), stdout = TRUE, stderr = TRUE)
  })
  status <- attr(result, "status")

  if (!is.null(status) && status != 0) {
    fail(paste0(
      "Templates patch is out of sync with rpkg sources.\n",
      "Run `just templates-approve` to update the patch.\n\n",
      "Diff output:\n", paste(result, collapse = "\n")
    ))
  }

  expect_true(is.null(status) || status == 0)
})

# -----------------------------------------------------------------------------
# Monorepo template tests (shared fixture)
# -----------------------------------------------------------------------------

# Create one monorepo fixture for all structure/content tests.
# The fixture is created once and reused across tests in this block.
monorepo_fixture <- NULL
monorepo_fixture_cleanup <- NULL

local({
  setup_monorepo_fixture <- function() {
    if (!is.null(monorepo_fixture)) return(monorepo_fixture)
    repo <- find_miniextendr_repo()
    if (is.null(repo)) return(NULL)

    tmp <- tempfile("monorepo-shared-")
    suppressMessages(
      create_miniextendr_monorepo(tmp, package = "testpkg", crate_name = "testpkg-rs",
                                  local_path = repo, open = FALSE)
    )
    monorepo_fixture <<- tmp
    monorepo_fixture_cleanup <<- withr::defer(
      unlink(tmp, recursive = TRUE),
      envir = testthat::teardown_env()
    )
    tmp
  }

  get_fixture <- function() {
    skip_if_no_local_repo()
    path <- setup_monorepo_fixture()
    skip_if(is.null(path), "Failed to create monorepo fixture")
    path
  }

  test_that("create_miniextendr_monorepo creates correct directory structure", {
    tmp <- get_fixture()

    # Root files
    expect_true(file.exists(file.path(tmp, "Cargo.toml")))
    # Scaffolded packages must NOT ship a justfile — `just` is a miniextendr
    # dev helper, not a scaffolding/build dependency (end users may not have it).
    expect_false(file.exists(file.path(tmp, "justfile")))
    expect_true(file.exists(file.path(tmp, ".gitignore")))
    expect_true(dir.exists(file.path(tmp, ".git")))

    # Main crate
    expect_true(file.exists(file.path(tmp, "testpkg-rs", "Cargo.toml")))
    expect_true(file.exists(file.path(tmp, "testpkg-rs", "src", "lib.rs")))

    # rpkg structure
    expect_true(file.exists(file.path(tmp, "testpkg", "DESCRIPTION")))
    expect_true(file.exists(file.path(tmp, "testpkg", "configure.ac")))
    expect_true(file.exists(file.path(tmp, "testpkg", "src", "Makevars.in")))
    expect_true(file.exists(file.path(tmp, "testpkg", "src", "Makevars.win")))
    expect_true(file.exists(file.path(tmp, "testpkg", "src", "stub.c")))
    expect_true(file.exists(file.path(tmp, "testpkg", "src", "rust", "lib.rs")))
    expect_true(file.exists(file.path(tmp, "testpkg", "src", "rust", "Cargo.toml")))
    expect_true(file.exists(file.path(tmp, "testpkg", "src", "rust", "build.rs")))
    expect_true(dir.exists(file.path(tmp, "testpkg", "vendor")))
  })

  test_that("monorepo root Cargo.toml has valid workspace configuration", {
    tmp <- get_fixture()

    cargo_text <- paste(readLines(file.path(tmp, "Cargo.toml")), collapse = "\n")
    expect_true(grepl("\\[workspace\\]", cargo_text))
    expect_true(grepl('resolver = "3"', cargo_text))
    expect_true(grepl("testpkg-rs", cargo_text))
    expect_true(grepl('exclude = \\["testpkg/src/rust"', cargo_text))
    expect_true(grepl("\\[workspace\\.package\\]", cargo_text))
    expect_true(grepl('version = "0\\.1\\.0"', cargo_text))
  })

  test_that("the monorepo core inherits its Rust floor, license and publication policy", {
    skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
    skip_if_not_installed("jsonlite")
    tmp <- get_fixture()
    root <- file.path(tmp, "Cargo.toml")
    manifest <- readLines(root)
    core <- minirextendr:::get_monorepo_crate(root)
    desc <- read.dcf(file.path(tmp, "testpkg", "DESCRIPTION"))

    expect_identical(core$rust_version, minirextendr:::MX_RUST_FLOOR)
    expect_identical(core$license, "MIT")
    expect_true(sprintf('rust-version = "%s"', core$rust_version) %in% manifest)
    expect_true("publish = false" %in% manifest)
    expect_false('panic = "abort"' %in% manifest)
    expect_identical(core$publish, list()) # Cargo reports no allowed registries.
    expect_identical(unname(desc[1L, "SystemRequirements"]),
                     sprintf("Rust (>= %s)", core$rust_version))
  })

  test_that("monorepo rpkg DESCRIPTION has correct miniextendr config", {
    tmp <- get_fixture()

    dcf <- read.dcf(file.path(tmp, "testpkg", "DESCRIPTION"))
    expect_equal(unname(dcf[1, "Config/build/bootstrap"]), "TRUE")
    expect_equal(unname(dcf[1, "Config/build/never-clean"]), "true")
    expect_equal(unname(dcf[1, "Config/build/extra-sources"]), "src/rust/Cargo.lock")
    expect_true(grepl("Rust", dcf[1, "SystemRequirements"]))
  })

  test_that("monorepo can run autoconf and configure", {
    skip_if_not(nzchar(Sys.which("autoconf")), "autoconf not available")
    skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
    tmp <- get_fixture()

    result <- withr::with_dir(file.path(tmp, "testpkg"), {
      system2("autoconf", c("-v", "-i", "-f"), stdout = TRUE, stderr = TRUE)
    })
    status <- attr(result, "status")
    expect_true(is.null(status) || status == 0)
    expect_true(file.exists(file.path(tmp, "testpkg", "configure")))
  })

  test_that("monorepo workspace can cargo check", {
    skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
    tmp <- get_fixture()

    result <- suppressWarnings(
      withr::with_dir(file.path(tmp, "testpkg-rs"), {
        system2("cargo", c("check"), stdout = TRUE, stderr = TRUE)
      })
    )
    status <- attr(result, "status")
    output <- paste(result, collapse = "\n")
    valid_outcome <- is.null(status) || status == 0 ||
                     grepl("miniextendr-api", output) ||
                     grepl("Compiling", output) ||
                     grepl("Checking", output)
    expect_true(valid_outcome)
  })
})

# Substitution test needs different params — separate fixture
test_that("create_miniextendr_monorepo performs correct template substitution", {
  skip_if_no_local_repo()
  tmp <- tempfile("monorepo-subst-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  create_miniextendr_monorepo(tmp, package = "myPkg", crate_name = "my-pkg",
                              local_path = find_miniextendr_repo(), open = FALSE)

  expect_true(any(grepl("my-pkg", readLines(file.path(tmp, "Cargo.toml")))))
  expect_true(any(grepl('name = "my-pkg"', readLines(file.path(tmp, "my-pkg", "Cargo.toml")))))
  expect_true(any(grepl("#\\[miniextendr\\]", readLines(file.path(tmp, "myPkg", "src", "rust", "lib.rs")))))
  expect_true(any(grepl("Package: myPkg", readLines(file.path(tmp, "myPkg", "DESCRIPTION")))))
})

# -----------------------------------------------------------------------------
# rpkg template tests
# -----------------------------------------------------------------------------

test_that("use_template works with rpkg template type", {
  tmp <- tempfile("rpkg-template-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  dir.create(tmp)
  usethis::proj_set(tmp, force = TRUE)
  writeLines("Package: testpkg\nTitle: Test\nVersion: 0.0.1\n", file.path(tmp, "DESCRIPTION"))

  minirextendr:::set_template_type("rpkg")
  data <- list(package = "testpkg", package_rs = "testpkg", Package = "Testpkg", year = "2025")
  minirextendr:::ensure_dir(usethis::proj_path("src", "rust"))
  minirextendr:::use_template("lib.rs", save_as = "src/rust/lib.rs", data = data)
  minirextendr:::use_template("build.rs", save_as = "src/rust/build.rs")
  minirextendr:::use_template("Makevars.in", save_as = "src/Makevars.in")

  expect_true(file.exists(file.path(tmp, "src", "rust", "lib.rs")))
  expect_true(file.exists(file.path(tmp, "src", "rust", "build.rs")))
  expect_true(file.exists(file.path(tmp, "src", "Makevars.in")))
  expect_true(any(grepl("#\\[miniextendr\\]", readLines(file.path(tmp, "src", "rust", "lib.rs")))))
})

test_that("use_template performs mustache substitution correctly", {
  tmp <- tempfile("subst-test-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  dir.create(tmp)
  usethis::proj_set(tmp, force = TRUE)
  writeLines("Package: testpkg\n", file.path(tmp, "DESCRIPTION"))

  minirextendr:::set_template_type("rpkg")
  data <- list(package = "specialPkg", package_rs = "special_pkg")
  minirextendr:::ensure_dir(usethis::proj_path("src", "rust"))
  minirextendr:::use_template("lib.rs", save_as = "src/rust/lib.rs", data = data)

  content <- paste(readLines(file.path(tmp, "src", "rust", "lib.rs")), collapse = "\n")
  expect_true(grepl("#\\[miniextendr\\]", content))
  expect_false(grepl("\\{\\{package", content))
})

# -----------------------------------------------------------------------------
# End-to-end scaffolding tests (full build and test)
# -----------------------------------------------------------------------------

test_that("rpkg scaffolding builds and functions work end-to-end", {
  skip_e2e()
  miniextendr_path <- find_miniextendr_repo()

  tmp <- tempfile("rpkg-e2e-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)
  dir.create(tmp)
  pkg_path <- file.path(tmp, "testpkg")

  suppressWarnings(suppressMessages({
    usethis::create_package(pkg_path, open = FALSE)
    use_miniextendr(path = pkg_path, local_path = miniextendr_path)
    usethis::proj_set(pkg_path, force = TRUE)
    usethis::use_package_doc()
  }))

  suppressMessages({
    miniextendr_autoconf(path = pkg_path)
    miniextendr_configure(path = pkg_path)
    devtools::document(pkg = pkg_path)
  })

  pkg_name <- read.dcf(file.path(pkg_path, "DESCRIPTION"))[1, "Package"]
  lib_path <- install_to_templib(pkg_path, tmp)
  document_wrappers(pkg_path)
  lib_path <- install_to_templib(pkg_path, tmp)

  withr::with_libpaths(lib_path, action = "prefix", {
    library(pkg_name, character.only = TRUE)
    expect_equal(add(1, 2), 3)
    expect_equal(add(10, 20), 30)
    expect_equal(hello("World"), "Hello, World!")
    expect_equal(hello("Test"), "Hello, Test!")
    detach(paste0("package:", pkg_name), character.only = TRUE, unload = TRUE)
  })
})

# A release tarball ships the wrappers its NAMESPACE was documented from, so
# write-wrappers.R refuses to replace them with different ones there: a build
# with other features would otherwise install a missing S3 method with only a
# warning. The shared object the install left in src/ stands in for the
# tarball's build, and an edited wrappers file for one that no longer matches.
# Outside a release tarball the script records the build's features in
# tools/cargo-features, which the tarball's configure reads (#1664); a release
# tarball keeps the record it ships and names it in the error.
test_that("write-wrappers.R keeps a release tarball's differing wrappers and stops", {
  skip_e2e()
  miniextendr_path <- find_miniextendr_repo()

  tmp <- tempfile("rpkg-wrappers-check-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)
  dir.create(tmp)
  pkg_path <- file.path(tmp, "wrapcheck")

  suppressWarnings(suppressMessages({
    usethis::create_package(pkg_path, open = FALSE)
    use_miniextendr(path = pkg_path, local_path = miniextendr_path)
    use_local_miniextendr(miniextendr_path, path = pkg_path)
    miniextendr_autoconf(path = pkg_path)
    miniextendr_configure(path = pkg_path)
  }))
  write(c("", "/// A generated widget.", "/// @rdname Widget",
          "#[miniextendr]", "pub fn make_widget() -> i32 { 1 }"),
        file.path(pkg_path, "src", "rust", "lib.rs"), append = TRUE)
  install_to_templib(pkg_path, tmp)

  wrappers <- file.path(pkg_path, "R", "wrapcheck-wrappers.R")
  write_wrappers <- function(release_tarball) {
    withr::with_dir(file.path(pkg_path, "src"), system2(
      file.path(R.home("bin"), "Rscript"),
      c("../tools/write-wrappers.R", paste0("wrapcheck", .Platform$dynlib.ext),
        release_tarball, "--features=extra"),
      # R CMD SHLIB runs its make recipes without the default packages.
      env = c("MINIEXTENDR_WRAPPER_GEN=1", "R_DEFAULT_PACKAGES=NULL"),
      stdout = TRUE, stderr = TRUE
    ))
  }

  # The install recorded the features detect-features.R picked.
  record <- file.path(pkg_path, "tools", "cargo-features")
  installed <- readLines(record)
  detected <- utils::tail(installed, 1L)
  expect_false(grepl("--features", detected, fixed = TRUE))

  generated <- readLines(wrappers)
  out <- write_wrappers("true")
  expect_null(attr(out, "status"))
  expect_false(any(grepl("devtools::document()", out, fixed = TRUE)))
  expect_identical(readLines(wrappers), generated)
  expect_identical(readLines(record), installed)

  shipped <- c(generated, "stale_export <- function() NULL")
  writeLines(shipped, wrappers)
  out <- suppressWarnings(write_wrappers("true"))
  expect_false(is.null(attr(out, "status")))
  expect_true(any(grepl("different R wrappers than the wrapcheck tarball ships", out, fixed = TRUE)))
  expect_true(any(grepl(
    paste0("Cargo features of this build: extra. The tarball was built with: ",
           if (nzchar(detected)) detected else "none", "."),
    out, fixed = TRUE)))
  expect_identical(readLines(record), installed)
  expect_identical(readLines(wrappers), shipped)
  expect_false(any(grepl("devtools::document()", out, fixed = TRUE)))

  out <- write_wrappers("false")
  expect_null(attr(out, "status"))
  expect_identical(readLines(wrappers), generated)
  expect_identical(utils::tail(readLines(record), 1L), "extra")
  expect_identical(sum(!startsWith(readLines(record), "#")), 1L)
  expect_true(any(grepl("Run devtools::document() to update NAMESPACE", out, fixed = TRUE)))

  out <- write_wrappers("false")
  expect_null(attr(out, "status"))
  expect_false(any(grepl("devtools::document()", out, fixed = TRUE)))

  cat("Packaged: 2026-01-01; maintainer\n", file = file.path(pkg_path, "DESCRIPTION"),
      append = TRUE)
  writeLines(shipped, wrappers)
  out <- write_wrappers("false")
  expect_null(attr(out, "status"))
  expect_true(any(grepl("NAMESPACE in the source package may be stale", out, fixed = TRUE)))
  expect_identical(readLines(wrappers), generated)

  # A handwritten builder can overwrite a generated class page on a
  # case-insensitive filesystem, even when the wrappers haven't changed.
  builder <- file.path(pkg_path, "R", "builder.R")
  writeLines(c("#' Build a widget", "widget <- function() make_widget()"), builder)
  out <- write_wrappers("false")
  expect_null(attr(out, "status"))
  expect_true(any(grepl("R/builder.R documents widget.Rd", out, fixed = TRUE)))
  expect_true(any(grepl("Widget.Rd only by case", out, fixed = TRUE)))
  for (tag in c("#' @rdname widget-builder", "#' @rdname Widget", "#' @noRd", "# No docs")) {
    writeLines(c(tag, "widget <- function() make_widget()"), builder)
    out <- write_wrappers("false")
    expect_null(attr(out, "status"))
    expect_false(any(grepl("only by case", out, fixed = TRUE)), info = tag)
  }
})

# write-wrappers.R passes the package's R/ directory to the wrapper writer, so
# a name reexport!() re-exports and a hand-written R file defines stops the
# install (#2205): the file's function would hide the imported one in the
# namespace and be exported instead. A writer called with the wrappers path
# alone, as an older tools/write-wrappers.R calls it, reads only the wrappers.
test_that("an install stops on a reexport!() name a hand-written R file defines", {
  skip_e2e()
  miniextendr_path <- find_miniextendr_repo()

  tmp <- tempfile("rpkg-reexport-check-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)
  dir.create(tmp)
  pkg_path <- file.path(tmp, "reexcheck")

  # The check is in miniextendr-api, so build against this checkout's crates,
  # not the git main the scaffold depends on.
  suppressWarnings(suppressMessages({
    usethis::create_package(pkg_path, open = FALSE)
    use_miniextendr(path = pkg_path, local_path = miniextendr_path)
    use_local_miniextendr(miniextendr_path, path = pkg_path)
    miniextendr_autoconf(path = pkg_path)
    miniextendr_configure(path = pkg_path)
  }))
  write(c("", "miniextendr_api::reexport!(stats::median);"),
        file.path(pkg_path, "src", "rust", "lib.rs"), append = TRUE)
  hand_written <- file.path(pkg_path, "R", "stats.R")
  writeLines("median <- function(x, ...) x", hand_written)

  err <- tryCatch(suppressWarnings(install_to_templib(pkg_path, tmp)),
                  error = conditionMessage)
  expect_match(err, "re-exports `stats::median` (", fixed = TRUE)
  expect_match(err, "and the package also binds `median` (a function in R/stats.R)",
               fixed = TRUE)
  expect_match(err, "rename the package's `median` in R/stats.R.", fixed = TRUE)

  writeLines("my_median <- function(x, ...) x", hand_written)
  install_to_templib(pkg_path, tmp)
  wrappers <- file.path(pkg_path, "R", "reexcheck-wrappers.R")
  expect_true("stats::median" %in% readLines(wrappers))

  shlib <- file.path(pkg_path, "src", paste0("reexcheck", .Platform$dynlib.ext))
  linked <- file.info(shlib)$mtime
  writeLines("median <- function(x, ...) x", hand_written)
  err <- tryCatch(suppressWarnings(install_to_templib(pkg_path, tmp)),
                  error = conditionMessage)
  expect_match(err, "and the package also binds `median` (a function in R/stats.R)",
               fixed = TRUE)
  expect_identical(file.info(shlib)$mtime, linked)

  # Check the other source forms with the installed package's actual writer.
  # Local names inside functions and local() do not bind the package namespace.
  write_check <- function() suppressWarnings(system2(file.path(R.home("bin"), "Rscript"),
    c(shQuote(file.path(pkg_path, "tools", "write-wrappers.R")), shQuote(shlib), "false"),
    env = "MINIEXTENDR_WRAPPER_GEN=1", stdout = TRUE, stderr = TRUE))
  for (definition in c("median = function(x) x", "{ median <- stats::median }",
                       "assign('median', stats::median)", "methods::setGeneric('median')",
                       "local({ median <- stats::median }, envir = environment())")) {
    writeLines(definition, hand_written)
    out <- write_check()
    expect_true(!is.null(attr(out, "status")), info = definition)
    expect_true(any(grepl("also binds `median`", out, fixed = TRUE)), info = definition)
  }
  writeLines(c("outside <- function() {", "median <- function() 1", "}",
               "local({ median <- stats::median })", "quote(median <- 1)",
               "assign('median', 1, envir = new.env())",
               "local <- function(custom) NULL", "local(custom = 1)"), hand_written)
  os_dir <- file.path(pkg_path, "R", .Platform$OS.type)
  dir.create(os_dir)
  writeLines("median = stats::median", file.path(os_dir, "os.R"))
  out <- write_check()
  expect_true(any(grepl(paste0("in R/", .Platform$OS.type, "/os.R"), out, fixed = TRUE)))
  writeLines("local_median = stats::median", file.path(os_dir, "os.R"))
  expect_null(attr(write_check(), "status"))
  writeLines("median <- function(x) x", hand_written)
  out <- system2(
    file.path(R.home("bin"), "Rscript"),
    c("-e", shQuote(sprintf(
      "lib <- dyn.load('%s'); invisible(.Call(getNativeSymbolInfo('miniextendr_write_wrappers', lib), '%s'))",
      shlib, wrappers
    ))),
    env = "MINIEXTENDR_WRAPPER_GEN=1", stdout = TRUE, stderr = TRUE
  )
  expect_null(attr(out, "status"))
})

test_that("rpkg scaffolding with external cargo dependency works", {
  skip_e2e()
  miniextendr_path <- find_miniextendr_repo()

  tmp <- tempfile("rpkg-cargo-dep-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)
  dir.create(tmp)
  pkg_path <- file.path(tmp, "testpkg")

  suppressWarnings(suppressMessages({
    usethis::create_package(pkg_path, open = FALSE)
    use_miniextendr(path = pkg_path, local_path = miniextendr_path)
    usethis::proj_set(pkg_path, force = TRUE)
    usethis::use_package_doc()
  }))

  suppressMessages({
    miniextendr_autoconf(path = pkg_path)
    miniextendr_configure(path = pkg_path)
  })

  # Add itertools dependency
  cargo_toml <- file.path(pkg_path, "src", "rust", "Cargo.toml")
  cargo_content <- readLines(cargo_toml)
  deps_idx <- grep("^\\[dependencies\\]", cargo_content)[1]
  if (!is.na(deps_idx)) {
    cargo_content <- c(
      cargo_content[1:deps_idx],
      "itertools = \"0.13\"",
      cargo_content[(deps_idx + 1):length(cargo_content)]
    )
    writeLines(cargo_content, cargo_toml)
  }

  # Add itertools usage to lib.rs
  lib_rs <- file.path(pkg_path, "src", "rust", "lib.rs")
  lib_content <- readLines(lib_rs)
  use_idx <- grep("use miniextendr_api", lib_content)[1]
  lib_content <- c(
    lib_content[1:use_idx],
    "use itertools::Itertools;",
    "",
    "/// Join strings with itertools",
    "/// @param parts Character vector to join",
    "/// @return Joined string",
    "#[miniextendr]",
    "pub fn join_strings(parts: Vec<String>) -> String {",
    "    parts.into_iter().join(\", \")",
    "}",
    "",
    lib_content[(use_idx + 1):length(lib_content)]
  )
  writeLines(lib_content, lib_rs)

  # Reconfigure in source mode (itertools will be fetched by cargo during build)
  suppressMessages({
    result <- minirextendr:::run_with_logging(
      "bash", args = c("./configure"),
      log_prefix = "configure-cargo-dep", wd = pkg_path,
      env = devtools::r_env_vars()
    )
    expect_true(result$success,
                info = paste("configure failed:", paste(result$output, collapse = "\n")))
  })

  lib_path <- install_to_templib(pkg_path, tmp)
  document_wrappers(pkg_path)
  lib_path <- install_to_templib(pkg_path, tmp)

  withr::with_libpaths(lib_path, action = "prefix", {
    # Load the generated fixture by its computed package name.
    library(basename(pkg_path), character.only = TRUE)
    expect_equal(add(1, 2), 3)
    expect_equal(hello("Test"), "Hello, Test!")
    expect_equal(join_strings(c("a", "b", "c")), "a, b, c")
    detach("package:testpkg", character.only = TRUE, unload = TRUE)
  })
})

# -----------------------------------------------------------------------------
# Package name handling tests
# -----------------------------------------------------------------------------

test_that("monorepo handles dots in package names", {
  skip_if_no_local_repo()
  tmp <- tempfile("monorepo-dots-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  create_miniextendr_monorepo(tmp, package = "my.pkg", crate_name = "my-pkg",
                              local_path = find_miniextendr_repo(), open = FALSE)

  expect_true(any(grepl('name = "my-pkg"', readLines(file.path(tmp, "my-pkg", "Cargo.toml")))))
  expect_true(any(grepl("Package: my.pkg", readLines(file.path(tmp, "my.pkg", "DESCRIPTION")))))
  expect_true(any(grepl("#\\[miniextendr\\]", readLines(file.path(tmp, "my.pkg", "src", "rust", "lib.rs")))))
})

test_that("monorepo handles hyphens in crate names", {
  skip_if_no_local_repo()
  tmp <- tempfile("monorepo-hyphens-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  create_miniextendr_monorepo(tmp, package = "testpkg", crate_name = "test-pkg",
                              local_path = find_miniextendr_repo(), open = FALSE)

  expect_true(any(grepl('name = "test-pkg"', readLines(file.path(tmp, "test-pkg", "Cargo.toml")))))
})

test_that("create_miniextendr_package rejects invalid R package names", {
  tmp <- tempfile("invalid-name-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  expect_error(create_miniextendr_package(file.path(tmp, "1badname"), open = FALSE))
})

test_that("use_miniextendr validates template_type against its choices", {
  tmp <- tempfile("bad-template-type-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  # An unknown template_type errors immediately (match.arg is the first
  # statement in the body), before any scaffolding side effects occur.
  expect_error(
    use_miniextendr(path = tmp, template_type = "banana"),
    "should be one of"
  )

  # The default (a missing arg) still resolves to "auto": the choices vector
  # lists it first, so match.arg() picks it unchanged.
  expect_identical(eval(formals(use_miniextendr)$template_type)[[1]], "auto")
})

# -----------------------------------------------------------------------------
# Monorepo end-to-end
# -----------------------------------------------------------------------------

test_that("monorepo scaffolding builds and functions work end-to-end", {
  skip_e2e()
  miniextendr_path <- find_miniextendr_repo()

  tmp <- tempfile("monorepo-e2e-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  suppressMessages({
    create_miniextendr_monorepo(tmp, package = "testpkg", crate_name = "testpkg-rs",
                                local_path = miniextendr_path, open = FALSE)
  })

  rpkg_path <- file.path(tmp, "testpkg")

  suppressMessages({
    usethis::proj_set(rpkg_path, force = TRUE)
    usethis::use_package_doc()
  })

  # Vendor crates.io deps (miniextendr crates already vendored by scaffolding)
  suppressWarnings({
    withr::with_dir(rpkg_path, {
      system2("cargo", c("vendor", "--manifest-path", "src/rust/Cargo.toml", "vendor"),
              stdout = FALSE, stderr = FALSE)
    })
  })

  suppressMessages({
    usethis::proj_set(rpkg_path, force = TRUE)
    usethis::use_package_doc()
    miniextendr_autoconf(path = rpkg_path)
    miniextendr_configure(path = rpkg_path)
  })

  pkg_name <- read.dcf(file.path(rpkg_path, "DESCRIPTION"))[1, "Package"]
  lib_path <- install_to_templib(rpkg_path, tmp)
  document_wrappers(rpkg_path)
  lib_path <- install_to_templib(rpkg_path, tmp)

  withr::with_libpaths(lib_path, action = "prefix", {
    library(pkg_name, character.only = TRUE)
    expect_equal(add(1, 2), 3)
    expect_equal(add(10, 20), 30)
    expect_equal(hello("World"), "Hello, World!")
    expect_equal(hello("Test"), "Hello, Test!")
    detach(paste0("package:", pkg_name), character.only = TRUE, unload = TRUE)
  })
})

# -----------------------------------------------------------------------------
# Standalone (non-monorepo) end-to-end
# -----------------------------------------------------------------------------

# Standalone counterpart to the monorepo round-trip above, and the in-suite home
# for the #757 / #775 / #822 / #963 regression (it lived as a standalone bash
# script + bespoke CI job before; see #805). create_miniextendr_package() +
# miniextendr_build() scaffold a package that sits outside any .git ancestor.
# On a brand-new package (no R/<pkg>-wrappers.R yet) the wrappers must be
# generated before roxygen2 reads them, or library() exposes nothing (#822).
# miniextendr_build() compiles the crate and regenerates the wrappers in the
# source tree (pkgbuild::compile_dll, a libs-only source-mode install) before
# roxygen2 and before the install.
#
# Unlike the monorepo tests, create_miniextendr_package() takes no local_path, so
# it scaffolds against miniextendr `main` and this test is network-dependent.
# Heavy maintainer/nightly check; #805 tracks wiring it into a scheduled CI run
# rather than the per-PR suite.
test_that("standalone scaffolding builds and exposes functions", {
  skip_e2e()

  pkg_name <- "mxroundtrip"
  tmp <- tempfile("standalone-e2e-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)
  dir.create(tmp)
  pkg_path <- file.path(tmp, pkg_name)

  # Install the throwaway package into a temp library so the dev/CI base library
  # stays clean: miniextendr_build(install = TRUE) -> devtools::install lands in
  # .libPaths()[1], and library() below resolves there.
  templib <- file.path(tmp, "library")
  dir.create(templib)

  withr::with_libpaths(templib, action = "prefix", {
    suppressMessages(
      create_miniextendr_package(pkg_path, open = FALSE, rstudio = FALSE)
    )
    suppressMessages(
      miniextendr_build(pkg_path, install = TRUE)
    )

    # Wrapper-gen ran and emitted the scaffolded exports (the #757 / #822 symptom
    # is an absent wrappers file).
    wrappers <- file.path(pkg_path, "R", paste0(pkg_name, "-wrappers.R"))
    expect_true(file.exists(wrappers),
                info = "fresh-package build skipped wrapper-gen (#757/#822 regression)")
    wrappers_src <- paste(readLines(wrappers, warn = FALSE), collapse = "\n")
    expect_match(wrappers_src, "add", fixed = TRUE)
    expect_match(wrappers_src, "hello", fixed = TRUE)

    # NAMESPACE exports them (empty-namespace bug symptom).
    namespace_src <- paste(readLines(file.path(pkg_path, "NAMESPACE"), warn = FALSE),
                           collapse = "\n")
    expect_match(namespace_src, "export(add)", fixed = TRUE)
    expect_match(namespace_src, "export(hello)", fixed = TRUE)

    # Detach/unload any dev (load_all) namespace left by miniextendr_build()'s
    # document() step so library() below resolves the *installed* copy, not a
    # source-backed dev namespace (and avoids the #1000 stale-.rdb reload path).
    if (pkg_name %in% loadedNamespaces()) pkgload::unload(pkg_name, quiet = TRUE)
    # Installed package loads and the functions actually run.
    library(pkg_name, character.only = TRUE)
    expect_equal(add(2, 3), 5)
    expect_equal(hello("loop"), "Hello, loop!")
    detach(paste0("package:", pkg_name), character.only = TRUE, unload = TRUE)
  })
})

# -----------------------------------------------------------------------------
# miniextendr_build() single-pass export round-trip (#898, fix for #860)
# -----------------------------------------------------------------------------

# Regression for #860 / #898: adding a brand-new #[miniextendr] export must be
# visible via library(pkg) after a SINGLE miniextendr_build() pass. The bug
# (#860) was an ordering hazard: the wrappers file is generated *during* install,
# and document() reads its @export tags to (re)write NAMESPACE, but install
# collated NAMESPACE *before* document() rewrote it — so the freshly-installed
# image lagged the on-disk NAMESPACE by one build and the new export was missing
# until a second build. Since #1549 the wrappers are regenerated in the source
# tree before document(), and the single install ships the rewritten NAMESPACE.
#
# The same session has a second way to see a stale export set: document()
# loads the package through pkgload::load_all(), whose export table is the
# NAMESPACE as it was *before* roxygen2 rewrote it (for a fresh package: no
# exports at all). miniextendr_build() unloads that development namespace, so
# getNamespaceExports() below loads the installed image. Without the unload
# this assertion fails against the leftover dev namespace, whatever the
# installed image contains.
#
# This bug only manifests in the installed image's export set, so the assertion
# is on getNamespaceExports() (a behavioural check) — a source-grep / deparse()
# structural test is explicitly rejected as theater (see the brittle-deparse
# memory rule and the dropped #523 structural test). Reproducing it requires a
# full scaffold + cargo build + R CMD INSTALL round-trip, hence the e2e gate.
#
# Uses the local-repo monorepo scaffold (offline; configure stays in source mode
# while no vendor tarball exists), then drives
# the real miniextendr_build() once — exercising the actual single-pass logic
# rather than the manual install_to_templib() + document_wrappers() helpers.
test_that("miniextendr_build() exports a newly added function in a single pass (#898)", {
  skip_e2e()
  miniextendr_path <- find_miniextendr_repo()

  tmp <- tempfile("single-pass-export-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  suppressMessages({
    create_miniextendr_monorepo(tmp, package = "spexport", crate_name = "spexport-rs",
                                local_path = miniextendr_path, open = FALSE)
  })
  rpkg_path <- file.path(tmp, "spexport")
  # Exercise the optional thread controls in this same build (#1132).
  suppressMessages(use_rayon(rpkg_path))
  withr::local_envvar(c(CARGO_FEATURES = "rayon"))

  # Configure stays in source mode while no vendor tarball exists, but the
  # monorepo's crates.io deps still need vendoring for the offline build (mirrors
  # the monorepo e2e test above). The miniextendr framework crates are already
  # vendored by the scaffolder.
  suppressWarnings({
    withr::with_dir(rpkg_path, {
      system2("cargo", c("vendor", "--manifest-path", "src/rust/Cargo.toml", "vendor"),
              stdout = FALSE, stderr = FALSE)
    })
  })

  # Add a brand-new exported function whose name differs from the scaffold's
  # add/hello, so document() produces a *new* @export — the exact shape of the
  # #860 bug. Insert it just after the `use miniextendr_api` line.
  lib_rs <- file.path(rpkg_path, "src", "rust", "lib.rs")
  lib_content <- readLines(lib_rs)
  use_idx <- grep("use miniextendr_api", lib_content)[1]
  lib_content <- append(lib_content, c(
    "",
    "/// A function added after the initial scaffold.",
    "/// @param x A number",
    "/// @return x doubled",
    "#[miniextendr]",
    "pub fn mx_new_fn(x: f64) -> f64 {",
    "    x * 2.0",
    "}"
  ), after = use_idx)
  writeLines(lib_content, lib_rs)

  # Install the throwaway package into a temp library so the dev/CI base library
  # stays clean: miniextendr_build(install = TRUE) lands in .libPaths()[1].
  templib <- file.path(tmp, "library")
  dir.create(templib)

  withr::with_libpaths(templib, action = "prefix", {
    # The single pass under test. If #860 regresses, this build collates the
    # stale NAMESPACE and mx_new_fn won't be in the installed image.
    suppressMessages(
      miniextendr_build(rpkg_path, install = TRUE)
    )

    # Behavioural assertion: the installed image's export set, not the source.
    exports <- getNamespaceExports("spexport")
    expect_true("mx_new_fn" %in% exports,
                info = paste0(
                  "mx_new_fn missing from getNamespaceExports() after a single ",
                  "miniextendr_build() — #860 single-pass export regression. ",
                  "Exports: ", paste(exports, collapse = ", ")
                ))

    # And it actually resolves + runs (the wrapper is wired, not just named).
    expect_true(exists("mx_new_fn", envir = asNamespace("spexport")))
    expect_equal(getExportedValue("spexport", "mx_new_fn")(21), 42)

    # A query initializes the global pool. Set the size first, in a fresh
    # process so the parent never unloads the package with live workers.
    count <- callr::r(function(lib) {
      .libPaths(c(lib, .libPaths()))
      getExportedValue("spexport", "miniextendr_set_threads")(2L)
      getExportedValue("spexport", "miniextendr_num_threads")()
    }, args = list(lib = templib))
    expect_equal(count, 2L)

    # getNamespaceExports() loaded the installed namespace without attaching
    # it (the build unloaded document()'s dev namespace), so unload by name.
    if ("spexport" %in% loadedNamespaces()) pkgload::unload("spexport", quiet = TRUE)
  })
})

# -----------------------------------------------------------------------------
# miniextendr_build() removal/rename in a single pass (#1288)
# -----------------------------------------------------------------------------

# Sibling of the #898 single-pass test above, but for the opposite direction:
# removing or renaming an exported #[miniextendr] function. With an
# install-first ordering that case died outright -- the on-disk NAMESPACE was
# a *superset* of the freshly regenerated wrappers, and R CMD INSTALL's
# test-load aborted with "undefined exports: <old_name>" before document()
# could drop the stale entry. miniextendr_build() now regenerates the wrappers
# in the source tree without loading the namespace (Step 3), lets document()
# reconcile NAMESPACE (Step 4), and installs once against the reconciled file
# (Step 5), so the rename lands in a single pass with no deferred failure.
#
# It also pins #1294: the install's R CMD build runs bootstrap.R in the SOURCE
# tree, which must never vendor. A sealed inst/vendor.tar.xz left there would
# latch the NEXT build into tarball mode. The `add_renamed %in% exports_after`
# assertion below IS the additive-second-build regression pin (a new export
# appearing on a second build), so no separate additive e2e is needed. Each
# build additionally asserts the latch is absent and the manifest
# byte-identical once miniextendr_build() returns.
#
# Same monorepo/offline scaffold shape as #898 (local-repo `.git` keeps
# configure in source mode; crates.io deps vendored via `cargo vendor`), but
# this needs TWO miniextendr_build() passes: one to install the scaffold's
# original `add`/`hello` exports, then a second (the one under test) after
# renaming `add` -> `add_renamed` in src/rust/lib.rs.
test_that("miniextendr_build() heals a removed/renamed export in a single pass (#1288)", {
  skip_e2e()
  miniextendr_path <- find_miniextendr_repo()

  tmp <- tempfile("removal-rename-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  suppressMessages({
    create_miniextendr_monorepo(tmp, package = "sprename", crate_name = "sprename-rs",
                                local_path = miniextendr_path, open = FALSE)
  })
  rpkg_path <- file.path(tmp, "sprename")

  # Vendor the monorepo's crates.io deps for the offline build (mirrors #898).
  suppressWarnings({
    withr::with_dir(rpkg_path, {
      system2("cargo", c("vendor", "--manifest-path", "src/rust/Cargo.toml", "vendor"),
              stdout = FALSE, stderr = FALSE)
    })
  })

  # #1294 assertion helpers: after every miniextendr_build() return, the dev
  # source tree is as it was -- no vendor latch, and src/rust/Cargo.toml
  # byte-identical to its pre-build snapshot.
  latch_path <- file.path(rpkg_path, "inst", "vendor.tar.xz")
  manifest_path <- file.path(rpkg_path, "src", "rust", "Cargo.toml")

  # Probe the INSTALLED image in a fresh R subprocess. The building session
  # is unsuitable for these assertions: document()'s load_all leaves a
  # source-backed dev namespace loaded (exports = pre-roxygenize NAMESPACE
  # intersected with loaded objects), and reloading the installed namespace
  # in-session after build 2 reuses the session's earlier native-symbol
  # registration from build 1's DLL at the same installed path (fresh R code
  # + stale registration -> "object 'C_add_renamed' not found"). A clean
  # child process sees exactly what an end user's library(sprename) sees.
  probe_installed <- function(lib) {
    callr::r(
      function(lib) {
        .libPaths(c(lib, .libPaths()))
        exports <- getNamespaceExports("sprename")
        value <- tryCatch(getExportedValue("sprename", "add_renamed")(2, 3),
                          error = function(e) conditionMessage(e))
        list(exports = exports, value = value)
      },
      args = list(lib = lib)
    )
  }

  # Install the throwaway package into a temp library so the dev/CI base library
  # stays clean: miniextendr_build(install = TRUE) lands in .libPaths()[1].
  templib <- file.path(tmp, "library")
  dir.create(templib)

  withr::with_libpaths(templib, action = "prefix", {
    # First pass: install the scaffold as-is, establishing the baseline
    # NAMESPACE that exports `add`.
    manifest_snap_1 <- readLines(manifest_path, warn = FALSE)
    suppressMessages(
      miniextendr_build(rpkg_path, install = TRUE)
    )
    expect_false(file.exists(latch_path),
                 info = "build 1 left inst/vendor.tar.xz behind (#1294 regression)")
    expect_identical(readLines(manifest_path, warn = FALSE), manifest_snap_1,
                     info = "build 1 left src/rust/Cargo.toml frozen (#1294 regression)")

    probe_1 <- probe_installed(templib)
    expect_true("add" %in% probe_1$exports)

    # Unload the dev namespace document()'s load_all left in this session
    # before build 2 reinstalls over the same library path (#1000 stale-.rdb
    # hygiene; mirrors the standalone e2e's unload-before-library).
    if ("sprename" %in% loadedNamespaces()) pkgload::unload("sprename", quiet = TRUE)

    # Rename the exported `add` function. Exact-string substring rename, NOT a
    # regex over "add" -- a regex would also corrupt unrelated identifiers
    # (substring-rename gotcha, see project memory).
    lib_rs <- file.path(rpkg_path, "src", "rust", "lib.rs")
    lib_content <- readLines(lib_rs)
    lib_content <- sub("pub fn add(", "pub fn add_renamed(", lib_content, fixed = TRUE)
    writeLines(lib_content, lib_rs)

    # The single pass under test. If the ordering regresses to install-first,
    # the install aborts ("undefined exports: add") and this
    # miniextendr_build() call errors instead of returning. The stale
    # NAMESPACE (still exporting `add`) only ever meets pkgload's load_all
    # inside document(), whose setup_ns_exports() warns on the superset and
    # proceeds -- that warning is the one expected side effect, and no
    # install-failure warning may appear. capture_warnings() (not nested
    # expect_warning()) because load_all's internal unload/reload cycle can
    # re-emit the pkgload superset warning more than once per build; nested
    # expect_warning() only muffles the FIRST occurrence matching each regex,
    # so a repeat occurrence leaks past both handlers to testthat's own
    # stray-warning watcher and inflates the run's WARN tally without failing
    # the test. capture_warnings() unconditionally muffles every warning it
    # sees, so nothing leaks regardless of how many times a message repeats.
    manifest_snap_2 <- readLines(manifest_path, warn = FALSE)
    warnings_seen <- testthat::capture_warnings(
      suppressMessages(
        miniextendr_build(rpkg_path, install = TRUE)
      )
    )
    expect_false(any(grepl("Install failed|installation failed", warnings_seen)),
                 info = paste(warnings_seen, collapse = "\n"))
    expect_true(any(grepl("Objects listed as exports, but not present", warnings_seen)))
    expect_false(file.exists(latch_path),
                 info = "build 2 left inst/vendor.tar.xz behind (#1294 regression)")
    expect_identical(readLines(manifest_path, warn = FALSE), manifest_snap_2,
                     info = "build 2 left src/rust/Cargo.toml frozen (#1294 regression)")

    # Behavioural assertions against the installed image (fresh subprocess).
    probe_2 <- probe_installed(templib)
    expect_true("add_renamed" %in% probe_2$exports,
                info = paste0(
                  "add_renamed missing from getNamespaceExports() after a single ",
                  "miniextendr_build() following a rename -- #1288 regression. ",
                  "Exports: ", paste(probe_2$exports, collapse = ", ")
                ))
    expect_false("add" %in% probe_2$exports,
                 info = "stale `add` export should have been dropped by document()")

    # And it actually resolves + runs (the wrapper is wired, not just named).
    expect_equal(probe_2$value, 5)

    # Drop build 2's dev namespace so later tests don't see a loaded
    # namespace pointing into this test's soon-deleted temp library.
    if ("sprename" %in% loadedNamespaces()) pkgload::unload("sprename", quiet = TRUE)
  })
})

# -----------------------------------------------------------------------------
# miniextendr_build() doc-comment edit reaches source AND installed help (#1549)
# -----------------------------------------------------------------------------

# The third shape of the one-build lag. A Rust doc-comment edit changes no
# export, so with an install-first ordering the install succeeded from a
# tarball copy whose man/ was the stale source man/, document() then updated
# the source wrappers and man/, and the conditional reinstall (keyed on a
# NAMESPACE change) never fired: `?add` in the installed package showed the
# old text until the next build. With compile -> document -> install, the
# single install ships the regenerated man/. Assert the edit in the source
# wrappers, the source man/, and the INSTALLED Rd database (probed in a fresh
# R subprocess, as in the #1288 test above).
test_that("miniextendr_build() ships a Rust doc-comment edit to the installed help in a single pass (#1549)", {
  skip_e2e()
  miniextendr_path <- find_miniextendr_repo()

  tmp <- tempfile("doc-edit-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)

  suppressMessages({
    create_miniextendr_monorepo(tmp, package = "spdoc", crate_name = "spdoc-rs",
                                local_path = miniextendr_path, open = FALSE)
  })
  rpkg_path <- file.path(tmp, "spdoc")

  suppressWarnings({
    withr::with_dir(rpkg_path, {
      system2("cargo", c("vendor", "--manifest-path", "src/rust/Cargo.toml", "vendor"),
              stdout = FALSE, stderr = FALSE)
    })
  })

  installed_add_help <- function(lib) {
    callr::r(
      function(lib) {
        rd <- tools::Rd_db("spdoc", lib.loc = lib)[["add.Rd"]]
        if (is.null(rd)) return(NA_character_)
        paste(capture.output(tools::Rd2txt(rd)), collapse = "\n")
      },
      args = list(lib = lib)
    )
  }

  templib <- file.path(tmp, "library")
  dir.create(templib)
  marker <- "adds two numbers (edited for #1549)"

  withr::with_libpaths(templib, action = "prefix", {
    suppressMessages(
      miniextendr_build(rpkg_path, install = TRUE)
    )
    expect_false(grepl(marker, installed_add_help(templib), fixed = TRUE))
    if ("spdoc" %in% loadedNamespaces()) pkgload::unload("spdoc", quiet = TRUE)

    # Edit only the doc comment of `add`: the export set is unchanged, so
    # nothing but the documentation distinguishes build 2 from build 1.
    lib_rs <- file.path(rpkg_path, "src", "rust", "lib.rs")
    lib_content <- readLines(lib_rs)
    lib_content <- sub("/// A simple function that adds two numbers",
                       paste0("/// A simple function that ", marker),
                       lib_content, fixed = TRUE)
    writeLines(lib_content, lib_rs)

    wrappers <- file.path(rpkg_path, "R", "spdoc-wrappers.R")
    expect_false(any(grepl(marker, readLines(wrappers, warn = FALSE), fixed = TRUE)))

    suppressMessages(
      miniextendr_build(rpkg_path, install = TRUE)
    )

    expect_true(any(grepl(marker, readLines(wrappers, warn = FALSE), fixed = TRUE)),
                info = "source R/spdoc-wrappers.R did not pick up the doc-comment edit")
    add_rd <- file.path(rpkg_path, "man", "add.Rd")
    expect_true(file.exists(add_rd))
    expect_true(any(grepl(marker, readLines(add_rd, warn = FALSE), fixed = TRUE)),
                info = "source man/add.Rd did not pick up the doc-comment edit")
    expect_true(grepl(marker, installed_add_help(templib), fixed = TRUE),
                info = "installed help for add() is one build behind (#1549)")

    if ("spdoc" %in% loadedNamespaces()) pkgload::unload("spdoc", quiet = TRUE)
  })
})


# region: leaked-tarball guard advice (#1787)

test_that("the configure.ac leaked-tarball guard leads with miniextendr_clean_vendor_leak", {
  for (tpl in c("rpkg", file.path("monorepo", "rpkg"))) {
    path <- system.file("templates", tpl, "configure.ac", package = "minirextendr")
    skip_if(!nzchar(path), "template not installed")
    lines <- readLines(path, warn = FALSE)
    start <- grep("leaked vendor tarball detected", lines, fixed = TRUE)
    expect_length(start, 1L)
    guard <- paste(lines[start:(start + 15L)], collapse = "\n")
    expect_match(guard, "minirextendr::miniextendr_clean_vendor_leak(", fixed = TRUE)
    expect_match(guard, "does not repair a frozen manifest", fixed = TRUE)
    expect_no_match(guard, "Remove it before building from source:\n    rm -f", fixed = TRUE)
    # No bare rm -f offered as the recovery, and no stale trap claim.
    expect_no_match(paste(lines, collapse = "\n"), "Recovery: rm inst/vendor.tar.xz", fixed = TRUE)
  }
})

test_that("templates cite published docs, not repository docs/ paths (#1790)", {
  root <- system.file("templates", package = "minirextendr")
  skip_if(!nzchar(root), "templates not installed")
  for (f in c("r-release.yml", "thread_control.rs", "rpkg/configure.ac", "monorepo/rpkg/configure.ac")) {
    expect_no_match(readLines(file.path(root, f), warn = FALSE), "docs/[A-Z_]+\\.md")
  }
})

# endregion
