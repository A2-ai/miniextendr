# Real Git plumbing in local repositories. Neither dependency fixture needs a
# registry, a compiler or the project's own Git configuration.
regen_git <- function(root, ..., fail = FALSE) {
  args <- c("-C", root, ...)
  out <- suppressWarnings(system2("git", shQuote(args), stdout = TRUE, stderr = TRUE))
  if (is.null(attr(out, "status")) == fail) {
    stop(paste(c(args, out), collapse = "\n"))
  }
  paste(out, collapse = "\n")
}

regen_fixture <- function(mono = FALSE, env = parent.frame()) {
  skip_if_not(nzchar(Sys.which("git")) && nzchar(Sys.which("sh")), "Git and sh required")
  skip_if_not(nzchar(Sys.which("cargo")), "Cargo required")
  tmp <- withr::local_tempdir(.local_envir = env)
  withr::local_envvar(c(GIT_CONFIG_GLOBAL = file.path(tmp, "no-user-config"),
                        GIT_CONFIG_NOSYSTEM = "1", CARGO_NET_OFFLINE = "true",
                        CARGO_TARGET_DIR = file.path(tmp, "target")), .local_envir = env)
  root <- file.path(tmp, "my repo")
  dir.create(root)
  regen_git(root, "init", "-q", "-b", "main")
  regen_git(root, "config", "user.email", "test@example.invalid")
  regen_git(root, "config", "user.name", "Test")
  pkg <- if (mono) file.path(root, "R bindings") else root
  dir.create(file.path(pkg, "src/rust"), recursive = TRUE)
  dir.create(file.path(pkg, "R"))
  dir.create(file.path(pkg, "man"))
  writeLines(c("Package: mergepkg", "Version: 0.1.0"), file.path(pkg, "DESCRIPTION"))
  writeLines(c("NAMESPACE -merge", "man/*.Rd -merge", "configure -merge",
               "R/*-wrappers.R -merge"), file.path(pkg, ".gitattributes"))
  writeLines(c("[package]", 'name = "mergepkg"', 'version = "0.4.0"', 'edition = "2024"',
               "[workspace]", "[lib]", 'path = "lib.rs"'), file.path(pkg, "src/rust/Cargo.toml"))
  writeLines("", file.path(pkg, "src/rust/lib.rs"))
  if (mono) {
    writeLines(c("[workspace]", 'members = ["engine"]', 'resolver = "3"'),
               file.path(root, "Cargo.toml"))
    dir.create(file.path(root, "engine/src"), recursive = TRUE)
    writeLines(c("[package]", 'name = "engine"', 'version = "0.4.0"', 'edition = "2024"'),
               file.path(root, "engine/Cargo.toml"))
    writeLines("", file.path(root, "engine/src/lib.rs"))
  }
  writeLines("dependencies = []", file.path(root, "rproject.toml"))
  list(root = root, pkg = pkg, tmp = tmp)
}

regen_commit <- function(repo, n) {
  version <- sprintf('version = "0.%d.0"', n)
  for (file in c("NAMESPACE", "man/add.Rd", "R/mergepkg-wrappers.R", "configure")) {
    writeLines(paste("generated", n), file.path(repo$pkg, file))
  }
  writeLines(c("version = 4", "", "[[package]]", 'name = "mergepkg"', version),
             file.path(repo$pkg, "src/rust/Cargo.lock"))
  if (repo$root != repo$pkg) {
    writeLines(c("version = 4", "", "[[package]]", 'name = "engine"', version),
               file.path(repo$root, "Cargo.lock"))
  }
  writeLines(paste("lock", n), file.path(repo$root, "rv.lock"))
  writeLines(paste("source", n), file.path(repo$root, paste0("source", n)))
  regen_git(repo$root, "add", ".")
  regen_git(repo$root, "commit", "-qm", paste("revision", n))
}

test_that("setup is scoped, idempotent and explicit, with clone and version diagnostics", {
  repo <- regen_fixture(TRUE)
  regen_commit(repo, 1)
  attrs <- file.path(repo$root, ".git/info/attributes")
  writeLines("elsewhere/* -merge", attrs)
  regen_git(repo$root, "config", "rerere.enabled", "true")
  suppressMessages(use_miniextendr_git_hooks(repo$pkg, hooks = character()))
  expect_identical(readLines(attrs), "elsewhere/* -merge")
  expect_warning(suppressMessages(use_miniextendr_git_hooks(repo$pkg, hooks = character(),
                                                            merge_drivers = TRUE)), "rerere")
  expect_identical(regen_git(repo$root, "config", "--bool", "rerere.enabled"), "true")
  initial <- readLines(attrs)
  expect_warning(script <- use_miniextendr_merge_drivers(repo$root, "R bindings"), "rerere")
  expect_identical(readLines(attrs), initial)
  expect_identical(initial[1L], "elsewhere/* -merge")
  expect_match(regen_git(repo$root, "check-attr", "merge", "--", "elsewhere/NAMESPACE"),
               "merge: -?unset")
  expect_match(regen_git(repo$root, "check-attr", "merge", "--", "NAMESPACE"), "unspecified")
  for (file in c("NAMESPACE", "man/add.Rd", "R/mergepkg-wrappers.R", "src/rust/Cargo.lock")) {
    expect_match(regen_git(repo$pkg, "check-attr", "merge", "--", file), "merge: mx-regen")
  }
  expect_length(minirextendr:::check_merge_driver(repo$pkg), 0L)
  writeLines("old", script)
  expect_match(minirextendr:::check_merge_driver(repo$pkg), "differs")
  expect_true(file.rename(script, tempfile()))
  expect_match(minirextendr:::check_merge_driver(repo$pkg), "missing")
  regen_git(repo$root, "config", "--unset", "merge.mx-regen.driver")
  expect_match(minirextendr:::check_merge_driver(repo$pkg), "no configured driver")

  clone <- file.path(repo$tmp, "clone")
  regen_git(repo$tmp, "clone", "-q", "--local", repo$root, clone)
  expect_match(regen_git(clone, "check-attr", "merge", "--", "R bindings/NAMESPACE"), "unset")
  writeLines("src/rust/Cargo.lock merge=mx-regen", file.path(clone, "R bindings/.gitattributes"))
  expect_match(minirextendr:::check_merge_driver(file.path(clone, "R bindings")), "no configured driver")
})

test_that("setup seeds missing Cargo locks offline and preserves a preexisting lock", {
  repo <- regen_fixture(TRUE)
  suppressMessages(use_miniextendr_merge_drivers(repo$pkg))
  expect_true(file.exists(file.path(repo$root, "Cargo.lock")))
  bridge <- file.path(repo$pkg, "src/rust/Cargo.lock")
  expect_true(file.exists(bridge))
  writeLines("unsaved edit", bridge)
  suppressMessages(use_miniextendr_merge_drivers(repo$pkg))
  expect_identical(readLines(bridge), "unsaved edit")
  expect_identical(regen_git(repo$root, "diff", "--cached", "--name-only"), "")
})

test_that("multi-commit rebases queue only this worktree, then rebuild once per tool", {
  skip_if_not_installed("devtools")
  skip_if_not(nzchar(Sys.which("autoconf")))
  for (mono in c(FALSE, TRUE)) {
    repo <- regen_fixture(mono)
    regen_commit(repo, 1)
    regen_git(repo$root, "branch", "feature")
    regen_commit(repo, 2)
    if (mono) {
      linked <- file.path(repo$tmp, "linked tree")
      regen_git(repo$root, "worktree", "add", "-q", linked, "feature")
      target <- list(root = linked, pkg = file.path(linked, "R bindings"))
    } else {
      regen_git(repo$root, "checkout", "-q", "feature")
      target <- repo
    }
    # Both branches predate the opt-in. The common directory supplies the
    # script even though no commit contains it.
    regen_commit(target, 3)
    regen_commit(target, 4)
    suppressMessages(use_miniextendr_merge_drivers(repo$pkg))
    log <- regen_git(target$root, "rebase", "main")
    expect_match(log, "mx-regen: kept")
    expect_match(log, "regenerate_merged")
    expect_true(file.exists(file.path(target$root, "source4")))
    expect_identical(readLines(file.path(target$pkg, "NAMESPACE")), "generated 2")
    paths <- minirextendr:::merge_driver_paths(target$pkg)
    if (mono) expect_false(file.exists(file.path(repo$root, ".git/mx-regenerate")))
    queue <- readLines(paths$queue)
    expect_setequal(queue, c(paste0(paths$prefix, c("NAMESPACE", "man/add.Rd", "configure",
                                                   "R/mergepkg-wrappers.R")), paths$cargo, "rv.lock"))
    expect_identical(queue, unique(queue))
    incoming <- list.files(file.path(dirname(paths$queue), "mx-regen-saved"), full.names = TRUE)
    expect_setequal(vapply(incoming, readLines, "", USE.NAMES = FALSE), c("lock 3", "lock 4"))

    bin <- file.path(repo$tmp, "bin")
    dir.create(bin)
    rv <- file.path(bin, "rv")
    writeLines(c("#!/bin/sh", 'test "$1" = sync || exit 2', 'echo synced > rv.lock'), rv)
    Sys.chmod(rv, "0755")
    withr::local_path(bin)
    stamp <- file.path(target$pkg, "rust-target/.miniextendr-wrappers")
    dir.create(dirname(stamp))
    writeLines("stale", stamp)
    builds <- 0L
    local_mocked_bindings(miniextendr_build = function(path, install) {
      expect_false(install)
      expect_false(file.exists(file.path(path, "rust-target/.miniextendr-wrappers")))
      builds <<- builds + 1L
      writeLines("regenerated", file.path(path, "NAMESPACE"))
      writeLines("dev lock", file.path(path, "src/rust/Cargo.lock"))
      invisible(TRUE)
    }, .package = "minirextendr")
    messages <- capture_messages(regenerate_merged(target$pkg))
    expect_true(any(grepl("mx-regen-saved", messages, fixed = TRUE)))
    expect_identical(builds, 1L)
    expect_identical(readLines(file.path(target$pkg, "NAMESPACE")), "regenerated")
    for (lock in paths$cargo) {
      expect_true('version = "0.4.0"' %in% readLines(file.path(target$root, lock)))
    }
    expect_identical(readLines(file.path(target$root, "rv.lock")), "synced")
    expect_length(readLines(paths$queue), 0L)
    expect_length(suppressMessages(regenerate_merged(target$pkg)), 0L)
  }
})

test_that("a clone without config and a missing installed script both stop the rebase", {
  for (scenario in c("unconfigured", "missing")) {
    repo <- regen_fixture()
    regen_commit(repo, 1)
    regen_git(repo$root, "branch", "feature")
    regen_commit(repo, 2)
    regen_git(repo$root, "checkout", "-q", "feature")
    regen_commit(repo, 3)
    script <- suppressMessages(use_miniextendr_merge_drivers(repo$pkg))
    if (scenario == "unconfigured") {
      regen_git(repo$root, "config", "--unset", "merge.mx-regen.driver")
    } else {
      expect_true(file.rename(script, tempfile()))
    }
    regen_git(repo$root, "rebase", "main", fail = TRUE)
    expect_match(regen_git(repo$root, "ls-files", "-u"), "NAMESPACE")
    if (scenario == "missing") {
      expect_identical(readLines(file.path(repo$pkg, "NAMESPACE")), "generated 2")
    }
    expect_false(file.exists(file.path(repo$root, ".git/mx-regenerate")))
    regen_git(repo$root, "rebase", "--abort")
  }
})

test_that("only framework pins and source-free package versions resolve automatically", {
  repo <- regen_fixture()
  regen_commit(repo, 1)
  script <- suppressMessages(use_miniextendr_merge_drivers(repo$pkg))
  lock <- "src/rust/Cargo.lock"
  queue <- file.path(repo$root, ".git/mx-regenerate")
  merge <- function(kind, clean) {
    for (n in 1:3) {
      pin <- strrep(as.character(n), 40)
      block <- switch(kind,
        framework = sprintf('source = "git+https://github.com/A2-ai/miniextendr?branch=main#%s"', pin),
        external = sprintf('source = "git+https://example.org/dependency#%s"', pin),
        registry = 'source = "registry+https://github.com/rust-lang/crates.io-index"',
        git_version = 'source = "git+https://example.org/dependency#main"',
        real = c("dependencies = [", sprintf(' "other%d",', n), "]")
      )
      version <- if (kind %in% c("registry", "git_version")) sprintf('version = "1.0.%d"', n) else 'version = "1.0.0"'
      writeLines(c("version = 4", "", "[[package]]", 'name = "miniextendr-api"', version, block),
                 file.path(repo$root, as.character(n)))
    }
    result <- minirextendr:::run_command("sh", c(shQuote(script), 1:3, 7, lock), wd = repo$root)
    lines <- readLines(file.path(repo$root, "2"))
    if (clean) {
      expect_null(attr(result, "status"))
      expect_true(any(endsWith(lines, paste0(strrep("2", 40), '"'))))
      expect_identical(readLines(queue), lock)
      writeLines(character(), queue)
    } else {
      expect_false(is.null(attr(result, "status")))
      expect_true(any(startsWith(lines, "<<<<<<<")))
      expect_length(readLines(queue), 0L)
    }
  }
  merge("framework", TRUE)
  merge("external", FALSE)
  merge("registry", FALSE)
  merge("git_version", FALSE)
  merge("real", FALSE)
})

test_that("an incomplete regeneration retains every path for retry", {
  repo <- regen_fixture()
  regen_commit(repo, 1)
  suppressMessages(use_miniextendr_merge_drivers(repo$pkg))
  queue <- file.path(repo$root, ".git/mx-regenerate")
  writeLines(c("configure", "other/user-file"), queue)
  expect_error(regenerate_merged(repo$pkg), "other/user-file")
  expect_length(readLines(queue), 2L)
  bin <- file.path(repo$tmp, "bin")
  dir.create(bin)
  rv <- file.path(bin, "rv")
  writeLines(c("#!/bin/sh", "exit 1"), rv)
  Sys.chmod(rv, "0755")
  withr::local_path(bin)
  writeLines(c("configure", "rv.lock"), queue)
  expect_error(regenerate_merged(repo$pkg), "rv sync")
  expect_identical(readLines(queue), c("configure", "rv.lock"))

  # Even a successful command is insufficient if rv has left no lock.
  writeLines(c("#!/bin/sh", ": > rv.lock"), rv)
  expect_error(regenerate_merged(repo$pkg), "rv sync")
  expect_identical(readLines(queue), c("configure", "rv.lock"))

  writeLines("src/rust/Cargo.lock", queue)
  writeLines("invalid manifest", file.path(repo$pkg, "src/rust/Cargo.toml"))
  expect_error(regenerate_merged(repo$pkg), "cargo update")
  expect_identical(readLines(queue), "src/rust/Cargo.lock")

  skip_if_not(nzchar(Sys.which("autoconf")))
  writeLines("configure", queue)
  writeLines(c("AC_INIT([mergepkg], [0.1.0])", "AC_OUTPUT"), file.path(repo$pkg, "configure.ac"))
  suppressMessages(regenerate_merged(repo$pkg))
  expect_length(readLines(queue), 0L)
  expect_true(any(grepl("Generated by GNU Autoconf", readLines(file.path(repo$pkg, "configure")))))

  skip_if_not_installed("devtools")
  local_mocked_bindings(miniextendr_build = function(path, install) {
    writeLines("dev lock", file.path(path, "src/rust/Cargo.lock"))
    stop("wrapper failure")
  }, .package = "minirextendr")
  lock <- file.path(repo$pkg, "src/rust/Cargo.lock")
  original <- readLines(lock)
  writeLines(c("configure", "NAMESPACE"), queue)
  expect_error(suppressMessages(regenerate_merged(repo$pkg)), "wrapper failure")
  expect_identical(readLines(queue), c("configure", "NAMESPACE"))
  expect_identical(readLines(lock), original)
})

test_that("a missing output and newly queued paths both prevent clearing the list", {
  skip_if_not(nzchar(Sys.which("autoconf")))
  repo <- regen_fixture()
  regen_commit(repo, 1)
  queue <- file.path(repo$root, ".git/mx-regenerate")
  writeLines("configure", queue)
  configure <- file.path(repo$pkg, "configure")
  expect_true(file.rename(configure, tempfile()))
  local_mocked_bindings(miniextendr_autoconf = function(path) invisible(TRUE),
                        .package = "minirextendr")
  expect_error(suppressMessages(regenerate_merged(repo$pkg)), "configure.*missing")
  expect_identical(readLines(queue), "configure")

  local_mocked_bindings(miniextendr_autoconf = function(path) {
    writeLines("configured", configure)
    cat("NAMESPACE\n", file = queue, append = TRUE)
    invisible(TRUE)
  }, .package = "minirextendr")
  expect_error(suppressMessages(regenerate_merged(repo$pkg)), "list changed")
  expect_identical(readLines(queue), c("configure", "NAMESPACE"))
})
