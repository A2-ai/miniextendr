#' Select R system libraries for a Rust-backed package
#'
#' Add one or several libraries to the package's
#' `Config/miniextendr/SystemLibs` field. Source and vendored installs then use
#' those providers on an ordinary `R CMD INSTALL`. Each library also has a
#' Cargo selector, for example `r-system-zlib`. Use `"all"` explicitly to
#' select the aggregate `r-system-libs` feature.
#'
#' @param libraries One or more choices from the usage above. Unique
#'   abbreviations are accepted as in [match.arg()]. Select `"all"` explicitly
#'   for every supported library. Calling without a choice lists the options.
#'   Repeated calls accumulate selections. See `r_system_libraries()` for
#'   the corresponding Rust crates.
#' @param path Path to the R package or a workspace with one R package.
#' @param add_crates Add the selected libraries' sys crates as direct Rust
#'   dependencies. Set to `FALSE` for bindings already supplied by another
#'   crate, or when writing your own FFI. Existing normal dependency
#'   declarations retain their versions, aliases, features and target restrictions.
#' @return `use_r_system_deps()` invisibly returns the configured selections.
#'   `r_system_libraries()` returns a character vector of Cargo binding crate
#'   specifications named by library.
#' @examples
#' r_system_libraries()
#' \dontrun{
#' use_r_system_deps("zlib")
#' use_r_system_deps(c("blas", "lapack"))
#' use_r_system_deps("zstd", add_crates = FALSE)
#' use_r_system_deps("all", add_crates = FALSE)
#' }
#' @export
use_r_system_deps <- function(libraries = c("zlib", "bzip2", "libdeflate", "zstd", "xz",
                                             "pcre2", "curl", "cairo", "pango", "png",
                                             "tiff", "blas", "lapack", "all"),
                              path = ".", add_crates = TRUE) {
  provider <- r_system_provider()
  choices <- c(names(provider$system_crates), "all")
  if (missing(libraries))
    cli::cli_abort("Select one or more R system libraries from: {paste(choices, collapse = ', ')}.")
  validate_non_empty_char(libraries, "libraries")
  requested <- vapply(trimws(libraries), function(lib) {
    tryCatch(match.arg(lib, choices), error = function(e) NA_character_)
  }, character(1), USE.NAMES = FALSE)
  if (anyNA(requested)) {
    invalid <- paste(unique(libraries[is.na(requested)]), collapse = ", ")
    cli::cli_abort(c("Unknown or ambiguous R system libraries: {invalid}.",
                     "i" = "Choices: {paste(choices, collapse = ', ')}."))
  }
  requested <- unique(requested)
  if (!is.logical(add_crates) || length(add_crates) != 1L || is.na(add_crates))
    cli::cli_abort("{.arg add_crates} must be TRUE or FALSE.")
  with_project(path)
  root <- usethis::proj_get()
  config <- file.path(root, "configure.ac")
  if (!file.exists(config) || !any(grepl("Config/miniextendr/SystemLibs", readLines(config, warn = FALSE), fixed = TRUE))) {
    cli::cli_abort(c("This package needs the per-library scaffold.",
                     "i" = "Run {.fn upgrade_miniextendr_package} before selecting libraries."))
  }

  desc <- file.path(root, "DESCRIPTION")
  previous <- unname(mx_desc_get_field("Config/miniextendr/SystemLibs", desc, default = ""))
  selection <- unique(c(trimws(strsplit(previous, ",", fixed = TRUE)[[1L]]), requested))
  selectors <- provider$system_features(selection)
  if ("all" %in% selection) selection <- "all"
  manifest <- normalizePath(cargo_toml_path(), winslash = "/")
  old <- setwd(dirname(manifest))
  on.exit(setwd(old), add = TRUE)
  workspace <- read_workspace_metadata(manifest)
  pkg <- Filter(function(pkg) identical(normalizePath(pkg$manifest_path, winslash = "/"), manifest),
                workspace$packages)[[1L]]
  specs <- provider$system_crates
  if (!"all" %in% requested) specs <- specs[requested]
  existing <- Filter(function(dep) is.null(dep$kind), pkg$dependencies)
  missing <- unname(specs[!sub("@.*", "", specs) %in% vapply(existing, `[[`, "", "name")])
  if (add_crates && length(missing)) {
    # Cargo can edit the manifest before reporting a resolution error. Keep
    # the project's original manifest and lock in that case.
    lock <- file.path(workspace$workspace_root, "Cargo.lock")
    originals <- c(manifest, lock)[file.exists(c(manifest, lock))]
    contents <- lapply(originals, function(f) readBin(f, "raw", n = file.size(f)))
    tryCatch(cargo_add(path = root, dep = missing, no_default_features = TRUE),
             error = function(e) {
               for (i in seq_along(originals)) writeBin(contents[[i]], originals[i])
               if (!lock %in% originals && file.exists(lock)) unlink(lock)
               stop(e)
             })
  }
  # Upgrades preserve the author's Cargo.toml, which can predate the selectors.
  for (feature in setdiff(selectors, names(pkg$features))) add_cargo_feature(feature, character())
  value <- paste(selection, collapse = ", ")
  if (!identical(value, previous)) mx_desc_set(desc, "Config/miniextendr/SystemLibs" = value)
  cli::cli_alert_success("Configured R system libraries: {.val {selection}}.")
  invisible(selection)
}

#' @rdname use_r_system_deps
#' @export
r_system_libraries <- function() r_system_provider()$system_crates

#' Load the package build helper's library catalogue
#' @return An environment containing the shipped provider catalogue and selectors.
#' @keywords internal
r_system_provider <- function() {
  env <- new.env(parent = baseenv())
  sys.source(system.file("templates/rpkg/tools/cargo-native.R", package = "minirextendr", mustWork = TRUE), env)
  env
}
