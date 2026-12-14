# Agent skills for scaffolded packages

#' Install project skills for miniextendr
#'
#' Copies the bundled agent skills (`.agents/skills/miniextendr-*`) into the
#' project so coding agents working in the package get progressive-loading
#' context about the miniextendr build pipeline, conversions, class systems,
#' data.frame interface, parallelism rules, debugging recipes, and the
#' release/vendoring story -- all framed for the scaffolded-package layout
#' (`src/rust/lib.rs`, `configure`, `tools/`).
#'
#' On a refresh, every installed `miniextendr-*` skill
#' directory is deleted, including one the bundle no longer ships, and the
#' bundled skills are copied in its place (the same delete-target-first
#' convention as [use_miniextendr()] templates). Local edits to those skills
#' are overwritten; merging them back, from git, is up to you.
#' [upgrade_miniextendr_package()] does the same for a package that has the
#' skills installed. Skill directories you added yourself under
#' `.agents/skills/` (not named `miniextendr-*`) are left untouched.
#'
#' When migrating a real `.claude/skills` directory, the first run moves
#' only the managed skill directories, keeping their contents, and adds
#' missing skills. Review local edits before a subsequent refresh.
#' An existing link between the two directories continues to share one
#' copy. No symlink permissions are needed for a fresh install or a move.
#' If both directories contain independent managed copies, reconcile
#' them before running the installer.
#'
#' When the project root is an R package (a `DESCRIPTION` is present),
#' `.agents/` and `AGENTS.md` are added to `.Rbuildignore` so agent guidance
#' never ships in the tarball. An `AGENTS.md` stub is
#' written only if the file does not already exist -- it is user-owned content.
#'
#' When [create_miniextendr_monorepo()] or [use_miniextendr()] installs
#' skills in a monorepo, `.agents/skills/MONOREPO.md` maps the package paths
#' to the workspace. An `AGENTS.md` in the R package points back to the
#' workspace instructions. These notes are yours to edit and survive refreshes.
#'
#' @param path Path to the project root, or `"."` to use the current directory.
#'   For monorepo layouts call this at the workspace root (where agents run),
#'   not inside the R package subdirectory.
#' @return Invisibly returns TRUE
#' @export
use_agent_skills <- function(path = ".") {
  with_project(path, package = FALSE)

  replace_miniextendr_skills(usethis::proj_get())

  # Keep the skills out of the built tarball. Only meaningful when the project
  # root is itself the R package; in a monorepo the R package lives in a
  # subdirectory and never sees the workspace-root .agents/.
  if (fs::file_exists(usethis::proj_path("DESCRIPTION"))) {
    usethis::use_build_ignore(c("^\\.agents$", "^\\.claude$", "^AGENTS\\.md$"), escape = FALSE)
  }

  write_agents_md_stub()

  invisible(TRUE)
}

#' The skill set bundled with minirextendr
#'
#' @return Path of the installed minirextendr's `claude/skills` directory,
#'   which holds one `miniextendr-*` directory per skill.
#' @keywords internal
bundled_skills_dir <- function() {
  system.file("claude", "skills", package = "minirextendr", mustWork = TRUE)
}

#' Locate the single project skill set before installing or upgrading
#'
#' Recognize an existing link between the two project directories. Never
#' follow links to unrelated skill trees or choose between independent copies.
#'
#' @param root Project root.
#' @return Project-relative source and destination directories and the names
#'   of installed miniextendr skills.
#' @keywords internal
project_skills <- function(root) {
  paths <- c(".agents/skills", ".claude/skills")
  dirs <- file.path(root, paths)
  links <- fs::link_exists(dirs)
  shared <- sum(links) == 1L && all(dir.exists(dirs)) &&
    length(unique(fs::path_real(dirs))) == 1L
  if (any(fs::link_exists(dirname(dirs))) || (any(links) && !shared)) {
    cli::cli_abort("A skill directory link must point to the other project skill directory.")
  }
  paths <- paths[!links]
  installed <- lapply(file.path(root, paths), function(dir) {
    entries <- list.files(dir, pattern = "^miniextendr-", full.names = TRUE)
    if (any(fs::link_exists(entries)) || any(!dir.exists(entries))) {
      cli::cli_abort("Expected regular miniextendr skill directories in {.path {dir}}.")
    }
    basename(entries)
  })
  present <- which(lengths(installed) > 0L)
  if (length(present) > 1L) {
    cli::cli_abort("Reconcile the separate miniextendr skills in {.path {paths}} before installing.")
  }
  index <- if (length(present)) present else 1L
  list(from = paths[[index]], to = paths[[1L]], installed = installed[[index]])
}

#' Install, migrate or refresh managed skills at the project root
#'
#' @param root Project root.
#' @param skills Locations and installed names returned by [project_skills()].
#' @return `NULL` invisibly. User skills outside the `miniextendr-*` set stay.
#' @keywords internal
replace_miniextendr_skills <- function(root, skills = project_skills(root)) {
  dest <- file.path(root, skills$to)
  ensure_dir(dest)

  src <- bundled_skills_dir()
  bundled <- list.dirs(src, full.names = FALSE, recursive = FALSE)
  if (skills$from != skills$to) {
    # Carry every local edit across the move, even outside a Git repository.
    for (slug in skills$installed) {
      fs::file_move(file.path(root, skills$from, slug), file.path(dest, slug))
    }
    bundled <- setdiff(bundled, skills$installed)
    cli::cli_alert_info("Moved miniextendr skills to {.path {skills$to}}. Review edits and update any local AGENTS.md references before refreshing.")
  } else {
    for (slug in skills$installed) {
      fs::dir_delete(file.path(dest, slug))
      if (!slug %in% bundled) {
        cli::cli_alert_success("Removed retired skill {.path {file.path(skills$to, slug)}}")
      }
    }
  }
  for (slug in bundled) {
    fs::dir_copy(file.path(src, slug), file.path(dest, slug))
    bullet_created(file.path(skills$to, slug), "Installed skill")
  }
  invisible()
}

#' Install workspace skills and explain package-relative paths
#'
#' @param pkg Package directory relative to the workspace root.
#' @param manifest Absolute path to the core library's Cargo.toml.
#' @param entry Absolute path to the core library source.
#' @return Invisibly `TRUE` after installing the skills and any missing notes.
#' @keywords internal
install_monorepo_skills <- function(pkg, manifest, entry) {
  root <- usethis::proj_get()
  replace_miniextendr_skills(root)

  # Both paths come from the selected library. A workspace member can live
  # at the root or in a directory whose name differs from the crate name.
  manifest <- fs::path_rel(manifest, start = root)
  entry <- fs::path_rel(entry, start = root)
  run_r <- c(
    "Start R at the workspace root so its `.Rprofile` can activate the rv library.",
    sprintf("Build the R package with `minirextendr::miniextendr_build(path = %s)`.",
            encodeString(pkg, quote = '"'))
  )

  write_agent_note(".agents/skills/MONOREPO.md", c(
    "# Workspace paths for the miniextendr skills",
    "",
    sprintf("The skills give paths relative to the R package in `%s/`.", pkg),
    "From the workspace root, use the following paths.",
    "",
    sprintf("- `DESCRIPTION` is `%s/DESCRIPTION`", pkg),
    sprintf("- `./configure` is `%s/configure`", pkg),
    sprintf("- `src/rust/lib.rs` is `%s/src/rust/lib.rs`", pkg),
    sprintf("- `inst/` is `%s/inst/`", pkg),
    "",
    sprintf("The Rust core uses `%s` and its library source is `%s`.", manifest, entry),
    "",
    run_r
  ))
  up <- fs::path_rel(root, start = file.path(root, pkg))
  write_agent_note(file.path(pkg, "AGENTS.md"), c(
    "# R package guidance",
    "",
    sprintf("Follow the [workspace instructions](%s/AGENTS.md).", up),
    sprintf("See the [skill path guide](%s/.agents/skills/MONOREPO.md).", up),
    "",
    run_r
  ))
  write_agents_md_stub(pkg)
  invisible(TRUE)
}

#' Create an agent note without replacing local instructions
#'
#' @param path Path relative to the active project.
#' @param lines Markdown lines to write.
#' @return Invisibly `TRUE` for a new file, `FALSE` for an existing path.
#' @keywords internal
write_agent_note <- function(path, lines) {
  dest <- usethis::proj_path(path)
  if (file.exists(dest) || fs::link_exists(dest)) {
    cli::cli_alert_info("{.path {path}} already exists, leaving it unchanged")
    return(invisible(FALSE))
  }
  writeLines(lines, dest)
  bullet_created(path)
  invisible(TRUE)
}

#' Write the AGENTS.md stub if absent
#'
#' AGENTS.md is user-owned once created, so this never overwrites.
#'
#' @param rpkg_name The R package subdirectory in a monorepo, or `NULL` for
#'   a standalone package.
#' @return Invisibly, `TRUE` if the active project's `AGENTS.md` was
#'   written, `FALSE` if it already existed.
#' @keywords internal
write_agents_md_stub <- function(rpkg_name = NULL) {
  arg <- if (is.null(rpkg_name)) "" else paste0("path = ", encodeString(rpkg_name, quote = '"'))
  write_agent_note(
    "AGENTS.md",
    c(
      "# Agent notes",
      "",
      "This R package has a Rust backend built with the",
      "[miniextendr](https://a2-ai.github.io/miniextendr) framework.",
      "",
      if (!is.null(rpkg_name)) c(
        sprintf("The skills use paths relative to `%s/`.", rpkg_name),
        "Start R at the workspace root. See the [skill path guide](.agents/skills/MONOREPO.md).",
        ""
      ),
      "Task-specific context lives in `.agents/skills/miniextendr-*/SKILL.md`",
      "(build pipeline, type conversions, class systems, data.frames,",
      "parallelism, debugging, releasing). Start with",
      "`.agents/skills/miniextendr-guide/SKILL.md` for orientation and a",
      "routing table to the rest.",
      "",
      "Ground rules:",
      "",
      sprintf("- Rebuild after Rust changes with `minirextendr::miniextendr_build(%s)`.", arg),
      "  A native install generates the R wrappers when it links the library.",
      "  The build helper also runs roxygen2 before installation so changes to",
      "  exports and help pages reach `NAMESPACE` and `man/`.",
      "- Never hand-edit generated files (`R/*-wrappers.R`, `src/Makevars`,",
      "  `configure`, `src/rust/wasm_registry.rs`).",
      sprintf("- `minirextendr::miniextendr_doctor(%s)` diagnoses most broken states.", arg)
    )
  )
}
