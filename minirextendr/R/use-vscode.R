#' Configure VS Code or Positron for a miniextendr monorepo
#'
#' Makes generated R wrappers visible in the explorer and search. Links
#' rust-analyzer to the Rust library and the R package's separate Cargo
#' workspace, sharing the package's `rust-target` directory. The macOS and
#' Linux terminal settings enable rv symlinks and set `NOT_CRAN=true`.
#' The helper leaves the Cargo profile alone.
#'
#' Merges the settings into `.vscode/settings.json`, retaining other settings,
#' additional linked projects and comments. Only that file is excluded from
#' the scaffold's `.vscode` ignore rule. Requires Cargo and jsonlite.
#'
#' @param path Path to the monorepo root.
#' @param rpkg_subdir Relative path to the R package. Detected for a single
#'   immediate child. Supply this for nested packages or multiple bindings.
#' @param crate_name Cargo library package name for a custom bridge. Defaults
#'   to the scaffold's `core_library` dependency, then the root or sole library.
#' @return Path to the settings file, invisibly.
#' @export
use_vscode <- function(path = ".", rpkg_subdir = NULL, crate_name = NULL) {
  root <- normalizePath(path, winslash = "/", mustWork = TRUE)
  rpkg_subdir <- rpkg_subdir %||% find_rpkg_subdir(root)
  if (is.null(rpkg_subdir)) {
    cli::cli_abort("No R package detected in {.path {root}}. Supply {.arg rpkg_subdir}.")
  }
  subdir <- scaffold_rpkg_dir(rpkg_subdir, root)
  bridge <- file.path(subdir, "src", "rust", "Cargo.toml")
  if (!file.exists(file.path(root, bridge))) {
    cli::cli_abort("No miniextendr bridge manifest at {.path {bridge}}.")
  }

  # The bridge can select one of several library members, even when the
  # workspace root is a library itself. Crate names need not be directories.
  if (is.null(crate_name)) {
    package <- read_workspace_metadata(file.path(root, bridge))$packages[[1L]]
    for (dep in package$dependencies) {
      if (identical(dep$rename, "core_library")) crate_name <- dep$name
    }
  }
  core <- get_monorepo_crate(file.path(root, "Cargo.toml"), crate_name)
  manifest <- as.character(fs::path_rel(core$manifest_path, start = root))

  templates <- system.file("templates", "monorepo", package = "minirextendr", mustWork = TRUE)
  settings <- jsonlite::read_json(file.path(templates, "vscode-settings.json"))
  settings[["rust-analyzer.linkedProjects"]] <- as.list(file.path("${workspaceFolder}", c(manifest, bridge)))
  settings[["rust-analyzer.cargo.targetDir"]] <- file.path("${workspaceFolder}", subdir, "rust-target")
  dest <- file.path(root, ".vscode", "settings.json")
  before <- if (file.exists(dest)) paste(readLines(dest, warn = FALSE), collapse = "\n") else "{}"
  after <- merge_vscode_settings(before, settings)
  if (!identical(before, after)) {
    fs::dir_create(dirname(dest))
    writeLines(after, dest)
    cli::cli_alert_success("Updated {.path {dest}}")
  }

  # Also reopen the directory when the project predates this template.
  patterns <- readLines(file.path(templates, "gitignore"))
  with_project(root, package = FALSE)
  usethis::use_git_ignore(grep("^!?/?\\.vscode/", patterns, value = TRUE))
  invisible(dest)
}

#' Merge settings while preserving unrelated JSONC text
#' @param text Existing contents of `.vscode/settings.json`.
#' @param settings Named list of settings to add or update.
#' @return Merged JSON with comments as a single string.
#' @keywords internal
merge_vscode_settings <- function(text, settings) {
  # jsonlite can read comments but does not write them. Locate the values
  # by depth and edit only those tokens, keeping comments and strings intact.
  pattern <- r"("(?:[^"\\]|\\.)*"|//[^\r\n]*|(?s:/\*.*?\*/)|true|false|null|[-+.0-9eE]+|\S)"
  matches <- gregexpr(pattern, text, perl = TRUE)
  tokens <- regmatches(text, matches)[[1L]]
  pos <- which(!startsWith(tokens, "/"))
  syntax <- tokens[pos]
  # VS Code accepts trailing commas. Drop only these before JSON validation.
  trailing <- syntax == "," & c(syntax[-1L] %in% c("}", "]"), FALSE)
  tokens[pos[trailing]] <- ""
  pos <- pos[!trailing]
  syntax <- tokens[pos]
  checked <- text
  regmatches(checked, matches) <- list(tokens)
  original <- tryCatch(jsonlite::parse_json(checked), error = function(e) {
    cli::cli_abort("Invalid {.file settings.json}: {conditionMessage(e)}")
  })
  if (is.null(names(original))) cli::cli_abort("{.file settings.json} must contain an object.")

  depth <- cumsum((syntax %in% c("{", "[")) - (syntax %in% c("}", "]")))
  update <- function(first, last, old, new) {
    if (syntax[first] == "[") {
      # Append missing linked projects without re-encoding existing inline
      # project descriptions or duplicating a relative manifest path.
      paths <- vapply(old, function(x) if (is.character(x)) x else "", character(1))
      known <- c(paths, file.path("${workspaceFolder}", paths))
      added <- new[!unlist(new) %in% known]
    } else {
      # Colons and value boundaries at this depth correspond to the object's
      # keys in jsonlite order, even when a value contains other objects.
      indices <- seq.int(first, last)
      fields <- indices[depth[indices] == depth[first]]
      starts <- fields[syntax[fields] == ":"] + 1L
      ends <- c(fields[syntax[fields] == ","], last) - 1L
      for (name in intersect(names(new), names(old))) {
        if (identical(old[[name]], new[[name]])) next
        i <- match(name, names(old))
        start <- starts[i]
        end <- ends[i]
        if (is.list(new[[name]])) {
          kind <- if (is.null(names(new[[name]]))) "[" else "{"
          if (syntax[start] != kind) {
            cli::cli_abort("Unexpected type for {.val {name}} in {.file settings.json}.")
          }
          update(start, end, old[[name]], new[[name]])
        } else {
          tokens[pos[start:end]] <<- ""
          tokens[pos[start]] <<- jsonlite::toJSON(new[[name]], auto_unbox = TRUE)
        }
      }
      added <- new[setdiff(names(new), names(old))]
    }
    if (length(added)) {
      block <- jsonlite::toJSON(added, auto_unbox = TRUE, pretty = TRUE)
      body <- substr(block, 2L, nchar(block) - 1L)
      if (depth[first] > 1L) body <- gsub("\n", "\n  ", body, fixed = TRUE)
      at <- pos[last - 1L]
      tokens[at] <<- paste0(tokens[at], if (length(old)) ",", body)
    }
  }
  update(1L, length(syntax), original, settings)
  regmatches(text, matches) <- list(tokens)
  jsonlite::parse_json(text) # Check the completed document before writing.
  text
}
