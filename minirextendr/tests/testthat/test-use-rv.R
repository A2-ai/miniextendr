rv_test_package <- function(path, package = "rvprobe") {
  dir.create(file.path(path, "R"), recursive = TRUE)
  writeLines(c(paste("Package:", package), "Version: 0.1.0", "Title: An rv Probe",
               "Description: Temporary package fixture.", "License: MIT",
               "Authors@R: person('Test', 'Project', role=c('aut','cre'), email='test@example.org')"),
             file.path(path, "DESCRIPTION"))
  writeLines("export(exampleValue)", file.path(path, "NAMESPACE"))
  writeLines("exampleValue <- function() 42L", file.path(path, "R", "exampleValue.R"))
}

skip_without_rv <- function() {
  skip_if_not(nzchar(Sys.which("rv")), "rv unavailable")
  version <- system2("rv", "--version", stdout = TRUE)
  number <- regmatches(version, regexpr("[0-9]+[.][0-9]+[.][0-9]+", version))
  skip_if(length(number) != 1L || numeric_version(number) < "0.23.0", "rv >= 0.23.0 required")
}

test_that("use_rv leaves existing projects and invalid configurations untouched", {
  for (name in c("rv", "rproject.toml", "rv.lock")) {
    root <- withr::local_tempdir()
    rv_test_package(root)
    file <- file.path(root, name)
    writeLines("existing", file)
    before <- list.files(root, recursive = TRUE, all.files = TRUE)
    expect_error(use_rv(root), "already exists")
    expect_identical(readLines(file), "existing")
    expect_identical(list.files(root, recursive = TRUE, all.files = TRUE), before)
  }
  root <- withr::local_tempdir()
  rv_test_package(root)
  expect_error(use_rv(root, r_version = "4.6\nextra = 1"), "r_version")
  expect_error(use_rv(root, branch = "main", commit = "abc"), "either")
  expect_error(use_rv(root, repositories = "https://example.invalid"), "named")
  expect_error(use_rv(root, self = NA), "logical")
  expect_error(use_rv(root, rpkg_subdir = "../outside"), "inside")
  writeLines('source("renv/activate.R")', file.path(root, ".Rprofile"))
  expect_error(use_rv(root), "already activates")
  expect_false(file.exists(file.path(root, "rproject.toml")))
  expect_false(dir.exists(file.path(root, "rv")))
})

test_that("rv command failures happen before edits to project files", {
  root <- withr::local_tempdir()
  rv_test_package(root)
  writeLines("preserve", file.path(root, ".Renviron"))
  local_mocked_bindings(check_installed_cmd = function(...) TRUE,
                        run_rv = function(...) "rv 0.22.9", .package = "minirextendr")
  expect_error(use_rv(root), "0.23.0", fixed = TRUE)
  local_mocked_bindings(run_rv = function(args) {
    if (args[[1L]] == "--version") return("rv 0.23.2-24248d9-1792413649")
    stop("rv init failed")
  }, .package = "minirextendr")
  expect_error(use_rv(root), "rv init failed")
  expect_identical(readLines(file.path(root, ".Renviron")), "preserve")
  expect_false(file.exists(file.path(root, ".Rprofile")))
  expect_false(file.exists(file.path(root, "rproject.toml")))
})

test_that("invalid Claude settings and links cannot redirect project writes", {
  skip_if_not_installed("jsonlite")
  root <- withr::local_tempdir()
  rv_test_package(root)
  dir.create(file.path(root, ".claude"))
  settings <- file.path(root, ".claude", "settings.json")
  for (invalid in c("{ broken", "[]", '{"env":false}')) {
    writeLines(invalid, settings)
    expect_error(use_rv(root), "settings.json")
    expect_identical(readLines(settings), invalid)
  }
  skip_on_os("windows")
  external <- withr::local_tempfile()
  writeLines("external file", external)
  expect_true(file.symlink(external, file.path(root, ".envrc")))
  expect_error(use_rv(root), "regular project files")
  expect_identical(readLines(external), "external file")
  expect_false(file.exists(file.path(root, "rproject.toml")))
})

test_that("rv settings preserve explicit link modes and only match env exactly", {
  skip_if_not_installed("jsonlite")
  root <- withr::local_tempdir()
  dir.create(file.path(root, ".claude"))
  file <- file.path(root, ".claude", "settings.json")
  writeLines('{"env":{"RV_LINK_MODE":"copy"}}', file)
  expect_null(rv_claude_settings(root))
  writeLines('{"environment":{"OTHER":"value"}}', file)
  settings <- jsonlite::parse_json(rv_claude_settings(root))
  expect_identical(settings$environment, list(OTHER = "value"))
  expect_identical(settings$env, list(RV_LINK_MODE = "symlink"))
})

test_that("use_rv preserves startup code, unrelated settings and an existing link mode", {
  skip_without_rv()
  skip_if_not_installed("jsonlite")
  root <- withr::local_tempdir()
  rv_test_package(root)
  writeLines("options(existing = TRUE)", file.path(root, ".Rprofile"))
  writeLines("EXISTING=yes", file.path(root, ".Renviron"))
  writeLines("export RV_LINK_MODE=copy", file.path(root, ".envrc"))
  dir.create(file.path(root, ".claude"))
  file <- file.path(root, ".claude", "settings.json")
  writeLines('{"env":{"OTHER":"value"},"permissions":{"allow":["one"]}}', file)
  messages <- capture_messages(dest <- use_rv(root))
  expect_match(paste(messages, collapse = " "), "repository root")
  expect_identical(readLines(file.path(root, ".Rprofile")), c(
    'source("rv/scripts/rvr.R")', 'source("rv/scripts/activate.R")', "options(existing = TRUE)"
  ))
  expect_identical(readLines(file.path(root, ".Renviron")), c("EXISTING=yes", "RV_LINK_MODE=symlink"))
  expect_identical(readLines(file.path(root, ".envrc")), "export RV_LINK_MODE=copy")
  settings <- jsonlite::read_json(file)
  expect_identical(settings$env$RV_LINK_MODE, "symlink")
  expect_identical(settings$env$OTHER, "value")
  expect_identical(settings$permissions$allow, list("one"))
  expect_true(".Renviron" %in% readLines(file.path(root, ".gitignore")))
  expect_true("library" %in% readLines(file.path(root, "rv", ".gitignore")))
  expect_true(all(c("^rv$", "^rv\\.lock$", "^rproject\\.toml$", "^\\.Renviron$") %in%
                    readLines(file.path(root, ".Rbuildignore"))))
  config <- readLines(dest)
  expect_true(any(grepl('path = ".", dependencies_only = false, install_suggestions = true', config, fixed = TRUE)))
  expect_true(any(grepl('branch = "main"', config, fixed = TRUE)))
  expect_true(all(sprintf('    "%s",', c("devtools", "testthat", "rcmdcheck")) %in% config))
  expect_false(file.exists(file.path(root, "rv.lock")))
  expect_error(use_rv(root), "already exists")
  expect_identical(readLines(dest), config)
})

test_that("use_rv supports an explicit nested directory, custom repositories and a commit pin", {
  skip_without_rv()
  root <- withr::local_tempdir()
  rv_test_package(file.path(root, "r/bindings"), "some.dice")
  writeLines("[workspace]", file.path(root, "Cargo.toml"))
  commit <- strrep("a", 40L)
  config <- readLines(suppressMessages(use_rv(
    root, r_version = "4.5", rpkg_subdir = "r/bindings", commit = commit,
    repositories = c(first = "https://example.org/first", second = "https://example.org/other"),
    install_suggestions = FALSE, dependencies_only = TRUE
  )))
  expect_true('r_version = "4.5"' %in% config)
  expect_true(any(grepl(sprintf('commit = "%s"', commit), config, fixed = TRUE)))
  expect_false(any(grepl("branch =", config, fixed = TRUE)))
  expect_true(any(grepl('name = "some.dice", path = ".", directory = "r/bindings"', config, fixed = TRUE)))
  expect_true(any(grepl('dependencies_only = true, install_suggestions = false', config, fixed = TRUE)))
  expect_lt(grep("first", config), grep("second", config))
  expect_false(file.exists(file.path(root, ".Rbuildignore")))
  expect_false(dir.exists(file.path(root, ".claude")))
  root <- withr::local_tempdir()
  rv_test_package(root)
  config <- readLines(suppressMessages(use_rv(root, self = FALSE, branch = "feature/test")))
  expect_false(any(grepl("path =", config)))
  expect_true(any(grepl('branch = "feature/test"', config, fixed = TRUE)))
})

test_that("use_rv locates the package in real scaffolds and handles existing Claude skills", {
  skip_without_rv()
  skip_if_not_installed("jsonlite")
  skip_if_not(nzchar(Sys.which("cargo")))
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(), .package = "minirextendr")
  parent <- withr::local_tempdir()
  root <- file.path(parent, "my-rust-workspace")
  suppressMessages(create_miniextendr_monorepo(root, package = "mypkg", crate_name = "core-lib",
                                              rpkg_name = "bindings", open = FALSE))
  config <- readLines(suppressMessages(use_rv(root)))
  expect_true(any(grepl('name = "mypkg", path = ".", directory = "bindings"', config, fixed = TRUE)))
  expect_false(file.exists(file.path(root, "bindings", "rproject.toml")))
  pkg <- file.path(parent, "standalonepkg")
  suppressMessages(create_miniextendr_package(pkg, open = FALSE, rstudio = FALSE))
  dir.create(file.path(pkg, ".claude", "skills"), recursive = TRUE)
  config <- readLines(suppressMessages(use_rv(pkg)))
  expect_true(any(grepl('name = "standalonepkg", path = ".", dependencies_only', config, fixed = TRUE)))
  settings <- jsonlite::read_json(file.path(pkg, ".claude", "settings.json"))
  expect_identical(settings$env$RV_LINK_MODE, "symlink")
})

test_that("rv sync installs both layouts and runs bootstrap with the Rust workspace available", {
  skip_on_cran()
  skip_on_os("windows")
  skip_without_rv()
  skip_if_not(nzchar(Sys.which("git")))
  framework <- normalizePath(withr::local_tempdir(), winslash = "/")
  rv_test_package(file.path(framework, "minirextendr"), "minirextendr")
  git <- function(...) {
    status <- system2("git", c("-C", shQuote(framework), "-c", "user.name=test", "-c",
      "user.email=test@example.org", "-c", "commit.gpgsign=false", "-c", "core.hooksPath=/dev/null", ...))
    expect_identical(status, 0L)
  }
  git("init", "--quiet", "-b", "main")
  git("add", "minirextendr")
  git("commit", "-qm", "fixture")
  # Test the generated Git dependency offline, in a private cache.
  withr::local_envvar(
    RV_CACHE_DIR = withr::local_tempdir(), RV_GLOBAL_CACHE_DIR = NA, RV_LINK_MODE = "symlink",
    GIT_ALLOW_PROTOCOL = "file", GIT_CONFIG_COUNT = "1",
    GIT_CONFIG_KEY_0 = paste0("url.file://", framework, ".insteadOf"),
    GIT_CONFIG_VALUE_0 = "https://github.com/A2-ai/miniextendr.git"
  )
  for (monorepo in c(FALSE, TRUE)) {
    root <- withr::local_tempdir()
    pkg <- if (monorepo) file.path(root, "rpkg") else root
    rv_test_package(pkg)
    if (monorepo) {
      writeLines("[workspace]", file.path(root, "Cargo.toml"))
      writeLines("CARGO_FEATURES=", file.path(pkg, "configure.ac"))
      cat("Config/build/bootstrap: TRUE\n", file = file.path(pkg, "DESCRIPTION"), append = TRUE)
      writeLines(c('stopifnot(file.exists("../Cargo.toml"))',
                   'writeLines("exampleValue <- function() 66L", "R/exampleValue.R")'),
                 file.path(pkg, "bootstrap.R"))
    }
    suppressMessages(use_rv(root, repositories = character(), packages = character()))
    withr::with_dir(root, {
      sync <- run_command("rv", "sync")
      expect_null(attr(sync, "status"), info = paste(sync, collapse = "\n"))
      lock <- readLines("rv.lock")
      if (monorepo) expect_true(any(grepl('path = ".", directory = "rpkg"', lock, fixed = TRUE)))
      expected <- if (monorepo) 66L else 42L
      probe <- sprintf("stopifnot(identical(rvprobe::exampleValue(), %dL))", expected)
      # R CMD check overrides startup files. Let Rscript discover this project's profile.
      result <- withr::with_envvar(c(R_PROFILE_USER = NA, R_ENVIRON_USER = NA, R_TESTS = NA), {
        run_command(file.path(R.home("bin"), "Rscript"), c("-e", shQuote(probe)))
      })
      expect_null(attr(result, "status"), info = paste(result, collapse = "\n"))
    })
    expect_identical(readLines(file.path(pkg, "R", "exampleValue.R")), "exampleValue <- function() 42L")
    if (!monorepo && requireNamespace("pkgbuild", quietly = TRUE)) {
      archive <- pkgbuild::build(pkg, dest_path = withr::local_tempdir(), binary = FALSE,
                                 vignettes = FALSE, manual = FALSE, quiet = TRUE)
      files <- utils::untar(archive, list = TRUE)
      expect_true("rvprobe/R/exampleValue.R" %in% files)
      expect_false(any(grepl("^rvprobe/(rv/|rv\\.lock|rproject\\.toml|\\.Rprofile|\\.Renviron|\\.envrc)", files)))
    }
  }
})
