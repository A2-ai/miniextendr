# Internal utility functions for minirextendr

#' Set active project for the duration of the calling function
#'
#' Calls `usethis::local_project()` so that all downstream
#' `usethis::proj_path()` / `usethis::proj_get()` calls resolve relative
#' to `path`. The project is restored when the calling function exits.
#'
#' Package helpers use a directory containing `DESCRIPTION`. From a workspace
#' with exactly one marked miniextendr package, they select that package and
#' print its path. An ambiguous or missing package is reported before any edit.
#'
#' @param path Package or project directory. `"."` and `NULL` inherit the active
#'   usethis project. The outer call names that project if it differs from the
#'   working directory.
#' @param package Whether to resolve an R package. Workspace tools and
#'   scaffolders that create `DESCRIPTION` use the project directory directly.
#' @param on_invalid Function to report an unresolved package path. The validator
#'   reports the diagnostic and returns `FALSE`; other helpers abort.
#' @param .local_envir Environment where the deferred restore should run
#'   (default: the caller's frame, i.e. the function that called
#'   `with_project()`).
#' @return Invisibly, whether the project was selected.
#' @keywords internal
with_project <- function(path, .local_envir = parent.frame(), package = TRUE,
                         on_invalid = cli::cli_abort) {
  implicit <- is.null(path) || identical(path, ".")
  if (implicit) {
    path <- tryCatch(usethis::proj_get(), error = function(e) ".")
  }
  path <- normalizePath(path, mustWork = FALSE)
  if (implicit && !identical(path, normalizePath(getwd())) &&
      !identical(path, getOption("minirextendr.scoped_project"))) {
    cli::cli_alert_info("Using active project {.path {path}}.")
  }

  if (package && !file.exists(file.path(path, "DESCRIPTION"))) {
    call_name <- as.character(sys.call(-1L)[[1L]])
    caller <- call_name[length(call_name)]
    found <- if (dir.exists(path)) rpkg_subdir_candidates(path) else character()
    # Ignore configure scripts in non-package tooling directories.
    found <- found[file.exists(file.path(path, found, "DESCRIPTION"))]
    if (length(found) != 1L) {
      candidates <- found
      if (!length(candidates) && dir.exists(path)) {
        dirs <- list.dirs(path, full.names = FALSE, recursive = FALSE)
        candidates <- dirs[file.exists(file.path(path, dirs, "DESCRIPTION"))]
      }
      if (!length(candidates)) candidates <- "<package directory>"
      examples <- cli::cli_vec(
        sprintf('%s("%s")', caller, file.path(path, candidates)),
        list("vec-last" = " or ")
      )
      on_invalid(c(
        if (length(found)) {
          "{.path {path}} holds {length(found)} miniextendr packages."
        } else {
          "DESCRIPTION not found in {.path {path}}. This directory is not an R package."
        },
        "i" = "Pass the package directory as {.arg path}, e.g. {.code {examples}}."
      ))
      return(invisible(FALSE))
    }
    path <- file.path(path, found)
    cli::cli_alert_info("Monorepo layout detected: {.fn {caller}} runs on the package {.path {path}}.")
  }

  withr::local_options(list(minirextendr.scoped_project = path), .local_envir = .local_envir)
  usethis::local_project(path, .local_envir = .local_envir, quiet = TRUE,
                         force = TRUE, setwd = FALSE)
  invisible(TRUE)
}

# Template type for current session (used by template functions)
.template_type <- new.env(parent = emptyenv())
.template_type$current <- "rpkg"

#' Set template type for scaffolding
#'
#' Records the session-wide template type that [template_path()],
#' [use_template()] and [template_data()] read back via
#' [get_template_type()].
#'
#' @param type Either "rpkg" (standalone R package) or "monorepo" (Rust workspace)
#' @return The validated `type`, invisibly.
#' @keywords internal
set_template_type <- function(type = c("rpkg", "monorepo")) {
  type <- match.arg(type)
  .template_type$current <- type
  invisible(type)
}

#' Get current template type
#'
#' @return The current template type, `"rpkg"` (the default) or
#'   `"monorepo"`, as last set by [set_template_type()].
#' @keywords internal
get_template_type <- function() {
  .template_type$current
}

#' Detect project type from directory structure
#'
#' Auto-detects whether the current project is:
#' - "monorepo": `path` has a `Cargo.toml`, or `path` has a `DESCRIPTION`
#'   and a `Cargo.toml` exists in `path` or one of its parents (an R package
#'   embedded in a Rust project)
#' - "rpkg": a standalone R package (has `DESCRIPTION`, no `Cargo.toml` in
#'   it or above it)
#'
#' The walk up the tree is [find_rust_root()].
#'
#' @param path Path to check (default: current project)
#' @return "monorepo" or "rpkg", or NULL if neither a `Cargo.toml` nor a
#'   `DESCRIPTION` is found in `path`.
#' @keywords internal
detect_project_type <- function(path = usethis::proj_get()) {
  # Check if we're in a Rust project (has Cargo.toml in current dir)
  cargo_toml <- file.path(path, "Cargo.toml")
  if (file.exists(cargo_toml)) {
    # Current directory is a Rust crate/workspace - this is a monorepo
    return("monorepo")
  }

  # Check if we're in an R package directory
  if (file.exists(file.path(path, "DESCRIPTION"))) {
    # Check if this rpkg is embedded in a Rust project (Cargo.toml anywhere up the tree)
    rust_root <- find_rust_root(path)
    if (!is.null(rust_root)) {
      # This is an rpkg inside a Rust project (monorepo)
      return("monorepo")
    }
    # Standalone R package
    return("rpkg")
  }

  NULL
}

#' Walk up directories to find a file
#'
#' Starting from `path`, walks up parent directories looking for `filename`.
#' Returns the directory containing the file, or NULL if not found. The walk
#' stops at the filesystem root (or after 100 levels).
#'
#' @param filename File to search for
#' @param path Starting directory
#' @return Path to the directory containing `filename`, or NULL
#' @keywords internal
find_root_with_file <- function(filename, path) {
  path <- normalizePath(path, mustWork = FALSE)
  for (i in seq_len(100)) {
    if (file.exists(file.path(path, filename))) return(path)
    parent <- dirname(path)
    if (parent == path) return(NULL)
    path <- parent
  }
  NULL
}

#' Find the root of a Rust project
#'
#' Walks up the directory tree from `path` (inclusive) to the nearest
#' directory containing a `Cargo.toml`, via [find_root_with_file()].
#'
#' @param path Path to start searching from (default: current project)
#' @return Path to Rust project root, or NULL if not found
#' @keywords internal
find_rust_root <- function(path = usethis::proj_get()) {
  find_root_with_file("Cargo.toml", path)
}

#' Get path to package template
#'
#' For "rpkg" templates, returns templates from `templates/rpkg/`.
#' For "monorepo" templates, returns templates from `templates/monorepo/`.
#'
#' @param name Name of the template file (relative to template type directory)
#' @param subdir Optional subdirectory within the template type
#' @return Full path to the template
#' @keywords internal
template_path <- function(name, subdir = NULL) {
  type <- get_template_type()
  if (!is.null(subdir)) {
    path <- file.path("templates", type, subdir, name)
  } else {
    path <- file.path("templates", type, name)
  }
  system.file(path, package = "minirextendr", mustWork = TRUE)
}

#' Get path to bundled script
#'
#' @param name Name of the script file
#' @return Full path to the script
#' @keywords internal
script_path <- function(name) {
  system.file("scripts", name, package = "minirextendr", mustWork = TRUE)
}

# region: shared scaffold content --------------------------------------------
# Byte-identical fragments needed by more than one of the three scaffold
# paths (standalone `use_miniextendr()`, monorepo `create_rpkg_subdirectory()`,
# inline `scaffold_inline_package()`). Centralized here so a change to one
# path can't silently diverge from the others. See audit
# `2026-07-03-dogfooding-minirextendr-r.md` finding #4.

#' `Config/build/*` DESCRIPTION fields required by miniextendr rpkgs
#'
#' Applied via `mx_desc_set()` in the standalone path
#' (`use_miniextendr_description()`) and baked into the hand-written
#' DESCRIPTION literal in the monorepo path (`create_rpkg_subdirectory()`,
#' which never has an existing DESCRIPTION to update). Not used by the inline
#' `rust_source()` path, which only needs `Config/build/bootstrap`.
#'
#' @keywords internal
MX_CONFIG_BUILD_FIELDS <- c(
  "Config/build/bootstrap" = "TRUE",
  "Config/build/never-clean" = "true",
  "Config/build/extra-sources" = "src/rust/Cargo.lock"
)

#' Minimum R version required by miniextendr-backed packages
#'
#' Every scaffold path writes this into the generated DESCRIPTION as
#' `Depends: R (>= 4.4)`. Keep in lock-step with
#' `rpkg/DESCRIPTION` and the CLI mirror (`R_VERSION_FLOOR` in
#' `miniextendr-cli/src/scaffold.rs`, whose `r_floor_matches_minirextendr_and_rpkg`
#' test asserts all three agree).
#'
#' @keywords internal
MX_R_FLOOR <- "4.4"

#' `Depends` entry carrying the `MX_R_FLOOR` R version floor
#'
#' @return Character string, e.g. `"R (>= 4.4)"`.
#' @keywords internal
mx_r_depends_entry <- function() {
  sprintf("R (>= %s)", MX_R_FLOOR)
}

#' Minimum Rust version required by miniextendr-backed packages
#'
#' New workspaces set the Rust version in Cargo.toml. All scaffold paths
#' use the same floor in the SystemRequirements field of DESCRIPTION.
#' Keep this in sync with rust-version in the framework workspace.
#'
#' @keywords internal
MX_RUST_FLOOR <- "1.88"

#' @rdname MX_RUST_FLOOR
MX_RUST_SYSTEM_REQUIREMENT <- sprintf("Rust (>= %s)", MX_RUST_FLOOR)

#' Minimal roxygen2-managed NAMESPACE content
#'
#' Carries the roxygen2 header so a later `devtools::document()` treats the
#' file as roxygen-managed and overwrites it cleanly, plus the single
#' `useDynLib()` directive so the freshly built shared library loads before
#' the first `document()` pass. Shared by `use_miniextendr_namespace()`
#' (standalone) and `create_rpkg_subdirectory()` (monorepo).
#'
#' @param pkg_name Package name to substitute into `useDynLib()`.
#' @return Character string (NAMESPACE file content).
#' @keywords internal
mx_minimal_namespace <- function(pkg_name) {
  sprintf(
    "# Generated by roxygen2: do not edit by hand\n\nuseDynLib(%s, .registration = TRUE)\n",
    pkg_name
  )
}

#' Minimal LICENSE file content for `License: MIT + file LICENSE`
#'
#' Shared by `use_miniextendr_description()` (standalone) and
#' `create_rpkg_subdirectory()` (monorepo).
#'
#' @param pkg_name Package name to substitute as the copyright holder.
#' @return Character string (LICENSE file content).
#' @keywords internal
mx_license_content <- function(pkg_name) {
  sprintf("YEAR: %s\nCOPYRIGHT HOLDER: %s authors\n",
          format(Sys.Date(), "%Y"), pkg_name)
}

#' Ignore-file patterns from an ignore template
#'
#' Reads an ignore-file template (`Rbuildignore` / `gitignore`) and filters it
#' down to the bare patterns: blank lines and `#` comment lines are dropped.
#' Shared prep step between the standalone path
#' (`use_miniextendr_rbuildignore()` / `use_miniextendr_gitignore()`, which
#' hand the patterns to `usethis::use_build_ignore()` /
#' `usethis::use_git_ignore()` for append + dedupe into a possibly
#' pre-existing file) and the monorepo path (`create_rpkg_subdirectory()`,
#' which writes them to a brand-new file). Empirically the two write paths
#' produce byte-identical files when the target does not yet exist (usethis
#' writes exactly the given lines, in order, newline-terminated), so a fresh
#' scaffold gets the same ignore-file content on both paths. See #1151.
#'
#' @param template Template file name (`"Rbuildignore"` or `"gitignore"`),
#'   resolved against the active template type via `template_path()`.
#' @param subdir Optional subdirectory within the template type (e.g. `"rpkg"`
#'   when scaffolding the R package subdirectory of a monorepo).
#' @return Character vector of ignore patterns.
#' @keywords internal
mx_ignore_patterns <- function(template, subdir = NULL) {
  lines <- readLines(template_path(template, subdir = subdir))
  lines[nzchar(lines) & !grepl("^#", lines)]
}

#' Copy the bundled config.guess / config.sub autoconf helper scripts
#'
#' All three scaffold paths need these under `tools/` for cross-compilation
#' support (`AC_CONFIG_AUX_DIR([tools])` in configure.ac): the standalone
#' path (`use_miniextendr_config_scripts()`), the monorepo path
#' (`create_rpkg_subdirectory()`), and the inline path
#' (`scaffold_inline_package()`).
#'
#' A destination `config.guess` / `config.sub` whose `timestamp=` is newer
#' than the bundled copy's is kept (a package may have refreshed it from GNU
#' config), so an upgrade never downgrades it (#1711). An older destination,
#' or one with no parseable timestamp, is replaced.
#'
#' @param dest_dir Absolute path to the (already-created) destination directory.
#' @param display_prefix Path prefix used in the "Copied" / "Kept" messages, or
#'   `NULL` to suppress them (used by the quiet inline path).
#' @param tools_subdir Template subdirectory holding the `tools/` scripts,
#'   resolved against the active template type: `"tools"`, or `"rpkg/tools"`
#'   for the R package subdirectory of a monorepo.
#' @return Invisibly returns TRUE.
#' @keywords internal
copy_config_scripts <- function(dest_dir, display_prefix = dest_dir,
                                tools_subdir = "tools") {
  tools <- template_path(tools_subdir)
  # Feature detection is opt-in. The HTML reference and lock checker have
  # their own installation paths in a full package scaffold.
  scripts <- setdiff(list.files(tools, pattern = "[.]R$", recursive = TRUE),
                     c("detect-features.R", "build-html-reference.R", "lock-shape-check.R"))
  for (script in scripts) {
    dest <- file.path(dest_dir, script)
    fs::dir_create(dirname(dest))
    fs::file_copy(template_path(script, subdir = tools_subdir), dest, overwrite = TRUE)
  }
  for (script in c("config.guess", "config.sub")) {
    src <- script_path(script)
    dest <- file.path(dest_dir, script)
    bundled_ts <- config_script_timestamp(src)
    dest_ts <- config_script_timestamp(dest)
    # YYYY-MM-DD sorts correctly as a string.
    if (!is.na(dest_ts) && !is.na(bundled_ts) && dest_ts > bundled_ts) {
      if (!is.null(display_prefix)) {
        cli::cli_alert_info(
          "Kept {.path {file.path(display_prefix, script)}} ({dest_ts}), newer than the bundled {bundled_ts}"
        )
      }
      next
    }
    fs::file_copy(src, dest, overwrite = TRUE)
    fs::file_chmod(dest, "755")
    if (!is.null(display_prefix)) {
      bullet_created(file.path(display_prefix, script), "Copied")
    }
  }
  invisible(TRUE)
}

#' Read the `timestamp='YYYY-MM-DD'` line of a config.guess / config.sub
#'
#' GNU config stamps each release of both scripts with a line such as
#' `timestamp='2024-07-27'` near the top of the file.
#'
#' @param path Path to the script.
#' @return The date string, or `NA` when the file is missing or has no
#'   parseable timestamp line.
#' @keywords internal
config_script_timestamp <- function(path) {
  if (!file.exists(path)) return(NA_character_)
  lines <- readLines(path, n = 50L, warn = FALSE)
  hit <- regmatches(lines, regexpr("^timestamp='[0-9]{4}-[0-9]{2}-[0-9]{2}'", lines))
  if (length(hit) == 0L) return(NA_character_)
  substr(hit[[1L]], 12L, 21L)
}

# endregion -------------------------------------------------------------------

#' Use a minirextendr template
#'
#' Uses usethis' templating machinery to render and write a template from
#' the current template type directory. Always overwrites existing files —
#' both initial scaffolding (in empty directories) and upgrade paths rely
#' on the template being the source of truth. usethis::use_template() skips
#' silently in non-interactive mode when the target exists; deleting first
#' makes the behavior predictable.
#'
#' @param template Name of template file (relative to template type directory)
#' @param save_as Path to save the file (relative to project root)
#' @param data Named list of template variables for `{{variable}}` substitution
#' @param subdir Optional subdirectory within the template type (e.g., "rpkg" for monorepo)
#' @param open Whether to open the file after creation (only honoured in an
#'   interactive session)
#' @return Invisibly, the value of `usethis::use_template()`: `TRUE` if the
#'   file was written.
#' @keywords internal
use_template <- function(template, save_as = template, data = list(),
                         subdir = NULL, open = FALSE) {
  template_rel <- if (is.null(subdir)) {
    file.path(get_template_type(), template)
  } else {
    file.path(get_template_type(), subdir, template)
  }

  target_path <- usethis::proj_path(save_as)
  ensure_dir(dirname(target_path))

  if (fs::file_exists(target_path)) {
    fs::file_delete(target_path)
  }

  new <- usethis::use_template(
    template = template_rel,
    save_as = save_as,
    data = data,
    open = open && interactive(),
    package = "minirextendr"
  )

  invisible(new)
}

#' Copy a template with simple string replacements
#'
#' Unlike `use_template()`, this does NOT use mustache rendering.
#' It performs literal `{{{key}}}` replacements only, preserving
#' `{{just_variables}}` and other double-brace syntax.
#'
#' @param template Template file name
#' @param save_as Target file path (relative to project root)
#' @param data Named list of replacements (keys are matched as `{{{key}}}`)
#' @param subdir Optional subdirectory within template type
#' @return Invisibly `TRUE`; called for its side effect of writing
#'   `save_as` (creating its parent directory if needed).
#' @keywords internal
copy_template <- function(template, save_as = template, data = list(),
                          subdir = NULL) {
  src <- template_path(template, subdir = subdir)
  content <- readLines(src, warn = FALSE)
  text <- paste(content, collapse = "\n")

  for (key in names(data)) {
    text <- gsub(paste0("{{{", key, "}}}"), data[[key]], text, fixed = TRUE)
  }

  target_path <- usethis::proj_path(save_as)
  ensure_dir(dirname(target_path))
  writeLines(text, target_path)
  bullet_created(save_as)

  invisible(TRUE)
}

#' Check if a system command is available
#'
#' Looks `cmd` up on `PATH` with `Sys.which()` and aborts when it is missing.
#'
#' @param cmd Command name to check
#' @param msg Optional custom error message (a character vector, passed to
#'   `cli::cli_abort()`); `NULL` uses a generic "not found on PATH" message.
#' @return `TRUE` invisibly if available, otherwise aborts
#' @keywords internal
check_installed_cmd <- function(cmd, msg = NULL) {
  path <- Sys.which(cmd)
  if (path == "") {
    msg <- msg %||% paste0(
      cmd, " is required but not found on PATH. ",
      "Please install ", cmd, " and ensure it's available."
    )
    cli::cli_abort(msg)
  }
  invisible(TRUE)
}

#' Check autoconf availability
#'
#' @return `TRUE` invisibly if autoconf is on `PATH`; otherwise aborts with
#'   install hints.
#' @keywords internal
check_autoconf <- function() {
  check_installed_cmd(
    "autoconf",
    c(
      "autoconf is required for miniextendr packages.",
      "i" = "Install via: brew install autoconf (macOS) or apt install autoconf (Ubuntu)"
    )
  )
}

#' Check cargo/rustc availability
#'
#' @return `TRUE` invisibly if both `cargo` and `rustc` are on `PATH`;
#'   otherwise aborts.
#' @keywords internal
check_rust <- function() {
 check_installed_cmd(
    "cargo",
    c(
      "Rust toolchain is required for miniextendr packages.",
      "i" = "Install from https://rustup.rs"
    )
  )
  check_installed_cmd("rustc")
}

#' Get package name from current project
#'
#' @return Package name as string (the `Package` field of the active
#'   project's DESCRIPTION).
#' @keywords internal
get_package_name <- function() {
  mx_desc_get_field("Package", file = usethis::proj_path("DESCRIPTION"))
}

#' Get package version from current project
#'
#' @return The `Version` field of the active project's DESCRIPTION, or
#'   `"0.0.0.9000"` (the version a freshly scaffolded DESCRIPTION gets) when
#'   the field is missing.
#' @keywords internal
get_package_version <- function() {
  mx_desc_get_field("Version", file = usethis::proj_path("DESCRIPTION"),
                    default = "0.0.0.9000")
}

# =============================================================================
# DESCRIPTION file helpers (replaces desc package)
# =============================================================================

#' Read a single field from a DESCRIPTION file
#'
#' @param field Field name
#' @param file Path to DESCRIPTION
#' @param default Value if field missing
#' @return Field value as string (whitespace-trimmed), or `default` when the
#'   field is absent.
#' @keywords internal
mx_desc_get_field <- function(field, file, default = NA_character_) {
  dcf <- read.dcf(file, fields = field)
  val <- dcf[1, 1]
  if (is.na(val)) default else trimws(val)
}

#' Set fields in a DESCRIPTION file
#'
#' Replaces an existing field (including its continuation lines) in place,
#' or appends the field at the end of the file.
#'
#' @param file Path to DESCRIPTION
#' @param ... Named values to set (e.g., Package = "foo")
#' @return `NULL` invisibly; called for its side effect of rewriting `file`.
#' @keywords internal
mx_desc_set <- function(file, ...) {
  fields <- list(...)
  lines <- readLines(file, warn = FALSE)

  for (nm in names(fields)) {
    val <- fields[[nm]]
    # Find existing field line
    pattern <- paste0("^", nm, ":")
    idx <- grep(pattern, lines)

    new_line <- paste0(nm, ": ", val)

    if (length(idx) > 0) {
      # Replace existing field (and any continuation lines)
      end <- idx[1]
      while (end < length(lines) && grepl("^\\s", lines[end + 1])) {
        end <- end + 1
      }
      lines <- c(lines[seq_len(idx[1] - 1)], new_line,
                  if (end < length(lines)) lines[(end + 1):length(lines)])
    } else {
      # Append new field before last empty line or at end
      lines <- c(lines, new_line)
    }
  }

  writeLines(lines, file)
}

#' Ensure DESCRIPTION declares at least the miniextendr R version floor
#'
#' Merges `R (>= MX_R_FLOOR)` into the `Depends` field rather than
#' overwriting it: no `Depends` field adds one carrying the floor; an
#' existing `Depends` without an `R` entry gains the floor (prepended, other
#' entries untouched); an `R` entry with a provably lower `>=`/`>` floor —
#' or no version constraint at all — is raised; a floor already at or above
#' `MX_R_FLOOR`, or a constraint using another operator, is left untouched.
#' Mirrored by `desc_ensure_r_floor()` in `miniextendr-cli/src/scaffold.rs`.
#'
#' @param file Path to DESCRIPTION
#' @return Invisibly, `TRUE` if the file was modified
#' @keywords internal
mx_desc_ensure_r_floor <- function(file) {
  floor_entry <- mx_r_depends_entry()
  depends <- mx_desc_get_field("Depends", file = file, default = "")
  if (!nzchar(depends)) {
    mx_desc_set(file, "Depends" = floor_entry)
    return(invisible(TRUE))
  }

  entries <- trimws(strsplit(depends, ",")[[1]])
  entries <- entries[nzchar(entries)]
  entry_names <- trimws(sub("\\(.*$", "", entries))
  r_idx <- which(entry_names == "R")[1]

  if (is.na(r_idx)) {
    entries <- c(floor_entry, entries)
  } else {
    entry <- entries[r_idx]
    m <- regmatches(entry, regexec("\\(\\s*(>=?)\\s*([0-9.]+)\\s*\\)", entry))[[1]]
    if (length(m) == 3 && utils::compareVersion(m[3], MX_R_FLOOR) >= 0) {
      # Existing floor already satisfies ours.
      return(invisible(FALSE))
    }
    if (length(m) == 0 && grepl("(", entry, fixed = TRUE)) {
      # A constraint we can't compare (e.g. `R (== 4.4)`): leave it alone.
      return(invisible(FALSE))
    }
    # Bare `R` or a provably lower `>=`/`>` floor: raise to ours.
    entries[r_idx] <- floor_entry
  }

  mx_desc_set(file, "Depends" = paste(entries, collapse = ", "))
  invisible(TRUE)
}

#' Get dependencies from DESCRIPTION
#'
#' @param file Path to DESCRIPTION
#' @return Data frame with columns: type, package, version
#' @keywords internal
mx_desc_get_deps <- function(file) {
  dcf <- read.dcf(file)
  result <- data.frame(type = character(), package = character(),
                       version = character(), stringsAsFactors = FALSE)

  for (type in c("Depends", "Imports", "Suggests", "LinkingTo", "Enhances")) {
    # read.dcf() returns only the fields the file has.
    if (!type %in% colnames(dcf)) next
    val <- dcf[1, type]
    if (is.na(val)) next
    pkgs <- trimws(strsplit(val, ",")[[1]])
    pkgs <- pkgs[nzchar(pkgs)]
    for (pkg in pkgs) {
      # Parse "pkg (>= 1.0)" or just "pkg"
      m <- regmatches(pkg, regexec("^([^(]+)\\s*(?:\\((.+)\\))?$", pkg))[[1]]
      pkg_name <- trimws(m[2])
      pkg_ver <- if (length(m) >= 3 && !is.na(m[3]) && nzchar(m[3])) trimws(m[3]) else "*"
      result <- rbind(result, data.frame(type = type, package = pkg_name,
                                         version = pkg_ver,
                                         stringsAsFactors = FALSE))
    }
  }
  result
}

#' Remove a dependency from one DESCRIPTION field
#'
#' Drops `pkg` (with any version constraint) from `type`, and the field
#' itself when it becomes empty.
#'
#' @param file Path to DESCRIPTION
#' @param pkg Package name
#' @param type Dependency field (e.g., "Suggests")
#' @return Invisibly, `TRUE` if the file was modified
#' @keywords internal
mx_desc_drop_dep <- function(file, pkg, type) {
  lines <- readLines(file, warn = FALSE)
  section_idx <- grep(paste0("^", type, ":"), lines)
  if (length(section_idx) == 0) {
    return(invisible(FALSE))
  }
  start <- section_idx[1]
  end <- start
  while (end < length(lines) && grepl("^\\s", lines[end + 1])) {
    end <- end + 1
  }
  deps_text <- sub(paste0("^", type, ":\\s*"), "", paste(lines[start:end], collapse = "\n"))
  deps <- trimws(strsplit(deps_text, ",")[[1]])
  deps <- deps[nzchar(deps)]
  keep <- trimws(sub("\\(.*$", "", deps)) != pkg
  if (all(keep)) {
    return(invisible(FALSE))
  }
  new_section <- if (any(keep)) {
    paste0(type, ":\n", paste0("    ", deps[keep], collapse = ",\n"))
  }
  lines <- c(
    if (start > 1) lines[1:(start - 1)],
    new_section,
    if (end < length(lines)) lines[(end + 1):length(lines)]
  )
  writeLines(lines, file)
  invisible(TRUE)
}

#' Add or update a dependency in DESCRIPTION
#'
#' Replaces any existing entry for `pkg` in the `type` field (creating the
#' field when absent) and re-sorts the field's entries.
#'
#' @param file Path to DESCRIPTION
#' @param pkg Package name
#' @param type Dependency type (e.g., "Imports")
#' @param version Version constraint (e.g., ">= 1.0") or NULL; `NULL`, `""`
#'   and `"*"` add the package without a constraint.
#' @return `NULL` invisibly; called for its side effect of rewriting `file`.
#' @keywords internal
mx_desc_set_dep <- function(file, pkg, type = "Imports", version = NULL) {
  lines <- readLines(file, warn = FALSE)

  # Build the dependency string
  dep_str <- if (!is.null(version) && nzchar(version) && version != "*") {
    paste0(pkg, " (", version, ")")
  } else {
    pkg
  }

  # Find the section
  section_idx <- grep(paste0("^", type, ":"), lines)

  if (length(section_idx) == 0) {
    # Add new section
    lines <- c(lines, paste0(type, ":\n    ", dep_str))
    writeLines(lines, file)
    return(invisible())
  }

  # Find extent of section (continuation lines start with whitespace)
  start <- section_idx[1]
  end <- start
  while (end < length(lines) && grepl("^\\s", lines[end + 1])) {
    end <- end + 1
  }

  # Extract current deps
  section_text <- paste(lines[start:end], collapse = "\n")
  # Remove field name
  deps_text <- sub(paste0("^", type, ":\\s*"), "", section_text)
  deps <- trimws(strsplit(deps_text, ",")[[1]])
  deps <- deps[nzchar(deps)]

  # Remove existing entry for this package
  pkg_pattern <- paste0("^", pkg, "\\b")
  deps <- deps[!grepl(pkg_pattern, deps)]

  # Add new entry
  deps <- c(deps, dep_str)
  deps <- sort(deps)

  # Rebuild section
  new_section <- paste0(type, ":\n", paste0("    ", deps, collapse = ",\n"))
  lines <- c(
    if (start > 1) lines[1:(start - 1)],
    new_section,
    if (end < length(lines)) lines[(end + 1):length(lines)]
  )

  writeLines(lines, file)
}

#' Convert R package name to Rust-safe identifier
#'
#' Replaces dots and hyphens with underscores.
#'
#' @param name R package name
#' @return Rust-safe name
#' @keywords internal
to_rust_name <- function(name) {
  gsub("[.-]", "_", name)
}

#' Read a Cargo workspace's manifests without resolving dependencies
#' @param cargo_path Path to the Cargo manifest.
#' @return The decoded Cargo metadata, including workspace members and their dependencies.
#' @keywords internal
read_workspace_metadata <- function(cargo_path) {
  if (!requireNamespace("jsonlite", quietly = TRUE)) {
    cli::cli_abort('Reading Cargo metadata requires {.pkg jsonlite}. Run {.code install.packages("jsonlite")}.')
  }

  # Let Cargo resolve workspace members and custom library targets.
  # Keep stderr separate: Cargo diagnostics are not part of the JSON document.
  diagnostics <- tempfile("cargo-metadata-")
  on.exit(unlink(diagnostics), add = TRUE)
  output <- suppressWarnings(system2("cargo", c(
    "metadata", "--no-deps", "--format-version", "1", "--manifest-path",
    shQuote(normalizePath(cargo_path, winslash = "/", mustWork = TRUE))
  ), stdout = TRUE, stderr = diagnostics))
  if (!is.null(attr(output, "status"))) {
    cli::cli_abort(c("Could not read the Rust workspace with {.code cargo metadata}.",
                    "i" = paste(readLines(diagnostics, warn = FALSE), collapse = "\n")))
  }
  jsonlite::fromJSON(paste(output, collapse = "\n"), simplifyVector = FALSE)
}

#' Select a Rust library from Cargo workspace metadata
#'
#' Runs `cargo metadata --no-deps` on `cargo_path` and picks the workspace
#' member with a `lib`/`rlib` target: the one named `crate_name` when given,
#' else the package whose manifest is `cargo_path`, else the only library
#' package. Aborts when no single package can be chosen, when `cargo_path`
#' is missing, or when jsonlite is not installed.
#'
#' @param cargo_path Path to Cargo.toml file
#' @param crate_name Optional workspace package to expose to R
#' @return Cargo metadata for the selected library package (one element of
#'   `cargo metadata`'s `packages` array, as a list).
#' @keywords internal
get_monorepo_crate <- function(cargo_path = file.path(usethis::proj_get(), "Cargo.toml"),
                                crate_name = NULL) {
  if (!file.exists(cargo_path)) {
    cli::cli_abort(c(
      "No {.file Cargo.toml} found at {.path {cargo_path}}.",
      "i" = "The {.val monorepo} template needs a Rust crate or workspace at the project root.",
      "i" = 'For a standalone R package, pass {.code template_type = "rpkg"}.'
    ))
  }
  metadata <- read_workspace_metadata(cargo_path)
  packages <- Filter(function(pkg) pkg$id %in% metadata$workspace_members &&
    any(vapply(pkg$targets, function(target) {
      any(target$crate_types %in% c("lib", "rlib"))
    }, logical(1))), metadata$packages)
  names <- vapply(packages, `[[`, character(1), "name")

  if (!is.null(crate_name)) {
    selected <- which(names == crate_name)
    if (!length(selected)) {
      cli::cli_abort(c("No workspace library package named {.val {crate_name}}.",
                      "i" = "Available library packages: {.val {names}}."))
    }
  } else {
    selected <- which(vapply(packages, function(pkg) {
      identical(normalizePath(pkg$manifest_path, winslash = "/"),
                normalizePath(cargo_path, winslash = "/"))
    }, logical(1)))
    if (!length(selected)) selected <- seq_along(packages)
    if (length(selected) != 1L) {
      cli::cli_abort(c(
        "Select one Rust library package to expose to R.",
        "i" = "Available library packages: {.val {names}}.",
        "i" = 'Pass {.code crate_name = "<package-name>"} to {.fn use_miniextendr}.'
      ))
    }
  }
  packages[[selected]]
}

#' Standard template data for current project
#'
#' @param crate_name Optional crate name for monorepo template
#' @param package Optional package name override (for when DESCRIPTION doesn't exist yet)
#' @param rpkg_name Optional R package subdirectory name for monorepo template
#' @return Named list with package, package_rs, version, crate_name, year,
#'   etc. `version` (`AC_INIT`'s in `configure.ac`) is DESCRIPTION's
#'   `Version`; with `package` given, DESCRIPTION is not read and it is the
#'   version a freshly scaffolded DESCRIPTION gets.
#' @keywords internal
template_data <- function(crate_name = NULL, package = NULL, rpkg_name = NULL) {
  # Get package name and version: use provided, or read from DESCRIPTION
  if (is.null(package)) {
    pkg <- get_package_name()
    version <- get_package_version()
  } else {
    pkg <- package
    version <- "0.0.0.9000"
  }

  pkg_rs <- to_rust_name(pkg)

  data <- list(
    package = pkg,
    package_rs = pkg_rs,
    Package = tools::toTitleCase(pkg),
    version = version,
    features_var = "CARGO_FEATURES",
    year = format(Sys.Date(), "%Y")
  )

  # Add monorepo-specific data
  if (!is.null(crate_name)) {
    data$crate_name <- crate_name
  } else if (get_template_type() == "monorepo") {
    # Default crate name is package name with dashes
    data$crate_name <- gsub("\\.", "-", pkg)
  }

  if (!is.null(rpkg_name)) {
    data$rpkg_name <- rpkg_name
  } else if (get_template_type() == "monorepo") {
    # Default rpkg directory name
    data$rpkg_name <- "rpkg"
  }

  data
}

#' Ensure directory exists
#'
#' @param path Path to directory
#' @return Invisibly returns path
#' @keywords internal
ensure_dir <- function(path) {
  if (!fs::dir_exists(path)) {
    fs::dir_create(path, recurse = TRUE)
    cli::cli_alert_success("Created {.path {path}}")
  }
  invisible(path)
}

#' Check if current project has miniextendr setup
#'
#' A project counts as a miniextendr package when its `configure.ac`
#' mentions `CARGO_FEATURES` and it has either `src/rust/Cargo.toml` plus
#' `src/Makevars.in`, or `src/stub.c` plus a generated `src/Makevars`.
#'
#' @return TRUE if project appears to be a miniextendr package
#' @keywords internal
is_miniextendr_package <- function() {
  configure_ac <- usethis::proj_path("configure.ac")
  if (!fs::file_exists(configure_ac)) {
    return(FALSE)
  }

  contents <- readLines(configure_ac, warn = FALSE)
  if (!any(grepl("CARGO_FEATURES", contents, fixed = TRUE))) {
    return(FALSE)
  }

  required <- c(
    "src/rust/Cargo.toml",
    "src/Makevars.in"
  )

  has_required <- all(fs::file_exists(usethis::proj_path(required)))
  # Also accept if stub.c or generated Makevars exists
  has_stub <- fs::file_exists(usethis::proj_path("src", "stub.c"))
  has_makevars <- fs::file_exists(usethis::proj_path("src", "Makevars"))

  has_required || (has_stub && has_makevars)
}

#' CLI bullet for file creation
#'
#' @param path Path that was created
#' @param verb Action verb (default "Created")
#' @return `NULL` invisibly; called for the `cli` success message.
#' @keywords internal
bullet_created <- function(path, verb = "Created") {
  cli::cli_alert_success("{verb} {.path {path}}")
}
