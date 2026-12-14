# Feature configuration functions
#
# These functions configure miniextendr features that require R package dependencies.
# They handle both the Cargo feature (if applicable) and the R package import.

# region: Helper functions

#' Add a feature to Cargo.toml
#'
#' Adds a feature line to the `[features]` section of src/rust/Cargo.toml.
#'
#' @param feature_name Name of the feature (e.g., "vctrs")
#' @param feature_spec Feature specification (e.g., "miniextendr-api/vctrs")
#' @return Invisibly returns TRUE if modified, FALSE if already present
#' @keywords internal
add_cargo_feature <- function(feature_name, feature_spec)
{
  cargo_in <- usethis::proj_path("src", "rust", "Cargo.toml")

  if (!fs::file_exists(cargo_in)) {
    cli::cli_abort(c(
      "Cargo.toml not found at {.path {cargo_in}}",
      "i" = "Run {.code minirextendr::miniextendr_configure()} first"
    ))
  }

  lines <- readLines(cargo_in, warn = FALSE)
  feature_line <- sprintf("%s = [%s]", feature_name, paste(encodeString(feature_spec, quote = '"'), collapse = ", "))

  # Limit lookup to the feature table: a dependency may have the same key.
  header <- grep("^\\s*\\[\\s*features\\s*\\]\\s*(#.*)?$", lines)
  if (length(header)) {
    sections <- grep("^\\s*\\[", lines)
    end <- min(c(sections[sections > header], length(lines) + 1L)) - 1L
    entries <- lines[seq_along(lines) > header & seq_along(lines) <= end]
    keys <- trimws(sub("=.*$", "", entries))
    if (feature_name %in% keys) {
      cli::cli_alert_info("Feature {.val {feature_name}} already in Cargo.toml")
      return(invisible(FALSE))
    }
    lines <- append(lines, feature_line, after = end)
  } else {
    lines <- c(lines, "", "[features]", feature_line)
  }
  writeLines(lines, cargo_in)

  cli::cli_alert_success("Added feature {.val {feature_name}} to Cargo.toml")
  invisible(TRUE)
}

#' Add an R package to Imports in DESCRIPTION
#'
#' @param pkg Package name to add to Imports
#' @param min_version Optional minimum version (e.g., ">= 0.6.0")
#' @return Invisibly returns TRUE if modified, FALSE if already present
#' @keywords internal
add_import <- function(pkg, min_version = NULL) {
  desc_path <- usethis::proj_path("DESCRIPTION")

  if (!fs::file_exists(desc_path)) {
    cli::cli_abort("DESCRIPTION file not found")
  }

  # Check if already in Imports
  deps <- mx_desc_get_deps(desc_path)
  imports <- deps[deps$type == "Imports", ]

  if (pkg %in% imports$package) {
    cli::cli_alert_info("{.pkg {pkg}} already in Imports")
    return(invisible(FALSE))
  }

  # Add to Imports; a package belongs in only one dependency field.
  mx_desc_set_dep(desc_path, pkg, type = "Imports", version = min_version)
  if (mx_desc_drop_dep(desc_path, pkg, type = "Suggests")) {
    cli::cli_alert_success("Moved {.pkg {pkg}} from Suggests to Imports in DESCRIPTION")
  } else {
    cli::cli_alert_success("Added {.pkg {pkg}} to Imports in DESCRIPTION")
  }
  invisible(TRUE)
}

# endregion

# region: Feature configuration functions

#' Enable vctrs support
#'
#' Configures your package to use vctrs for custom vector types.
#' This enables:
#' - The `vctrs` Cargo feature in miniextendr-api
#' - `vctrs::new_vctr()`, `vctrs::new_rcrd()`, `vctrs::new_list_of()` constructors
#' - S3 method generation for vctrs generics (`vec_proxy`, `vec_restore`, etc.)
#' - Automatic `@importFrom vctrs` in generated R wrappers
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @return Invisibly returns TRUE
#' @export
#'
#' @examples
#' \dontrun{
#' use_vctrs()
#' }
use_vctrs <- function(path = ".") {
  with_project(path)
  # Add Cargo feature
  add_cargo_feature("vctrs", "miniextendr-api/vctrs")

  # Add R package dependency
  add_import("vctrs", ">= 0.6.0")

  # The generated vctrs S3 generics classify any existing binding of a method
  # name before creating/reusing a generic (#1248, shares emit_s3_generic_guard
  # with use_s3()): they call `utils::isS3stdGeneric()` and `methods::isGeneric()`.
  # Declare both so `R CMD check` does not NOTE an undeclared `::` import for
  # packages with base-name-colliding vctrs methods.
  add_import("methods")
  add_import("utils")

  cli::cli_alert_info("See {.url https://vctrs.r-lib.org/} for vctrs documentation")

  invisible(TRUE)
}

#' Enable S3 class system support
#'
#' Adds the dependencies needed for `#[miniextendr(s3)]` impl blocks.
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @return Invisibly returns TRUE
#' @export
#'
#' @examples
#' \dontrun{
#' use_s3()
#' }
use_s3 <- function(path = ".") {
  with_project(path)
  # The generated S3 generics classify any existing binding of a method name
  # before creating/reusing a generic (#1248): they call
  # `utils::isS3stdGeneric()` and `methods::isGeneric()` to detect a base
  # non-generic (e.g. `var`, `get`, `diag`) and shadow it with a
  # package-local generic. Declare both so `R CMD check` does not NOTE an
  # undeclared `::` import for packages with base-name-colliding S3 methods.
  add_import("methods")
  add_import("utils")

  cli::cli_alert_info("Use {.code #[miniextendr(s3)]} on impl blocks for S3 classes")

  invisible(TRUE)
}

#' Enable R6 class system support
#'
#' Adds R6 as a dependency for using the R6 class system with `#[miniextendr(r6)]`.
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @return Invisibly returns TRUE
#' @export
#'
#' @examples
#' \dontrun{
#' use_r6()
#' }
use_r6 <- function(path = ".") {
  with_project(path)
  add_import("R6")

  cli::cli_alert_info("Use {.code #[miniextendr(r6)]} on impl blocks for R6 classes")
  cli::cli_alert_info("See {.url https://r6.r-lib.org/} for R6 documentation")

  invisible(TRUE)
}

#' Enable S7 class system support
#'
#' Adds S7 as a dependency for using the S7 class system with
#' `#[miniextendr(s7)]`, and makes the package register its S7 methods when it
#' loads.
#'
#' The generated S7 wrappers need S7 1.0.0 or later, so `use_s7()` adds
#' `S7 (>= 1.0.0)` to `Imports` (moving S7 from `Suggests`), and raises an
#' `Imports` entry whose requirement admits an older S7.
#'
#' S7 records methods for generics that belong to other packages (base
#' generics such as `format()`, base operators such as `[[` and `+`, and
#' generics from other packages) when the package is built, and registers them
#' in a new R session only when the package's `.onLoad()` calls
#' `S7::methods_register()`. Without that call such methods work in the session
#' that installed the package and nowhere else. So `use_s7()` also:
#'
#' - writes an `.onLoad()` that calls `S7::methods_register()` to `R/zzz.R`
#'   (creating the file or appending to it) when the package defines no
#'   `.onLoad()`, and adds `zzz.R` to a `Collate` field if there is one;
#' - leaves an existing `.onLoad()` alone, and if it does not call
#'   `S7::methods_register()`, prints the line to add and the file it goes in.
#'
#' Running it again changes nothing. A package that never calls `use_s7()`
#' does not depend on S7. [miniextendr_doctor()] reports an S7 package whose
#' `.onLoad()` does not register its methods, or whose `Imports` admits an S7
#' older than 1.0.0.
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @return Invisibly returns TRUE
#' @export
#'
#' @examples
#' \dontrun{
#' use_s7()
#' }
use_s7 <- function(path = ".") {
  with_project(path)
  use_s7_requirement()
  # The generated S7 wrappers classify any existing binding of a method name
  # before creating a generic (#1114): they call `utils::isS3stdGeneric()` and
  # `methods::isGeneric()`. Declare both so `R CMD check` does not NOTE an
  # undeclared `::` import for packages with base-name-colliding S7 methods.
  add_import("methods")
  add_import("utils")
  use_s7_load_hook()

  cli::cli_alert_info("Use {.code #[miniextendr(s7)]} on impl blocks for S7 classes")
  cli::cli_alert_info("See {.url https://rconsortium.github.io/S7/} for S7 documentation")

  invisible(TRUE)
}

#' Oldest S7 release the generated S7 wrappers work with
#'
#' A generated subclass constructor builds its parent part with the parent's
#' constructor: S7 1.0.0 checks that `new_object()` gets an instance of the
#' parent class, and runs an abstract parent's constructor there. A generated
#' `Ops` or `%*%` method has no `...`, as S7 1.0.0's operator generics have
#' none. [use_s7()] requires this version and [miniextendr_doctor()] checks it.
#' @keywords internal
MX_S7_MIN_VERSION <- "1.0.0"

#' Require the S7 release the generated wrappers need
#'
#' Adds `S7 (>= MX_S7_MIN_VERSION)` to `Imports` (moving S7 from `Suggests`),
#' or raises an `Imports` entry whose requirement admits an older S7.
#'
#' @return Invisibly, `TRUE` if DESCRIPTION changed.
#' @keywords internal
use_s7_requirement <- function() {
  desc_path <- usethis::proj_path("DESCRIPTION")
  required <- paste(">=", MX_S7_MIN_VERSION)
  deps <- mx_desc_get_deps(desc_path)
  current <- deps$version[deps$type == "Imports" & deps$package == "S7"]
  if (length(current) == 0L) {
    return(add_import("S7", required))
  }
  if (s7_requirement_met(current[[1L]])) {
    cli::cli_alert_info("{.pkg S7} already in Imports")
    return(invisible(FALSE))
  }
  mx_desc_set_dep(desc_path, "S7", type = "Imports", version = required)
  cli::cli_alert_success(
    "Raised {.pkg S7} in Imports to {.code S7 ({required})}, which the generated S7 wrappers need"
  )
  invisible(TRUE)
}

#' Whether a DESCRIPTION requirement rules out S7 releases the wrappers can't use
#'
#' @param requirement A version requirement as [mx_desc_get_deps()] reads it,
#'   such as `">= 1.0.0"`, or `"*"` for none.
#' @return `TRUE` when every version the requirement admits is at least
#'   [MX_S7_MIN_VERSION].
#' @keywords internal
s7_requirement_met <- function(requirement) {
  m <- regmatches(requirement, regexec("^(>=|>|==)\\s*([0-9]+([.-][0-9]+)*)$", trimws(requirement)))[[1L]]
  length(m) > 0L && package_version(m[[3L]]) >= MX_S7_MIN_VERSION
}

#' Load hook that `use_s7()` writes when a package has no `.onLoad()`
#'
#' Mirrors rpkg's `.onLoad()` (`rpkg/R/rpkg-package.R`).
#' @keywords internal
MX_S7_LOAD_HOOK <- c(
  "# Register S7 methods when the package loads. S7 records methods for",
  "# generics from other packages (base generics such as format(), operators",
  "# such as `[[` and `+`) when the package is built; S7::methods_register()",
  "# registers them again in every new session.",
  "# suppressMessages(): under devtools::load_all() methods for another",
  "# package's S7 generic are registered twice, and S7 reports the second",
  "# registration as \"Overwriting method\".",
  ".onLoad <- function(libname, pkgname) {",
  "  suppressMessages(S7::methods_register())",
  "}"
)

#' Make the active package register its S7 methods on load
#'
#' See `use_s7()` for the rules. Never edits an existing `.onLoad()`.
#'
#' @return Invisibly, `TRUE` if a hook was written.
#' @keywords internal
use_s7_load_hook <- function() {
  scan <- s7_load_hooks(usethis::proj_get())
  line <- "suppressMessages(S7::methods_register())"

  if (length(scan$failed) > 0L) {
    cli::cli_alert_warning(
      "Could not parse {.path {scan$failed}}, so the {.code .onLoad()} check was skipped."
    )
    cli::cli_bullets(c(" " = "Make sure {.code .onLoad()} calls {.code {line}}."))
    return(invisible(FALSE))
  }

  hooks <- scan$hooks
  if (length(hooks) > 1L) {
    files <- vapply(hooks, `[[`, character(1), "file")
    cli::cli_alert_warning(
      "{.code .onLoad()} is defined {length(hooks)} times ({.path {files}}); R keeps only the one collated last."
    )
    cli::cli_bullets(c(" " = "Merge them into one that calls {.code {line}}."))
    return(invisible(FALSE))
  }
  if (length(hooks) == 1L) {
    hook <- hooks[[1L]]
    if (hook$registers) {
      cli::cli_alert_info("{.code .onLoad()} in {.path {hook$file}} already registers S7 methods")
    } else {
      cli::cli_alert_warning(
        "{.code .onLoad()} in {.path {hook$file}} does not call {.code S7::methods_register()}."
      )
      cli::cli_bullets(c(
        " " = "Add {.code {line}} to its body, or S7 methods for other packages' generics are lost in new sessions."
      ))
    }
    return(invisible(FALSE))
  }

  zzz <- usethis::proj_path("R", "zzz.R")
  existing <- if (fs::file_exists(zzz)) readLines(zzz, warn = FALSE) else character()
  ensure_dir(dirname(zzz))
  writeLines(if (length(existing)) c(existing, "", MX_S7_LOAD_HOOK) else MX_S7_LOAD_HOOK, zzz)

  desc_path <- usethis::proj_path("DESCRIPTION")
  collate <- mx_desc_get_field("Collate", file = desc_path)
  if (!is.na(collate) && !grepl("(^|[[:space:]'\"])zzz\\.R(['\"]|[[:space:]]|$)", collate)) {
    # read.dcf() drops the continuation-line indent; restore it.
    entries <- c(strsplit(trimws(collate), "[[:space:]]+")[[1]], "'zzz.R'")
    mx_desc_set(desc_path, Collate = paste(entries, collapse = "\n    "))
    cli::cli_alert_success("Added {.path zzz.R} to {.field Collate} in DESCRIPTION")
  }

  cli::cli_alert_success(
    "Added an {.code .onLoad()} that calls {.code S7::methods_register()} to {.path R/zzz.R}"
  )
  invisible(TRUE)
}

#' `.onLoad()` definitions in a package's R sources
#'
#' Parses the collated R files under `R/` (the generated `*-wrappers.R` is
#' skipped) without evaluating them, and returns every top-level
#' `.onLoad <- function(...)` or `.onLoad = function(...)` assignment, with
#' whether its body calls `S7::methods_register()` (or `S7::S7_on_load()`, its
#' name after S7 0.2.2). A call reached through a helper function is not
#' seen.
#'
#' @param pkg_dir Package directory.
#' @return `list(hooks = list(list(file, registers)), failed = <chr>)`: one
#'   entry per definition (`file` relative to `pkg_dir`), and the files that
#'   could not be parsed.
#' @keywords internal
s7_load_hooks <- function(pkg_dir) {
  r_dir <- file.path(pkg_dir, "R")
  r_files <- if (dir.exists(r_dir)) {
    # .R/.r/.S/.s/.q are the code extensions R CMD INSTALL collates (WRE 1.1.5).
    list.files(r_dir, pattern = "\\.[RrSsq]$", full.names = TRUE)
  } else {
    character()
  }
  r_files <- r_files[!grepl("-wrappers\\.R$", basename(r_files))]

  hooks <- list()
  failed <- character()
  for (f in r_files) {
    rel <- file.path("R", basename(f))
    exprs <- tryCatch(
      parse(f, keep.source = FALSE, encoding = "UTF-8"),
      error = function(e) NULL
    )
    if (is.null(exprs)) {
      failed <- c(failed, rel)
      next
    }
    for (e in exprs) {
      is_onload <- is.call(e) && length(e) == 3L &&
        (identical(e[[1L]], as.name("<-")) || identical(e[[1L]], as.name("="))) &&
        (identical(e[[2L]], as.name(".onLoad")) || identical(e[[2L]], ".onLoad"))
      if (is_onload) {
        registers <- any(c("methods_register", "S7_on_load") %in% all.names(e[[3L]]))
        hooks[[length(hooks) + 1L]] <- list(file = rel, registers = registers)
      }
    }
  }
  list(hooks = hooks, failed = failed)
}

#' Enable S4 class system support
#'
#' Adds methods as a dependency for using the S4 class system with `#[miniextendr(s4)]`.
#' Note: The methods package is usually already available as a base R package.
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @return Invisibly returns TRUE
#' @export
#'
#' @examples
#' \dontrun{
#' use_s4()
#' }
use_s4 <- function(path = ".") {
  with_project(path)
  add_import("methods")

  cli::cli_alert_info("Use {.code #[miniextendr(s4)]} on impl blocks for S4 classes")

  invisible(TRUE)
}

#' Enable rayon parallel processing support
#'
#' Adds `rayon = ["miniextendr-api/rayon"]` to the package's Cargo features
#' and copies the example package's R-callable thread controls to
#' `src/rust/thread_control.rs`. The module is enabled only with the `rayon`
#' feature. Include it in `CARGO_FEATURES` or your crate's default features
#' and run [miniextendr_build()] to generate and export the R wrappers.
#'
#' `miniextendr_num_threads()` reports the size of the Rayon pool, creating it
#' on first use. To request a specific size, call `miniextendr_set_threads(n)`
#' before the first parallel operation or query. The pool cannot be resized.
#' The bundled `rayon_bridge` helpers already respect the CRAN core limit by
#' default. Before using raw Rayon iterators, call
#' `miniextendr_api::optionals::parallel::ensure_pool()`.
#'
#' Run this again to add the controls to a package with an existing
#' `miniextendr-api/rayon` feature pass-through. Existing modules and
#' hand-written controls are left in place. The helper uses `cargo metadata
#' --no-deps` and `jsonlite` to check the crate's features and library target.
#'
#' @param path Path to the R package or a workspace with one R package.
#' @return Invisibly returns TRUE
#' @export
#'
#' @examples
#' \dontrun{
#' use_rayon()
#' }
use_rayon <- function(path = ".") {
  with_project(path)
  manifest <- normalizePath(cargo_toml_path(), winslash = "/")
  workspace <- read_workspace_metadata(manifest)
  pkg <- Filter(function(pkg) identical(normalizePath(pkg$manifest_path, winslash = "/"), manifest),
                workspace$packages)[[1L]]
  feature <- pkg$features[["rayon"]]
  if (is.null(feature)) {
    add_cargo_feature("rayon", "miniextendr-api/rayon")
  } else if (!"miniextendr-api/rayon" %in% feature) {
    cli::cli_abort(c(
      "The existing {.val rayon} feature does not list {.val miniextendr-api/rayon}.",
      "i" = "Add it to the feature in {.path src/rust/Cargo.toml} and run {.fn use_rayon} again."
    ))
  }
  if (use_rayon_controls(pkg$targets)) {
    cli::cli_alert_info("Include {.val rayon} in {.envvar CARGO_FEATURES} and run {.fn miniextendr_build} to export the controls.")
  }
  cli::cli_alert_info("Use {.code miniextendr_api::rayon_bridge::rayon::prelude::*} for parallel iterators.")
  invisible(TRUE)
}

#' Add the optional Rayon controls to a package's Rust crate
#'
#' @param targets The package's targets from `cargo metadata --no-deps`.
#' @return Invisibly, whether the module was added.
#' @keywords internal
use_rayon_controls <- function(targets) {
  rust <- usethis::proj_path("src", "rust")
  lib <- file.path(rust, "lib.rs")
  dest <- file.path(rust, "thread_control.rs")
  if (!file.exists(lib) || !any(vapply(targets, function(t) {
    "staticlib" %in% t$crate_types && fs::path_norm(t$src_path) == fs::path_norm(lib)
  }, logical(1)))) {
    cli::cli_alert_info("The crate uses a custom layout. Add the thread controls to its library manually.")
    return(invisible(FALSE))
  }
  if (file.exists(dest) || fs::link_exists(dest) || dir.exists(file.path(rust, "thread_control"))) {
    cli::cli_alert_info("Keeping the existing thread_control module. Check {.path src/rust/lib.rs} for {.code mod thread_control;}.")
    return(invisible(FALSE))
  }

  # Packages may already have copied the wrappers or declared an inline
  # module. Avoid duplicate exports and respect custom #[path] attributes.
  files <- list.files(rust, pattern = "\\.rs$", recursive = TRUE)
  files <- files[!grepl("^(target|vendor)/", files)]
  for (file in file.path(rust, files)) {
    lines <- sub("//.*", "", readLines(file, warn = FALSE))
    if (grepl("\\b(mod\\s+(r#)?thread_control|fn\\s+(r#)?miniextendr_(num|set)_threads)\\b",
              paste(lines, collapse = "\n"), perl = TRUE)) {
      cli::cli_alert_info("Keeping existing thread controls or module in {.path {file}}.")
      return(invisible(FALSE))
    }
  }
  r_files <- list.files(usethis::proj_path("R"), pattern = "\\.[RrSsq]$", full.names = TRUE)
  for (file in r_files[!grepl("-wrappers\\.R$", r_files)]) {
    if (any(grepl("^\\s*miniextendr_(num|set)_threads\\s*(<-|=)", readLines(file, warn = FALSE)))) {
      cli::cli_alert_info("Keeping existing thread controls in {.path {file}}.")
      return(invisible(FALSE))
    }
  }

  template <- system.file("templates", "thread_control.rs", package = "minirextendr",
                          mustWork = TRUE)
  # Open for append first so a read-only crate root leaves no orphan module.
  out <- file(lib, open = "a")
  on.exit(close(out), add = TRUE)
  fs::file_copy(template, dest)
  cat('\n#[cfg(feature = "rayon")]\nmod thread_control;\n', file = out)
  cli::cli_alert_success("Added {.path src/rust/thread_control.rs} and declared it in {.path src/rust/lib.rs}.")
  invisible(TRUE)
}

#' Enable serde serialization support
#'
#' Configures your package to use serde for serialization.
#' Useful for JSON, TOML, or other format support.
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @return Invisibly returns TRUE
#' @export
#'
#' @examples
#' \dontrun{
#' use_serde()
#' }
use_serde <- function(path = ".") {
  with_project(path)
  add_cargo_feature("serde", "miniextendr-api/serde")

  cli::cli_alert_info("Derive with {.code #[derive(Serialize, Deserialize)]}")

  invisible(TRUE)
}

# endregion

# region: Feature Detection Generator

#' Generate feature detection code
#'
#' Generates Rust code that exposes enabled Cargo features to R, and R helper
#' functions to query them. This allows tests to skip when features are missing.
#'
#' @details
#' This function scans your `src/rust/Cargo.toml` for features and generates:
#'
#' 1. **Rust code** (`<package>_enabled_features()`) - Returns a vector of enabled feature names
#' 2. **R helpers** (`has_feature()`, `skip_if_missing_feature()`) - For runtime feature checks
#'
#' The generated Rust function uses `cfg!(feature = "...")` at compile time to build

#' a list of enabled features. This is useful for:
#'
#' - Skipping tests when optional features are not compiled in
#' - Conditional code paths based on available features
#' - Documentation of what's included in a build
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @param package_name Package name (default: derived from DESCRIPTION)
#' @param features Character vector of feature names to include. Default NULL
#'   scans Cargo.toml automatically.
#' @param rust_file Path for generated Rust code (default: "src/rust/feature_detection.rs")
#' @param r_file Path for generated R helpers (default: "R/feature_helpers.R")
#' @param overwrite Logical, whether to overwrite existing files
#'
#' @return Invisibly returns list of generated file paths
#' @export
#'
#' @examples
#' \dontrun{
#' # Auto-detect features from Cargo.toml
#' use_feature_detection()
#'
#' # Manually specify features
#' use_feature_detection(features = c("rayon", "serde", "uuid"))
#' }
use_feature_detection <- function(path = ".",
                                   package_name = NULL,
                                   features = NULL,
                                   rust_file = "src/rust/feature_detection.rs",
                                   r_file = "R/feature_helpers.R",
                                   overwrite = FALSE) {
  with_project(path)

  # Get package name from DESCRIPTION if not provided
  if (is.null(package_name)) {
    desc_path <- usethis::proj_path("DESCRIPTION")
    if (fs::file_exists(desc_path)) {
      package_name <- mx_desc_get_field("Package", file = desc_path)
    } else {
      cli::cli_abort("Could not determine package name. Provide it explicitly or run from package root.")
    }
  }

  # Detect features from Cargo.toml if not provided
  if (is.null(features)) {
    features <- detect_cargo_features()
    if (length(features) == 0) {
      cli::cli_alert_warning("No features found in Cargo.toml")
      cli::cli_alert_info("Add features to [features] section or specify manually")
    }
  }

  cli::cli_alert_info("Generating feature detection for {length(features)} features")

  # Generate Rust code
  rust_path <- usethis::proj_path(rust_file)
  if (fs::file_exists(rust_path) && !overwrite) {
    cli::cli_alert_warning("{.path {rust_file}} already exists. Use {.code overwrite = TRUE} to replace.")
  } else {
    rust_code <- generate_feature_detection_rust(package_name, features)
    ensure_dir(dirname(rust_path))
    writeLines(rust_code, rust_path)
    cli::cli_alert_success("Created {.path {rust_file}}")
  }

  # Generate R helpers
  r_path <- usethis::proj_path(r_file)
  if (fs::file_exists(r_path) && !overwrite) {
    cli::cli_alert_warning("{.path {r_file}} already exists. Use {.code overwrite = TRUE} to replace.")
  } else {
    r_code <- generate_feature_detection_r(package_name)
    ensure_dir(dirname(r_path))
    writeLines(r_code, r_path)
    cli::cli_alert_success("Created {.path {r_file}}")
  }

  cli::cli_alert_info("Remember to:")
  cli::cli_bullets(c(
    " " = "Add {.code mod feature_detection;} to lib.rs",
    " " = "Run {.code devtools::document()} to update NAMESPACE"
  ))

  invisible(list(rust = rust_path, r = r_path))
}

#' Update feature detection to match Cargo.toml
#'
#' Re-scans Cargo.toml and regenerates feature detection code.
#' Equivalent to calling `use_feature_detection(overwrite = TRUE)`.
#'
#' @param path Path to the R package root, or `"."` to use the current directory.
#' @param overwrite Logical, whether to overwrite existing files (default TRUE)
#' @return Invisibly returns list of generated file paths
#' @keywords internal
#' @export
#'
#' @examples
#' \dontrun{
#' # After adding new features via use_rayon(), use_serde(), etc.
#' update_feature_detection()
#' }
update_feature_detection <- function(path = ".", overwrite = TRUE) {
  use_feature_detection(path = path, overwrite = overwrite)
}

#' Detect features from Cargo.toml
#'
#' Parses the `[features]` section of src/rust/Cargo.toml to extract feature names.
#'
#' @return Character vector of feature names, `default` excluded; empty when
#'   there is no `[features]` section, or (with a warning) no Cargo.toml.
#' @keywords internal
detect_cargo_features <- function() {
  cargo_in <- usethis::proj_path("src", "rust", "Cargo.toml")

  if (!fs::file_exists(cargo_in)) {
    cli::cli_warn("Cargo.toml not found at {.path {cargo_in}}")
    return(character())
  }

  lines <- readLines(cargo_in, warn = FALSE)

  # Find [features] section
  features_idx <- grep("^\\[features\\]", lines)
  if (length(features_idx) == 0) {
    return(character())
  }

  # Find next section
  next_section <- grep("^\\[", lines)
  next_section <- next_section[next_section > features_idx[1]]
  if (length(next_section) > 0) {
    end_idx <- next_section[1] - 1
  } else {
    end_idx <- length(lines)
  }

  # Extract feature names (lines like: feature_name = [...])
  feature_lines <- lines[(features_idx[1] + 1):end_idx]
  feature_lines <- feature_lines[grepl("^[a-zA-Z0-9_-]+\\s*=", feature_lines)]

  # Extract just the feature names
  features <- sub("\\s*=.*", "", feature_lines)
  features <- trimws(features)

  # Filter out "default" feature
  features <- features[features != "default"]

  features
}

#' Generate Rust feature detection code
#'
#' Emits a module with one `#[miniextendr]` function,
#' `<package_rs>_enabled_features()`, that returns the names of the listed
#' features compiled in (checked with `cfg!(feature = ...)`).
#'
#' @param package_name Package name
#' @param features Vector of feature names
#' @return Character string of Rust code
#' @keywords internal
generate_feature_detection_rust <- function(package_name, features) {
  package_rs <- gsub("[.-]", "_", package_name)
  fn_name <- paste0(package_rs, "_enabled_features")

  # Build cfg! checks for each feature
  checks <- vapply(features, function(f) {
    sprintf('    if cfg!(feature = "%s") {\n        features.push("%s");\n    }', f, f)
  }, character(1))

  code <- sprintf(
'//! Feature detection - generated by minirextendr::use_feature_detection()
//!
//! This module provides runtime access to compile-time feature flags.
//! Regenerate with: minirextendr::update_feature_detection()

use miniextendr_api::miniextendr;

/// Returns a vector of enabled Cargo features
///
/// This function is auto-generated from Cargo.toml features.
/// Use `%s_has_feature()` in R to check for specific features.
#[miniextendr]
pub fn %s() -> Vec<&\'static str> {
    let mut features = Vec::new();

%s

    features
}
',
    package_rs,
    fn_name,
    paste(checks, collapse = "\n")
  )

  code
}

#' Generate R feature helper code
#'
#' Emits the exported `<package_rs>_has_feature()` and
#' `skip_if_missing_feature()` helpers, both built on the Rust
#' `<package_rs>_enabled_features()` from
#' [generate_feature_detection_rust()].
#'
#' @param package_name Package name
#' @return Character string of R code
#' @keywords internal
generate_feature_detection_r <- function(package_name) {
  package_rs <- gsub("[.-]", "_", package_name)
  fn_name <- paste0(package_rs, "_enabled_features")

  code <- sprintf(
'# Feature detection helpers - generated by minirextendr::use_feature_detection()
#
# These functions provide access to compile-time feature flags at runtime.
# Regenerate with: minirextendr::update_feature_detection()

#\' Check if a feature is enabled
#\'
#\' Check if a specific optional feature was compiled into the package.
#\'
#\' @param name Character string naming the feature to check.
#\' @return Logical `TRUE` if the feature is enabled, `FALSE` otherwise.
#\' @examples
#\' %s_has_feature("rayon")
#\' %s_has_feature("serde")
#\' @export
%s_has_feature <- function(name) {
  name %%in%% %s()
}

#\' Skip test if feature is missing
#\'
#\' For use in testthat tests to skip tests when an optional feature is not enabled.
#\'
#\' @param name Character string naming the required feature.
#\' @return Invisibly returns `NULL`. Called for its side effect of skipping tests.
#\' @examples
#\' \\dontrun{
#\' test_that("rayon feature works", {
#\'   skip_if_missing_feature("%s")
#\'   # ... test code ...
#\' })
#\' }
#\' @export
skip_if_missing_feature <- function(name) {
  if (!%s_has_feature(name)) {
    testthat::skip(paste("feature not enabled:", name))
  }
}
',
    package_rs, package_rs,
    package_rs, fn_name,
    package_name,
    package_rs
  )

  code
}

# endregion

# region: Render workflow scaffolding helpers

#' Add miniextendr knitr setup to a vignette
#'
#' Prepends a setup chunk that calls [miniextendr_knitr_setup()] to
#' the specified Rmd/qmd file, ensuring the Rust package is built
#' before code chunks run.
#'
#' @param path Path to the Rmd or qmd file.
#' @return Invisibly returns `TRUE` if the file was modified.
#' @export
#'
#' @examples
#' \dontrun{
#' use_miniextendr_knitr("vignettes/my-vignette.Rmd")
#' }
use_miniextendr_knitr <- function(path) {
  if (missing(path) || !is.character(path) || length(path) != 1) {
    cli::cli_abort("Provide a single path to an Rmd or qmd file")
  }
  if (!file.exists(path)) {
    cli::cli_abort("File not found: {.path {path}}")
  }

  lines <- readLines(path, warn = FALSE)

  # Check if setup chunk already exists
  if (any(grepl("miniextendr_knitr_setup", lines, fixed = TRUE))) {
    cli::cli_alert_info("miniextendr_knitr_setup() already present in {.path {path}}")
    return(invisible(FALSE))
  }

  setup_chunk <- c(
    "```{r setup, include=FALSE}",
    "minirextendr::miniextendr_knitr_setup()",
    "```",
    ""
  )

  # Insert after YAML front matter
  yaml_delims <- grep("^---\\s*$", lines)
  if (length(yaml_delims) >= 2) {
    insert_after <- yaml_delims[2]
  } else {
    insert_after <- 0
  }

  lines <- append(lines, setup_chunk, after = insert_after)
  writeLines(lines, path)
  cli::cli_alert_success("Added miniextendr_knitr_setup() chunk to {.path {path}}")
  invisible(TRUE)
}

#' Set miniextendr rmarkdown output format
#'
#' Replaces the output format in an Rmd file's YAML header with
#' a miniextendr-aware wrapper format (e.g., `miniextendr_html_document`).
#'
#' @param path Path to the Rmd file.
#' @param format Output format name. One of `"html_document"` (default),
#'   `"pdf_document"`, or `"word_document"`.
#' @return Invisibly returns `TRUE` if the file was modified.
#' @export
#'
#' @examples
#' \dontrun{
#' use_miniextendr_rmarkdown("vignettes/my-vignette.Rmd")
#' }
use_miniextendr_rmarkdown <- function(path,
                                       format = c("html_document",
                                                   "pdf_document",
                                                   "word_document")) {
  if (missing(path) || !is.character(path) || length(path) != 1) {
    cli::cli_abort("Provide a single path to an Rmd file")
  }
  if (!file.exists(path)) {
    cli::cli_abort("File not found: {.path {path}}")
  }
  format <- match.arg(format)

  mx_format <- paste0("minirextendr::miniextendr_", format)
  lines <- readLines(path, warn = FALSE)

  # Check if already using miniextendr format
  if (any(grepl(mx_format, lines, fixed = TRUE))) {
    cli::cli_alert_info("{.val {mx_format}} already in {.path {path}}")
    return(invisible(FALSE))
  }

  # Find and replace output format in YAML header
  yaml_delims <- grep("^---\\s*$", lines)
  if (length(yaml_delims) < 2) {
    cli::cli_abort("No YAML front matter found in {.path {path}}")
  }

  yaml_start <- yaml_delims[1]
  yaml_end <- yaml_delims[2]

  # Look for output: line in YAML
  output_idx <- grep("^output:", lines[yaml_start:yaml_end]) + yaml_start - 1
  if (length(output_idx) == 0) {
    # No output field — add one before end of YAML
    lines <- append(lines, paste0("output: ", mx_format), after = yaml_end - 1)
  } else {
    # Replace existing output line
    lines[output_idx[1]] <- paste0("output: ", mx_format)
  }

  writeLines(lines, path)
  cli::cli_alert_success("Set output format to {.val {mx_format}} in {.path {path}}")
  invisible(TRUE)
}

#' Add miniextendr pre-render hook to Quarto project
#'
#' Adds a `project.pre-render` entry to `_quarto.yml` that calls
#' [miniextendr_quarto_pre_render()] before rendering.
#'
#' @param path Path to the directory containing `_quarto.yml`,
#'   or the `_quarto.yml` file itself.
#' @return Invisibly returns `TRUE` if the file was modified.
#' @export
#'
#' @examples
#' \dontrun{
#' use_miniextendr_quarto("vignettes/")
#' }
use_miniextendr_quarto <- function(path = ".") {
  if (dir.exists(path)) {
    qmd_path <- file.path(path, "_quarto.yml")
  } else {
    qmd_path <- path
  }

  pre_render_cmd <- "Rscript -e 'minirextendr::miniextendr_quarto_pre_render()'"

  if (!file.exists(qmd_path)) {
    # Create minimal _quarto.yml
    writeLines(c(
      "project:",
      paste0("  pre-render: ", pre_render_cmd)
    ), qmd_path)
    cli::cli_alert_success("Created {.path {qmd_path}} with pre-render hook")
    return(invisible(TRUE))
  }

  lines <- readLines(qmd_path, warn = FALSE)

  # Check if already present
  if (any(grepl("miniextendr_quarto_pre_render", lines, fixed = TRUE))) {
    cli::cli_alert_info("miniextendr pre-render hook already in {.path {qmd_path}}")
    return(invisible(FALSE))
  }

  # Look for project: section
  project_idx <- grep("^project:", lines)
  if (length(project_idx) == 0) {
    # Append project section
    lines <- c(lines, "", "project:",
               paste0("  pre-render: ", pre_render_cmd))
  } else {
    # Insert pre-render after project: line
    lines <- append(lines, paste0("  pre-render: ", pre_render_cmd),
                    after = project_idx[1])
  }

  writeLines(lines, qmd_path)
  cli::cli_alert_success("Added miniextendr pre-render hook to {.path {qmd_path}}")
  invisible(TRUE)
}

# endregion
