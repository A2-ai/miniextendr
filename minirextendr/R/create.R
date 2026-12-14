# Package creation functions

#' Validate the R package name before a scaffold writes its first file
#' @param package Name to write to DESCRIPTION.
#' @return Invisibly returns `TRUE` for a valid name.
#' @keywords internal
check_scaffold_package_name <- function(package) {
  if (!is.character(package) || length(package) != 1L || is.na(package) ||
      !grepl("^[A-Za-z][A-Za-z0-9.]*[A-Za-z0-9]$", package)) {
    cli::cli_abort(c(
      "Package name {.val {package}} is not a valid R package name.",
      "i" = "Use at least two ASCII letters, digits, or dots, starting with a letter and ending with a letter or digit.",
      if (is.character(package) && length(package) == 1L && !is.na(package)) {
        c("i" = "Try: {.val {gsub('[^a-zA-Z0-9.]', '', package)}}")
      }
    ))
  }
  invisible(TRUE)
}

#' Resolve the destination of a scaffolded R package inside the Rust project
#' @param rpkg_name Relative path to the R package directory.
#' @param root Absolute project directory.
#' @return Normalized path relative to the project root.
#' @keywords internal
scaffold_rpkg_dir <- function(rpkg_name, root) {
  if (is.character(rpkg_name) && length(rpkg_name) == 1L && !is.na(rpkg_name) &&
      nzchar(trimws(rpkg_name)) && !fs::is_absolute_path(rpkg_name)) {
    dest <- fs::path_abs(rpkg_name, start = root)
    relative <- as.character(fs::path_rel(dest, start = root))
    if (relative != "." && fs::path_has_parent(dest, root)) return(relative)
  }
  cli::cli_abort("{.arg rpkg_name} must name a subdirectory inside the Rust project.")
}

#' Create a new miniextendr package
#'
#' Creates a new R package with full miniextendr scaffolding, ready for
#' Rust development. This combines `usethis::create_package()` with
#' `use_miniextendr()`. Creation installs Git hooks when the new package is
#' itself the root of a Git repository. To install hooks for an enclosing
#' repository, call [use_miniextendr_git_hooks()] explicitly.
#'
#' Works non-interactively even when `path` is **already a project** (e.g. an
#' existing git repo). `usethis::create_package()` normally raises an
#' interactive "would be nested inside an existing project" challenge in that
#' case, which aborts in a non-interactive session. To scaffold cleanly we set
#' `options(usethis.allow_nested_project = TRUE)` for the duration of the call
#' (restored on exit), suppressing that prompt.
#'
#' @param path Path where to create the package
#' @inheritParams usethis::create_package
#' @return Path to the created package (invisibly)
#' @export
create_miniextendr_package <- function(path, open = interactive(),
                                        rstudio = TRUE, check_name = FALSE) {
  check_scaffold_package_name(basename(normalizePath(path, mustWork = FALSE)))

  # Allow scaffolding into an existing project (e.g. a git repo) without the
  # interactive nested-project challenge that would otherwise abort a
  # non-interactive session. Saved + restored via base on.exit() (withr is
  # Suggests-only, matching the rest of minirextendr).
  old_nested <- getOption("usethis.allow_nested_project")
  options(usethis.allow_nested_project = TRUE)
  on.exit(options(usethis.allow_nested_project = old_nested), add = TRUE)

  # Create basic package
  usethis::create_package(
    path,
    open = FALSE,
    rstudio = rstudio,
    check_name = check_name
  )

  # Select the new package even when it is nested inside the active project.
  usethis::proj_set(path, force = TRUE)

  # Add miniextendr scaffolding
  use_miniextendr(template_type = "rpkg", git_hooks = file.exists(usethis::proj_path(".git")))

  # Open if requested
  if (open) {
    usethis::proj_activate(path)
  }

  invisible(path)
}

#' Create a new miniextendr monorepo
#'
#' Creates a new Rust workspace with an embedded R package. This is the
#' "monorepo" template where Rust is the primary project and the R package
#' lives inside it (similar to how miniextendr itself is organized).
#' When created inside another Git repository, the new project shares its
#' version control. To install hooks there, call [use_miniextendr_git_hooks()].
#' For a directory that already contains a Cargo.toml, use
#' `use_miniextendr(path, template_type = "monorepo")` to add R bindings.
#'
#' @param path Path where to create the monorepo
#' @param package R package name. Defaults to the project directory name with
#'   hyphens and underscores converted to dots.
#' @param crate_name Main Rust crate name (default: derived from package name)
#' @param rpkg_name R package subdirectory. Defaults to the package name when
#'   distinct from the Rust crate directory, and to `rpkg` otherwise
#'   (`rpkg-rpkg` when the Rust crate is itself called `rpkg`).
#' @param local_path Optional path to local miniextendr repository. If provided,
#'   vendors from local path instead of downloading from GitHub.
#' @param miniextendr_version Version tag to download (default: "main" for latest).
#'   Passed to [miniextendr_vendor()]. Ignored when `local_path` is provided.
#' @param open Whether to open the new project in RStudio/IDE
#' @return Path to the created monorepo (invisibly)
#' @export
create_miniextendr_monorepo <- function(path, package = NULL,
                                         crate_name = gsub("\\.", "-", package),
                                         rpkg_name = NULL,
                                         local_path = NULL,
                                         miniextendr_version = "main",
                                         open = interactive()) {
  cli::cli_h1("Creating miniextendr monorepo")

  path <- as.character(fs::path_abs(path))
  manifest <- fs::path(path, "Cargo.toml")
  if (fs::file_exists(manifest)) {
    cli::cli_abort(c(
      "Cargo.toml already exists at {.path {manifest}}.",
      "i" = 'Use {.code use_miniextendr(path, template_type = "monorepo")} to add R bindings to an existing Cargo project.'
    ))
  }

  package <- package %||% gsub("[-_]", ".", basename(path))
  check_scaffold_package_name(package)
  if (!is.character(crate_name) || length(crate_name) != 1L || is.na(crate_name) ||
      !grepl("^[[:alpha:]_][[:alnum:]_-]*$", crate_name) || crate_name == "_") {
    cli::cli_abort("{.arg crate_name} must be a Rust library crate name.")
  }
  if (is.null(rpkg_name)) {
    rpkg_name <- if (tolower(package) != tolower(crate_name)) package else "rpkg"
    if (tolower(rpkg_name) == tolower(crate_name)) rpkg_name <- paste0(crate_name, "-rpkg")
  }
  rpkg_name <- scaffold_rpkg_dir(rpkg_name, path)

  if (tolower(rpkg_name) == tolower(crate_name)) {
    cli::cli_abort(c(
      "{.arg rpkg_name} and {.arg crate_name} must be different (both are {.val {crate_name}}).",
      "i" = "Set {.arg rpkg_name} explicitly, e.g. {.code rpkg_name = \"{crate_name}-rpkg\"}"
    ))
  }

  # Check prerequisites
  check_rust()

  # Create root directory and normalize path
  fs::dir_create(path)
  path <- normalizePath(path, mustWork = TRUE)

  # Set project without checking for package structure
  usethis::proj_set(path, force = TRUE)

  set_template_type("monorepo")
  on.exit(set_template_type("rpkg"), add = TRUE)

  pkg_rs <- to_rust_name(package)
  data <- list(
    package = package,
    package_rs = pkg_rs,
    Package = tools::toTitleCase(package),
    crate_name = crate_name,
    crate_name_rs = to_rust_name(crate_name),
    rust_version = MX_RUST_FLOOR,
    crate_path = as.character(fs::path_rel(
      fs::path(path, crate_name), start = fs::path(path, rpkg_name, "src", "rust")
    )),
    core_example_prefix = "",
    # The example's closing line, prefix included: whisker reads the `}` in
    # `{{{core_example_prefix}}}}` as part of the tag and drops it.
    core_example_close = "}",
    rpkg_name = rpkg_name,
    features_var = "CARGO_FEATURES",
    year = format(Sys.Date(), "%Y")
  )

  # Root workspace files
  cli::cli_h2("Creating workspace root")
  use_template("Cargo.toml.tmpl", save_as = "Cargo.toml", data = data)
  use_template("gitignore", save_as = ".gitignore", data = data)
  use_miniextendr_gitattributes()

  # Version-sync helper: `Rscript tools/bump-version.R <rpkg> --sync` keeps
  # the Cargo.toml versions in lockstep with DESCRIPTION.
  ensure_dir(usethis::proj_path("tools"))
  copy_template("bump-version.R", save_as = file.path("tools", "bump-version.R"),
                subdir = "tools", data = data)

  # Create main Rust crate
  cli::cli_h2("Creating main Rust crate")
  ensure_dir(usethis::proj_path(crate_name, "src"))
  use_template("Cargo.toml.tmpl", save_as = file.path(crate_name, "Cargo.toml"),
               subdir = "my-crate", data = data)
  use_template("lib.rs", save_as = file.path(crate_name, "src", "lib.rs"),
               subdir = file.path("my-crate", "src"), data = data)

  # Create R package in rpkg/
  cli::cli_h2("Creating R package")
  create_rpkg_subdirectory(data, rpkg_name = rpkg_name)

  # Generate configure script from configure.ac
  if (nzchar(Sys.which("autoconf"))) {
    cli::cli_h2("Generating configure script")
    tryCatch(
      miniextendr_autoconf(usethis::proj_path(rpkg_name)),
      error = function(e) {
        cli::cli_alert_warning("autoconf failed: {conditionMessage(e)}")
        cli::cli_alert_info("Run {.code miniextendr_autoconf()} manually later")
      }
    )
  }

  # Install once at the workspace root before the initial Git commit.
  install_monorepo_skills(rpkg_name, usethis::proj_path(crate_name, "Cargo.toml"),
                          usethis::proj_path(crate_name, "src", "lib.rs"))

  # usethis also sees enclosing repositories. Only initialize a new one
  # when this directory has no repository, and only install hooks at its root.
  if (!file.exists(file.path(path, ".git")) && is.null(resolve_git_hooks_dir(path))) {
    usethis::use_git()
  }

  if (file.exists(file.path(path, ".git"))) {
    cli::cli_h2("Installing git hooks")
    tryCatch(
      use_miniextendr_git_hooks(),
      error = function(e) {
        cli::cli_alert_info("Tip: run {.code minirextendr::use_miniextendr_git_hooks()} to install git hooks")
      }
    )
  }

  cli::cli_h1("Monorepo created!")
  cli::cli_alert_info("Next steps:")
  build_call <- paste0("minirextendr::miniextendr_build(path = ", encodeString(rpkg_name, quote = '"'), ")")
  cli::cli_bullets(c(
    " " = "1. Edit {.path {crate_name}/src/lib.rs} for your main Rust library",
    " " = "2. Edit {.path {rpkg_name}/src/rust/lib.rs} for R-exposed functions",
    " " = "3. Run {.code {build_call}} from this workspace root to compile, generate R wrappers + NAMESPACE, and install"
  ))

  if (open) {
    usethis::proj_activate(path)
  }

  invisible(path)
}

#' Create rpkg subdirectory for monorepo template
#'
#' Reuses the standalone `use_miniextendr_*()` helpers (passing `path` as the
#' rpkg subdirectory and `subdir = "rpkg"` so they read from
#' `templates/monorepo/rpkg/` instead of `templates/<type>/`) for every file
#' whose content only depends on the package name — this is what keeps the
#' monorepo scaffold in lockstep with the standalone one instead of
#' re-implementing the sequence by hand. Genuinely monorepo-specific content
#' (DESCRIPTION shape, the Rust workspace-sibling `Cargo.toml`/`lib.rs`) is
#' still written directly here. See audit
#' `2026-07-03-dogfooding-minirextendr-r.md` finding #4.
#'
#' Runs with the monorepo workspace root as the active usethis project and
#' with the "monorepo" template type set.
#'
#' @param data Template data list (as from [template_data()]; `package` is
#'   read here, the rest is passed to the templates)
#' @param rpkg_name Name of the R package subdirectory (default: "rpkg")
#' @return Invisibly `TRUE`; called for its side effect of writing the R
#'   package under `rpkg_name`.
#' @keywords internal
create_rpkg_subdirectory <- function(data, rpkg_name = "rpkg") {
  # Create directory structure
  ensure_dir(usethis::proj_path(rpkg_name, "R"))
  ensure_dir(usethis::proj_path(rpkg_name, "src", "rust"))
  ensure_dir(usethis::proj_path(rpkg_name, "vendor"))

  rpkg_path <- usethis::proj_path(rpkg_name)

  # Create DESCRIPTION manually (not from template — Title/Description/
  # Authors@R placeholders differ from usethis::use_description()'s output,
  # and there's never an existing DESCRIPTION to update here). Config/build/*
  # fields come from the same MX_CONFIG_BUILD_FIELDS constant the standalone
  # path applies via mx_desc_set() in use_miniextendr_description(); the
  # Depends R floor comes from MX_R_FLOOR, which the standalone path merges
  # via mx_desc_ensure_r_floor().
  desc_path <- usethis::proj_path(rpkg_name, "DESCRIPTION")
  config_build_lines <- paste0(names(MX_CONFIG_BUILD_FIELDS), ": ",
                               MX_CONFIG_BUILD_FIELDS, collapse = "\n")
  desc_content <- sprintf(
    "Package: %s\nTitle: What the Package Does (One Line, Title Case)\nVersion: 0.0.0.9000\nDepends: %s\nAuthors@R:\n    person(\"First\", \"Last\", , \"first.last@example.com\", role = c(\"aut\", \"cre\"))\nDescription: What the package does (one paragraph).\nLicense: MIT + file LICENSE\nEncoding: UTF-8\nSystemRequirements: %s\n%s\nConfig/roxygen2/markdown: TRUE\nConfig/roxygen2/version: 8.0.0\n",
    data$package, mx_r_depends_entry(), MX_RUST_SYSTEM_REQUIREMENT, config_build_lines
  )
  writeLines(desc_content, desc_path)
  bullet_created(file.path(rpkg_name, "DESCRIPTION"))

  # Create LICENSE file (required by License: MIT + file LICENSE) — shared
  # body with use_miniextendr_description() via mx_license_content().
  license_path <- usethis::proj_path(rpkg_name, "LICENSE")
  writeLines(mx_license_content(data$package), license_path)
  bullet_created(file.path(rpkg_name, "LICENSE"))

  # Create minimal NAMESPACE (required for configure.ac check). Must include
  # the roxygen2 header so devtools::document() can overwrite it — shared
  # content with use_miniextendr_namespace() via mx_minimal_namespace().
  namespace_path <- usethis::proj_path(rpkg_name, "NAMESPACE")
  writeLines(mx_minimal_namespace(data$package), namespace_path)
  bullet_created(file.path(rpkg_name, "NAMESPACE"))

  # From here on, DESCRIPTION exists at rpkg_path, so the use_miniextendr_*()
  # helpers below can resolve the package name themselves via template_data()
  # when called with path = rpkg_path.

  # R package files (from rpkg subdir of monorepo template)
  use_miniextendr_package_doc(path = rpkg_path, subdir = "rpkg")

  # Build system files
  use_miniextendr_configure(path = rpkg_path, subdir = "rpkg")
  use_miniextendr_bootstrap(path = rpkg_path, subdir = "rpkg")
  use_miniextendr_cleanup(path = rpkg_path, subdir = "rpkg")
  use_miniextendr_configure_win(path = rpkg_path, subdir = "rpkg")
  use_miniextendr_config_scripts(path = rpkg_path, subdir = "rpkg")
  use_miniextendr_html_reference(path = rpkg_path, subdir = "rpkg")

  # src/ files
  use_miniextendr_makevars(path = rpkg_path, subdir = "rpkg")
  use_miniextendr_stub(path = rpkg_path, subdir = "rpkg")
  use_miniextendr_mx_abi(path = rpkg_path, subdir = "rpkg")

  # Rust project files. Cargo.toml.tmpl and lib.rs are genuinely
  # monorepo-specific (they reference the workspace-sibling crate_name /
  # crate_name_rs, which use_miniextendr_rust()'s standalone templates don't
  # have) so they stay hand-rolled; build.rs is byte-identical to the
  # standalone template and goes through the shared helper.
  use_template("Cargo.toml.tmpl", save_as = file.path(rpkg_name, "src", "rust", "Cargo.toml"), subdir = "rpkg", data = data)
  use_miniextendr_build_rs(path = rpkg_path, subdir = "rpkg")
  use_template("lib.rs", save_as = file.path(rpkg_name, "src", "rust", "lib.rs"), subdir = "rpkg", data = data)

  # Ignore files. Content comes from the same "read template, filter comments"
  # prep as the standalone use_miniextendr_rbuildignore() /
  # use_miniextendr_gitignore() — see mx_ignore_patterns() (#1151) — but this
  # path keeps its fresh-file overwrite semantics (re-running the scaffold
  # resets scaffolding files) rather than usethis's append + dedupe into a
  # pre-existing file. For a brand-new file the two write paths are
  # byte-identical, so fresh scaffolds match the standalone output exactly.
  rbuildignore_path <- usethis::proj_path(rpkg_name, ".Rbuildignore")
  writeLines(mx_ignore_patterns("Rbuildignore", subdir = "rpkg"), rbuildignore_path)
  bullet_created(file.path(rpkg_name, ".Rbuildignore"))
  gitignore_path <- usethis::proj_path(rpkg_name, ".gitignore")
  writeLines(mx_ignore_patterns("gitignore", subdir = "rpkg"), gitignore_path)
  bullet_created(file.path(rpkg_name, ".gitignore"))
  use_miniextendr_gitattributes(path = rpkg_path, subdir = "rpkg")

  invisible(TRUE)
}

#' Add miniextendr to an existing package
#'
#' Sets up all miniextendr scaffolding. Automatically detects whether to use
#' the standalone R package template or the monorepo template based on context:
#'
#' - **In an R package** (has DESCRIPTION): Adds Rust scaffolding to current directory
#' - **In a Rust crate** (has Cargo.toml): Creates `rpkg/` subdirectory with R package
#'
#' This is an all-in-one function that calls all the individual `use_miniextendr_*()`
#' functions.
#'
#' If the target package has no `NAMESPACE` (e.g. it was set up via
#' `usethis::use_description()` in an existing repo rather than
#' `usethis::create_package()`), a minimal roxygen2-managed `NAMESPACE`
#' containing `useDynLib(<pkg>, .registration = TRUE)` is seeded so the first
#' build does not fail on the configure-time guard. A later
#' `devtools::document()` populates it from your roxygen comments.
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @param template_type Template type. One of `"auto"` (the default; detect
#'   from directory structure based on whether Cargo.toml or DESCRIPTION exists),
#'   `"rpkg"` for a standalone R package, or `"monorepo"` for a Rust workspace.
#' @param rpkg_name Name of the R package subdirectory for monorepo template
#'   (default: "rpkg"). Only used when template_type is "monorepo".
#' @param package R package name for a monorepo. Defaults to the selected Rust
#'   crate name with hyphens and underscores converted to dots.
#' @param crate_name Rust workspace package to expose to R. Defaults to the root
#'   library package, or the sole library member of a virtual workspace. Required
#'   for virtual workspaces with multiple libraries. Only used for monorepos.
#' @param miniextendr_version Version of miniextendr to vendor (default: "main").
#'   For monorepo projects, vendoring is only needed for CRAN submission.
#' @param local_path Optional path to local miniextendr repository. If provided,
#'   vendors from local path instead of downloading from GitHub. Useful for
#'   development and testing before the package is published.
#' @param agent_skills Whether to install the bundled agent skill set
#'   via [use_agent_skills()] (default `TRUE`). The skills are agent-facing
#'   documentation only — they are `.Rbuildignore`d and never affect the built
#'   package.
#' @param git_hooks Install Git hooks for standalone R package scaffolding in
#'   the enclosing repository. Defaults to `TRUE`.
#' @return Invisibly returns TRUE
#' @export
use_miniextendr <- function(path = ".",
                            template_type = c("auto", "rpkg", "monorepo"),
                            rpkg_name = NULL,
                            miniextendr_version = "main", local_path = NULL,
                            agent_skills = TRUE, crate_name = NULL, package = NULL,
                            git_hooks = TRUE) {
  template_type <- match.arg(template_type)
  with_project(path, package = FALSE)
  # Warn if the package directory being scaffolded is not at a git workspace
  # root. Resolve everything from the *project* directory, not getwd():
  # with_project() sets the usethis project without changing the working dir
  # (setwd = FALSE), so getwd() is the caller's CWD — which, for an explicit
  # `path` (e.g. create_miniextendr_package("/tmp/pkg")), is unrelated to the
  # package being created and produced spurious warnings.
  git_available <- nzchar(Sys.which("git"))
  if (git_available) {
    proj_dir <- usethis::proj_get()
    res <- run_command("git", c("rev-parse", "--show-toplevel"), wd = proj_dir)
    status <- attr(res, "status")
    # Only a clean exit yields a real toplevel; a non-zero exit (no repo) leaves
    # the error text in `res` (stdout+stderr are merged), so gate on status.
    git_root <- if (is.null(status) || identical(as.integer(status), 0L)) {
      trimws(paste(res, collapse = "\n"))
    } else {
      NA_character_
    }
    if (!is.na(git_root) && nzchar(git_root) &&
        normalizePath(git_root, mustWork = FALSE) !=
          normalizePath(proj_dir, mustWork = FALSE)) {
      warning(
        "use_miniextendr() is not being called from the git workspace root. ",
        "Package directory: ", proj_dir, "\n",
        "Git workspace root: ", git_root,
        call. = FALSE
      )
    }
  }

  cli::cli_h1("Setting up miniextendr")

  # Auto-detect template type if requested
  if (template_type == "auto") {
    detected <- detect_project_type()
    proj_dir <- usethis::proj_get()
    if (is.null(detected)) {
      cli::cli_alert_info("Could not auto-detect project type, defaulting to 'rpkg'")
      template_type <- "rpkg"
    } else if (detected == "monorepo" &&
               !file.exists(file.path(proj_dir, "Cargo.toml"))) {
      # detect_project_type() reports "monorepo" both when the project dir is
      # itself a Rust crate and when a DESCRIPTION-bearing R package merely sits
      # *inside* a Rust repo (Cargo.toml in an ancestor, not the project dir).
      # The monorepo scaffold branch below reads the crate name from Cargo.toml
      # at the project root, so the ancestor-only case would abort opaquely.
      # Scaffold as a standalone rpkg into this directory instead.
      rust_root <- find_rust_root(proj_dir)
      cli::cli_alert_info(
        "Found a Rust project at {.path {rust_root}}, but {.path {proj_dir}} has no {.file Cargo.toml} of its own \u2014 scaffolding as a standalone {.val rpkg}."
      )
      cli::cli_alert_info(
        "To create a monorepo layout instead, run {.fn use_miniextendr} from the Rust workspace root."
      )
      template_type <- "rpkg"
    } else {
      template_type <- detected
      cli::cli_alert_info("Detected project type: {.val {template_type}}")
    }
  }

  # Set template type for this session
  set_template_type(template_type)
  on.exit(set_template_type("rpkg"), add = TRUE)

  # Check prerequisites
  check_rust()

  # Handle monorepo differently: create rpkg/ subdirectory
  if (template_type == "monorepo") {
    core <- get_monorepo_crate(crate_name = crate_name)
    package_name <- package %||% gsub("[-_]", ".", core$name)
    check_scaffold_package_name(package_name)
    rpkg_name <- rpkg_name %||% "rpkg"
    rpkg_name <- scaffold_rpkg_dir(rpkg_name, usethis::proj_get())
    cli::cli_alert_info("Detected Rust project - creating R package in {.path {rpkg_name}/} subdirectory")
    cli::cli_alert_info("Using package name: {.val {package_name}}")

    data <- template_data(package = package_name, rpkg_name = rpkg_name,
                          crate_name = core$name)
    data$crate_name_rs <- to_rust_name(core$name)
    data$crate_path <- as.character(fs::path_rel(
      dirname(core$manifest_path), usethis::proj_path(rpkg_name, "src", "rust")
    ))
    # Existing libraries have arbitrary APIs; only the newly created core
    # template is known to provide hello().
    data$core_example_prefix <- "// "
    data$core_example_close <- "// }"
    create_rpkg_subdirectory(data, rpkg_name = rpkg_name)
    # Cargo packages an ancestor root crate too. Keep nested R build output
    # and development bundles out of that crate, preserving existing rules.
    root_ignores <- gsub("{{rpkg_name}}", rpkg_name,
                         mx_ignore_patterns("gitignore"), fixed = TRUE)
    usethis::use_git_ignore(root_ignores, directory = ".")
    use_miniextendr_gitattributes()

    # Auto-run autoconf if available
    if (nzchar(Sys.which("autoconf"))) {
      cli::cli_h2("Generating configure script")
      tryCatch(
        miniextendr_autoconf(usethis::proj_path(rpkg_name)),
        error = function(e) {
          cli::cli_alert_warning("autoconf failed: {conditionMessage(e)}")
        }
      )
    }

    if (agent_skills) {
      cli::cli_h2("Installing agent skills")
      # get_monorepo_crate() selected a library. Honor its custom [lib] path.
      lib <- Filter(function(target) {
        any(target$crate_types %in% c("lib", "rlib"))
      }, core$targets)[[1L]]
      install_monorepo_skills(rpkg_name, core$manifest_path, lib$src_path)
    }

    cli::cli_h1("Setup complete!")
    cli::cli_alert_info("Next steps:")
    build_call <- paste0("minirextendr::miniextendr_build(path = ", encodeString(rpkg_name, quote = '"'), ")")
    cli::cli_bullets(c(
      " " = "1. Edit {.path {rpkg_name}/src/rust/lib.rs} to add R-exposed functions",
      " " = "2. Run {.code {build_call}} from this workspace root to compile, generate R wrappers + NAMESPACE, and install"
    ))

    return(invisible(TRUE))
  }

  # Standard rpkg template: add to current R package directory
  # Update DESCRIPTION first
  cli::cli_h2("Updating DESCRIPTION")
  use_miniextendr_description()

  # Build system
  cli::cli_h2("Adding build system")
  use_miniextendr_configure()
  use_miniextendr_bootstrap()
  use_miniextendr_cleanup()
  use_miniextendr_configure_win()
  use_miniextendr_config_scripts()
  use_miniextendr_html_reference()
  use_miniextendr_makevars()

  # Rust project
  cli::cli_h2("Creating Rust project")
  use_miniextendr_rust()
  use_miniextendr_stub()
  use_miniextendr_mx_abi()

  # R package files
  cli::cli_h2("Setting up R package")
  use_miniextendr_package_doc()
  # Ensure a NAMESPACE exists. usethis::create_package() seeds one, but when
  # use_miniextendr() is run against a package set up another way (e.g.
  # usethis::use_description() in an existing repo) there may be none, and the
  # first build then fails on the configure guard. Seed a roxygen-managed
  # minimal NAMESPACE so the shared library loads and document() can take over.
  use_miniextendr_namespace()
  use_miniextendr_rbuildignore()
  use_miniextendr_gitignore()
  use_miniextendr_gitattributes()

  # Auto-run autoconf if available
  has_configure <- FALSE
  if (nzchar(Sys.which("autoconf"))) {
    cli::cli_h2("Generating configure script")
    tryCatch(
      {
        miniextendr_autoconf()
        has_configure <- TRUE
      },
      error = function(e) {
        cli::cli_alert_warning("autoconf failed: {conditionMessage(e)}")
      }
    )
  }

  if (agent_skills) {
    cli::cli_h2("Installing agent skills")
    use_agent_skills()
  }

  if (git_hooks) {
    cli::cli_h2("Installing git hooks")
    tryCatch(
      use_miniextendr_git_hooks(),
      error = function(e) {
        cli::cli_alert_info("Tip: run {.code minirextendr::use_miniextendr_git_hooks()} to install git hooks")
      }
    )
  }

  # Summary
  cli::cli_h1("Setup complete!")
  cli::cli_alert_info("Next steps:")
  if (has_configure) {
    cli::cli_bullets(c(
      " " = "1. Edit {.path src/rust/lib.rs} to add your Rust functions",
      " " = "2. Run {.code minirextendr::miniextendr_build()} to compile, generate R wrappers + NAMESPACE, and install"
    ))
  } else {
    cli::cli_bullets(c(
      " " = "1. Edit {.path src/rust/lib.rs} to add your Rust functions",
      " " = "2. Install {.pkg autoconf}, then run {.code minirextendr::miniextendr_build()} to compile, generate R wrappers + NAMESPACE, and install"
    ))
  }
  cli::cli_alert_info(
    "Note: every install regenerates the R wrappers, but only roxygen2 writes {.path NAMESPACE}. After adding or removing a Rust function, run {.code miniextendr_build()} (compile, document, install) so {.code library(...)} exports it."
  )

  invisible(TRUE)
}
