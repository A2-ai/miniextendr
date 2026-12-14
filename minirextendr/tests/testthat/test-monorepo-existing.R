# Existing Cargo projects must scaffold without guessing a sibling directory or
# assuming that their public API matches our new-library hello() example.

write_existing_library <- function(path, name = "core") {
  dir.create(file.path(path, "src"), recursive = TRUE, showWarnings = FALSE)
  writeLines(c("[package]", paste0('name = "', name, '"'),
               'version = "0.1.0"', 'edition = "2024"'),
             file.path(path, "Cargo.toml"))
  writeLines("pub fn add(a: u64, b: u64) -> u64 { a + b }",
             file.path(path, "src", "lib.rs"))
}

test_that("the monorepo creator refuses existing Cargo roots before scaffolding", {
  local_mocked_bindings(check_rust = function() stop("unexpected toolchain check"),
                        .package = "minirextendr")
  for (virtual in c(FALSE, TRUE)) {
    root <- withr::local_tempdir()
    if (virtual) {
      write_existing_library(file.path(root, "core"))
      writeLines(c("[workspace]", 'members = ["core"]'), file.path(root, "Cargo.toml"))
    } else {
      write_existing_library(root)
    }
    manifest <- file.path(root, "Cargo.toml")
    before <- readBin(manifest, "raw", n = file.size(manifest))
    contents <- list.files(root, all.files = TRUE, recursive = TRUE)
    withr::with_dir(root, {
      for (path in c(".", "./", root)) {
        expect_error(create_miniextendr_monorepo(path), "Cargo.toml already exists", fixed = TRUE)
      }
    })
    expect_identical(readBin(manifest, "raw", n = file.size(manifest)), before)
    expect_identical(list.files(root, all.files = TRUE, recursive = TRUE), contents)
  }
})

test_that("new workspaces derive names from the resolved project directory", {
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  for (case in list(c("some-dice", ".", "some.dice", "some.dice"),
                    c("plainpkg", "./", "plainpkg", "rpkg"))) {
    root <- file.path(withr::local_tempdir(), case[[1L]])
    dir.create(root)
    withr::with_dir(root, suppressMessages(create_miniextendr_monorepo(case[[2L]], open = FALSE)))
    expect_identical(unname(read.dcf(file.path(root, case[[4L]], "DESCRIPTION"), "Package")[1L]),
                     case[[3L]])
    expect_true(file.exists(file.path(root, case[[1L]], "Cargo.toml")))
    expect_false(file.exists(file.path(root, "DESCRIPTION")))
  }
})

test_that("nested bindings point back to the new core crate", {
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  root <- file.path(withr::local_tempdir(), "some-dice")
  suppressMessages(create_miniextendr_monorepo(root, rpkg_name = "r/bindings", open = FALSE))
  manifest <- readLines(file.path(root, "r/bindings/src/rust/Cargo.toml"))
  expect_true(any(grepl('path = "../../../../some-dice"', manifest, fixed = TRUE)))
})

test_that("monorepo guidance maps package paths without changing the bundled skills", {
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  root <- file.path(withr::local_tempdir(), "some-dice")
  suppressMessages(create_miniextendr_monorepo(root, rpkg_name = "r/bindings", open = FALSE))
  guidance <- file.path(root, ".agents/skills/MONOREPO.md")
  pointer <- file.path(root, "r/bindings/AGENTS.md")
  expect_true(file.exists(guidance))
  expect_true(file.exists(pointer))
  read_note <- function(path) paste(readLines(path), collapse = "\n")
  notes <- read_note(guidance)
  expect_match(notes, "some-dice/Cargo.toml", fixed = TRUE)
  expect_match(notes, "r/bindings/src/rust/lib.rs", fixed = TRUE)
  expect_match(notes, "r/bindings/DESCRIPTION", fixed = TRUE)
  expect_match(notes, "r/bindings/configure", fixed = TRUE)
  expect_match(read_note(pointer), "../../AGENTS.md", fixed = TRUE)
  expect_match(read_note(pointer), "../../.agents/skills/MONOREPO.md", fixed = TRUE)
  for (file in c(guidance, pointer, file.path(root, "AGENTS.md"))) {
    expect_match(read_note(file), 'minirextendr::miniextendr_build(path = "r/bindings")',
                 fixed = TRUE)
  }

  suppressMessages(use_agent_skills(root))
  expect_identical(read_note(guidance), notes)
  guide <- "miniextendr-guide/SKILL.md"
  expect_identical(readLines(file.path(root, ".agents/skills", guide)),
                   readLines(file.path(minirextendr:::bundled_skills_dir(), guide)))
})

test_that("agent guidance uses the selected Cargo library and preserves local notes", {
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
  skip_if_not_installed("jsonlite")
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  for (virtual in c(FALSE, TRUE)) {
    root <- withr::local_tempdir()
    core <- if (virtual) file.path(root, "crates/logic") else root
    write_existing_library(core, "some-dice")
    if (virtual) {
      cat('\n[lib]\npath = "core.rs"\n', file = file.path(core, "Cargo.toml"), append = TRUE)
      writeLines("pub fn hello() {}", file.path(core, "core.rs"))
      writeLines(c("[workspace]", 'members = ["crates/*"]', 'resolver = "3"'),
                 file.path(root, "Cargo.toml"))
    }
    writeLines("Local instructions", file.path(root, "AGENTS.md"))
    suppressMessages(use_miniextendr(root, "monorepo", package = "somedice"))
    expect_identical(readLines(file.path(root, "AGENTS.md")), "Local instructions")
    path <- file.path(root, ".agents/skills/MONOREPO.md")
    notes <- paste(readLines(path), collapse = "\n")
    manifest <- if (virtual) "crates/logic/Cargo.toml" else "Cargo.toml"
    entry <- if (virtual) "crates/logic/core.rs" else "src/lib.rs"
    expect_match(notes, paste0("`", manifest, "`"), fixed = TRUE)
    expect_match(notes, paste0("`", entry, "`"), fixed = TRUE)
    expect_false(grepl("some-dice/Cargo.toml", notes, fixed = TRUE))
    expect_match(notes, 'minirextendr::miniextendr_build(path = "rpkg")', fixed = TRUE)
    pointer <- file.path(root, "rpkg/AGENTS.md")
    expect_true(any(grepl("../AGENTS.md", readLines(pointer), fixed = TRUE)))

    writeLines("Local package instructions", pointer)
    writeLines("Local layout", path)
    suppressMessages(use_miniextendr(root, "monorepo", package = "somedice"))
    expect_identical(readLines(pointer), "Local package instructions")
    expect_identical(readLines(path), "Local layout")
  }
})

test_that("invalid scaffold names fail before any file is written", {
  local_mocked_bindings(check_rust = function() stop("unexpected toolchain check"),
                        .package = "minirextendr")
  parent <- withr::local_tempdir()
  root <- file.path(parent, "newpkg")
  expect_error(create_miniextendr_monorepo(root, package = "2invalid"), "R package name")
  expect_error(create_miniextendr_monorepo(root, crate_name = "wrong.name"), "crate_name")
  expect_error(create_miniextendr_monorepo(root, rpkg_name = "."), "rpkg_name")
  expect_error(create_miniextendr_monorepo(root, rpkg_name = "child/.."), "rpkg_name")
  expect_error(create_miniextendr_monorepo(root, rpkg_name = "../outside"), "rpkg_name")
  expect_false(dir.exists(root))
})

test_that("an existing crate can choose its R package name independently", {
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  root <- withr::local_tempdir()
  write_existing_library(root, "some-dice")
  before <- readLines(file.path(root, "Cargo.toml"))
  suppressMessages(use_miniextendr(root, "monorepo", rpkg_name = "r/bindings",
                                   package = "somedice", agent_skills = FALSE))
  expect_identical(readLines(file.path(root, "Cargo.toml")), before)
  expect_identical(unname(read.dcf(file.path(root, "r/bindings", "DESCRIPTION"), "Package")[1L]),
                   "somedice")
  manifest <- readLines(file.path(root, "r/bindings", "src", "rust", "Cargo.toml"))
  expect_true(any(grepl('package = "some-dice"', manifest, fixed = TRUE)))
  expect_true(any(grepl('path = "../../../.."', manifest, fixed = TRUE)))
})

test_that("existing root and virtual workspaces produce distinct binding packages", {
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
  skip_if_not_installed("jsonlite")
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")

  for (virtual in c(FALSE, TRUE)) {
    root <- withr::local_tempdir()
    core <- if (virtual) file.path(root, "crates", "logic") else root
    write_existing_library(core)
    if (virtual) {
      writeLines(c("[workspace]", 'members = ["crates/*"]', 'resolver = "3"'),
                 file.path(root, "Cargo.toml"))
    }
    writeLines("caller-owned/", file.path(root, ".gitignore"))
    manifest_before <- readLines(file.path(core, "Cargo.toml"))
    messages <- capture_messages(use_miniextendr(
      path = root, template_type = "monorepo", agent_skills = FALSE
    ))
    messages <- gsub("[[:space:]]+", " ", paste(messages, collapse = " "))
    expect_match(messages, "from this workspace root", fixed = TRUE)
    expect_true(any(grepl('path = "rpkg"', messages, fixed = TRUE)))
    root_ignores <- readLines(file.path(root, ".gitignore"))
    expect_true(all(c("caller-owned/", "rpkg/rust-target/", "rpkg/src/rust/vendor/") %in% root_ignores))
    rust_dir <- file.path(root, "rpkg", "src", "rust")
    metadata <- jsonlite::fromJSON(paste(system2("cargo", c(
      "metadata", "--no-deps", "--format-version", "1", "--manifest-path",
      shQuote(file.path(rust_dir, "Cargo.toml"))
    ), stdout = TRUE), collapse = "\n"), simplifyVector = FALSE)
    binding <- metadata$packages[[1L]]
    expect_identical(binding$name, "core-r")
    expect_identical(binding$targets[[1L]]$name, "core")
    dep <- Filter(function(dep) identical(dep$name, "core"), binding$dependencies)[[1L]]
    expect_identical(dep$rename, "core_library")
    expect_identical(normalizePath(dep$path), normalizePath(core))
    expect_identical(readLines(file.path(core, "Cargo.toml")), manifest_before)
    expect_false(file.exists(file.path(root, "rpkg/AGENTS.md")))
    expect_false(file.exists(file.path(root, ".agents/skills/MONOREPO.md")))
    source <- paste(readLines(file.path(rust_dir, "lib.rs")), collapse = "\n")
    active_source <- readLines(file.path(rust_dir, "lib.rs"))
    active_source <- active_source[!grepl("^//", active_source)]
    expect_false(any(grepl("::hello()", active_source, fixed = TRUE)))
    expect_match(source, "core_library", fixed = TRUE)
    expect_false(grepl("{{", source, fixed = TRUE))
  }
})

test_that("a virtual workspace with multiple libraries requires an explicit member", {
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
  skip_if_not_installed("jsonlite")
  root <- withr::local_tempdir()
  write_existing_library(file.path(root, "first"), "first-lib")
  write_existing_library(file.path(root, "second"), "second-lib")
  writeLines(c("[workspace]", 'members = ["first", "second"]', 'resolver = "3"'),
             file.path(root, "Cargo.toml"))
  expect_error(suppressMessages(use_miniextendr(
    path = root, template_type = "monorepo", agent_skills = FALSE
  )), 'crate_name = "<package-name>"', fixed = TRUE)
  expect_false(dir.exists(file.path(root, "rpkg")))
  selected <- minirextendr:::get_monorepo_crate(
    file.path(root, "Cargo.toml"), crate_name = "second-lib"
  )
  expect_identical(selected$name, "second-lib")
  expect_identical(normalizePath(dirname(selected$manifest_path)),
                   normalizePath(file.path(root, "second")))
  expect_error(minirextendr:::get_monorepo_crate(
    file.path(root, "Cargo.toml"), crate_name = "missing"
  ), "No workspace library package")
})

test_that("a root library is preferred over other workspace members", {
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
  skip_if_not_installed("jsonlite")
  root <- withr::local_tempdir()
  write_existing_library(root, "root-lib")
  write_existing_library(file.path(root, "child"), "child-lib")
  cat('\n[workspace]\nmembers = ["child"]\n',
      file = file.path(root, "Cargo.toml"), append = TRUE)
  expect_identical(minirextendr:::get_monorepo_crate(
    file.path(root, "Cargo.toml")
  )$name, "root-lib")
})


test_that("existing monorepos build twice and restore their path dependencies (#1429)", {
  run_e2e <- tolower(Sys.getenv("MINIEXTENDR_RUN_E2E", "")) %in% c("1", "true", "yes")
  if (!run_e2e) skip_on_ci()
  for (command in c("cargo", "cargo-revendor", "autoconf", "R")) {
    skip_if_not(nzchar(Sys.which(command)), paste(command, "not available"))
  }
  skip_if_no_local_repo()
  repo <- find_miniextendr_repo()
  skip_if_not_installed("callr")
  skip_if_not_installed("pkgload")
  # R CMD check exports _R_SHLIB_BUILD_OBJECTS_SYMBOL_TABLES_=TRUE to every
  # process it starts, tests included, so under check each nested R CMD INSTALL
  # also runs `nm -Pg` over the Rust staticlib to write R's symbols.rds. The
  # macOS system nm can be older than rustc's LLVM and then fails on the bitcode
  # in the precompiled std objects ("Unknown attribute kind"), which R reports
  # as a warning. Build the way a plain install does under any test harness, so
  # the no-warning assertion below still covers every warning from the build.
  withr::local_envvar(c("_R_SHLIB_BUILD_OBJECTS_SYMBOL_TABLES_" = "false"))

  for (virtual in c(FALSE, TRUE)) {
    root <- withr::local_tempdir()
    core <- if (virtual) file.path(root, "crates", "logic") else root
    write_existing_library(core)
    if (virtual) {
      writeLines(c("[workspace]", 'members = ["crates/*"]', 'resolver = "3"'),
                 file.path(root, "Cargo.toml"))
    }
    # A source checkout uses the workspace dependency: miniextendr_build()
    # installs in place, where the path resolves as written, and stages nothing.
    expect_identical(system2("git", c("-C", shQuote(root), "init", "--quiet")), 0L)
    # Cargo applies Git ignores only once the package manifest is tracked.
    # Model an existing Rust project, rather than an entirely untracked tree.
    expect_identical(system2("git", c("-C", shQuote(root), "add", ".")), 0L)
    suppressMessages(use_miniextendr(root, template_type = "monorepo", agent_skills = FALSE))
    rpkg <- file.path(root, "rpkg")
    suppressMessages(use_local_miniextendr(repo, path = rpkg))
    lib <- withr::local_tempdir()
    rust_source <- file.path(rpkg, "src", "rust", "lib.rs")
    cat('\n/// Add through the existing library.\n/// @param a First number.\n/// @param b Second number.\n/// @return Their sum.\n#[miniextendr]\npub fn core_sum(a: i32, b: i32) -> i32 {\n    core_library::add(a, b)\n}\n',
        file = rust_source, append = TRUE)
    # Use i32 in this fixture's API so the regression concerns the dependency,
    # rather than adding checked integer conversion requirements to the test.
    writeLines("pub fn add(a: i32, b: i32) -> i32 { a + b }",
               file.path(core, "src", "lib.rs"))
    manifest <- file.path(rpkg, "src", "rust", "Cargo.toml")
    before <- readLines(manifest)
    for (iteration in seq_len(2L)) {
      build_log <- capture.output(callr::r(function(repo, rpkg, lib) {
        pkgload::load_all(file.path(repo, "minirextendr"), quiet = TRUE)
        .libPaths(c(lib, .libPaths()))
        minirextendr::miniextendr_build(path = rpkg)
      }, args = list(repo = repo, rpkg = rpkg, lib = lib), show = TRUE))
      expect_false(any(grepl("Warning", build_log, fixed = TRUE)),
                   info = paste(build_log, collapse = "\n"))
      bundled <- list.files(file.path(rpkg, "src", "rust", "vendor"),
                            recursive = TRUE, all.files = TRUE)
      expect_false(any(grepl("rust-target|dev-vendor-backup", bundled)))
      expect_identical(readLines(manifest), before,
                       info = paste("manifest restored after build", iteration))
      expect_false(file.exists(file.path(rpkg, "inst", "vendor.tar.xz")))
      value <- callr::r(function(lib) {
        .libPaths(c(lib, .libPaths()))
        getExportedValue("core", "core_sum")(2L, 3L)
      }, args = list(lib = lib))
      expect_identical(value, 5L)
    }
  }
})
