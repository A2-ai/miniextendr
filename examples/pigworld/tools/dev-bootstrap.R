# Path-dependency staging. Base R only; no minirextendr runtime dependency.
# bootstrap runs in the checkout; cleanup activates only in R CMD build's copy.
# Only crates that src/rust/Cargo.toml reaches by `path` outside the package are
# staged: registry and git dependencies resolve at install time. configure
# checks that no path dependency outside the package went missing on the way to
# the build directory (an installer that skipped bootstrap.R).
dev_bootstrap_paths <- function(root = ".") {
  root <- normalizePath(root, winslash = "/", mustWork = TRUE)
  list(root = root, manifest = file.path(root, "src/rust/Cargo.toml"),
       portable = file.path(root, "src/rust/.Cargo.toml.dev"),
       state = file.path(root, "src/rust/.dev-bootstrap.rds"),
       vendor = file.path(root, "src/rust/vendor"))
}

dev_bootstrap_backup <- function(paths, files) {
  files <- files[file.exists(files)]
  if (!length(files)) return(invisible(NULL))
  backup <- tempfile(".dev-vendor-backup-", dirname(paths$manifest))
  dir.create(backup)
  for (file in files) {
    if (!file.rename(file, file.path(backup, basename(file)))) {
      stop("Unable to retain development staging file: ", file, call. = FALSE)
    }
  }
  invisible(backup)
}

# region: base-R stager

# `cargo metadata` without a JSON parser: dependency objects are flat, and each
# package object opens with name/version/id, which delimits the packages.
cargo_json_field <- function(json, key) {
  m <- regmatches(json, regexec(sprintf('"%s":(null|"((\\\\.|[^"\\\\])*)")', key), json, perl = TRUE))[[1L]]
  if (!length(m) || m[[2L]] == "null") return(NA_character_)
  gsub("\\\\(.)", "\\1", m[[3L]], perl = TRUE)
}

# A path dependency that exists in the checkout goes missing when the installer
# copies only the package directory.
missing_path_hint <- paste0(
  "If the missing path exists in your checkout, this build started from a copy of the package ",
  "directory alone (pak `local::` makes one). Build from the checkout ",
  "(devtools::build()) or install from the repository with a subdirectory reference."
)

cargo_manifest <- function(manifest) {
  manifest <- normalizePath(manifest, winslash = "/", mustWork = TRUE)
  err <- tempfile()
  on.exit(unlink(err), add = TRUE)
  out <- suppressWarnings(system2("cargo", c("metadata", "--no-deps", "--format-version", "1",
    "--offline", "--manifest-path", shQuote(manifest)), stdout = TRUE, stderr = err))
  if (!is.null(attr(out, "status"))) {
    stderr <- readLines(err, warn = FALSE)
    stop("cargo metadata failed for ", manifest, ":\n", paste(stderr, collapse = "\n"),
         "\nFix the manifest error above, then rerun bootstrap.R.",
         if (any(grepl("failed to load manifest for dependency", stderr, fixed = TRUE))) {
           paste0("\n", missing_path_hint)
         },
         call. = FALSE)
  }
  json <- paste(out, collapse = "")
  starts <- gregexpr('\\{"name":"[^"]*","version":"[^"]*","id":', json, perl = TRUE)[[1L]]
  pkgs <- substring(json, starts, c(starts[-1L] - 1L, nchar(json)))
  own <- vapply(pkgs, function(pkg) identical(normalizePath(cargo_json_field(pkg, "manifest_path"),
    winslash = "/"), manifest), logical(1), USE.NAMES = FALSE)
  pkg <- pkgs[own][[1L]]
  deps <- sub('^.*?"dependencies":\\[(.*?)\\],"targets":.*$', "\\1", pkg, perl = TRUE)
  objs <- regmatches(deps, gregexpr("\\{[^{}]*\\}", deps, perl = TRUE))[[1L]]
  field <- function(key) vapply(objs, cargo_json_field, "", key = key, USE.NAMES = FALSE)
  deps <- data.frame(name = field("name"), rename = field("rename"), kind = field("kind"),
    req = field("req"), target = field("target"), path = field("path"), source = field("source"))
  deps$alias <- ifelse(is.na(deps$rename), deps$name, deps$rename)
  list(name = cargo_json_field(pkg, "name"), version = cargo_json_field(pkg, "version"),
       manifest = manifest, dir = dirname(manifest), deps = deps,
       workspace = normalizePath(cargo_json_field(json, "workspace_root"), winslash = "/"))
}

path_inside <- function(path, root) startsWith(paste0(path, "/"), paste0(root, "/"))

# Cargo joins a `path` to its manifest's directory and collapses `.` and `..`
# lexically. normalizePath() returns a missing path unchanged, `..` included,
# which would place `<pkg>/src/rust/../../../core` inside the package.
collapse_dots <- function(path) {
  path <- gsub("\\", "/", path, fixed = TRUE)
  parts <- strsplit(path, "/", fixed = TRUE)[[1L]]
  kept <- character()
  for (part in parts[-1L]) {
    if (part %in% c("", ".")) next
    kept <- if (part == "..") kept[-length(kept)] else c(kept, part)
  }
  # A UNC path keeps its leading `//`.
  paste0(if (startsWith(path, "//")) "/", paste(c(parts[[1L]], kept), collapse = "/"))
}

path_literal <- "(?<![A-Za-z0-9_-])path\\s*=\\s*(\"(?:[^\"\\\\]|\\\\.)*\"|'[^']*')"

# The path a `path = "..."` literal holds, unquoted.
path_literal_value <- function(hit) {
  quoted <- sub(path_literal, "\\1", hit, perl = TRUE)
  value <- substr(quoted, 2L, nchar(quoted) - 1L)
  if (startsWith(quoted, '"')) value <- gsub("\\\\(.)", "\\1", value, perl = TRUE)
  value
}

path_is_absolute <- function(value) grepl("^([A-Za-z]:)?[/\\\\]", value)

# The directory a `path = "..."` literal names, from the manifest directory `base`.
path_literal_dir <- function(hit, base) {
  value <- path_literal_value(hit)
  if (!path_is_absolute(value)) value <- file.path(base, value)
  normalizePath(collapse_dots(value), winslash = "/", mustWork = FALSE)
}

# Whether a `path = "..."` literal, from the manifest directory `base`, names a
# directory outside the package `root`. A relative path that climbs out of the
# package names one outside it even where it lands back inside: `../../../dep`
# from a tarball unpacked into a directory named `dep` is the package itself.
path_literal_outside <- function(hit, base, root) {
  value <- path_literal_value(hit)
  if (path_is_absolute(value)) return(!path_inside(path_literal_dir(hit, base), root))
  dir <- base
  for (part in strsplit(gsub("\\", "/", value, fixed = TRUE), "/", fixed = TRUE)[[1L]]) {
    if (part %in% c("", ".")) next
    dir <- if (part == "..") dirname(dir) else file.path(dir, part)
    if (!path_inside(dir, root)) return(TRUE)
  }
  FALSE
}

# Every `path = "..."` literal of a manifest outside comments: its line, the
# table it sits in ("" at the top level), and the directory it resolves to.
path_literals <- function(lines, base) {
  rows <- list(data.frame(line = integer(), hit = character(), section = character(), dir = character()))
  section <- ""
  for (i in which(!startsWith(trimws(lines), "#"))) {
    s <- trimws(lines[[i]])
    if (startsWith(s, "[")) {
      section <- sub("\\]\\s*#.*$", "]", s)
      next
    }
    hits <- regmatches(lines[[i]], gregexpr(path_literal, lines[[i]], perl = TRUE))[[1L]]
    if (length(hits)) {
      rows[[length(rows) + 1L]] <- data.frame(line = i, hit = hits, section = section,
        dir = vapply(hits, path_literal_dir, "", base = base, USE.NAMES = FALSE))
    }
  }
  do.call(rbind, rows)
}

dependency_table <- function(section) {
  grepl("dependencies(\\.[^]]+)?\\]$", section) & !startsWith(section, "[patch")
}

# Path-dependency closure of the R crate. Every root edge ships (R builds the
# root as a workspace member, dev-dependencies included). For siblings, only
# normal/build edges participate in the R crate's dependency graph.
path_dependency_closure <- function(paths) {
  root <- cargo_manifest(paths$manifest)
  nodes <- list()
  problems <- character()
  dangling <- character()
  pending <- list(root)
  while (length(pending)) {
    info <- pending[[1L]]
    pending <- pending[-1L]
    sibling <- !identical(info$dir, root$dir)
    for (i in seq_len(nrow(info$deps))) {
      dep <- info$deps[i, ]
      dev <- identical(dep$kind, "dev")
      if (sibling && !dev && is_git_source(dep$source) && dep$req == "*") {
        problems <- c(problems, sprintf(
          "%s: Git dependency `%s` has no version requirement; add `version` matching the Git package",
          info$manifest, dep$alias))
      }
      if (is.na(dep$path)) next
      dir <- normalizePath(dep$path, winslash = "/", mustWork = FALSE)
      if (identical(dir, root$dir)) next
      if (!file.exists(file.path(dir, "Cargo.toml"))) {
        dangling <- c(dangling, dir)
        problems <- c(problems, sprintf("%s: path dependency `%s` points at %s, which has no Cargo.toml; fix its `path`",
                                        info$manifest, dep$alias, dir))
        next
      }
      if (sibling && dev) next
      if (is.null(nodes[[dir]])) {
        nodes[[dir]] <- cargo_manifest(file.path(dir, "Cargo.toml"))
        pending <- c(pending, list(nodes[[dir]]))
      }
      if (!sibling) next
      if (dep$req == "*") {
        problems <- c(problems, sprintf("%s: path dependency `%s` has no version requirement; add `version = \"%s\"`%s",
          info$manifest, dep$alias, nodes[[dir]]$version,
          if (identical(info$workspace, info$dir)) "" else
            sprintf(" (or to [workspace.dependencies] in %s/Cargo.toml when inherited)", info$workspace)))
      }
    }
  }
  list(root = root, nodes = nodes, problems = problems, dangling = dangling)
}

# The staging plan, or NULL when no path in the manifest or its dependency
# closure leaves the package. Every blocking problem is reported in one error
# before staging.
path_dependency_plan <- function(paths) {
  plan <- path_dependency_closure(paths)
  plan$lines <- readLines(paths$manifest, warn = FALSE)
  plan$slots <- vapply(plan$nodes, function(node) paste0(node$name, "-", node$version), "")
  portable <- portable_manifest(paths, plan)
  outside <- !vapply(c(names(plan$nodes), plan$dangling), path_inside, logical(1), root = paths$root)
  if (!any(outside) && !length(portable$outside)) return(NULL)
  problems <- c(plan$problems, portable$outside, portable$missed)
  if (!any(grepl("^\\s*\\[workspace\\]\\s*(#.*)?$", plan$lines)) &&
      any(grepl("(^|[{,.[:space:]])workspace\\s*=\\s*true", plan$lines))) {
    problems <- c(problems, sprintf("%s: inherits from a parent workspace; give it its own [workspace] table",
                                    paths$manifest))
  }
  crates <- vapply(plan$nodes, `[[`, "", "name")
  if (anyDuplicated(crates)) {
    problems <- c(problems, sprintf("path dependencies share a package name: %s; rename one of them",
      paste(plan$slots[crates %in% crates[duplicated(crates)]], collapse = ", ")))
  }
  if (length(problems)) {
    stop(paste(c("Cannot stage path dependencies:", paste0("  - ", problems),
      if (length(plan$dangling)) missing_path_hint,
      "Fix the entries above, then rerun bootstrap.R."),
      collapse = "\n"), call. = FALSE)
  }
  plan$portable <- portable$lines
  plan
}

is_git_source <- function(source) !is.na(source) & startsWith(source, "git+")

# Cargo metadata supplies the original selector. Keep it with the Git URL
# so the source identity matches the commit pinned by the R crate's lockfile.
git_source_lines <- function(source) {
  parts <- regmatches(source, regexec("^git\\+(.+?)(?:\\?(branch|tag|rev)=(.+))?$", source, perl = TRUE))[[1L]]
  c(paste("git =", encodeString(parts[[2L]], quote = '"')),
    if (nzchar(parts[[3L]])) paste(parts[[3L]], "=", encodeString(parts[[4L]], quote = '"')))
}

# `cargo package` rewrites nested path and Git dependencies to version-only
# [<kind>.<alias>] tables. Restore each source on its own dependency, so two
# edges with the same package name can still use different Git revisions.
restore_sibling_sources <- function(node, lines, slots) {
  deps <- node$deps
  deps <- deps[(!is.na(deps$path) | is_git_source(deps$source)) & !deps$kind %in% "dev", ]
  at <- integer()
  add <- list()
  for (i in seq_len(nrow(deps))) {
    dep <- deps[i, ]
    section <- if (identical(dep$kind, "build")) "build-dependencies" else "dependencies"
    heads <- if (is.na(dep$target)) sprintf("[%s.%s]", section, dep$alias) else
      sprintf("[target.%s.%s.%s]", c(dep$target, sprintf('"%s"', gsub('"', '\\"', dep$target, fixed = TRUE)),
                                     sprintf("'%s'", dep$target)), section, dep$alias)
    hit <- which(trimws(lines) %in% heads)
    if (length(hit) != 1L) {
      stop("Cannot locate ", heads[[1L]], " in the packaged manifest of ", node$name, call. = FALSE)
    }
    at <- c(at, hit)
    add[[i]] <- if (is_git_source(dep$source)) {
      git_source_lines(dep$source)
    } else {
      sprintf('path = "../%s"', slots[[normalizePath(dep$path, winslash = "/")]])
    }
  }
  for (j in order(at, decreasing = TRUE)) lines <- append(lines, add[[j]], after = at[[j]])
  lines
}

# The R crate's own manifest cannot come from `cargo package`, which rejects or
# rewrites its git dependencies. Rewrite only its dependency-table path literals
# that resolve to a staged crate, keep the staged copies out of its workspace,
# and report every other path literal that would dangle once the package leaves
# its checkout (a [patch] or [replace] source, a target outside the package).
portable_manifest <- function(paths, plan) {
  lines <- plan$lines
  literals <- path_literals(lines, dirname(paths$manifest))
  rewritten <- character()
  outside <- character()
  for (i in unique(literals$line)) {
    here <- literals[literals$line == i, ]
    m <- gregexpr(path_literal, lines[[i]], perl = TRUE)
    regmatches(lines[[i]], m) <- list(vapply(seq_len(nrow(here)), function(j) {
      hit <- here$hit[[j]]
      dir <- here$dir[[j]]
      section <- here$section[[j]]
      if (dependency_table(section) && !is.null(plan$nodes[[dir]])) {
        rewritten <<- c(rewritten, dir)
        return(sprintf('path = "vendor/%s"', plan$slots[[dir]]))
      }
      if (!path_inside(dir, paths$root) && !dir %in% plan$dangling) {
        fix <- if (grepl("^\\[(patch|replace)", section)) {
          "patch sources are not staged, so move that crate inside the package"
        } else {
          "move it inside the package"
        }
        outside <<- c(outside, sprintf("%s: `%s` under %s points outside the package; %s",
                                       paths$manifest, hit, if (nzchar(section)) section else "the top level", fix))
      }
      hit
    }, ""))
  }
  deps <- plan$root$deps[!is.na(plan$root$deps$path), ]
  dirs <- normalizePath(deps$path, winslash = "/", mustWork = FALSE)
  missed <- unique(deps$alias[!dirs %in% c(rewritten, plan$dangling, plan$root$dir)])
  missed <- sprintf("%s: cannot find the `path = \"...\"` entry of `%s` to rewrite; declare it with a plain `path` key",
                    paths$manifest, missed)
  ws <- which(grepl("^\\s*\\[workspace\\]\\s*(#.*)?$", lines))
  if (!length(ws)) {
    lines <- c(lines, "", "[workspace]", 'exclude = ["vendor"]')
  } else {
    heads <- which(grepl("^\\s*\\[", lines))
    end <- c(heads[heads > ws[[1L]]], length(lines) + 1L)[[1L]]
    body <- seq.int(ws[[1L]] + 1L, length.out = end - ws[[1L]] - 1L)
    ex <- body[grepl("^\\s*exclude\\s*=\\s*\\[", lines[body])]
    if (length(ex)) {
      lines[[ex[[1L]]]] <- sub("[", '["vendor", ', lines[[ex[[1L]]]], fixed = TRUE)
    } else {
      lines <- append(lines, 'exclude = ["vendor"]', after = ws[[1L]])
    }
  }
  list(lines = lines, outside = outside, missed = missed)
}

# Stage every node of the plan under src/rust/vendor/<name>-<version>/.
# No .cargo-checksum.json: path crates need none.
stage_path_dependencies <- function(paths, plan) {
  # Same prefix as the backups, so an interrupted run stays ignored. Beside the
  # output, which is not the manifest's directory when staging a linked tree.
  stage <- tempfile(".dev-vendor-backup-", dirname(paths$vendor))
  tree <- file.path(stage, "vendor")
  dir.create(tree, recursive = TRUE)
  on.exit(unlink(stage, recursive = TRUE), add = TRUE)
  # As in cargo-revendor, skip generating a per-sibling lockfile. It would
  # resolve the normalized dependencies against crates.io before we can
  # restore their sources. The R crate already owns the graph's Cargo.lock.
  for (dir in names(plan$nodes)) {
    node <- plan$nodes[[dir]]
    status <- system2("cargo", c("package", "--quiet", "--no-verify", "--allow-dirty", "--exclude-lockfile",
      "--manifest-path", shQuote(node$manifest), "--target-dir", shQuote(file.path(stage, "target"))))
    if (status != 0L) stop("cargo package failed for ", node$name, " (exit ", status, ").", call. = FALSE)
    if (utils::untar(file.path(stage, "target/package", paste0(plan$slots[[dir]], ".crate")), exdir = tree) != 0L) {
      stop("Unable to unpack the packaged ", node$name, call. = FALSE)
    }
    manifest <- file.path(tree, plan$slots[[dir]], "Cargo.toml")
    writeLines(restore_sibling_sources(node, readLines(manifest, warn = FALSE), plan$slots), manifest)
  }
  if (!file.rename(tree, paths$vendor)) stop("Unable to publish ", paths$vendor, call. = FALSE)
  writeLines(plan$portable, paths$portable)
  message("Staged ", length(plan$slots), " path dependencies under src/rust/vendor: ",
          paste(plan$slots, collapse = ", "))
  invisible(TRUE)
}

# Fingerprint the source files behind each staged slot (its packaged file list
# mapped back to the origin, plus an inherited workspace manifest), so the build
# copy can refuse a staging that is older than its path dependencies.
path_dependency_sources <- function(nodes, vendor) {
  sources <- list()
  for (node in nodes) {
    slot <- paste0(node$name, "-", node$version)
    staged <- file.path(vendor, slot)
    if (!dir.exists(staged)) next
    files <- file.path(node$dir, list.files(staged, recursive = TRUE, all.files = TRUE))
    files <- files[file.exists(files)]
    if (!identical(node$workspace, node$dir)) files <- c(files, file.path(node$workspace, "Cargo.toml"))
    sources[[slot]] <- list(name = node$name, dir = node$dir, md5 = tools::md5sum(unique(files)))
  }
  sources
}

# endregion

prepare_dev_bootstrap <- function(root = ".") {
  paths <- dev_bootstrap_paths(root)
  if (file.exists(file.path(paths$root, "inst/vendor.tar.xz"))) {
    stop("Development bootstrap requires a source tree without inst/vendor.tar.xz; ",
         "restore the source tree with minirextendr::miniextendr_clean_vendor_leak() first.",
         call. = FALSE)
  }
  original <- unname(tools::md5sum(paths$manifest))
  plan <- path_dependency_plan(paths)
  clear_dev_bootstrap(root)
  if (is.null(plan)) return(invisible(FALSE))
  if (file.exists(paths$vendor)) {
    stop(paths$vendor, " exists but bootstrap did not create it (no .dev-bootstrap.rds beside Cargo.toml); ",
         "move it out of src/rust, then rerun bootstrap.R.", call. = FALSE)
  }
  # Anything at the staging paths from here on is this run's output.
  done <- FALSE
  on.exit(if (!done) unlink(c(paths$vendor, paths$portable), recursive = TRUE), add = TRUE)
  stage_path_dependencies(paths, plan)
  if (!identical(unname(tools::md5sum(paths$manifest)), original)) {
    stop("Development bootstrap changed the source Cargo.toml.", call. = FALSE)
  }
  saveRDS(list(root = paths$root, manifest = original,
               sources = path_dependency_sources(plan$nodes, paths$vendor)), paths$state)
  # R CMD build runs ./cleanup, which activates the staging, only when it is
  # executable. pak's git client checks every file out without mode bits.
  cleanup <- file.path(paths$root, "cleanup")
  if (file.exists(cleanup) && !file_test("-x", cleanup)) {
    Sys.chmod(cleanup, file.mode(cleanup) | as.octmode("111"))
  }
  done <- TRUE
  invisible(TRUE)
}

# A staging is ours only when its state file exists. It is regenerated on
# every bootstrap, so it is removed rather than retained.
clear_dev_bootstrap <- function(root = ".") {
  paths <- dev_bootstrap_paths(root)
  if (file.exists(paths$state)) {
    unlink(c(paths$vendor, paths$portable, paths$state), recursive = TRUE)
  }
  invisible(TRUE)
}

activate_dev_bootstrap <- function(root = ".") {
  paths <- dev_bootstrap_paths(root)
  if (!file.exists(paths$state)) return(invisible(FALSE))
  state <- readRDS(paths$state)
  if (identical(paths$root, state$root)) return(invisible(FALSE))
  if (!identical(unname(tools::md5sum(paths$manifest)), state$manifest)) {
    stop("Source Cargo.toml changed after development bootstrap; rerun bootstrap.R.", call. = FALSE)
  }
  # Sources that no longer exist (a relocated checkout) cannot be compared.
  changed <- character()
  for (source in state$sources) {
    if (!dir.exists(source$dir)) next
    now <- tools::md5sum(names(source$md5))
    if (!identical(unname(now), unname(source$md5))) changed <- c(changed, source$name)
  }
  if (length(changed)) {
    stop(sprintf("path %s %s changed since bootstrap; rerun bootstrap.R.",
                 if (length(changed) == 1L) "dependency" else "dependencies", paste(changed, collapse = ", ")),
         call. = FALSE)
  }
  # Preserve the staged original too. The checkout was never rewritten.
  dev_bootstrap_backup(paths, c(paths$manifest, paths$state))
  if (!file.rename(paths$portable, paths$manifest)) {
    stop("Unable to activate the development manifest in the staged package.", call. = FALSE)
  }
  invisible(TRUE)
}

# region: configure-time check

# Path literals in the tables cargo loads (every dependency table, dev and
# target-specific ones included, [workspace.dependencies], and [patch] sources)
# that leave the package and name no crate here. bootstrap.R stages such crates
# while the package still sits in its checkout; they go missing when an
# installer takes the package directory out without running it.
missing_path_dependencies <- function(paths) {
  # Resolved from the manifest's own path, as cargo does, not from the file a
  # symlinked manifest points at.
  literals <- path_literals(readLines(paths$manifest, warn = FALSE), dirname(paths$manifest))
  loaded <- dependency_table(literals$section) | startsWith(literals$section, "[patch")
  outside <- vapply(literals$hit, path_literal_outside, logical(1), base = dirname(paths$manifest),
                    root = paths$root, USE.NAMES = FALSE)
  literals[loaded & outside & !file.exists(file.path(literals$dir, "Cargo.toml")), ]
}

# The package directory a build tree of symlinks mirrors (rv up to 0.12.0 links
# every file of the package into a temporary directory), or NULL. Cargo.toml and
# DESCRIPTION must both resolve into one package directory other than this one.
linked_origin <- function(paths) {
  if (!nzchar(Sys.readlink(paths$manifest))) return(NULL)
  manifest <- normalizePath(paths$manifest, winslash = "/", mustWork = TRUE)
  root <- dirname(dirname(dirname(manifest)))
  description <- normalizePath(file.path(paths$root, "DESCRIPTION"), winslash = "/", mustWork = FALSE)
  if (!identical(file.path(root, "src/rust/Cargo.toml"), manifest) || identical(root, paths$root) ||
      !identical(description, file.path(root, "DESCRIPTION"))) {
    return(NULL)
  }
  list(root = root, manifest = manifest)
}

# Stage the path dependencies of the package a linked tree mirrors into the
# tree. Every write is a new entry of the tree: the staged crates, then the
# portable manifest and a copy of the lockfile renamed over their symlinks, so
# neither this step nor cargo later writes through to the mirrored package.
stage_linked_tree <- function(paths, origin) {
  if (file.exists(paths$vendor)) {
    stop(paths$vendor, " already exists, so the path dependencies cannot be staged beside it.", call. = FALSE)
  }
  source <- list(root = origin$root, manifest = origin$manifest, vendor = paths$vendor,
                 portable = tempfile(".Cargo.toml.linked-", dirname(paths$vendor)))
  on.exit(unlink(source$portable), add = TRUE)
  stage_path_dependencies(source, path_dependency_plan(source))
  lock <- file.path(dirname(paths$manifest), "Cargo.lock")
  if (nzchar(Sys.readlink(lock))) {
    copy <- tempfile(".Cargo.lock.linked-", dirname(lock))
    if (!file.copy(lock, copy) || !file.rename(copy, lock)) stop("Unable to copy ", lock, call. = FALSE)
  }
  if (!file.rename(source$portable, paths$manifest)) stop("Unable to replace ", paths$manifest, call. = FALSE)
  invisible(TRUE)
}

installs_with_bootstrap <- c(
  "Install the package in one of these ways, which run bootstrap.R while the repository is present:",
  "  - rv >= 0.23.0 with a git source, or a local path to the repository root, plus `directory`",
  "    naming the package's subdirectory",
  "  - pak with a repository ref and a subdirectory, e.g. pak::pak(\"<owner>/<repo>/<subdirectory>\")",
  "  - build the tarball in the checkout with devtools::build() and install that tarball"
)

# configure: recover a linked tree from the package it mirrors, or stop before
# cargo with the path that is missing and the installs that work. A vendored
# tarball and a staged or activated bootstrap leave nothing missing.
configure_path_dependencies <- function(root = ".") {
  paths <- dev_bootstrap_paths(root)
  if (file.exists(file.path(paths$root, "inst/vendor.tar.xz"))) return(invisible(FALSE))
  missing <- missing_path_dependencies(paths)
  if (!nrow(missing)) return(invisible(FALSE))
  origin <- linked_origin(paths)
  intro <- if (file.exists(paths$state)) {
    # R CMD build's cleanup activates a staging only while it matches its
    # sources, and R CMD build discards cleanup's error and exit status.
    c("An earlier bootstrap.R run staged these crates, but the staging was not activated for this",
      "build: R CMD build's cleanup refuses it once src/rust/Cargo.toml or a staged crate has",
      "changed since bootstrap.R ran, and R CMD build hides that error. Rerun bootstrap.R in the",
      "checkout before R CMD build, or use one of the installs below.")
  } else {
    c("bootstrap.R did not run for this build. It stages the crates that the package's",
      "src/rust/Cargo.toml reaches outside the package directory, but the installer took",
      "the package directory out of its repository without running it.")
  }
  if (!is.null(origin) && all(file.exists(file.path(
    vapply(missing$hit, path_literal_dir, "", base = dirname(origin$manifest), USE.NAMES = FALSE), "Cargo.toml")))) {
    message(paste(c(intro, sprintf("This build directory links to %s; staging its path dependencies from there.",
                                   origin$root)), collapse = "\n"))
    return(tryCatch(stage_linked_tree(paths, origin), error = function(e) {
      stop(paste(c(sprintf("Staging the path dependencies of %s failed:", origin$root), conditionMessage(e),
                   installs_with_bootstrap), collapse = "\n"), call. = FALSE)
    }))
  }
  stop(paste(c("Path dependencies outside the package directory are missing:",
               sprintf("  - `%s` under %s in src/rust/Cargo.toml: %s has no Cargo.toml",
                       missing$hit, missing$section, missing$dir),
               intro,
               if (!is.null(origin)) sprintf("This build directory links to %s, where they are missing too.", origin$root),
               installs_with_bootstrap), collapse = "\n"), call. = FALSE)
}

# endregion

if (sys.nframe() == 0L) {
  action <- match.arg(commandArgs(trailingOnly = TRUE)[[1L]], c("prepare", "activate", "clear", "configure"))
  switch(action, prepare = prepare_dev_bootstrap(), activate = activate_dev_bootstrap(),
         clear = clear_dev_bootstrap(),
         configure = tryCatch(configure_path_dependencies(), error = function(e) {
           message(conditionMessage(e))
           quit(save = "no", status = 1L)
         }))
}
