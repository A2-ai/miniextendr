test_that("a monorepo gets separate R and Rust checks with both workspaces", {
  skip_if_not(nzchar(Sys.which("cargo")))
  skip_if_not_installed("jsonlite")
  skip_if_not_installed("yaml")
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  base <- withr::local_tempdir()
  usethis::local_project(base, force = TRUE, setwd = FALSE, quiet = TRUE)
  for (subdir in c("my.pkg", "bindings/R user's package")) {
    root <- file.path(base, basename(subdir))
    suppressMessages(create_miniextendr_monorepo(root, package = "my.pkg", crate_name = "core-lib",
                                                rpkg_name = subdir, open = FALSE))
    selected <- if (subdir != "my.pkg") subdir
    expect_error(use_check_workflow(root, selected), "rproject.toml")
    rust <- use_rust_workflow(root, selected)
    webr <- use_webr_workflow(root, selected)
    project <- file.path(root, "rproject.toml")
    config <- c("[project]", 'r_version = "4.4"', 'dependencies = ["rcmdcheck"]')
    writeLines(config, project)
    check <- use_check_workflow(root, selected)
    expect_identical(readLines(project), config)
    expect_identical(basename(rust), "rust.yml")
    expect_identical(basename(webr), "webr.yml")
    expect_identical(basename(check), "R-CMD-check.yaml")

    if (nzchar(Sys.which("actionlint"))) {
      expect_equal(system2("actionlint", shQuote(c(check, rust, webr))), 0L)
    }
    for (path in c(check, rust)) {
      workflow <- yaml::read_yaml(path)
      expect_identical(workflow$env$R_PACKAGE_DIR, subdir)
      job <- workflow$jobs[[1]]
      expect_match(job$name, "core-lib")
      cache <- Filter(function(s) identical(s$uses, "Swatinem/rust-cache@v2"), job$steps)
      expect_identical(cache[[1]]$with$workspaces, paste0(
        ". -> target\n", "${{ env.R_PACKAGE_DIR }}/src/rust -> ../../rust-target\n"
      ))
    }
    rust_steps <- yaml::read_yaml(rust)$jobs$rust$steps
    fmt <- Filter(function(s) startsWith(s$run %||% "", "cargo fmt"), rust_steps)[[1]]$run
    expect_match(fmt, "cargo fmt --all --check", fixed = TRUE)
    expect_match(fmt, 'cargo fmt --check --manifest-path "$R_PACKAGE_DIR/src/rust/Cargo.toml"', fixed = TRUE)

    job <- yaml::read_yaml(check)$jobs$check
    expect_setequal(job$strategy$matrix$r, c("release", "oldrel-1"))
    step <- function(prefix) {
      Filter(function(s) startsWith(s$name %||% s$uses %||% "", prefix), job$steps)[[1]]
    }
    expect_gte(numeric_version(step("a2-ai/setup-rv")$with$version), numeric_version("0.23.0"))
    select <- step("Select the matrix")
    expect_identical(select$shell, "Rscript --vanilla {0}")
    withr::with_dir(root, eval(parse(text = select$run), envir = new.env()))
    version <- paste(R.version$major, sub("\\..*", "", R.version$minor), sep = ".")
    expect_identical(readLines(project), c(config[1], sprintf('r_version = "%s"', version), config[3]))
    requirements <- step("Install system")$run
    expect_match(requirements, "rv plan --json", fixed = TRUE)
    expect_match(requirements, "reqs$packages$system_packages", fixed = TRUE)
    expect_no_match(requirements, "pre_install|install_scripts|post_install")
    expect_match(step("Install cargo-revendor")$run, "cargo install --locked")
    sync <- step("Install the package")$run
    expect_match(sync, "rv sync", fixed = TRUE)
    expect_match(sync, "lib=$(rv library)", fixed = TRUE)
    expect_match(sync, 'R_LIBS_USER=$(realpath "$lib")', fixed = TRUE)
    prepare <- step("Generate wrappers")
    expect_match(prepare$run, "minirextendr::miniextendr_vendor()", fixed = TRUE)
    expect_identical(prepare[["working-directory"]], "${{ env.R_PACKAGE_DIR }}")
    expect_identical(step("r-lib/actions/check-r-package")$with[["working-directory"]],
                     "${{ env.R_PACKAGE_DIR }}")

    jobs <- yaml::read_yaml(webr)$jobs
    core <- vapply(jobs$check$steps, function(s) s$run %||% "", "")
    expect_true(any(grepl("cargo check --package 'core-lib' --target wasm32-unknown-emscripten",
                          core, fixed = TRUE)))
    bridge <- jobs$webr
    expect_identical(bridge$needs, "check")
    expect_identical(bridge$defaults$run[["working-directory"]], subdir)
    expect_match(bridge$container$image, "^ghcr.io/r-wasm/webr@sha256:[a-f0-9]{64}$")
    expect_match(bridge[["if"]], "github.event.label.name == 'webr'", fixed = TRUE)
    # The upstream monorepo smoke runs these exact step IDs from the rendered file.
    steps <- Filter(function(s) !is.null(s$id), bridge$steps)
    expect_identical(vapply(steps, `[[`, "", "id"), c("native", "wasm", "smoke"))
    expect_match(steps[[1]]$run, "R CMD INSTALL", fixed = TRUE)
    expect_match(steps[[1]]$run, "src/rust/wasm_registry.rs", fixed = TRUE)
    expect_match(steps[[2]]$run, "CC=emcc bash ./configure", fixed = TRUE)
    expect_match(steps[[2]]$run, "--library=/tmp/wasm-lib", fixed = TRUE)
    smoke <- steps[[3]]$run
    expect_match(smoke, "library(pkg, character.only = TRUE)", fixed = TRUE)
    expect_match(smoke, 'NOT_CRAN = "true"', fixed = TRUE)
    expect_match(smoke, 'load_package = "installed", stop_on_failure = TRUE', fixed = TRUE)
    if (nzchar(Sys.which("node"))) {
      module <- tempfile(tmpdir = root, fileext = ".mjs")
      writeLines(sub("(?s).*<<'JS'\\n(.*)\\nJS\\n.*", "\\1", smoke, perl = TRUE), module)
      expect_equal(system2("node", c("--check", shQuote(module))), 0L)
    }

    writeLines("custom", rust)
    expect_error(use_rust_workflow(root, selected), "already exists")
    expect_error(use_rust_workflow(root, selected, "missing", overwrite = TRUE), "No workspace")
    expect_identical(readLines(rust), "custom")
    use_rust_workflow(root, selected, "core-lib", overwrite = TRUE)
    expect_identical(yaml::read_yaml(rust)$env$R_PACKAGE_DIR, subdir)
  }
})

test_that("workflow paths cannot escape the repository or inject Actions expressions", {
  root <- withr::local_tempdir()
  expect_error(use_rust_workflow(root), "No R package")
  expect_error(use_rust_workflow(root, "../other"), "inside the Rust project")
  expect_error(use_rust_workflow(root, "${{ github.ref }}"), "Actions expressions")
  expect_error(use_rust_workflow(root, "my\npackage"), "line breaks")
  expect_error(use_rust_workflow(root, "rpkg"), "Rust bridge")
  expect_false(dir.exists(file.path(root, ".github")))

  skip_on_os("windows")
  outside <- withr::local_tempdir()
  fs::link_create(outside, file.path(root, ".github"))
  expect_error(use_rust_workflow(root, "rpkg", overwrite = TRUE), "symbolic link")
  expect_false(dir.exists(file.path(outside, "workflows")))
})
