#' Initialize an rv project for a package or a Rust workspace
#'
#' Run this once at the repository root with rv 0.23.0 or newer installed.
#' Review `rproject.toml`, close R sessions using the project library, then
#' run `rv sync` in a terminal there. Start R from that same directory so
#' `.Rprofile` activates the library. Sync replaces the library, including
#' local development installs.
#'
#' The default local dependency installs the package itself. For a monorepo
#' its `path` is the repository root and `directory` selects the R package,
#' keeping sibling Rust crates available to `bootstrap.R`. The helper also
#' adds minirextendr from Git. It never runs `rv sync` or replaces an existing
#' rv project. It preserves startup code and existing link mode choices.
#'
#' @param path Repository root containing an R package or a Rust workspace.
#' @param r_version R version for rv. Defaults to the running major and minor.
#' @param self Include the local R package in the dependencies.
#' @param rpkg_subdir Relative path to the R package in a monorepo.
#'   A single immediate miniextendr package is detected automatically.
#' @param repositories Named character vector of repository URLs, in priority order.
#' @param dependencies_only Install just the local package's dependencies.
#' @param install_suggestions Install the local package's suggested packages.
#' @param branch Branch of `A2-ai/miniextendr` to use. Defaults to `main`
#'   unless `commit` is supplied.
#' @param commit Git commit to pin instead of tracking a branch.
#' @param packages Additional R packages for development.
#' @return Path to the generated `rproject.toml`, invisibly.
#' @export
use_rv <- function(path = ".", r_version = paste(R.version$major,
                     sub("\\..*$", "", R.version$minor), sep = "."), self = TRUE,
                   rpkg_subdir = NULL, repositories = c(CRAN = "https://cloud.r-project.org/"),
                   dependencies_only = FALSE, install_suggestions = TRUE,
                   branch = NULL, commit = NULL,
                   packages = c("devtools", "testthat", "rcmdcheck")) {
  root <- normalizePath(path, winslash = "/", mustWork = TRUE)
  if (is.null(rpkg_subdir) && !file.exists(file.path(root, "DESCRIPTION"))) {
    rpkg_subdir <- find_rpkg_subdir(root)
    if (is.null(rpkg_subdir)) {
      cli::cli_abort("No R package detected in {.path {root}}. Supply {.arg rpkg_subdir}.")
    }
  }
  subdir <- if (!is.null(rpkg_subdir)) scaffold_rpkg_dir(rpkg_subdir, root)
  desc <- file.path(root, subdir %||% ".", "DESCRIPTION")
  if (!file.exists(desc)) cli::cli_abort("Missing {.path {desc}}.")
  package <- mx_desc_get_field("Package", file = desc)
  check_scaffold_package_name(package)

  # Validate the entire configuration before changing any project files.
  owned <- file.path(root, c("rproject.toml", "rv.lock", "rv"))
  existing <- owned[file.exists(owned) | fs::link_exists(owned)]
  if (length(existing)) {
    cli::cli_abort("An rv project already exists. Leaving {.path {existing}} unchanged.")
  }
  files <- file.path(root, c(".Rprofile", ".Renviron", ".envrc", ".gitignore",
                             if (is.null(subdir)) ".Rbuildignore", ".claude/settings.json"))
  if (fs::link_exists(file.path(root, ".claude")) || any(fs::link_exists(files) | dir.exists(files))) {
    cli::cli_abort("Expected regular project files. Check links and directories in {.path {root}}.")
  }
  config <- rv_project_config(package, subdir, self, r_version, repositories, dependencies_only,
                              install_suggestions, branch, commit, packages)
  claude <- rv_claude_settings(root)
  profile <- file.path(root, ".Rprofile")
  startup <- if (file.exists(profile)) readLines(profile, warn = FALSE)
  if (any(grepl("(rv/scripts|renv/activate)[/.]", startup))) {
    cli::cli_abort("{.file .Rprofile} already activates a project library.")
  }

  check_installed_cmd("rv")
  version <- run_rv("--version")
  number <- regmatches(version, regexpr("[0-9]+[.][0-9]+[.][0-9]+", version))
  if (length(number) != 1L || numeric_version(number) < "0.23.0") {
    cli::cli_abort("Install rv 0.23.0 or newer for subdirectory dependencies.")
  }
  # Ask rv for the startup scripts, then let its own parser validate our TOML.
  stage <- tempfile("rv-project-")
  on.exit(unlink(stage, recursive = TRUE), add = TRUE)
  run_rv(c("init", "--r-version", shQuote(r_version), shQuote(stage)))
  staged <- file.path(stage, "rproject.toml")
  writeLines(config, staged)
  run_rv(c("library", "--config-file", shQuote(staged)))

  with_project(root, package = FALSE)
  usethis::use_git_ignore(".Renviron")
  if (is.null(subdir)) {
    usethis::use_build_ignore(c("^rv$", "^rv\\.lock$", "^rproject\\.toml$", "^\\.Rprofile$",
                                "^\\.Renviron$", "^\\.envrc$", "^\\.claude$"), escape = FALSE)
  }
  fs::dir_copy(file.path(stage, "rv"), file.path(root, "rv"))
  dest <- file.path(root, "rproject.toml")
  fs::file_copy(staged, dest)
  writeLines(c(readLines(file.path(stage, ".Rprofile")), startup), profile)
  for (name in c(".Renviron", ".envrc")) {
    file <- file.path(root, name)
    lines <- if (file.exists(file)) readLines(file, warn = FALSE)
    if (!any(grepl("^\\s*(export\\s+)?RV_LINK_MODE\\s*=", lines))) {
      set <- paste0(if (name == ".envrc") "export ", "RV_LINK_MODE=symlink")
      writeLines(c(lines, set), file)
    }
  }
  if (!is.null(claude)) writeLines(claude, file.path(root, ".claude", "settings.json"))

  cli::cli_alert_success("Created {.path {dest}}.")
  cli::cli_alert_info("Close active project sessions, run {.code rv sync}, then start R from the repository root.")
  invisible(dest)
}

#' Prepare the rv project files
#' @inheritParams use_rv
#' @param package Package name from DESCRIPTION.
#' @param subdir Package directory relative to the repository, or `NULL`.
#' @param root Absolute repository root.
#' @param args Command arguments for rv.
#' @return The TOML lines, the optional Claude settings JSON or rv command output.
#' @keywords internal
rv_project_config <- function(package, subdir, self, r_version, repositories, dependencies_only,
                              install_suggestions, branch, commit, packages) {
  if (!is.null(branch) && !is.null(commit)) cli::cli_abort("Choose either {.arg branch} or {.arg commit}.")
  scalar <- function(x) is.character(x) && length(x) == 1L && !is.na(x) && nzchar(trimws(x))
  if (!scalar(r_version) || !grepl("^[0-9]+[.][0-9]+([.][0-9]+)?$", r_version)) {
    cli::cli_abort("Supply {.arg r_version} as a version string such as {.val 4.6}.")
  }
  ref <- commit %||% branch %||% "main"
  if (!scalar(ref)) cli::cli_abort("Supply a single Git branch or commit.")
  if (!is.character(repositories) || (length(repositories) &&
      (is.null(names(repositories)) || anyDuplicated(names(repositories)) ||
       anyNA(names(repositories)) || any(!nzchar(names(repositories))) ||
       anyNA(repositories) || any(!nzchar(repositories))))) {
    cli::cli_abort("Supply {.arg repositories} as a named character vector of URLs.")
  }
  if (!is.character(packages) || anyNA(packages) || any(!nzchar(packages))) {
    cli::cli_abort("Supply {.arg packages} as a character vector of package names.")
  }
  for (flag in list(self, dependencies_only, install_suggestions)) {
    if (!is.logical(flag) || length(flag) != 1L || is.na(flag)) {
      cli::cli_abort("Supply single logical values for the local dependency options.")
    }
  }
  quoted <- function(x) encodeString(x, quote = '"')
  # rv add --path . --directory rpkg loses directory in rv 0.23.2 (A2-ai/rv#538).
  # The root must accompany the subdirectory so bootstrap sees sibling crates.
  c("[project]", paste("name =", quoted(package)), paste("r_version =", quoted(r_version)),
    "repositories = [",
    sprintf("    { alias = %s, url = %s },", quoted(names(repositories)), quoted(repositories)),
    "]", "dependencies = [", sprintf("    %s,", quoted(packages)),
    sprintf(paste0('    { name = "minirextendr", git = "https://github.com/A2-ai/miniextendr.git", ',
                   'directory = "minirextendr", %s = %s },'),
            if (is.null(commit)) "branch" else "commit", quoted(ref)),
    if (self) sprintf('    { name = %s, path = "."%s, dependencies_only = %s, install_suggestions = %s },',
                      quoted(package), if (is.null(subdir)) "" else paste0(", directory = ", quoted(subdir)),
                      tolower(dependencies_only), tolower(install_suggestions)),
    "]")
}

#' @rdname rv_project_config
run_rv <- function(args) {
  output <- run_command("rv", args)
  if (!is.null(attr(output, "status"))) {
    cli::cli_abort(c("Could not run {.code rv {args[[1L]]}}.", "x" = "{paste(output, collapse = '\\n')}"))
  }
  output
}

#' @rdname rv_project_config
rv_claude_settings <- function(root) {
  file <- file.path(root, ".claude", "settings.json")
  if (!file.exists(file) && !dir.exists(file.path(root, ".claude", "skills"))) return(NULL)
  if (!requireNamespace("jsonlite", quietly = TRUE)) {
    cli::cli_abort("Install {.pkg jsonlite} to merge {.file .claude/settings.json}.")
  }
  text <- if (file.exists(file)) paste(readLines(file, warn = FALSE), collapse = "\n") else "{}"
  if (!jsonlite::validate(text)) cli::cli_abort("Invalid JSON in {.file .claude/settings.json}.")
  settings <- jsonlite::parse_json(text)
  if (is.null(names(settings)) || ("env" %in% names(settings) && is.null(names(settings[["env"]])))) {
    cli::cli_abort("Expected an object with an optional {.field env} object in {.file .claude/settings.json}.")
  }
  if ("RV_LINK_MODE" %in% names(settings[["env"]])) return(NULL)
  settings[["env"]][["RV_LINK_MODE"]] <- "symlink"
  jsonlite::toJSON(settings, auto_unbox = TRUE, null = "null", digits = NA, pretty = TRUE)
}
