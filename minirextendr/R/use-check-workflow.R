#' Add GitHub Actions checks to a Rust monorepo
#'
#' `use_check_workflow()` writes `.github/workflows/R-CMD-check.yaml` for an
#' rv project. Its root `rproject.toml` should include the local package with
#' `path = "."` and `directory` set to its subdirectory, plus minirextendr,
#' devtools and rcmdcheck. Each Linux runner selects its own R version,
#' syncs the project and checks a vendored source package.
#'
#' `use_rust_workflow()` writes `.github/workflows/rust.yml`. It checks
#' formatting in both Cargo workspaces and runs Clippy and tests on the
#' root workspace. It does not need rv.
#'
#' `use_webr_workflow()` writes `.github/workflows/webr.yml`. It checks
#' the Rust library for wasm32 on pull requests. Add the `webr` label to
#' run the native and WebAssembly installs and the Node smoke test, including
#' any `tests/testthat` suite. Pushes to `main` and manual runs do both.
#' The workflow uses the public webR image and does not need rv.
#'
#' @param path Repository root containing the Rust workspace.
#' @param rpkg_subdir Relative path to the R package. By default, find a
#'   single miniextendr package directly under `path`.
#' @param crate_name Rust library package name for the job label. Defaults
#'   to the root library or the only library in the workspace.
#' @param overwrite If `TRUE`, replace an existing workflow of the same name.
#' @return Path to the written workflow, invisibly.
#' @seealso [use_release_workflow()]
#' @export
use_check_workflow <- function(path = ".", rpkg_subdir = NULL, crate_name = NULL,
                               overwrite = FALSE) {
  if (!file.exists(file.path(path, "rproject.toml"))) {
    cli::cli_abort("Set up rv at the repository root first. No {.file rproject.toml} in {.path {path}}.")
  }
  write_monorepo_workflow("R-CMD-check.yaml", path, rpkg_subdir, crate_name, overwrite)
}

#' @rdname use_check_workflow
#' @export
use_rust_workflow <- function(path = ".", rpkg_subdir = NULL, crate_name = NULL,
                              overwrite = FALSE) {
  write_monorepo_workflow("rust.yml", path, rpkg_subdir, crate_name, overwrite)
}

#' @rdname use_check_workflow
#' @export
use_webr_workflow <- function(path = ".", rpkg_subdir = NULL, crate_name = NULL,
                              overwrite = FALSE) {
  write_monorepo_workflow("webr.yml", path, rpkg_subdir, crate_name, overwrite)
}

#' Render a monorepo workflow without expanding GitHub Actions expressions
#' @inheritParams use_check_workflow
#' @param template Bundled workflow filename.
#' @return Path to the written workflow, invisibly.
#' @keywords internal
write_monorepo_workflow <- function(template, path, rpkg_subdir, crate_name, overwrite) {
  root <- normalizePath(path, winslash = "/", mustWork = TRUE)
  dir <- file.path(path, ".github", "workflows")
  dest <- file.path(dir, template)
  if (any(fs::link_exists(c(dirname(dir), dir, dest)))) {
    cli::cli_abort("Cannot write {.path {dest}} through a symbolic link.")
  }
  if (file.exists(dest) && !isTRUE(overwrite)) {
    cli::cli_abort(c("{.path {dest}} already exists.",
                     "i" = "Use {.code overwrite = TRUE} to replace it."))
  }

  subdir <- rpkg_subdir %||% find_rpkg_subdir(root)
  if (is.null(subdir)) {
    cli::cli_abort("No R package detected in {.path {root}}. Supply {.arg rpkg_subdir}.")
  }
  subdir <- scaffold_rpkg_dir(subdir, root)
  # This is a YAML scalar, an Actions string and a rust-cache workspace spec.
  if (grepl("[\r\n]|\\$\\{\\{|->", subdir)) {
    cli::cli_abort("{.arg rpkg_subdir} cannot contain line breaks, Actions expressions or arrows.")
  }
  pkg <- file.path(root, subdir)
  if (!file.exists(file.path(pkg, "DESCRIPTION")) ||
      !file.exists(file.path(pkg, "src", "rust", "Cargo.toml")) ||
      !fs::path_has_parent(fs::path_real(pkg), root)) {
    cli::cli_abort("Expected an R package with a Rust bridge inside {.path {root}} at {.path {subdir}}.")
  }
  crate <- get_monorepo_crate(file.path(root, "Cargo.toml"), crate_name)
  src <- system.file("templates", template, package = "minirextendr", mustWork = TRUE)
  lines <- readLines(src)
  lines <- gsub("{{crate_name}}", crate$name, lines, fixed = TRUE)
  lines <- gsub("{{rpkg_name}}", gsub("'", "''", subdir, fixed = TRUE), lines, fixed = TRUE)
  fs::dir_create(dir)
  writeLines(lines, dest)
  cli::cli_alert_success("Written {.path {dest}}")
  invisible(dest)
}
