#!/usr/bin/env Rscript
# Generate R/<pkg>-wrappers.R and src/rust/wasm_registry.rs from the shared
# library R just linked. src/Makevars runs this from src/, after the link, as
#
#   Rscript ../tools/write-wrappers.R $(SHLIB) $(IS_TARBALL_INSTALL) $(CARGO_FEATURES_FLAG) [generator]
#
# $(SHLIB) is the file name R's make gives the package's shared object
# (<pkg>.so, <pkg>.dll), so it also names the package. Loading it runs
# R_init_<pkg>; MINIEXTENDR_WRAPPER_GEN=1 keeps that to routine registration.
# Both writers are registered routines that walk the package's
# #[distributed_slice] tables, and each replaces its file only when the content
# changed, so an unchanged file keeps its mtime. The wrapper writer also gets
# the package's R/ directory, to check the names reexport!() re-exports against
# the hand-written R files there. Base R only.
#
# Outside a release tarball, the build's Cargo features are recorded in
# tools/cargo-features next to the wrappers they generated (rewritten only when
# they change). The file is not tracked but ships in the tarball, whose
# configure builds with the recorded features unless CARGO_FEATURES is set.
#
# A release tarball (one carrying inst/vendor.tar.xz) ships the wrappers its
# NAMESPACE and man/ were documented from. When this build generates different
# ones, it was compiled with other features or for another target than the
# tarball was built with, or the tarball was built from stale wrappers. The
# install stops here: R's load check fails on a missing export, but a missing
# S3 method only warns, and the package would install with broken dispatch.

args <- commandArgs(trailingOnly = TRUE)
if (!length(args) %in% 2:4) {
  stop("Usage: Rscript ../tools/write-wrappers.R <shlib> <is-tarball-install> ",
       "[<cargo-features-flag> [<generator>]]", call. = FALSE)
}
shlib <- normalizePath(args[[1L]], winslash = "/", mustWork = TRUE)
release_tarball <- identical(args[[2L]], "true")
features <- if (length(args) >= 3L) sub("^--features=", "", args[[3L]]) else ""
package <- tools::file_path_sans_ext(basename(shlib))
root <- dirname(dirname(shlib))
# A temporary writer DLL changes only what we load, never the package name
# or the locations used for wrapper generation and tarball comparisons.
if (length(args) == 4L) shlib <- normalizePath(args[[4L]], mustWork = TRUE)
wrappers <- file.path(root, "R", paste0(package, "-wrappers.R"))
record <- file.path(root, "tools", "cargo-features")

# Generate into a copy of the shipped file, so a mismatch leaves it untouched.
destination <- wrappers
if (release_tarball && file.exists(wrappers)) {
  destination <- file.path(tempfile("wrappers-"), basename(wrappers))
  dir.create(dirname(destination))
  invisible(file.copy(wrappers, destination))
}

# Inspect assignments that execute in the namespace. Never evaluate package
# code during wrapper generation or descend into a function or quoted code.
namespace_bindings <- function(expr) {
  if (!is.call(expr)) return(character())
  op <- expr[[1L]]
  if (identical(op, quote(base::assign))) op <- quote(assign)
  if (identical(op, quote(methods::setGeneric))) op <- quote(setGeneric)
  if (identical(op, quote(base::local))) op <- quote(local)
  if (!is.symbol(op)) return(character())
  op <- as.character(op)
  if (op %in% c("<-", "=")) {
    target <- expr[[2L]]
    name <- if (is.symbol(target) || is.character(target)) as.character(target)
    return(c(name, namespace_bindings(expr[[3L]])))
  }
  if (op %in% c("{", "(")) {
    return(unlist(lapply(as.list(expr)[-1L], namespace_bindings), use.names = FALSE))
  }
  if (op == "if" && is.logical(expr[[2L]]) && length(expr[[2L]]) == 1L) {
    if (isTRUE(expr[[2L]])) return(namespace_bindings(expr[[3L]]))
    if (identical(expr[[2L]], FALSE) && length(expr) == 4L) return(namespace_bindings(expr[[4L]]))
  }
  if (op == "local") {
    args <- tryCatch(match.call(base::local, expr), error = function(e) NULL)
    if (identical(args$envir, quote(environment()))) return(namespace_bindings(args$expr))
  }
  if (op == "assign") {
    args <- tryCatch(match.call(base::assign, expr), error = function(e) NULL)
    if ((!is.null(args$envir) && !identical(args$envir, quote(environment()))) ||
        (!is.null(args$pos) && !identical(args$pos, -1)) ||
        (!is.null(args$inherits) && !identical(args$inherits, FALSE))) return(character())
    if (is.character(args$x)) return(args$x)
  }
  if (op == "setGeneric") {
    args <- tryCatch(match.call(methods::setGeneric, expr), error = function(e) NULL)
    if ((is.null(args$where) || identical(args$where, quote(topenv())) ||
         identical(args$where, quote(environment()))) && is.character(args$name)) return(args$name)
  }
  character()
}

# Inspect the roxygen block immediately above each top-level function. The
# source references keep examples in strings and nested definitions out.
function_topics <- function(code) {
  lines <- attr(code, "srcfile")$lines
  refs <- attr(code, "srcref")
  topics <- lapply(seq_along(code), function(i) {
    expr <- code[[i]]
    if (!is.call(expr) || !is.symbol(expr[[1L]]) ||
        !as.character(expr[[1L]]) %in% c("<-", "=") || !is.symbol(expr[[2L]]) ||
        !is.call(expr[[3L]]) || !identical(expr[[3L]][[1L]], quote(`function`))) return(NULL)
    last <- refs[[i]][[1L]] - 1L
    first <- last + 1L
    while (first > 1L && grepl("^\\s*#+'", lines[[first - 1L]])) first <- first - 1L
    if (first > last) return(NULL)
    tags <- sub("^\\s*#+'\\s*", "", lines[first:last])
    if (any(grepl("^@(noRd|describeIn|evalRd|rawRd)\\b", tags))) return(NULL)
    for (tag in c("@rdname", "@name")) {
      hit <- grep(paste0("^", tag, "\\s+"), tags, value = TRUE)
      if (length(hit)) return(trimws(sub("^\\S+\\s+", "", hit[[1L]])))
    }
    as.character(expr[[2L]])
  })
  unique(unlist(topics, use.names = FALSE))
}

r_dir <- file.path(root, "R")
files <- tools::list_files_with_type(r_dir, "code", full.names = FALSE)
files <- files[files != basename(wrappers)]
encoding <- read.dcf(file.path(root, "DESCRIPTION"), fields = "Encoding")[[1L]]
if (is.na(encoding)) encoding <- "unknown"
paths <- c(destination, r_dir)
sources <- lapply(files, function(name) {
  code <- parse(file = file.path(r_dir, name), encoding = encoding, keep.source = !release_tarball)
  list(bindings = as.character(unique(unlist(lapply(code, namespace_bindings), use.names = FALSE))),
       topics = if (!release_tarball) function_topics(code))
})
names(sources) <- files
attr(paths, "miniextendr_bindings") <- lapply(sources, `[[`, "bindings")

lib <- dyn.load(shlib)
changed <- .Call(getNativeSymbolInfo("miniextendr_write_wrappers", lib), paths)
if (!identical(destination, wrappers) &&
    !identical(readLines(wrappers), readLines(destination))) {
  recorded <- ""
  remedy <- "Install with the features the tarball was built with"
  if (file.exists(record)) {
    lines <- grep("^#", readLines(record), value = TRUE, invert = TRUE)
    recorded <- paste0(" The tarball was built with: ",
                       sub("^$", "none", trimws(paste(lines, collapse = ""))), ".")
    remedy <- paste(remedy, "(with CARGO_FEATURES unset, configure uses them)")
  }
  stop("This build generated different R wrappers than the ", package,
       " tarball ships, and the tarball's NAMESPACE and man/ were documented ",
       "from the shipped ones.\n",
       "Cargo features of this build: ", sub("^$", "none", features), ".",
       recorded, " A different feature set (CARGO_FEATURES, or ",
       "tools/detect-features.R deciding otherwise on this machine) or ",
       "another target compiles other #[miniextendr] items.\n",
       remedy, ", or rebuild the tarball with ",
       "minirextendr::miniextendr_build_tarball().",
       call. = FALSE)
}
if (!release_tarball) {
  # A class and a builder differing only by case write the same file on
  # common macOS and Windows filesystems. Identical topics share a page.
  generated <- grep("^#' @rdname ", readLines(wrappers, warn = FALSE), value = TRUE)
  topics <- unique(trimws(sub("^#' @rdname ", "", generated)))
  for (name in files) {
    for (topic in sources[[name]]$topics) {
      clashes <- topics[tolower(topics) == tolower(topic) & topics != topic]
      for (other in clashes) {
        warning("R/", name, " documents ", topic, ".Rd, which differs from generated ",
                other, ".Rd only by case. Give the function a distinct @rdname to ",
                "avoid overwriting one help page.", call. = FALSE)
      }
    }
  }
  if (isTRUE(changed)) {
    built <- read.dcf(file.path(root, "DESCRIPTION"), fields = c("Packaged", "Built"))
    if (any(!is.na(built))) {
      message("NOTE: ", basename(wrappers), " changed. NAMESPACE in the source package ",
              "may be stale. Run devtools::document() there.")
    } else {
      message("NOTE: ", basename(wrappers), " changed. Run devtools::document() ",
              "to update NAMESPACE.")
    }
  }
  # Binary mode, so the file has LF line endings on Windows too: configure
  # reads it with the shell.
  content <- charToRaw(paste0(
    "# Cargo features R/", basename(wrappers), " was generated with, written ",
    "by tools/write-wrappers.R.\n",
    "# A release tarball's configure builds with them unless CARGO_FEATURES ",
    "is set.\n",
    features, "\n"))
  if (!file.exists(record) ||
      !identical(readBin(record, "raw", file.size(record)), content)) {
    writeBin(content, record)
  }
}
invisible(.Call(getNativeSymbolInfo("miniextendr_write_wasm_registry", lib),
                file.path(root, "src", "rust", "wasm_registry.rs")))
dyn.unload(shlib)
