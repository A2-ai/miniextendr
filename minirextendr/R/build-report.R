#' Explain which crates Cargo rebuilt and why
#'
#' Capture one install with `CARGO_TERM_VERBOSE=true R CMD INSTALL . >install.log 2>&1`,
#' then pass the log to this function. Cargo's `Dirty` lines explain fingerprint
#' changes. New artifacts (including some flag and feature changes) may have no
#' previous fingerprint. The report never guesses a cause or runs Cargo.
#'
#' @param log Path to a captured install or verbose Cargo log, or its lines.
#' @param root Optional Cargo package name to report separately from dependencies.
#' @return Invisibly, a data frame of observed package names, versions, statuses
#'   and reasons, with the configured target directory in the `target_dir`
#'   attribute if available. A `Compiling` line means compilation started, not
#'   that the build succeeded. Non-verbose logs usually omit fresh crates.
#' @examples
#' miniextendr_build_report(c("Fresh log v0.4.0", "Dirty demo v1.0.0: src/lib.rs changed",
#'                            "Compiling demo v1.0.0"), root = "demo")
#' @export
miniextendr_build_report <- function(log, root = NULL) {
  path <- if (length(log) == 1L && !grepl("\n", log, fixed = TRUE)) log
  if (!is.null(path) && file.exists(path)) {
    log <- readLines(path, warn = FALSE)
    path <- NULL
  }
  # A compiler message can quote bytes that are not text in this locale.
  log <- iconv(log, "", "UTF-8", sub = "byte")
  lines <- trimws(gsub("\033\\[[0-9;]*m", "", unlist(strsplit(log, "\n", fixed = TRUE))))
  target <- sub("^configure: CARGO_TARGET_DIR *= *", "",
                grep("^configure: CARGO_TARGET_DIR *=", lines, value = TRUE))
  # Match Cargo status lines only. In particular, never echo `Running` commands
  # with the build environment. A path package can have spaces and a drive colon.
  pattern <- "^(Fresh|Compiling|Checking|Dirty) ([^ ]+) v([^ :]+)(?: \\(.*?\\))?(?:: (.*))?$"
  matches <- regmatches(lines, regexec(pattern, lines, perl = TRUE))
  events <- do.call(rbind, matches[lengths(matches) > 0L])
  if (is.null(events)) {
    if (!is.null(path)) {
      cli::cli_abort("{.arg log} is neither an existing file nor a Cargo status line: {.val {path}}.")
    }
    cli::cli_abort("No Cargo crate status lines found. Capture both output streams with {.code CARGO_TERM_VERBOSE=true}.")
  }
  key <- paste(events[, 3L], events[, 4L])
  dirty <- events[, 2L] == "Dirty"
  reason <- events[dirty, 5L][match(key, key[dirty])]
  # One package can build for both host and target. A compilation takes
  # precedence over a fresh unit of the same name and version.
  order <- order(match(events[, 2L], c("Compiling", "Checking", "Dirty", "Fresh")))
  rows <- order[!duplicated(key[order])]
  report <- data.frame(crate = events[rows, 3L], version = events[rows, 4L],
                       status = events[rows, 2L], reason = reason[rows],
                       row.names = NULL, stringsAsFactors = FALSE)
  report$reason[report$status == "Fresh"] <- NA_character_
  if (length(target)) {
    attr(report, "target_dir") <- target[[1L]]
    cat("Cargo target:", target[[1L]], "\n")
  }
  deps <- !report$crate %in% root
  if (!is.null(root)) {
    state <- report$status[!deps]
    cat("Root crate:", root, if (length(state)) toString(state) else "not reported", "\n")
  }
  cat(if (is.null(root)) "Crates:" else "Dependencies:",
      if (any(report$status == "Fresh")) sum(report$status[deps] == "Fresh") else "unknown",
      "fresh,", sum(report$status[deps] == "Compiling"), "compiled,",
      sum(report$status[deps] == "Checking"), "checked\n")
  for (i in which(report$status != "Fresh")) {
    cat(sprintf("  %s v%s (%s): %s\n", report$crate[i], report$version[i], report$status[i],
                if (is.na(report$reason[i])) "reason not reported" else report$reason[i]))
  }
  invisible(report)
}
