# Diagnostic functions for miniextendr project health

#' Run comprehensive miniextendr project diagnostics
#'
#' The primary diagnostic function for miniextendr projects. Checks the
#' health of a miniextendr project, including toolchain availability,
#' vendored crate status, generated file freshness, and common
#' configuration mistakes.
#'
#' When the project is inside a git work tree, the doctor also flags
#' configure-/install-generated files (`src/rust/.cargo/config.toml`,
#' `src/Makevars`, `*-wrappers.R`, `src/rust/wasm_registry.rs`) that are
#' tracked in git. The scaffold's `.gitignore` keeps these out of version
#' control, but a `.gitignore` only affects *untracked* files, so packages
#' scaffolded before the pattern fix in #1226 may have committed them --
#' producing VCS churn on every `bash ./configure` and potentially leaking
#' one machine's install-mode configuration into the repository. The remedy
#' is `git rm --cached <path>` (removes the file from the index, keeps it on
#' disk); the doctor only advises and never modifies the git index. This
#' check is skipped silently when git is unavailable or there is no
#' enclosing git repository (e.g. an extracted source tarball or CRAN's
#' build farm).
#'
#' The NAMESPACE section also flags stale-export drift: explicit `export()`
#' directives with no backing definition in the union of top-level objects
#' defined in `R/` sources (including the generated `R/<pkg>-wrappers.R`)
#' and imported names (re-exports). Whole-package `import()` directives are
#' attributed from installed namespace metadata or the shipped NAMESPACE,
#' without loading the dependency. After a `#[miniextendr]` function
#' is removed or renamed, `pkgload::load_all()` and `testthat` merely warn
#' on the superset NAMESPACE and proceed, so the drift stays invisible in
#' the dev loop until `R CMD check` or `library()` fails far from the cause;
#' [miniextendr_build()] reconciles it. The comparison is fully static (no
#' package code is loaded or executed). `exportPattern()` name-sets are not
#' expanded, `S3method()` / `exportMethods()` / `exportClasses()` directives
#' are out of scope, and the check skips when the wrappers file has not been
#' generated yet or when a whole-package import is unavailable, has unreadable
#' namespace metadata, or uses `exportPattern()` (whose names depend on loading).
#'
#' For a package that uses S7 (S7 in `Imports`, or generated wrappers that
#' call it), the doctor also checks that `.onLoad()` calls
#' `S7::methods_register()`. S7 records methods for other packages' generics
#' (base generics and operators such as `[[`, `format()` or `+`, and external
#' generics) when the package is built, and only that call registers them in a
#' new session; [use_s7()] adds it. The check parses `R/` without running it,
#' so a call reached through a helper function is not seen. It also warns when
#' DESCRIPTION's S7 requirement admits a release older than 1.0.0, which the
#' generated S7 wrappers need.
#'
#' In a git work tree the doctor also fails on a tracked `vendor.tar.xz`
#' (`inst/vendor.tar.xz`, or one elsewhere in the package) and prints the
#' `git rm --cached <path>` fix. That goes beyond the on-disk check: a tracked
#' tarball is in every clone, and every committed version stays in the
#' repository history.
#'
#' When rv and Cargo both use Git for miniextendr, the doctor checks the
#' full commit IDs in the working copies of `rv.lock` and `src/rust/Cargo.lock`.
#' It looks for `rv.lock` at the Git root first, then in the package directory.
#' Different commits among the `miniextendr-*` crates or a mismatch with
#' `minirextendr` count as failures. The doctor suggests how to align the
#' commits without changing either file. [use_miniextendr_git_hooks()] installs
#' the corresponding check for staged files.
#'
#' For more targeted checks, see [miniextendr_status()] (file presence)
#' and [miniextendr_validate()] (configuration correctness).
#'
#' For packages using mx-regen, the doctor also checks for a missing
#' configuration, missing driver script or outdated installed copy.
#' Re-run [use_miniextendr_merge_drivers()] to refresh the setup.
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#'   From a monorepo workspace root the miniextendr package subdirectory is
#'   checked; any other directory without a `DESCRIPTION` is an error.
#' @param webr Also check namespace-level imports for webR compatibility
#'   (see [miniextendr_webr_import_lint()]) and warn about registered
#'   `.Call` symbols without the R package prefix. For `my.pkg`, the
#'   accepted prefixes are `C_my_pkg_` and `my_pkg_`. This checks the
#'   `src/rust/wasm_registry.rs` snapshot from the last native install.
#'   Reinstall after changing Rust code, features or the crate name.
#'   Matching prefixes alone cannot guarantee uniqueness across packages.
#' @return Invisibly returns a list with `pass`, `warn`, and `fail` entries.
#' @export
miniextendr_doctor <- function(path = ".", webr = FALSE) {
  with_project(path)
  cli::cli_h1("miniextendr doctor")

  results <- list(pass = character(), warn = character(), fail = character())

  cli::cli_h2("minirextendr installation")
  copies <- report_minirextendr_installation()
  if (length(copies) > 1L) {
    cli::cli_alert_warning("Multiple minirextendr copies are available; starting R in another directory may select a different copy.")
    for (copy in copies[-1L]) {
      cli::cli_alert_info("Version {copy$version}: {.path {copy$path}}")
    }
    results$warn <- c(results$warn, "multiple minirextendr installations")
  }

  # -- Toolchain checks --
  cli::cli_h2("Toolchain")

  # Rust
  rustc <- Sys.which("rustc")
  if (nzchar(rustc)) {
    version <- tryCatch(
      run_command("rustc", c("--version"))[1],
      error = function(e) "unknown"
    )
    cli::cli_alert_success("Rust: {version}")
    results$pass <- c(results$pass, "Rust installed")
  } else {
    cli::cli_alert_danger("Rust not found")
    results$fail <- c(results$fail, "Rust not found - install from https://rustup.rs")
  }

  # Cargo
  cargo <- Sys.which("cargo")
  if (nzchar(cargo)) {
    cli::cli_alert_success("cargo available")
    results$pass <- c(results$pass, "cargo available")
  } else {
    cli::cli_alert_danger("cargo not found")
    results$fail <- c(results$fail, "cargo not found")
  }

  # autoconf
  autoconf <- Sys.which("autoconf")
  if (nzchar(autoconf)) {
    cli::cli_alert_success("autoconf available")
    results$pass <- c(results$pass, "autoconf available")
  } else {
    cli::cli_alert_warning("autoconf not found (needed for configure.ac changes)")
    results$warn <- c(results$warn, "autoconf not found")
  }

  # R development headers
  r_home <- R.home()
  r_include <- file.path(r_home, "include", "R.h")
  if (file.exists(r_include)) {
    cli::cli_alert_success("R development headers present")
    results$pass <- c(results$pass, "R headers present")
  } else {
    cli::cli_alert_danger("R development headers not found at {.path {r_include}}")
    results$fail <- c(results$fail, "R development headers missing")
  }

  # -- Cargo.toml check --
  cli::cli_h2("Cargo.toml")
  cargo_toml_path <- tryCatch(usethis::proj_path("src", "rust", "Cargo.toml"), error = function(e) NULL)
  if (is.null(cargo_toml_path) || !file.exists(cargo_toml_path)) {
    cli::cli_alert_danger("{.path src/rust/Cargo.toml} not found")
    results$fail <- c(results$fail, "src/rust/Cargo.toml not found")
  } else {
    cargo_contents <- readLines(cargo_toml_path, warn = FALSE)
    if (any(grepl("miniextendr-api", cargo_contents, fixed = TRUE))) {
      cli::cli_alert_success("{.path src/rust/Cargo.toml} declares {.code miniextendr-api}")
      results$pass <- c(results$pass, "Cargo.toml declares miniextendr-api")
    } else {
      cli::cli_alert_danger("{.path src/rust/Cargo.toml} is missing {.code miniextendr-api} dependency")
      results$fail <- c(results$fail, "Cargo.toml missing miniextendr-api")
    }

    # Diagnose vendor-bound entries before generic relative dependencies so
    # interrupted freezes include their patch entries and recovery guidance.
    frozen <- frozen_manifest_entries(usethis::proj_get())
    prefreeze_present <- file.exists(prefreeze_sidecar_path(usethis::proj_get()))
    if (length(frozen)) {
      report_frozen_manifest(frozen, snapshot = prefreeze_present)
      results$warn <- c(results$warn, vapply(frozen, function(entry) {
        paste0("vendor-bound Cargo.toml [", entry$section, "]: ", entry$crate)
      }, character(1)))
    } else if (prefreeze_present) {
      # The manifest was restored by other means; the snapshot is stale.
      cli::cli_alert_warning(
        "{.path src/rust/.Cargo.toml.prefreeze} is present but {.path src/rust/Cargo.toml} is not vendor-bound; {.code miniextendr_clean_vendor_leak()} removes the stale snapshot."
      )
      results$warn <- c(results$warn, "stale src/rust/.Cargo.toml.prefreeze snapshot")
    }
    frozen_deps <- Filter(function(entry) entry$section == "dependencies", frozen)
    frozen_names <- vapply(frozen_deps, `[[`, character(1), "crate")
    # Only a path that leaves the package needs bootstrap.R to carry it along.
    rust_dir <- usethis::proj_path("src", "rust")
    outside_path_deps <- Filter(function(entry) {
      resolved <- fs::path_norm(fs::path_abs(entry$path, start = rust_dir))
      !entry$crate %in% frozen_names && !fs::path_has_parent(resolved, usethis::proj_get())
    }, parse_relative_path_deps(cargo_contents))
    if (length(outside_path_deps) > 0L) {
      for (dep_info in outside_path_deps) {
        cli::cli_alert_warning(
          paste0(
            "{.path src/rust/Cargo.toml} {.code [dependencies]} entry ",
            "{.val {dep_info$crate}} uses {.code path = {dep_info$path}}, outside the ",
            "package. Only a build that runs {.path bootstrap.R} while the repository ",
            "is present carries it along ({.code devtools::build()}, pak with a ",
            "repository ref and a subdirectory, rv 0.23.0 or later); an installer ",
            "that copies the package directory alone stops in configure."
          )
        )
        results$warn <- c(
          results$warn,
          paste0("path dep outside the package in [dependencies]: ", dep_info$crate)
        )
      }
    } else if (!length(frozen)) {
      results$pass <- c(results$pass, "no path deps outside the package in [dependencies]")
    }
  }

  # inst/vendor.tar.xz is gitignored and only belongs in the source tree
  # transiently (during `miniextendr_vendor()` + `R CMD build`). Its presence
  # is resolved once here (the #908 marker check below needs it); the actual
  # pass/warn/fail report happens in the single "Vendor tarball" check below
  # (#BUG6 -- this used to be reported twice, with contradictory severity).
  vendor_tarball_path <- tryCatch(
    usethis::proj_path("inst", "vendor.tar.xz"),
    error = function(e) NULL
  )

  # -- Local miniextendr override marker (#908) --
  cli::cli_h2("Local override marker")
  # .miniextendr-local is a dev-only marker written by use_local_miniextendr().
  # It is gitignored and Rbuildignored; warn loudly if still present so the
  # developer doesn't accidentally ship a package that requires a local path.
  local_marker_path <- tryCatch(
    usethis::proj_path(".miniextendr-local"),
    error = function(e) NULL
  )
  if (!is.null(local_marker_path) && file.exists(local_marker_path)) {
    local_mx_path <- tryCatch(
      trimws(readLines(local_marker_path, n = 1L, warn = FALSE)),
      error = function(e) ""
    )
    tarball_present <- !is.null(vendor_tarball_path) && file.exists(vendor_tarball_path)
    if (tarball_present) {
      # Marker is inert (tarball mode wins), but still stale -- inform rather than warn.
      cli::cli_alert_info(
        "{.path .miniextendr-local} is present but inert: tarball mode wins over the \\
local override. Remove the marker before distributing: \\
{.code unuse_local_miniextendr()}."
      )
      results$warn <- c(results$warn, ".miniextendr-local present (inert: tarball mode wins)")
    } else {
      cli::cli_alert_warning(
        "Local miniextendr override is active ({.path .miniextendr-local} = \\
{.path {local_mx_path}}). Run {.code unuse_local_miniextendr()} before \\
vendoring or distributing this package."
      )
      results$warn <- c(results$warn, ".miniextendr-local override active \u2014 run unuse_local_miniextendr() before distributing")
    }
  } else if (!is.null(local_marker_path)) {
    cli::cli_alert_success("No {.path .miniextendr-local} override marker")
    results$pass <- c(results$pass, "no .miniextendr-local override")
  }

  # -- Hand-rolled [patch."https://github.com/A2-ai/miniextendr"] in Cargo.toml (#823 workaround) --
  # Warn if the user manually added this block to src/rust/Cargo.toml; the
  # supported path is use_local_miniextendr() which writes .miniextendr-local
  # and lets configure.ac manage the patch block in .cargo/config.toml.
  if (!is.null(cargo_toml_path) && file.exists(cargo_toml_path)) {
    cargo_lines_for_patch <- readLines(cargo_toml_path, warn = FALSE)
    if (any(grepl('patch.*github.com.*A2-ai.*miniextendr', cargo_lines_for_patch))) {
      cli::cli_alert_warning(
        "{.path src/rust/Cargo.toml} contains a hand-rolled \\
{.code [patch.\"https://github.com/A2-ai/miniextendr\"]} block. \\
This is the manual workaround from #823; use \\
{.code use_local_miniextendr()} instead so configure.ac manages the \\
patch block in {.path src/rust/.cargo/config.toml}."
      )
      results$warn <- c(results$warn, "hand-rolled [patch] block in src/rust/Cargo.toml \u2014 use use_local_miniextendr()")
    }
  }

  cargo_config_path <- tryCatch(
    usethis::proj_path("src", "rust", ".cargo", "config.toml"),
    error = function(e) NULL
  )
  if (!is.null(cargo_config_path) && !file.exists(cargo_config_path)) {
    cli::cli_alert_danger(
      "{.path src/rust/.cargo/config.toml} is missing"
    )
    cli::cli_alert_info(
      "This is generated by {.code bash ./configure}. If {.path inst/vendor.tar.xz} \\
was present, a previous tarball-mode build may have deleted it via the \\
tarball-mode cleanup in Makevars. Fix: \\
{.code minirextendr::miniextendr_clean_vendor_leak()}, which removes the \\
archive and restores a frozen {.path src/rust/Cargo.toml} (removing the \\
archive alone does not), then {.code bash ./configure}"
    )
    results$fail <- c(results$fail, "src/rust/.cargo/config.toml missing")
  } else if (!is.null(cargo_config_path)) {
    cli::cli_alert_success("{.path src/rust/.cargo/config.toml} present")
    results$pass <- c(results$pass, "cargo config.toml present")
  }

  # -- Generated file freshness --
  cli::cli_h2("Generated files")

  template_pairs <- list(
    list(template = "src/Makevars.in", generated = "src/Makevars")
  )

  for (pair in template_pairs) {
    template_path <- tryCatch(usethis::proj_path(pair$template), error = function(e) NULL)
    generated_path <- tryCatch(usethis::proj_path(pair$generated), error = function(e) NULL)

    if (is.null(template_path)) next

    if (!file.exists(template_path)) next

    if (!file.exists(generated_path)) {
      cli::cli_alert_warning("{.path {pair$generated}} missing (run ./configure)")
      results$warn <- c(results$warn, paste(pair$generated, "missing"))
    } else {
      tmpl_mtime <- file.mtime(template_path)
      gen_mtime <- file.mtime(generated_path)
      if (tmpl_mtime > gen_mtime) {
        cli::cli_alert_warning("{.path {pair$generated}} is stale (template is newer)")
        results$warn <- c(results$warn, paste(pair$generated, "stale"))
      } else {
        cli::cli_alert_success("{.path {pair$generated}} up to date")
        results$pass <- c(results$pass, paste(pair$generated, "fresh"))
      }
    }
  }

  # -- Tracked generated files (#1250) --
  # The scaffold's .gitignore keeps configure-/install-generated files out of
  # version control, but a .gitignore only affects UNTRACKED files. Packages
  # scaffolded before the #1226 gitignore-pattern fix (the old
  # `.cargo/config.toml` pattern was mis-anchored and never matched the
  # nested path) may have already committed src/rust/.cargo/config.toml --
  # install-mode-specific and rewritten by every `bash ./configure`, so a
  # tracked copy produces confusing VCS churn and can leak one machine's
  # local override into the repo. upgrade_miniextendr_package() cannot
  # un-track a file; only `git rm --cached` can, so the doctor advises and
  # never mutates the index. Skipped silently (NULL, no section printed)
  # when git is unavailable or there is no enclosing git work tree (CRAN's
  # offline farm, extracted tarballs) -- same spirit as the vendor-tarball
  # check's no-.git-ancestor gate below.
  tracked_generated <- tracked_generated_files(usethis::proj_get())
  if (!is.null(tracked_generated)) {
    cli::cli_h2("Tracked generated files")
    if (length(tracked_generated) == 0L) {
      cli::cli_alert_success("No generated files tracked in git")
      results$pass <- c(results$pass, "no generated files tracked in git")
    } else {
      cli::cli_alert_warning(
        "{length(tracked_generated)} generated file{?s} {?is/are} tracked in git:"
      )
      for (tracked_file in tracked_generated) {
        cli::cli_bullets(c(
          "x" = "{.path {tracked_file}} \u2014 fix: {.code git rm --cached {tracked_file}}"
        ))
      }
      cli::cli_bullets(c(
        "i" = paste0(
          "These files are regenerated by {.code bash ./configure} / ",
          "{.code R CMD INSTALL} and are install-mode- or machine-specific; ",
          "tracking them causes VCS churn and can leak one machine's local ",
          "configuration into the repository."
        ),
        "i" = paste0(
          "{.code git rm --cached} removes a file from the index but keeps ",
          "it on disk; the scaffold {.path .gitignore} (refresh with ",
          "{.code upgrade_miniextendr_package()}) then keeps it untracked."
        )
      ))
      results$warn <- c(
        results$warn,
        paste0("generated file tracked in git: ", tracked_generated)
      )
    }
  }

  # -- NAMESPACE check --
  cli::cli_h2("NAMESPACE")

  namespace_path <- tryCatch(usethis::proj_path("NAMESPACE"), error = function(e) NULL)
  if (!is.null(namespace_path) && file.exists(namespace_path)) {
    ns_content <- readLines(namespace_path, warn = FALSE)
    if (any(grepl("useDynLib", ns_content))) {
      cli::cli_alert_success("NAMESPACE contains useDynLib")
      results$pass <- c(results$pass, "useDynLib present")
    } else {
      cli::cli_alert_danger("NAMESPACE missing useDynLib directive")
      results$fail <- c(results$fail, "NAMESPACE missing useDynLib")
    }

    # -- Stale-export drift (#1304/#1305) --
    # miniextendr_build() self-heals a NAMESPACE that still lists an export
    # whose backing #[miniextendr] function was removed or renamed (#1288),
    # but pkgload::load_all() / testthat only *warn* on a superset NAMESPACE
    # ("Objects listed as exports, but not present in namespace") and
    # proceed -- a dev loop that never runs a full build carries the drift
    # green all the way to R CMD check / library(), which hard-fail far from
    # the cause. Compare explicit export() directives against the union of
    # top-level definitions in R/ (which includes the generated
    # R/<pkg>-wrappers.R) and importFrom() names (re-exports). Fully static:
    # doctor never loads or executes package code. Warn, not fail: dynamic
    # definitions (computed assign() names, makeActiveBinding()) are
    # invisible to a static scan.
    drift <- stale_namespace_exports(usethis::proj_get())
    if (identical(drift$status, "skip")) {
      if (identical(drift$reason, "no-wrappers-file")) {
        cli::cli_alert_info(
          "Stale-export check skipped: no generated {.path R/<pkg>-wrappers.R} \\
on disk yet (fresh clone or scaffold). Run {.code miniextendr_build()} to \\
generate the wrappers."
        )
      } else if (drift$reason %in% c(
        "import-not-installed", "import-export-patterns", "import-parse-error"
      )) {
        explanation <- switch(drift$reason,
          "import-not-installed" = "the imported package is not installed locally.",
          "import-export-patterns" = paste0(
            "the imported package uses exportPattern(), whose exports ",
            "cannot be enumerated without loading it."
          ),
          "import-parse-error" = "the imported package's namespace metadata could not be read."
        )
        cli::cli_alert_info(
          "Stale-export check skipped for {.code import({drift$detail})}: {explanation}"
        )
      } else if (identical(drift$reason, "parse-error")) {
        cli::cli_alert_info(
          "Stale-export check skipped: {.path {drift$detail}} could not be parsed."
        )
      }
    } else {
      if (isTRUE(drift$has_export_patterns)) {
        cli::cli_alert_info(
          "{.code exportPattern()} directives present: pattern-derived exports \\
are not validated (only explicit {.code export()} names are checked)."
        )
      }
      if (length(drift$stale) == 0L) {
        cli::cli_alert_success(
          "All {.code export()} directives have a backing definition"
        )
        results$pass <- c(results$pass, "no stale NAMESPACE exports")
      } else {
        cli::cli_alert_warning(
          "{length(drift$stale)} NAMESPACE export{?s} {?has/have} no backing \\
definition in {.path R/} or the generated wrappers (stale-export drift):"
        )
        for (stale_export in drift$stale) {
          cli::cli_bullets(c("x" = "{.code export({stale_export})}"))
        }
        cli::cli_bullets(c(
          "i" = paste0(
            "This typically means a {.code #[miniextendr]} function was ",
            "removed or renamed after the last {.code devtools::document()}: ",
            "{.code pkgload::load_all()} / {.code testthat} only warn on the ",
            "superset NAMESPACE and proceed, but {.code R CMD check} and ",
            "{.code library()} fail."
          ),
          "i" = paste0(
            "Fix: run {.code miniextendr_build()} (regenerates the wrappers, ",
            "reconciles NAMESPACE, then installs), or ",
            "{.code devtools::document()} followed by an install."
          )
        ))
        results$warn <- c(
          results$warn,
          paste0("stale NAMESPACE export: ", drift$stale)
        )
      }
    }
  }

  # -- S7 method registration --
  # S7 records methods for other packages' generics (base generics,
  # operators, external generics) at build time; only an .onLoad() calling
  # S7::methods_register() registers them in a new session, so without it
  # `x[[i]]`, `format(x)` or `x + 1` work right after install and fail in
  # every later session. Static like the export check; silent for packages
  # that do not use S7.
  s7 <- s7_registration_status(usethis::proj_get())
  if (!is.null(s7)) {
    cli::cli_h2("S7 method registration")
    if (!s7$imported) {
      cli::cli_alert_warning(
        "The generated wrappers call {.pkg S7}, but DESCRIPTION does not import it."
      )
      cli::cli_bullets(c("i" = "Fix: run {.code minirextendr::use_s7()}."))
      results$warn <- c(results$warn, "S7 used by the wrappers but not in Imports")
    } else if (!s7_requirement_met(s7$requirement)) {
      declared <- if (identical(s7$requirement, "*")) "S7" else paste0("S7 (", s7$requirement, ")")
      cli::cli_alert_warning(
        "DESCRIPTION declares {.code {declared}}, which admits S7 releases older than {MX_S7_MIN_VERSION}: the generated S7 wrappers need S7 {MX_S7_MIN_VERSION} or later."
      )
      cli::cli_bullets(c("i" = "Fix: run {.code minirextendr::use_s7()}."))
      results$warn <- c(results$warn, "S7 requirement admits releases older than 1.0.0")
    }
    hooks <- s7$hooks
    if (length(s7$failed) > 0L) {
      cli::cli_alert_info(
        "S7 registration check skipped: {.path {s7$failed}} could not be parsed."
      )
    } else if (length(hooks) == 0L) {
      cli::cli_alert_warning(
        "No {.code .onLoad()} calls {.code S7::methods_register()}: S7 methods for other packages' generics (base operators such as {.code [[}, {.code format()}, external generics) are lost in new sessions."
      )
      cli::cli_bullets(c("i" = "Fix: run {.code minirextendr::use_s7()}."))
      results$warn <- c(results$warn, "S7 methods not registered on load (no .onLoad)")
    } else if (length(hooks) > 1L) {
      files <- vapply(hooks, `[[`, character(1), "file")
      cli::cli_alert_warning(
        "{.code .onLoad()} is defined {length(hooks)} times ({.path {files}}); R keeps only the one collated last. Merge them into one that calls {.code S7::methods_register()}."
      )
      results$warn <- c(results$warn, "S7: .onLoad defined more than once")
    } else if (!hooks[[1L]]$registers) {
      cli::cli_alert_warning(
        "{.code .onLoad()} in {.path {hooks[[1L]]$file}} does not call {.code S7::methods_register()}: S7 methods for other packages' generics are lost in new sessions. Add {.code suppressMessages(S7::methods_register())} to its body."
      )
      results$warn <- c(results$warn, "S7 methods not registered on load (.onLoad lacks methods_register)")
    } else {
      cli::cli_alert_success(
        "{.code .onLoad()} in {.path {hooks[[1L]]$file}} registers S7 methods"
      )
      results$pass <- c(results$pass, "S7 methods registered on load")
    }
  }

  # -- Vendor tarball leak --
  # inst/vendor.tar.xz is gitignored and only belongs in the source tree
  # transiently (during `miniextendr_vendor()` + `R CMD build`). This is the
  # single check for it (#BUG6 -- previously duplicated as both a hard fail
  # and a separate warning, with contradictory guidance). Severity is gated
  # on whether we are in a developer source tree (a `.git` ancestor present):
  #   - dev source tree: this is the latch leak (CLAUDE.md "The latch leak
  #     (#441)") -- a previous build's trap-clean was bypassed, and if left
  #     behind it makes the post-build Makevars cleanup delete
  #     src/rust/.cargo/ from the source tree on the next
  #     `miniextendr_build()`. Fail loudly.
  #   - no `.git` ancestor: may be intentional CRAN-prep staging or a
  #     legitimate offline install. Configure never creates the tarball; warn
  #     because the helper cannot distinguish those from a leaked build artifact.
  cli::cli_h2("Vendor tarball")

  repo_root <- find_root_with_file(".git", usethis::proj_get())
  is_dev_source_tree <- !is.null(repo_root)
  # NULL when git is missing or this is not a git work tree: skip silently.
  tracked_tarballs <- tracked_vendor_tarballs(usethis::proj_get())

  if (!is.null(vendor_tarball_path) && fs::file_exists(vendor_tarball_path)) {
    if (is_dev_source_tree) {
      cli::cli_alert_danger("{.path inst/vendor.tar.xz} is present in the source tree.")
      cli::cli_bullets(c(
        "i" = paste0(
          "This flips {.code ./configure} into offline tarball mode and hides ",
          "workspace edits. If left behind after an interrupted build, the ",
          "post-build Makevars cleanup also deletes {.path src/rust/.cargo/}, ",
          "breaking the monorepo [patch] override on the next ",
          "{.code miniextendr_build()}."
        ),
        "i" = if ("inst/vendor.tar.xz" %in% tracked_tarballs) {
          paste0(
            "It is tracked in git (see below): untrack it first, then run ",
            "{.code miniextendr_clean_vendor_leak()}, which removes it and ",
            "restores a frozen {.path src/rust/Cargo.toml} from its snapshot."
          )
        } else {
          paste0(
            "Run {.code miniextendr_clean_vendor_leak()}: it removes the archive ",
            "and restores a frozen {.path src/rust/Cargo.toml} from its snapshot."
          )
        }
      ))
      results$fail <- c(results$fail, "stale inst/vendor.tar.xz in source tree")
    } else {
      cli::cli_alert_warning("{.path inst/vendor.tar.xz} is present.")
      cli::cli_bullets(c(
        "i" = paste0(
          "No {.code .git} ancestor found. If this is a dev tree, the tarball ",
          "may have leaked from an interrupted package-build workflow."
        ),
        "i" = paste0(
          "Tarball mode skips wrapper regeneration, so new ",
          "{.code #[miniextendr]} functions never become callable."
        ),
        "i" = paste0(
          "If you are staging for CRAN, this is expected. Otherwise run ",
          "{.code miniextendr_clean_vendor_leak()}."
        )
      ))
      results$warn <- c(results$warn, "inst/vendor.tar.xz present (may flip tarball mode)")
    }
  } else {
    cli::cli_alert_success("No {.path inst/vendor.tar.xz} leak detected")
    results$pass <- c(results$pass, "No vendor tarball leak")
  }

  # A tracked tarball is in every clone, where configure's leaked-tarball guard
  # then stops the build, and each committed refresh adds the whole tarball to
  # the repository history. The scaffold .gitignore can't untrack it.
  if (!is.null(tracked_tarballs)) {
    if (length(tracked_tarballs) == 0L) {
      cli::cli_alert_success("No vendor tarball tracked in git")
      results$pass <- c(results$pass, "no vendor tarball tracked in git")
    } else {
      cli::cli_alert_danger(
        "{length(tracked_tarballs)} vendor tarball{?s} {?is/are} tracked in git:"
      )
      for (tarball in tracked_tarballs) {
        cli::cli_bullets(c(
          "x" = "{.path {tarball}} \u2014 fix: {.code git rm --cached {tarball}}"
        ))
      }
      cli::cli_bullets(c(
        "i" = paste0(
          "It is a build artifact: {.code miniextendr_build_tarball()} vendors ",
          "it into the release tarball and removes it again. ",
          "{.code git rm --cached} keeps the file on disk and the scaffold ",
          "{.path .gitignore} keeps it out afterwards."
        ),
        "i" = paste0(
          "Earlier commits still hold every version you committed; only a ",
          "history rewrite removes those."
        )
      ))
      results$fail <- c(
        results$fail,
        paste0("vendor tarball tracked in git: ", tracked_tarballs)
      )
    }
  }

  # -- Cargo.lock shape --
  cli::cli_h2("Cargo.lock shape")

  lock_path <- tryCatch(usethis::proj_path("src", "rust", "Cargo.lock"), error = function(e) NULL)
  if (!is.null(lock_path) && fs::file_exists(lock_path)) {
    lock_lines <- readLines(lock_path, warn = FALSE)
    # Only `path+` source entries count as drift. `checksum = "..."` lines are
    # canonical post-#408 (cargo-revendor writes valid .cargo-checksum.json), so
    # they are allowed in tarball-shape and must not be flagged here.
    n_path <- sum(grepl('^source = "path\\+', lock_lines))

    if (n_path > 0L) {
      cli::cli_alert_warning(
        "{.path src/rust/Cargo.lock} has drifted into source-shape ({n_path} {.code path+} source entr{?y/ies})."
      )
      cli::cli_alert_info(
        "Run {.code miniextendr_repair_lock()} to restore tarball-shape."
      )
      results$warn <- c(results$warn, "Cargo.lock drifted into source-shape")
    } else {
      cli::cli_alert_success("{.path src/rust/Cargo.lock} is in tarball-shape")
      results$pass <- c(results$pass, "Cargo.lock in tarball-shape")
    }

    pkg_dir <- usethis::proj_get()
    pins <- report_lock_pins(pkg_dir, repo_root %||% pkg_dir, lock_lines)
    results$pass <- c(results$pass, pins$pass)
    results$fail <- c(results$fail, pins$fail)
  }

  # -- Git Hooks --
  cli::cli_h2("Git Hooks")

  hook_status <- has_miniextendr_git_hooks(usethis::proj_get())
  if (all(hook_status)) {
    cli::cli_alert_success("miniextendr git hooks installed (pre-commit, post-merge)")
    results$pass <- c(results$pass, "git hooks installed")
  } else {
    missing <- names(hook_status)[!hook_status]
    cli::cli_alert_warning("Missing miniextendr git hooks: {paste(missing, collapse = ', ')}")
    cli::cli_alert_info("Run {.code minirextendr::use_miniextendr_git_hooks()} to install")
    results$warn <- c(results$warn, "git hooks missing")
  }

  driver_problem <- check_merge_driver(usethis::proj_get())
  if (length(driver_problem)) {
    cli::cli_alert_warning("{driver_problem}. Run {.code minirextendr::use_miniextendr_merge_drivers()}.")
    results$warn <- c(results$warn, driver_problem)
  }

  # -- webR (opt-in) --
  if (isTRUE(webr)) {
    cli::cli_h2("webR namespace imports")
    webr_results <- webr_report_findings(
      webr_import_findings(usethis::proj_get())
    )
    results$pass <- c(results$pass, webr_results$pass)
    results$warn <- c(results$warn, webr_results$warn)
    results$fail <- c(results$fail, webr_results$fail)

    cli::cli_h2("webR .Call symbols")
    symbols <- webr_call_symbols(usethis::proj_get())
    if (is.null(symbols)) {
      cli::cli_alert_info(
        "Skipped the prefix check. No complete .Call table found in \
{.path src/rust/wasm_registry.rs}. Run a native install to generate it."
      )
    } else {
      package <- to_rust_name(get_package_name())
      prefix <- paste0(package, "_")
      generated <- paste0("C_", prefix)
      risky <- symbols[!startsWith(symbols, generated) & !startsWith(symbols, prefix)]
      if (length(risky)) {
        examples <- risky[seq_len(min(5L, length(risky)))]
        cli::cli_alert_warning(
          "{length(risky)} registered .Call symbol{?s} without a package prefix \
could collide in webR, including {.val {examples}}."
        )
        cli::cli_alert_info(
          "Use {.code {generated}} or {.code {prefix}} for {.code c_symbol}, \
{.code export_name} and registered extern functions. For generated names, \
check {.code [lib] name} or its default, {.code [package] name}, in {.file Cargo.toml}."
        )
        results$warn <- c(results$warn, paste("webR .Call symbol without package prefix", risky))
      } else {
        cli::cli_alert_success("All registered .Call symbols in the snapshot have a package prefix")
        results$pass <- c(results$pass, "webR .Call symbols have a package prefix")
      }
      cli::cli_alert_info(
        "The snapshot reflects the last native install. Reinstall after changing \
Rust code, features or the crate name."
      )
    }
  }

  # -- Summary --
  cli::cli_h2("Summary")
  cli::cli_alert_success("{length(results$pass)} passed")
  if (length(results$warn) > 0) {
    cli::cli_alert_warning("{length(results$warn)} warning(s)")
  }
  if (length(results$fail) > 0) {
    cli::cli_alert_danger("{length(results$fail)} failure(s)")
    for (f in results$fail) {
      cli::cli_bullets(c("x" = f))
    }
  }

  invisible(results)
}

#' Relative path dependencies declared in Cargo.toml
#'
#' Parses `src/rust/Cargo.toml` lines and returns a `list(crate, path)` for
#' each `[dependencies]` entry that has a relative `path = "..."` value.
#'
#' Rules:
#' - Only entries inside a `[dependencies]` section are checked.
#' - `[patch.crates-io]` and all other sections are ignored.
#' - A path is relative when [is_absolute_path()] says it is not absolute.
#' - Both bare `crate = { path = "..." }` inline tables and multi-line
#'   dependency blocks preceded by `[dependencies.crate]` are handled.
#'
#' @param lines Character vector: the raw lines of Cargo.toml.
#' @return A list of named lists with elements `crate` and `path`.
#' @keywords internal
parse_relative_path_deps <- function(lines) {
  results <- list()

  # Track which TOML section we are in.
  # section: "deps" for [dependencies] / [dependencies.*], anything else ignored.
  section <- "other"
  current_crate <- NULL  # set when we enter [dependencies.crate_name]

  for (line in lines) {
    stripped <- trimws(line)

    # Skip blank lines and comments.
    if (nchar(stripped) == 0L || startsWith(stripped, "#")) {
      # A blank line between a multi-line dep block and the next entry doesn't
      # reset current_crate; only a new section header does.
      next
    }

    # Section header?
    if (startsWith(stripped, "[")) {
      # Match e.g. [dependencies], [dependencies.foo], [dev-dependencies], etc.
      if (grepl("^\\[dependencies\\]", stripped)) {
        section <- "deps"
        current_crate <- NULL
      } else if (grepl("^\\[dependencies\\.", stripped)) {
        section <- "deps"
        # Extract crate name from [dependencies.crate_name]
        current_crate <- sub("^\\[dependencies\\.([^]]+)\\].*", "\\1", stripped)
      } else {
        # Any other section (including [patch.crates-io]) -- stop watching.
        section <- "other"
        current_crate <- NULL
      }
      next
    }

    if (section != "deps") next

    # Inline table: `crate_name = { ..., path = "...", ... }`
    # e.g. my-crate = { path = "../my-crate" }
    #      my-crate = { version = "1.0", path = "../my-crate", features = [] }
    inline_match <- regmatches(
      stripped,
      regexpr(
        '^([A-Za-z0-9_-]+)\\s*=\\s*\\{[^}]*path\\s*=\\s*"([^"]*)"',
        stripped,
        perl = TRUE
      )
    )
    if (length(inline_match) > 0L && nchar(inline_match) > 0L) {
      m <- regmatches(
        stripped,
        regexec(
          '^([A-Za-z0-9_-]+)\\s*=\\s*\\{[^}]*path\\s*=\\s*"([^"]*)"',
          stripped,
          perl = TRUE
        )
      )[[1L]]
      crate <- m[[2L]]
      path  <- m[[3L]]
      if (!is_absolute_path(path)) {
        results <- c(results, list(list(crate = crate, path = path)))
      }
      next
    }

    # Multi-line block: we entered via [dependencies.crate_name] and now see
    # a line like `path = "..."`.
    if (!is.null(current_crate)) {
      path_match <- regmatches(
        stripped,
        regexec('^path\\s*=\\s*"([^"]*)"', stripped, perl = TRUE)
      )[[1L]]
      if (length(path_match) >= 2L) {
        path <- path_match[[2L]]
        if (!is_absolute_path(path)) {
          results <- c(results, list(list(crate = current_crate, path = path)))
        }
      }
    }
  }

  results
}

#' Whether a path is absolute
#'
#' @param path Character vector of paths.
#' @return Logical vector: `TRUE` where the path starts with `/`, or with a
#'   Windows drive letter and colon followed by a slash or backslash.
#' @keywords internal
is_absolute_path <- function(path) {
  grepl("^(/|[A-Za-z]:[/\\\\])", path)
}

#' Git pathspecs of the generated files the scaffold ignores
#'
#' Git pathspecs for the configure-/install-generated files that the scaffold
#' `.gitignore` keeps out of version control (see
#' `inst/templates/rpkg/gitignore`). Only the mode-/machine-specific files
#' belong here, not build artifacts (`*.o`, `*.so`, target dirs) or
#' `inst/vendor.tar.xz`, which has its own dedicated doctor check. Keep the
#' primary real-world offender (`src/rust/.cargo/config.toml`, #1226/#1250)
#' first so it leads the report.
#' @keywords internal
MX_GENERATED_GITIGNORED_PATHSPECS <- c(
  "src/rust/.cargo/config.toml",
  "src/Makevars",
  "src/*-win.def",
  "src/*-wrappers.R",
  "R/*-wrappers.R",
  "src/rust/wasm_registry.rs"
)

#' Files matching git pathspecs that are tracked in git
#'
#' A `.gitignore` only affects untracked files: packages scaffolded before the
#' #1226 pattern fix (the old `.cargo/config.toml` pattern was mis-anchored
#' and never matched the nested path) may have `git add`ed generated files
#' before the corrected pattern arrived, and `upgrade_gitignore()` cannot
#' un-track them. Runs a single batched `git ls-files` over every pathspec
#' ([MX_GENERATED_GITIGNORED_PATHSPECS] for generated files, vendor tarball
#' paths for [tracked_vendor_tarballs()]) so all offenders are collected in one
#' pass rather than bailing at the first.
#'
#' `git ls-files` reads the index, so a file counts as tracked from the moment
#' it is `git add`ed, committed or not -- exactly the set that
#' `git rm --cached` acts on. Read-only: never mutates the index.
#'
#' @param proj_dir Package directory to inspect. Git runs *in* this directory
#'   (via `run_command(wd = )`, not the caller's working directory -- same
#'   rationale as `check_scaffolding_clean()`), so the relative pathspecs
#'   resolve against the package root and the reported paths come back
#'   relative to it, ready to paste into `git rm --cached`.
#' @param pathspecs Git pathspecs, relative to `proj_dir`.
#' @return Character vector of tracked paths relative to `proj_dir`;
#'   `character(0)` when the check ran and found none. `NULL` when the check
#'   cannot run at all: git missing from PATH, or `proj_dir` not inside a git
#'   work tree (CRAN's offline farm, an extracted source tarball, or a test
#'   fixture's bare `.git` stub directory).
#' @keywords internal
tracked_files <- function(proj_dir, pathspecs) {
  if (!nzchar(Sys.which("git"))) {
    return(NULL)
  }

  # Not in a git work tree: skip silently. `git rev-parse` exits non-zero
  # both outside any repo and for a fake/corrupt `.git` directory.
  probe <- run_command("git", c("rev-parse", "--show-toplevel"), wd = proj_dir)
  if (!is.null(attr(probe, "status"))) {
    return(NULL)
  }

  # `git ls-files -- <pathspecs>` lists each TRACKED file matching the
  # pathspecs (glob patterns included) and exits 0 whether or not anything
  # matched, so one invocation batches the whole sweep.
  tracked <- run_command(
    "git",
    c("ls-files", "--", pathspecs),
    wd = proj_dir
  )
  if (!is.null(attr(tracked, "status"))) {
    return(NULL)
  }
  tracked[nzchar(tracked)]
}

#' Generated files that are tracked in git
#'
#' [tracked_files()] over [MX_GENERATED_GITIGNORED_PATHSPECS].
#'
#' @inheritParams tracked_files
#' @return Same `NULL` / `character(0)` contract as [tracked_files()].
#' @keywords internal
tracked_generated_files <- function(proj_dir = usethis::proj_get()) {
  tracked_files(proj_dir, MX_GENERATED_GITIGNORED_PATHSPECS)
}

#' Vendor tarballs that are tracked in git
#'
#' `inst/vendor.tar.xz`, or any `vendor.tar.xz` below the package, such as the
#' `src/rust/vendor.tar.xz` of older scaffolds. A plain pathspec `*` also
#' matches `/`, so `*/vendor.tar.xz` covers every depth.
#'
#' @inheritParams tracked_files
#' @return Same `NULL` / `character(0)` contract as [tracked_files()].
#' @keywords internal
tracked_vendor_tarballs <- function(proj_dir = usethis::proj_get()) {
  tracked_files(proj_dir, c("vendor.tar.xz", "*/vendor.tar.xz"))
}

#' S7 use and load-hook state of a package
#'
#' A package uses S7 when DESCRIPTION lists it in `Imports` or `Depends`, or
#' when a generated `R/*-wrappers.R` calls `S7::`. Fully static, like
#' `stale_namespace_exports()`.
#'
#' @param pkg_dir Package directory to inspect.
#' @return `NULL` when the package does not use S7; otherwise
#'   `list(imported = <lgl>, requirement = , hooks = , failed = )`, where
#'   `requirement` is the version requirement of the `Imports` / `Depends`
#'   entry (`"*"` for none, `NA` when not imported), and `hooks` / `failed`
#'   come from `s7_load_hooks()`.
#' @keywords internal
s7_registration_status <- function(pkg_dir = usethis::proj_get()) {
  desc_path <- file.path(pkg_dir, "DESCRIPTION")
  requirement <- NA_character_
  if (file.exists(desc_path)) {
    deps <- mx_desc_get_deps(desc_path)
    entry <- deps$version[deps$package == "S7" & deps$type %in% c("Imports", "Depends")]
    if (length(entry) > 0L) requirement <- entry[[1L]]
  }
  imported <- !is.na(requirement)
  wrappers <- list.files(file.path(pkg_dir, "R"), pattern = "-wrappers\\.R$", full.names = TRUE)
  in_wrappers <- any(vapply(wrappers, function(f) {
    any(grepl("S7::", readLines(f, warn = FALSE), fixed = TRUE))
  }, logical(1)))
  if (!imported && !in_wrappers) {
    return(NULL)
  }
  c(list(imported = imported, requirement = requirement), s7_load_hooks(pkg_dir))
}

#' Stale NAMESPACE exports (#1304/#1305)
#'
#' Compares the package's explicit `export()` directives against the union of
#' (a) top-level objects defined in `R/` sources -- which includes the
#' generated `R/<pkg>-wrappers.R`, since it lives in `R/` -- and (b) names
#' brought in by `importFrom()` and whole-package `import()` directives.
#' Installed dependencies contribute explicit exports from `Meta/nsInfo.rds`,
#' falling back to their shipped NAMESPACE if the metadata is unavailable.
#' Everything is derived statically (`parse()` + `parseNamespaceFile()` and
#' installed metadata); no namespace is loaded or executed, so the
#' check is side-effect-free and safe to run on a broken tree.
#'
#' Directive semantics (deliberate):
#' - Only plain `export()` names are checked. Each must resolve to an object
#'   in the namespace at `loadNamespace()` time, so a name with no backing
#'   definition is a guaranteed `library()` / `R CMD check` failure.
#' - `exportPattern()` patterns are not expanded: they only *add* exports
#'   (whatever happens to match at load time), so they cannot rescue a
#'   missing explicit export, and expanding them statically would guess.
#'   Their presence is surfaced via `has_export_patterns` so the doctor can
#'   note that pattern-derived exports go unvalidated.
#' - `S3method()` registers methods rather than exporting objects, and
#'   `exportMethods()` / `exportClasses()` (S4) are backed by `setMethod()` /
#'   `setClass()` side effects, not top-level assignments -- a static
#'   assignment scan would false-positive them, so they are out of scope.
#' - Whole-package imports contribute their installed explicit export sets,
#'   minus any `except` names. Missing/unreadable imports and dependencies
#'   using `exportPattern()` still require a skip rather than guessing their
#'   runtime exports.
#'
#' The generated wrappers file is gitignored in the scaffold: a fresh clone
#' legitimately has NAMESPACE exports for every Rust wrapper but no
#' `R/<pkg>-wrappers.R` on disk until the first build regenerates it. Running
#' the comparison there would flag every Rust-backed export, so the check
#' skips until the wrappers file exists.
#'
#' @param pkg_dir Package directory to inspect.
#' @return `list(status = "ok", stale = <chr>, has_export_patterns = <flag>)`
#'   when the check ran (`stale` empty = clean). `list(status = "skip",
#'   reason = <chr>, detail = <chr or NULL>)` when it cannot run without
#'   guessing; `reason` is one of `"no-namespace"`, `"no-wrappers-file"`,
#'   `"import-not-installed"`, `"import-export-patterns"`, or
#'   `"import-parse-error"` (`detail` = the imported package), or
#'   `"parse-error"` (`detail` = the unparseable file, relative to
#'   `pkg_dir`).
#' @keywords internal
stale_namespace_exports <- function(pkg_dir = usethis::proj_get()) {
  skip <- function(reason, detail = NULL) {
    list(status = "skip", reason = reason, detail = detail)
  }

  if (!file.exists(file.path(pkg_dir, "NAMESPACE"))) {
    return(skip("no-namespace"))
  }
  if (!wrappers_file_exists(pkg_dir)) {
    return(skip("no-wrappers-file"))
  }

  ns <- tryCatch(
    parseNamespaceFile(basename(pkg_dir), dirname(pkg_dir)),
    error = function(e) NULL
  )
  if (is.null(ns)) {
    return(skip("parse-error", detail = "NAMESPACE"))
  }

  has_export_patterns <- length(ns$exportPatterns) > 0L

  imported <- character()
  for (entry in ns$imports) {
    # parseNamespaceFile() shapes (see also webr_import_findings()):
    # bare character = import(pkg); list with an `except` element =
    # import(pkg, except = ...); otherwise list(pkg, names) = importFrom().
    if (is.character(entry) || "except" %in% names(entry)) {
      info <- installed_namespace_exports(entry[[1L]])
      if (identical(info$status, "skip")) {
        return(info)
      }
      except <- if (is.list(entry)) entry$except else character()
      imported <- c(imported, setdiff(info$exports, except))
    } else {
      imported <- c(imported, as.character(entry[[2L]]))
    }
  }

  r_dir <- file.path(pkg_dir, "R")
  r_files <- if (dir.exists(r_dir)) {
    # .R/.r/.S/.s/.q are the code extensions R CMD INSTALL collates (WRE 1.1.5).
    list.files(r_dir, pattern = "\\.[RrSsq]$", full.names = TRUE)
  } else {
    character()
  }
  scan <- r_top_level_definitions(r_files)
  if (length(scan$failed) > 0L) {
    return(skip(
      "parse-error",
      detail = file.path("R", basename(scan$failed[[1L]]))
    ))
  }

  list(
    status = "ok",
    stale = setdiff(unique(as.character(ns$exports)), c(scan$names, imported)),
    has_export_patterns = has_export_patterns
  )
}

#' Explicit exports from an installed dependency without loading its namespace
#'
#' R's installed namespace metadata records explicit exports and patterns.
#' Prefer it over reparsing the shipped NAMESPACE, matching R's loader. A
#' missing or unreadable cache falls back to the NAMESPACE; unavailable or
#' pattern-derived export sets cannot safely contribute to static attribution.
#' @param package Name of the imported package.
#' @return An `ok` result with `exports`, or a `skip` result with reason/detail.
#' @keywords internal
installed_namespace_exports <- function(package) {
  skip <- function(reason) {
    list(status = "skip", reason = reason, detail = package)
  }
  pkg_dir <- find.package(package, quiet = TRUE)
  if (!length(pkg_dir)) {
    return(skip("import-not-installed"))
  }

  info <- NULL
  cache <- file.path(pkg_dir, "Meta", "nsInfo.rds")
  if (file.exists(cache)) {
    info <- tryCatch(readRDS(cache), error = function(e) NULL, warning = function(w) NULL)
  }
  if (!is.list(info) || !is.character(info$exports) || !is.character(info$exportPatterns)) {
    info <- tryCatch(
      parseNamespaceFile(basename(pkg_dir), dirname(pkg_dir)),
      error = function(e) NULL, warning = function(w) NULL
    )
  }
  if (is.null(info)) {
    return(skip("import-parse-error"))
  }
  if (length(info$exportPatterns)) {
    return(skip("import-export-patterns"))
  }
  list(status = "ok", exports = unique(info$exports))
}

#' Top-level object definitions in R source files
#'
#' Statically collects the names a set of R source files define at top level,
#' without evaluating any code: `<-` / `=` / `<<-` assignments to a symbol or
#' string literal (functions, operators, replacement functions, plain
#' objects), literal-name `assign()` / `delayedAssign()` calls, and
#' `setGeneric("name", ...)` (which creates an object of that name).
#' Top-level `if` branches and `{` blocks are descended into --
#' `loadNamespace()` evaluates whichever branch applies at load time, and
#' taking the optimistic union of all branches avoids false positives.
#' Dynamic definitions (computed names, `makeActiveBinding()`) are invisible
#' to this scan -- one reason the doctor reports stale exports as warnings,
#' not failures.
#'
#' @param r_files Character vector of file paths to parse.
#' @return `list(names = <chr>, failed = <chr>)`: the unique defined names,
#'   and any files that could not be parsed (syntax errors).
#' @keywords internal
r_top_level_definitions <- function(r_files) {
  defined <- character()
  failed <- character()

  add_name <- function(x) {
    if (is.name(x)) {
      defined[[length(defined) + 1L]] <<- as.character(x)
    } else if (is.character(x) && length(x) == 1L && !is.na(x)) {
      defined[[length(defined) + 1L]] <<- x
    }
  }

  walk <- function(e) {
    if (!is.call(e) || !is.name(e[[1L]])) {
      return(invisible(NULL))
    }
    op <- as.character(e[[1L]])
    if (op %in% c("<-", "=", "<<-") && length(e) == 3L) {
      # `x -> y` parses as `y <- x`, so right-assign is covered too.
      add_name(e[[2L]])
    } else if (op %in% c("assign", "delayedAssign", "setGeneric") &&
      length(e) >= 2L) {
      # Positional literal first argument only; a computed name is a dynamic
      # definition this scan deliberately cannot see.
      add_name(e[[2L]])
    } else if (op == "if") {
      if (length(e) >= 3L) walk(e[[3L]])
      if (length(e) >= 4L) walk(e[[4L]])
    } else if (op == "{") {
      for (i in seq_len(length(e) - 1L)) walk(e[[i + 1L]])
    }
    invisible(NULL)
  }

  for (f in r_files) {
    exprs <- tryCatch(
      parse(f, keep.source = FALSE, encoding = "UTF-8"),
      error = function(e) NULL
    )
    if (is.null(exprs)) {
      failed <- c(failed, f)
      next
    }
    for (e in exprs) walk(e)
  }

  list(names = unique(defined), failed = failed)
}
