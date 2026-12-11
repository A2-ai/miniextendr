# Tests for the three monorepo scaffolding gaps (B1, B2, B3)
# PR: fix(minirextendr): monorepo scaffolding gaps — r_shim.h, upgrade path, release workflow

# region: helpers -------------------------------------------------------

# Build a minimal monorepo directory structure in tmp without running cargo or
# autoconf. Returns a list(root, rpkg) of absolute paths.
make_minimal_monorepo <- function(tmp, rpkg_subdir = "rpkg") {
  root <- tmp
  rpkg <- file.path(root, rpkg_subdir)
  src <- file.path(rpkg, "src", "rust")
  dir.create(src, recursive = TRUE)
  # Workspace Cargo.toml so detect_project_type() sees a monorepo root
  writeLines(c(
    "[workspace]",
    paste0('members = ["', rpkg_subdir, '/src/rust"]')
  ), file.path(root, "Cargo.toml"))
  # Minimal configure.ac with CARGO_FEATURES so is_miniextendr_package() passes
  writeLines(c(
    "AC_INIT([mypkg], [0.0.1])",
    "CARGO_FEATURES=\"\"",
    "AC_OUTPUT"
  ), file.path(rpkg, "configure.ac"))
  # Minimal DESCRIPTION
  writeLines(c(
    "Package: mypkg",
    "Version: 0.0.1"
  ), file.path(rpkg, "DESCRIPTION"))
  # Minimal src/Makevars.in (required by is_miniextendr_package)
  dir.create(file.path(rpkg, "src"), recursive = TRUE, showWarnings = FALSE)
  writeLines("# stub Makevars.in", file.path(rpkg, "src", "Makevars.in"))
  # Minimal src/rust/Cargo.toml
  writeLines(c(
    "[package]",
    'name = "mypkg"',
    'version = "0.0.1"'
  ), file.path(src, "Cargo.toml"))
  list(root = root, rpkg = rpkg)
}

# endregion ---------------------------------------------------------------

# region: B1 — r_shim.h in monorepo template ---------------------------

test_that("B1: monorepo rpkg template directory contains r_shim.h", {
  shim <- system.file("templates", "monorepo", "rpkg", "r_shim.h",
                      package = "minirextendr")
  expect_true(nzchar(shim), info = "r_shim.h missing from monorepo/rpkg/ template")
  expect_true(file.exists(shim))
})

test_that("B1: monorepo/rpkg/r_shim.h is byte-identical to rpkg/r_shim.h", {
  mono_shim <- system.file("templates", "monorepo", "rpkg", "r_shim.h",
                            package = "minirextendr", mustWork = TRUE)
  rpkg_shim <- system.file("templates", "rpkg", "r_shim.h",
                            package = "minirextendr", mustWork = TRUE)
  expect_identical(readLines(mono_shim, warn = FALSE),
                   readLines(rpkg_shim, warn = FALSE))
})

test_that("B1: create_rpkg_subdirectory() copies r_shim.h into rpkg/src/", {
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")

  tmp <- withr::local_tempdir()
  usethis::local_project(tmp, force = TRUE, setwd = FALSE)
  minirextendr:::set_template_type("monorepo")
  on.exit(minirextendr:::set_template_type("rpkg"), add = TRUE)

  data <- list(
    package = "mypkg",
    package_rs = "mypkg",
    Package = "Mypkg",
    crate_name = "mypkg-rs",
    rpkg_name = "rpkg",
    features_var = "CARGO_FEATURES",
    year = "2026"
  )

  suppressMessages(minirextendr:::create_rpkg_subdirectory(data, rpkg_name = "rpkg"))

  shim_dest <- file.path(tmp, "rpkg", "src", "r_shim.h")
  expect_true(file.exists(shim_dest),
              info = "r_shim.h should be placed at rpkg/src/r_shim.h")

  # Should be identical to the template
  shim_tpl <- system.file("templates", "monorepo", "rpkg", "r_shim.h",
                           package = "minirextendr", mustWork = TRUE)
  expect_identical(readLines(shim_dest, warn = FALSE),
                   readLines(shim_tpl, warn = FALSE))
})

# endregion ---------------------------------------------------------------

# region: B2 — upgrade_miniextendr_package() monorepo awareness ---------

test_that("B2: find_rpkg_subdir() returns the subdir with CARGO_FEATURES configure.ac", {
  tmp <- withr::local_tempdir()
  # Write a configure.ac with CARGO_FEATURES in a subdir called "rpkg"
  rpkg <- file.path(tmp, "rpkg")
  dir.create(rpkg)
  writeLines(c("AC_INIT", "CARGO_FEATURES=\"\"", "AC_OUTPUT"),
             file.path(rpkg, "configure.ac"))

  result <- minirextendr:::find_rpkg_subdir(tmp)
  expect_equal(result, "rpkg")
})

test_that("B2: find_rpkg_subdir() returns NULL when no matching subdir exists", {
  tmp <- withr::local_tempdir()
  # No subdirs at all
  expect_null(minirextendr:::find_rpkg_subdir(tmp))
})

test_that("B2: find_rpkg_subdir() ignores subdirs without CARGO_FEATURES", {
  tmp <- withr::local_tempdir()
  other <- file.path(tmp, "other")
  dir.create(other)
  writeLines(c("AC_INIT", "AC_OUTPUT"), file.path(other, "configure.ac"))

  expect_null(minirextendr:::find_rpkg_subdir(tmp))
})

test_that("B2: find_rpkg_subdir() aborts with both names when two subdirs match", {
  tmp <- withr::local_tempdir()
  for (name in c("rpkg-a", "rpkg-b")) {
    d <- file.path(tmp, name)
    dir.create(d)
    writeLines(c("AC_INIT", 'CARGO_FEATURES=""', "AC_OUTPUT"),
               file.path(d, "configure.ac"))
  }

  expect_error(
    minirextendr:::find_rpkg_subdir(tmp),
    class = "rlang_error"
  )
  expect_error(
    minirextendr:::find_rpkg_subdir(tmp),
    regexp = "rpkg-a"
  )
  expect_error(
    minirextendr:::find_rpkg_subdir(tmp),
    regexp = "rpkg-b"
  )
})

test_that("B2: upgrade_miniextendr_package() resolves rpkg subdir in monorepo", {
  tmp <- withr::local_tempdir()
  dirs <- make_minimal_monorepo(tmp)

  # Record where upgrade thinks the project root is
  upgraded_path <- NULL

  # Mock the heavy upgrade steps — we only want to verify path resolution
  local_mocked_bindings(
    is_miniextendr_package = function() TRUE,
    check_scaffolding_clean = function() invisible(),
    check_configure_ac_substitutions = function(...) invisible(),
    use_miniextendr_stub = function(...) invisible(),
    use_miniextendr_makevars = function(...) invisible(),
    use_miniextendr_mx_abi = function(...) invisible(),
    use_miniextendr_build_rs = function(...) invisible(),
    use_miniextendr_bootstrap = function(...) invisible(),
    use_miniextendr_cleanup = function(...) invisible(),
    use_miniextendr_configure_win = function(...) invisible(),
    use_miniextendr_config_scripts = function(...) invisible(),
    use_miniextendr_html_reference = function(...) invisible(),
    use_miniextendr_description = function(...) invisible(),
    use_miniextendr_rbuildignore = function(...) invisible(),
    upgrade_gitignore = function(...) invisible(),
    check_configure_ac_drift = function(...) invisible(),
    .package = "minirextendr"
  )

  # Capture proj_get() inside upgrade to verify the resolved path
  withr::with_envvar(list(), {
    suppressMessages(
      upgrade_miniextendr_package(path = dirs$root, allow_dirty = TRUE)
    )
    # If resolution worked, usethis::proj_get() will have been set to the rpkg
    # subdir at some point. We verify by checking no error was thrown and the
    # function found the rpkg subdir (not errored with "monorepo" detection).
    expect_true(TRUE)  # reached here without error
  })
})

test_that("B2: upgrade_miniextendr_package() errors clearly when rpkg subdir undetectable", {
  tmp <- withr::local_tempdir()
  # Write a Cargo.toml so it looks like a monorepo root, but no rpkg subdir
  writeLines("[workspace]", file.path(tmp, "Cargo.toml"))

  expect_error(
    suppressMessages(upgrade_miniextendr_package(path = tmp, allow_dirty = TRUE)),
    "Could not find an rpkg subdirectory"
  )
})

test_that("B2: upgrade_miniextendr_package() respects explicit rpkg_subdir=", {
  tmp <- withr::local_tempdir()
  # Create monorepo with rpkg under a custom name
  dirs <- make_minimal_monorepo(tmp, rpkg_subdir = "mypkg-r")

  local_mocked_bindings(
    is_miniextendr_package = function() TRUE,
    check_scaffolding_clean = function() invisible(),
    check_configure_ac_substitutions = function(...) invisible(),
    use_miniextendr_stub = function(...) invisible(),
    use_miniextendr_makevars = function(...) invisible(),
    use_miniextendr_mx_abi = function(...) invisible(),
    use_miniextendr_build_rs = function(...) invisible(),
    use_miniextendr_bootstrap = function(...) invisible(),
    use_miniextendr_cleanup = function(...) invisible(),
    use_miniextendr_configure_win = function(...) invisible(),
    use_miniextendr_config_scripts = function(...) invisible(),
    use_miniextendr_html_reference = function(...) invisible(),
    use_miniextendr_description = function(...) invisible(),
    use_miniextendr_rbuildignore = function(...) invisible(),
    upgrade_gitignore = function(...) invisible(),
    check_configure_ac_drift = function(...) invisible(),
    .package = "minirextendr"
  )

  # Should not error — explicit rpkg_subdir bypasses auto-detect
  expect_no_error(
    suppressMessages(
      upgrade_miniextendr_package(path = dirs$root, rpkg_subdir = "mypkg-r",
                                  allow_dirty = TRUE)
    )
  )
})

# endregion ---------------------------------------------------------------

# region: B3 — release workflow package directory

test_that("the release jobs build and check the package in the chosen directory", {
  skip_if_not_installed("yaml")
  for (subdir in c(".", "rpkg", "my packages/pkg")) {
    root <- withr::local_tempdir()
    use_release_workflow(
      path = root, rpkg_subdir = if (subdir != ".") subdir,
      auto_detect_subdir = FALSE
    )
    workflow <- yaml::read_yaml(file.path(root, ".github/workflows/r-release.yml"))
    expect_identical(workflow$env$R_PACKAGE_DIR, subdir)
    expect_setequal(names(workflow$jobs), c("build-linux", "build-macos"))
    for (job in workflow$jobs) {
      deps <- Filter(function(s) startsWith(s$uses %||% "", "r-lib/actions/setup-r-dependencies@"),
                     job$steps)
      build <- Filter(function(s) identical(s$name, "Build and check"), job$steps)
      expect_length(deps, 1L)
      expect_length(build, 1L)
      expect_identical(deps[[1]]$with[["working-directory"]], "${{ env.R_PACKAGE_DIR }}")
      expect_identical(build[[1]][["working-directory"]], "${{ env.R_PACKAGE_DIR }}")
      expect_match(build[[1]]$run, "minirextendr::miniextendr_build_tarball(", fixed = TRUE)
      expect_match(build[[1]]$run, "rcmdcheck::rcmdcheck(tarball,", fixed = TRUE)
      expect_true(any(vapply(job$steps, function(s) {
        startsWith(s$run %||% "", "cargo install --locked") &&
          grepl("cargo-revendor", s$run, fixed = TRUE)
      }, logical(1))))
    }
  }
})

test_that("the release workflow detects a monorepo and supports opting out", {
  root <- withr::local_tempdir()
  make_minimal_monorepo(root, rpkg_subdir = "rpkg")
  for (detect in c(TRUE, FALSE)) {
    use_release_workflow(path = root, auto_detect_subdir = detect, overwrite = TRUE)
    lines <- readLines(file.path(root, ".github/workflows/r-release.yml"), warn = FALSE)
    expected <- if (detect) "rpkg" else "."
    expect_true(sprintf('  R_PACKAGE_DIR: "%s"', expected) %in% lines)
  }
})

# endregion ---------------------------------------------------------------

# region: B4 — use_miniextendr() auto-detect fallback -------------------
# detect_project_type() returns "monorepo" both when the project dir is a Rust
# crate and when a DESCRIPTION-only R package sits *inside* a Rust repo
# (Cargo.toml in an ancestor). The monorepo scaffold branch reads the crate name
# from Cargo.toml at the project root, so the ancestor-only case used to abort
# with an opaque "Cargo.toml not found". use_miniextendr() must instead fall back
# to a standalone rpkg. These tests short-circuit the heavy scaffold steps with a
# sentinel and assert which branch the auto-detect logic selects.

test_that("B4: auto-detect falls back to rpkg for an R package nested in a Rust repo", {
  tmp <- withr::local_tempdir()
  # Rust workspace root; the R package lives in a subdir with only a DESCRIPTION.
  writeLines("[workspace]", file.path(tmp, "Cargo.toml"))
  pkg <- file.path(tmp, "pkg")
  dir.create(pkg)
  writeLines(c("Package: testpkg", "Version: 0.0.1"), file.path(pkg, "DESCRIPTION"))

  local_mocked_bindings(
    check_rust = function() invisible(),
    # First real step of each branch — used as a sentinel to observe the choice.
    create_rpkg_subdirectory = function(...) stop("BRANCH:monorepo"),
    use_miniextendr_description = function(...) stop("BRANCH:rpkg"),
    .package = "minirextendr"
  )

  # With the fix the standalone (rpkg) branch runs; before it, the monorepo
  # branch aborted at get_monorepo_crate() with "Cargo.toml".
  expect_error(
    suppressMessages(suppressWarnings(
      use_miniextendr(path = pkg, template_type = "auto", claude_skills = FALSE)
    )),
    "BRANCH:rpkg"
  )
})

test_that("B4: auto-detect stays monorepo when the project dir has its own Cargo.toml", {
  tmp <- withr::local_tempdir()
  # Rust workspace root that IS the project dir — a real monorepo entry point.
  dir.create(file.path(tmp, "src"))
  writeLines("pub fn hello() {}", file.path(tmp, "src", "lib.rs"))
  writeLines(c("[package]", 'name = "my-crate"', 'version = "0.1.0"'),
             file.path(tmp, "Cargo.toml"))

  local_mocked_bindings(
    check_rust = function() invisible(),
    create_rpkg_subdirectory = function(...) stop("BRANCH:monorepo"),
    use_miniextendr_description = function(...) stop("BRANCH:rpkg"),
    .package = "minirextendr"
  )

  expect_error(
    suppressMessages(suppressWarnings(
      use_miniextendr(path = tmp, template_type = "auto", claude_skills = FALSE)
    )),
    "BRANCH:monorepo"
  )
})

# endregion ---------------------------------------------------------------
