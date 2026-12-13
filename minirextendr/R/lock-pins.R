#' Git commits recorded in the R and Rust lockfiles
#'
#' [miniextendr_doctor()] checks the working copies of the locks. The bundled
#' pre-commit hook makes the same comparison on the staged copies.
#'
#' @param lines Lines of a generated lockfile.
#' @param header Package table header, `[[packages]]` for rv or `[[package]]` for Cargo.
#' @return `lock_package_sources()` returns source strings named by package,
#'   including repeated names for crates resolved from multiple sources.
#' @keywords internal
lock_package_sources <- function(lines, header) {
  # Match top-level fields within each table. A path crate may have no source,
  # and a dependency in rv.lock may have a name of its own.
  headers <- startsWith(lines, "[")
  section <- cumsum(headers)
  packages <- which(lines[headers] == header)
  sources <- which(startsWith(lines, "source = ") & section %in% packages)
  keys <- which(startsWith(lines, 'name = "'))
  keys <- keys[match(section[sources], section[keys])]
  values <- sub("^source = ", "", lines[sources])
  names(values) <- sub('^name = "([^"]+)".*$', "\\1", lines[keys])
  values[!is.na(keys)]
}

#' @rdname lock_package_sources
#' @param pkg_dir R package directory.
#' @param root Enclosing Git root, or the package directory outside Git.
#' @param cargo_lines Contents of the package's `src/rust/Cargo.lock`.
#' @return `report_lock_pins()` prints the comparison and returns a doctor
#'   `pass` or `fail` entry, or `NULL` when there is nothing to compare.
report_lock_pins <- function(pkg_dir, root, cargo_lines) {
  rv_dir <- if (file.exists(file.path(root, "rv.lock"))) root else pkg_dir
  rv_path <- file.path(rv_dir, "rv.lock")
  if (!file.exists(rv_path)) return(NULL)

  rv <- lock_package_sources(readLines(rv_path, warn = FALSE), "[[packages]]")
  source <- rv["minirextendr"]
  if (is.na(source)) return(NULL)
  field <- function(key) {
    pattern <- paste0('[{ ,]', key, ' = "([^"]*)"')
    regmatches(source, regexec(pattern, source))[[1L]][2L]
  }
  url <- field("git")
  sha <- field("sha")
  if (is.na(url) || !nzchar(url) || !grepl("^[0-9a-f]{40}$", sha)) return(NULL)

  crates <- lock_package_sources(cargo_lines, "[[package]]")
  git_source <- '^"git[+][^#]+#([0-9a-f]{40})"$'
  crates <- crates[startsWith(names(crates), "miniextendr-") & grepl(git_source, crates)]
  if (!length(crates)) return(NULL)
  pins <- sub(git_source, "\\1", crates)

  cli::cli_h2("miniextendr Git commits")
  if (all(pins == sha)) {
    cli::cli_alert_success("rv.lock and Cargo.lock agree on {.code {sha}}")
    return(list(pass = "miniextendr commits match"))
  }

  rv_lock <- as.character(fs::path_rel(rv_path, start = root))
  rust_dir <- as.character(fs::path_rel(file.path(pkg_dir, "src", "rust"), start = root))
  cargo_lock <- file.path(rust_dir, "Cargo.lock")
  if (length(unique(pins)) > 1L) {
    problem <- paste(cargo_lock, "pins the miniextendr crates to different commits")
    cli::cli_alert_danger("{problem}")
    for (i in seq_along(pins)) {
      cli::cli_verbatim(sprintf("  %s %s", names(pins)[i], pins[i]))
    }
    cli::cli_alert_info(
      paste0("Give all miniextendr-* dependencies in {.path {rust_dir}/Cargo.toml} ",
             "the same Git source at the commit in {.path {rv_lock}} ({.code {sha}}).")
    )
    return(list(fail = problem))
  }

  problem <- paste(rv_lock, "and", cargo_lock, "pin different miniextendr commits")
  cli::cli_alert_danger("{problem}")
  cli::cli_verbatim(sprintf("  %s (minirextendr) %s", rv_lock, sha))
  cli::cli_verbatim(sprintf("  %s (miniextendr-*) %s", cargo_lock, pins[1L]))

  # Commands start at the checked project's root, which may differ from getwd().
  arg <- function(x) if (grepl("^[a-zA-Z0-9_./:@+-]+$", x)) x else shQuote(x)
  update <- paste("cargo update -p", arg(names(crates)[1L]))
  cli::cli_alert_info("To move Rust to the R commit, run from {.path {root}}.")
  if (any(grepl("[?&](rev|tag)=", crates))) {
    cli::cli_text(paste0(
      'First set rev = "{sha}" on the miniextendr-* dependencies in ',
      "{.path {rust_dir}/Cargo.toml}, removing any tag or branch."
    ))
  } else {
    update <- paste(update, "--precise", sha)
  }
  cli::cli_verbatim(sprintf("  (cd %s && %s)", arg(rust_dir), update))

  add <- paste("rv remove minirextendr --no-sync && rv add minirextendr --git",
               arg(url), "--commit", pins[1L])
  directory <- field("directory")
  if (!is.na(directory)) add <- paste(add, "--directory", arg(directory))
  if (rv_lock != "rv.lock") add <- sprintf("(cd %s && %s)", arg(dirname(rv_lock)), add)
  cli::cli_alert_info("Or pin minirextendr to the Rust commit in rv.")
  cli::cli_verbatim(paste0("  ", add))
  list(fail = problem)
}
