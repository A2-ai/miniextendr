test_that("use_rayon adds the gated controls once to either package layout", {
  skip_if_not(nzchar(Sys.which("cargo")))
  skip_if_not(nzchar(Sys.which("git")))
  skip_if_not_installed("jsonlite")
  root <- withr::local_tempdir(pattern = "rayon controls ")
  usethis::local_project(root, force = TRUE, setwd = FALSE)
  withr::local_envvar(c(CARGO_NET_OFFLINE = "true"))
  standalone <- file.path(root, "parallelpkg")
  workspace <- file.path(root, "workspace")
  suppressMessages(create_miniextendr_package(standalone, open = FALSE, rstudio = FALSE))
  # Let the scaffolder install hooks without committing a new repository.
  expect_equal(system2("git", c("init", "-q", shQuote(workspace))), 0L)
  suppressMessages(create_miniextendr_monorepo(
    workspace, package = "rayonpkg", crate_name = "core-lib",
    rpkg_name = "R bindings", open = FALSE
  ))
  core <- file.path(workspace, "core-lib", "src", "lib.rs")
  core_before <- tools::md5sum(core)
  template <- system.file("templates", "thread_control.rs", package = "minirextendr",
                          mustWork = TRUE)
  for (path in c(standalone, workspace)) {
    pkg <- if (path == workspace) file.path(path, "R bindings") else path
    rust <- file.path(pkg, "src", "rust")
    manifest <- file.path(rust, "Cargo.toml")
    lib <- file.path(rust, "lib.rs")
    controls <- file.path(rust, "thread_control.rs")
    expect_false(file.exists(controls))
    expect_false(any(grepl("thread_control", readLines(lib))))
    cat("\n// mod thread_control; was an example, not a declaration\npub fn mine() {}",
        file = lib, append = TRUE)
    original <- readBin(lib, "raw", n = file.size(lib))
    if (path == workspace) {
      # Existing users of the old helper already have the feature.
      lines <- readLines(manifest)
      i <- match("[features]", lines)
      writeLines(append(lines, 'rayon = ["miniextendr-api/rayon"] # keep', i), manifest)
      before <- tools::md5sum(manifest)
    }

    expect_true(suppressMessages(use_rayon(path)))
    expect_identical(readBin(lib, "raw", n = length(original)), original)
    expect_identical(utils::tail(readLines(lib), 2L), c('#[cfg(feature = "rayon")]', "mod thread_control;"))
    expect_identical(readLines(controls), readLines(template))
    for (name in c("miniextendr_num_threads", "miniextendr_set_threads")) {
      expect_true(any(startsWith(readLines(controls), paste0("pub fn ", name, "("))))
    }
    features <- minirextendr:::read_workspace_metadata(manifest)$packages[[1L]]$features
    expect_true("miniextendr-api/rayon" %in% features$rayon)
    expect_false("rayon" %in% features$default)
    if (path == workspace) expect_identical(tools::md5sum(manifest), before)

    cat("\n// My edits\n", file = controls, append = TRUE)
    files <- c(lib, controls, manifest)
    saved <- tools::md5sum(files)
    expect_true(suppressMessages(use_rayon(pkg)))
    expect_identical(tools::md5sum(files), saved)
  }
  expect_identical(tools::md5sum(core), core_before)
})

test_that("use_rayon preserves user modules, wrappers and conflicting features", {
  skip_if_not(nzchar(Sys.which("cargo")))
  skip_if_not_installed("jsonlite")
  path <- withr::local_tempdir()
  rust <- file.path(path, "src", "rust")
  dir.create(rust, recursive = TRUE)
  dir.create(file.path(path, "R"))
  writeLines(c("Package: testpkg", "Version: 0.1.0"), file.path(path, "DESCRIPTION"))
  manifest <- file.path(rust, "Cargo.toml")
  lib <- file.path(rust, "lib.rs")
  dest <- file.path(rust, "thread_control.rs")
  base <- c("[package]", 'name = "testpkg"', 'version = "0.1.0"', 'edition = "2024"',
            "[workspace]", "[lib]", 'path = "lib.rs"', 'crate-type = ["staticlib"]',
            "[dependencies]", 'miniextendr-api = "0.1"', "[features]")
  writeLines(c(base, 'rayon = ["local"]', "local = []"), manifest)
  writeLines("pub fn mine() {}", lib)
  saved <- tools::md5sum(c(manifest, lib))
  expect_error(use_rayon(path), "miniextendr-api/rayon", fixed = TRUE)
  expect_identical(tools::md5sum(c(manifest, lib)), saved)
  expect_false(file.exists(dest))

  writeLines(c(base, 'rayon = ["miniextendr-api/rayon"]'), manifest)
  cases <- list(
    "pub mod thread_control { pub fn mine() {} }",
    "pub mod r#thread_control { pub fn mine() {} }",
    c('#[path = "elsewhere.rs"]', "pub(crate) mod thread_control;"),
    "pub fn miniextendr_set_threads(x: i32) {}",
    "pub fn miniextendr_num_threads() -> i32 { 1 }"
  )
  for (code in cases) {
    writeLines(code, lib)
    expect_true(suppressMessages(use_rayon(path)))
    expect_identical(readLines(lib), code)
    expect_false(file.exists(dest))
  }

  writeLines("pub fn mine() {}", lib)
  custom <- file.path(rust, "bindings.rs")
  writeLines("pub fn mine() {}", custom)
  manifest_lines <- readLines(manifest)
  writeLines(sub("lib.rs", "bindings.rs", manifest_lines, fixed = TRUE), manifest)
  saved <- tools::md5sum(c(lib, custom, manifest))
  expect_true(suppressMessages(use_rayon(path)))
  expect_identical(tools::md5sum(c(lib, custom, manifest)), saved)
  expect_false(file.exists(dest))
  writeLines(manifest_lines, manifest)

  user <- file.path(path, "R", "threads.R")
  writeLines("miniextendr_num_threads <- function() 1L", user)
  saved <- tools::md5sum(c(manifest, lib, user))
  expect_true(suppressMessages(use_rayon(path)))
  expect_identical(tools::md5sum(c(manifest, lib, user)), saved)
  expect_false(file.exists(dest))
  writeLines("# unrelated R code", user)
  writeLines("// My thread controls", dest)
  saved <- tools::md5sum(c(manifest, lib, user, dest))
  expect_true(suppressMessages(use_rayon(path)))
  expect_identical(tools::md5sum(c(manifest, lib, user, dest)), saved)
})
