# Release workflow scaffolding

#' Add an r-release.yml workflow with miniextendr platform fixes
#'
#' Copies the bundled `r-release.yml` template into a target package's
#' `.github/workflows/` directory. The template encodes the four platform
#' gotchas surfaced when running release workflows against AlmaLinux 8
#' container builds and macOS arm64 runners (issue #448):
#'
#' 1. `LANG=C.UTF-8` scoped to container jobs -- AlmaLinux 8 minimal defaults
#'    to the `C` locale, which fails miniextendr's UTF-8 assertion.
#' 2. Not set workflow-wide -- macOS rejects `C.UTF-8` (glibc-only identifier).
#' 3. `dnf install git gh` + `gh auth setup-git` for AlmaLinux 8 minimal.
#' 4. `CARGO_NET_GIT_FETCH_WITH_CLI=true` workflow-wide so cargo uses the
#'    system git binary and can authenticate private git dependencies.
#'
#' See the [release workflow guide](https://a2-ai.github.io/miniextendr/manual/release-workflow/)
#' for the full platform rationale and the explanation of the UTF-8 check.
#'
#' For **monorepo layouts** (where the R package lives in a subdirectory such as
#' `rpkg/`), set `rpkg_subdir` so dependency setup and the release build both
#' run in that directory. The workflow builds the offline source tarball with
#' [miniextendr_build_tarball()] and checks that archive. When `rpkg_subdir`
#' is `NULL` (default) and `auto_detect_subdir` is `TRUE` (default),
#' auto-detection via `detect_project_type()` is attempted.
#' For a confirmed standalone package, set `auto_detect_subdir = FALSE` to skip
#' detection and write the plain template unchanged.
#'
#' @param path Path to the package root (standalone) or monorepo workspace root.
#'   Defaults to `"."`.
#' @param rpkg_subdir For monorepo layouts: name of the R package subdirectory
#'   (e.g. `"rpkg"`). If `NULL` (default) and `auto_detect_subdir` is `TRUE`,
#'   the subdirectory is auto-detected. If a string, it is used directly
#'   regardless of `auto_detect_subdir`.
#' @param auto_detect_subdir If `TRUE` (default) and `rpkg_subdir` is `NULL`,
#'   attempts to auto-detect the monorepo layout via `detect_project_type()`.
#'   Set to `FALSE` to force standalone mode and suppress auto-detection.
#' @param overwrite If `TRUE`, replace an existing
#'   `.github/workflows/r-release.yml`. Default `FALSE`.
#' @return The path to the written file, invisibly.
#' @export
use_release_workflow <- function(path = ".", rpkg_subdir = NULL,
                                  auto_detect_subdir = TRUE,
                                  overwrite = FALSE) {
  dest_dir <- file.path(path, ".github", "workflows")
  dest_file <- file.path(dest_dir, "r-release.yml")

  if (fs::file_exists(dest_file) && !overwrite) {
    cli::cli_abort(c(
      "{.path {dest_file}} already exists.",
      "i" = "Use {.code overwrite = TRUE} to replace it."
    ))
  }

  # Resolve rpkg_subdir:
  #   - explicit string -> use it directly.
  #   - NULL + auto_detect_subdir = TRUE -> attempt auto-detection.
  #   - NULL + auto_detect_subdir = FALSE -> standalone (no detection).
  resolved_subdir <- NULL
  if (!is.null(rpkg_subdir)) {
    resolved_subdir <- as.character(rpkg_subdir)
  } else if (auto_detect_subdir) {
    resolved_path <- normalizePath(path, mustWork = FALSE)
    project_type <- detect_project_type(resolved_path)
    if (identical(project_type, "monorepo") &&
        !file.exists(file.path(resolved_path, "configure.ac"))) {
      resolved_subdir <- find_rpkg_subdir(resolved_path)
      if (is.null(resolved_subdir)) {
        cli::cli_warn(c(
          "Monorepo layout detected but could not find an rpkg subdirectory.",
          "i" = "Pass {.code rpkg_subdir = '<name>'} explicitly for a monorepo-aware workflow."
        ))
      }
    }
  }

  src <- system.file("templates", "r-release.yml", package = "minirextendr",
                     mustWork = TRUE)

  fs::dir_create(dest_dir, recurse = TRUE)

  if (is.null(resolved_subdir)) {
    # Standalone: copy template unchanged.
    fs::file_copy(src, dest_file, overwrite = TRUE)
  } else {
    # The dependency action and release build both read this workflow setting.
    lines <- readLines(src, warn = FALSE)
    lines[lines == '  R_PACKAGE_DIR: "."'] <- paste0(
      "  R_PACKAGE_DIR: ", encodeString(resolved_subdir, quote = '"')
    )
    writeLines(lines, dest_file)
  }

  cli::cli_alert_success("Written {.path {dest_file}}")
  cli::cli_alert_info(c(
    "Review the template and extend it with your package's setup steps.",
    "i" = "See {.url https://a2-ai.github.io/miniextendr/manual/release-workflow/} for the rationale."
  ))

  invisible(dest_file)
}
