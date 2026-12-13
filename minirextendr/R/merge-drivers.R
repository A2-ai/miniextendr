# Git invokes the command from the top of each worktree. Resolve the common
# directory at invocation time, even on branches predating the installation.
mx_driver_command <- paste(
  'sh "$(git rev-parse --git-common-dir)/minirextendr/merge-driver-regen.sh"',
  "%O %A %B %L %P %S %X %Y"
)

#' Resolve the merge driver's per-clone and per-worktree paths
#'
#' @param package Absolute R package directory.
#' @return A list of directories, package-relative patterns and lock paths, or
#'   `NULL` outside Git.
#' @keywords internal
merge_driver_paths <- function(package) {
  if (!nzchar(Sys.which("git"))) return(NULL)
  package <- normalizePath(package, winslash = "/")
  paths <- run_command("git", c("rev-parse", "--show-toplevel", "--git-common-dir",
                                "--git-dir", "--git-path", "info/attributes"), wd = package)
  if (!is.null(attr(paths, "status"))) return(NULL)
  paths <- normalizePath(fs::path_abs(paths, start = package), winslash = "/", mustWork = FALSE)
  root <- paths[[1L]]
  prefix <- as.character(fs::path_rel(package, start = root))
  prefix <- if (prefix == ".") "" else paste0(prefix, "/")
  if (grepl("[\r\n]", prefix)) cli::cli_abort("A merge path cannot contain a newline.")

  # Scope rules to this package, including when a repository contains several.
  cargo <- paste0(prefix, "src/rust/Cargo.lock")
  if (file.exists(file.path(root, "Cargo.toml"))) cargo <- c(cargo, "Cargo.lock")
  rv <- unique(c("rv.lock", paste0(prefix, "rv.lock")))
  rv <- rv[file.exists(file.path(root, rv)) |
           file.exists(file.path(root, dirname(rv), "rproject.toml"))]
  list(root = root, package = package, prefix = prefix, cargo = cargo, rv = rv,
       script = file.path(paths[[2L]], "minirextendr", "merge-driver-regen.sh"),
       source = system.file("merge-driver-regen.sh", package = "minirextendr", mustWork = TRUE),
       queue = file.path(paths[[3L]], "mx-regenerate"), attributes = paths[[4L]])
}

#' Replace one package's private Git attributes block
#'
#' @param paths Paths from `merge_driver_paths()`.
#' @return The updated lines of `info/attributes`.
#' @keywords internal
merge_driver_attributes <- function(paths) {
  existing <- if (file.exists(paths$attributes)) readLines(paths$attributes, warn = FALSE) else character()
  start <- paste0("# minirextendr mx-regen: begin /", paths$prefix)
  end <- paste0("# minirextendr mx-regen: end /", paths$prefix)
  first <- which(existing == start)
  last <- which(existing == end)
  if (length(first) || length(last)) {
    if (length(first) != 1L || length(last) != 1L || first >= last) {
      cli::cli_abort("Incomplete or duplicate minirextendr block in {.path {paths$attributes}}.")
    }
    existing <- existing[-seq.int(first, last)]
  }

  patterns <- c("NAMESPACE", "man/*.Rd", "configure")
  tracked <- run_command("git", c("ls-files", "--", shQuote("R/*-wrappers.R")), wd = paths$package)
  if (!is.null(attr(tracked, "status"))) cli::cli_abort("git ls-files failed. {paste(tracked, collapse = '\\n')}")
  if (length(tracked)) patterns <- c(patterns, "R/*-wrappers.R")
  # Anchor even a standalone NAMESPACE. A bare name would also match nested
  # packages. Escape glob characters in the directory, then quote for Git.
  prefix <- gsub("([][*?\\\\])", "\\\\\\1", paths$prefix)
  patterns <- c(paste0(prefix, patterns), gsub("([][*?\\\\])", "\\\\\\1", c(paths$cargo, paths$rv)))
  rules <- paste(encodeString(paste0("/", patterns), quote = '"'), "merge=mx-regen")
  append(existing, c(start, rules, end), after = if (length(first)) first - 1L else length(existing))
}

#' Seed missing Cargo lockfiles without changing an existing lock
#'
#' @param paths Paths from `merge_driver_paths()`.
#' @return Invisibly `NULL`.
#' @keywords internal
seed_merge_locks <- function(paths) {
  for (lock in paths$cargo) {
    dest <- file.path(paths$root, lock)
    manifest <- file.path(dirname(dest), "Cargo.toml")
    if (file.exists(dest) || fs::is_link(dest) || !file.exists(manifest)) next
    # Stay out of the bridge's generated .cargo/config.toml. Never regenerate
    # an enclosing workspace's lock when the manifest is only a member.
    args <- c("--offline", "--manifest-path", shQuote(manifest))
    if (nzchar(Sys.which("cargo"))) {
      owner <- run_command("cargo", c("locate-project", "--workspace", "--message-format", "plain",
                                      args), wd = tempdir())
      if (is.null(attr(owner, "status")) && length(owner) == 1L &&
          identical(normalizePath(owner), normalizePath(manifest))) {
        result <- run_command("cargo", c("generate-lockfile", args), wd = tempdir())
        if (is.null(attr(result, "status")) && file.exists(dest)) {
          cli::cli_alert_success("Created {.path {lock}} offline. Review and commit it.")
          next
        }
      }
    }
    cli::cli_alert_warning("Could not seed {.path {lock}} offline. Build the project and commit the lock.")
  }
  invisible(NULL)
}

#' Opt in to regenerating generated files after Git merges
#'
#' Install the bundled POSIX sh driver in the Git common directory. Only the
#' clone's local Git config and `info/attributes` select the driver. Repeating
#' this updates the managed block and the script, including in linked worktrees.
#' No hooks or rerere settings are changed. Missing Cargo locks are created
#' from the offline cache when possible. Review and commit both bridge and
#' workspace locks yourself. No files are staged.
#'
#' The driver keeps the current side of conflicting generated files. During
#' rebase that is the upstream side. Run [regenerate_merged()] after merging
#' or rebasing, then review and commit the regenerated files.
#'
#' @param path Package directory or a workspace containing one package.
#' @param subdir Optional R package subdirectory relative to `path`.
#' @return Invisibly the installed driver path.
#' @export
use_miniextendr_merge_drivers <- function(path = ".", subdir = NULL) {
  if (!is.null(subdir)) path <- file.path(path, subdir)
  with_project(path)
  paths <- merge_driver_paths(usethis::proj_get())
  if (is.null(paths)) cli::cli_abort("Initialize a Git repository before installing merge drivers.")
  current <- run_command("git", c("config", "--local", "--get", "merge.mx-regen.driver"),
                         wd = paths$root)
  if (is.null(attr(current, "status")) && !identical(current, mx_driver_command)) {
    cli::cli_abort("A different {.code merge.mx-regen.driver} is already configured in this repository.")
  }
  attributes <- merge_driver_attributes(paths)
  fs::dir_create(dirname(paths$script))
  fs::dir_create(dirname(paths$attributes))
  fs::file_copy(paths$source, paths$script, overwrite = TRUE)
  result <- run_command("git", c("config", "--local", "merge.mx-regen.driver",
                                  shQuote(mx_driver_command)), wd = paths$root)
  if (!is.null(attr(result, "status"))) cli::cli_abort("git config failed. {paste(result, collapse = '\\n')}")
  writeLines(attributes, paths$attributes)
  enabled <- run_command("git", c("config", "--bool", "--get", "rerere.enabled"), wd = paths$root)
  if (identical(enabled, "true")) {
    cli::cli_warn("rerere.enabled is true. Git may replay past conflict resolutions. Review generated files after every rebase.")
  }
  seed_merge_locks(paths)
  cli::cli_alert_success("Installed mx-regen. Run {.code minirextendr::regenerate_merged()} after merging.")
  invisible(paths$script)
}

#' Diagnose an opted-in package's merge driver
#'
#' @param package Absolute R package directory.
#' @return A diagnostic string, or an empty character vector for an unconfigured
#'   package or a working driver.
#' @keywords internal
check_merge_driver <- function(package) {
  paths <- merge_driver_paths(package)
  if (is.null(paths)) return(character())
  files <- c(paste0(paths$prefix, c("NAMESPACE", "configure", "man/example.Rd", "R/example-wrappers.R")),
             paths$cargo, paths$rv)
  attrs <- run_command("git", c("check-attr", "merge", "--", shQuote(files)), wd = paths$root)
  if (!any(endsWith(attrs, ": merge: mx-regen"))) return(character())
  driver <- run_command("git", c("config", "--get", "merge.mx-regen.driver"), wd = paths$root)
  if (!length(driver) || !is.null(attr(driver, "status"))) return("mx-regen attributes have no configured driver")
  if (!identical(driver, mx_driver_command)) return(character())
  if (!file.exists(paths$script)) return("mx-regen driver script is missing")
  if (!identical(readLines(paths$script, warn = FALSE), readLines(paths$source))) {
    return("mx-regen driver differs from the installed minirextendr version")
  }
  character()
}

#' Refresh generated R files without committing a development lockfile
#'
#' @param package Absolute R package directory.
#' @return Invisibly the build result.
#' @keywords internal
document_merged_package <- function(package) {
  # Source-mode configure can introduce local [patch] overrides. Preserve the
  # merged pins, including an explicit offline update made earlier in this run.
  lock <- file.path(package, "src/rust/Cargo.lock")
  if (file.exists(lock)) {
    before <- readBin(lock, "raw", n = file.size(lock))
    on.exit({
      if (!file.exists(lock) || !identical(before, readBin(lock, "raw", n = file.size(lock)))) {
        writeBin(before, lock)
      }
    }, add = TRUE)
  }
  # Even a forced pkgbuild compile lets make reuse a newer stamp. After
  # merging a tracked wrapper, that stamp can describe a different file.
  stamp <- file.path(package, "rust-target/.miniextendr-wrappers")
  if (file.exists(stamp)) fs::file_move(stamp, tempfile("mx-regen-stamp-"))
  miniextendr_build(package, install = FALSE)
}

#' Regenerate files kept by the mx-regen merge driver
#'
#' Run this in the worktree that merged or rebased. Resolve source conflicts
#' first. The list survives errors, including unrecognised paths and missing
#' tools. [miniextendr_build()] generates wrappers before roxygen2 and skips
#' the final install. Cargo refreshes workspace packages offline. `rv sync`
#' reconciles the R library and lock with `rproject.toml`, and may install or
#' remove packages. Review the saved incoming locks before committing.
#'
#' @param path Package directory or a workspace containing one package.
#' @return Invisibly the paths that were queued in this worktree.
#' @seealso [use_miniextendr_merge_drivers()]
#' @export
regenerate_merged <- function(path = ".") {
  with_project(path)
  paths <- merge_driver_paths(usethis::proj_get())
  if (is.null(paths)) cli::cli_abort("No Git worktree found.")
  queued <- if (file.exists(paths$queue)) unique(readLines(paths$queue)) else character()
  if (!length(queued)) {
    cli::cli_alert_info("No files queued for regeneration in this worktree.")
    return(invisible(character()))
  }

  local <- startsWith(queued, paths$prefix)
  files <- substring(queued, nchar(paths$prefix) + 1L)
  docs <- local & (files == "NAMESPACE" | grepl("^man/[^/]+[.]Rd$|^R/[^/]+-wrappers[.]R$", files))
  configure <- local & files == "configure"
  cargo <- queued %in% paths$cargo
  rv <- queued %in% paths$rv
  unknown <- queued[!(docs | configure | cargo | rv)]
  if (length(unknown)) cli::cli_abort("No regeneration tool for {.path {unknown}}. Queue retained.")
  unmerged <- run_command("git", c("ls-files", "-u"), wd = paths$root)
  if (length(unmerged) || !is.null(attr(unmerged, "status"))) {
    cli::cli_abort("Resolve all Git conflicts before regenerating files.")
  }

  tools <- c(if (any(cargo)) "cargo", if (any(rv)) "rv", if (any(configure | docs)) "autoconf")
  missing <- tools[!nzchar(Sys.which(tools))]
  if (length(missing)) {
    cli::cli_abort("Missing {.val {missing}} to rebuild {.path {queued}}. Queue retained.")
  }
  if (any(docs) && !requireNamespace("devtools", quietly = TRUE)) {
    cli::cli_abort("Install {.pkg devtools} to regenerate {.path {queued[docs]}}. Queue retained.")
  }

  for (lock in queued[rv]) {
    target <- file.path(paths$root, lock)
    directory <- dirname(target)
    if (!file.exists(file.path(directory, "rproject.toml"))) {
      cli::cli_abort("Cannot run {.code rv sync} for {.path {lock}} without rproject.toml.")
    }
    result <- run_command("rv", "sync", wd = directory)
    if (!is.null(attr(result, "status")) || !isTRUE(file.size(target) > 0)) {
      detail <- paste(result, collapse = "\n")
      cli::cli_abort(c("rv sync failed for {.path {lock}}. Queue retained.", "x" = "{detail}"))
    }
    saved <- file.path(dirname(paths$queue), "mx-regen-saved")
    if (dir.exists(saved)) {
      cli::cli_alert_warning("Review {.path {lock}} against incoming locks in {.path {saved}}. {.code rv sync} can reuse current pins.")
    } else {
      cli::cli_alert_warning("Review {.path {lock}} against the rebased branch. {.code rv sync} can reuse current pins.")
    }
  }

  for (lock in queued[cargo]) {
    target <- file.path(paths$root, lock)
    manifest <- file.path(dirname(target), "Cargo.toml")
    # Cargo reads config from its working directory, including generated
    # development [patch] tables. Resolve from a neutral directory instead.
    result <- run_command("cargo", c("update", "--workspace", "--offline",
                                     "--manifest-path", shQuote(manifest)), wd = tempdir())
    if (!is.null(attr(result, "status")) || !isTRUE(file.size(target) > 0)) {
      detail <- paste(result, collapse = "\n")
      cli::cli_abort(c("cargo update --workspace --offline failed for {.path {lock}}. Queue retained.",
                       "x" = "{detail}"))
    }
  }

  # The build runs autoconf too. Never document against old wrappers.
  if (any(docs)) {
    cli::cli_alert_info("Running {.code miniextendr_build(install = FALSE)} for {.path {queued[docs | configure]}}.")
    document_merged_package(paths$package)
  } else if (any(configure)) {
    cli::cli_alert_info("Running autoconf for {.path {queued[configure]}}.")
    miniextendr_autoconf(paths$package)
  }
  # A removed export can legitimately lose its help page. The other
  # generated files should always be present after a successful rebuild.
  required <- queued[configure | (docs & !startsWith(files, "man/"))]
  missing <- required[!file.exists(file.path(paths$root, required))]
  if (length(missing)) {
    cli::cli_abort("autoconf or miniextendr_build left {.path {missing}} missing. Queue retained.")
  }
  if (!identical(queued, unique(readLines(paths$queue)))) {
    cli::cli_abort("The regeneration list changed during the build. Run again to include new paths.")
  }
  writeLines(character(), paths$queue)
  cli::cli_alert_success("Regenerated {.path {queued}}. Review the changes before committing.")
  invisible(queued)
}
