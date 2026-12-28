# use_agent_skills(): bundled agent skills installed into scaffolded packages

expected_skill_slugs <- c(
  "miniextendr-guide", "miniextendr-debugging", "miniextendr-conversions",
  "miniextendr-classes", "miniextendr-dataframe", "miniextendr-parallel",
  "miniextendr-release", "miniextendr-serde-remote", "miniextendr-roxygen"
)

test_that("the bundled skill set ships complete, with frontmatter", {
  src <- system.file("claude", "skills", package = "minirextendr")
  skip_if(!nzchar(src), "inst/claude/skills not installed (devtools shim?)")

  slugs <- basename(list.dirs(src, recursive = FALSE))
  expect_setequal(slugs, expected_skill_slugs)

  skip_if_not_installed("yaml")

  for (slug in slugs) {
    skill_md <- file.path(src, slug, "SKILL.md")
    expect_true(file.exists(skill_md), info = slug)
    lines <- readLines(skill_md, warn = FALSE)
    # frontmatter with name + description ("Use when..." trigger), read as
    # YAML, as Claude Code reads it
    expect_identical(lines[[1]], "---", info = slug)
    close <- which(lines == "---")[[2]]
    meta <- yaml::yaml.load(paste(lines[2:(close - 1)], collapse = "\n"))
    expect_identical(meta$name, slug, info = slug)
    expect_match(meta$description, "^Use when", info = slug)
    # YAML reads the whole description line. In an unquoted value " #"
    # starts a comment, so write attributes as code: `#[miniextendr]`.
    raw <- sub("^description: ", "", grep("^description: ", lines, value = TRUE))
    if (startsWith(raw, "'")) {
      raw <- gsub("''", "'", substr(raw, 2, nchar(raw) - 1), fixed = TRUE)
    }
    expect_identical(meta$description, raw, info = slug)
    # self-contained budget from the plan: <= 250 lines per skill
    expect_lte(length(lines), 250)
  }
})

test_that("use_agent_skills() installs skills, .Rbuildignore, and AGENTS.md", {
  root <- tempfile("agent-skills-")
  on.exit(unlink(root, recursive = TRUE), add = TRUE)
  dir.create(root)
  tmp <- file.path(root, "testpkg")
  suppressMessages(usethis::create_package(tmp, open = FALSE))

  suppressMessages(use_agent_skills(path = tmp))

  installed <- basename(list.dirs(file.path(tmp, ".agents", "skills"),
                                  recursive = FALSE))
  expect_setequal(installed, expected_skill_slugs)

  rbuildignore <- readLines(file.path(tmp, ".Rbuildignore"), warn = FALSE)
  expect_true("^\\.agents$" %in% rbuildignore)
  expect_true("^AGENTS\\.md$" %in% rbuildignore)

  agents <- file.path(tmp, "AGENTS.md")
  expect_true(file.exists(agents))
  expect_true(any(grepl(".agents/skills/miniextendr-guide", readLines(agents), fixed = TRUE)))
})

test_that("use_agent_skills() re-run replaces the miniextendr skills, keeps user files", {
  root <- tempfile("agent-skills-rerun-")
  on.exit(unlink(root, recursive = TRUE), add = TRUE)
  dir.create(root)
  tmp <- file.path(root, "testpkg")
  suppressMessages(usethis::create_package(tmp, open = FALSE))
  suppressMessages(use_agent_skills(path = tmp))

  guide <- file.path(tmp, ".agents", "skills", "miniextendr-guide", "SKILL.md")
  writeLines("stale local edit", guide)
  custom <- file.path(tmp, ".agents", "skills", "my-own-skill", "SKILL.md")
  dir.create(dirname(custom), recursive = TRUE)
  writeLines("user-owned", custom)
  # A skill an older minirextendr shipped.
  retired <- file.path(tmp, ".agents", "skills", "miniextendr-old")
  dir.create(retired)
  writeLines("retired", file.path(retired, "SKILL.md"))
  agents <- file.path(tmp, "AGENTS.md")
  writeLines("user-owned agents notes", agents)

  suppressMessages(use_agent_skills(path = tmp))

  # bundled skill restored from the package copy; the retired one is gone
  expect_true(any(grepl("^name: miniextendr-guide$",
                        readLines(guide, warn = FALSE))))
  expect_false(dir.exists(retired))
  # user-owned files untouched
  expect_identical(readLines(custom, warn = FALSE), "user-owned")
  expect_identical(readLines(agents, warn = FALSE), "user-owned agents notes")
  # .Rbuildignore not duplicated
  rbuildignore <- readLines(file.path(tmp, ".Rbuildignore"), warn = FALSE)
  expect_identical(sum(rbuildignore == "^\\.agents$"), 1L)
  expect_identical(sum(rbuildignore == "^AGENTS\\.md$"), 1L)
})

test_that("use_miniextendr(agent_skills = FALSE) opts out", {
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")

  root <- tempfile("agent-skills-optout-")
  on.exit(unlink(root, recursive = TRUE), add = TRUE)
  dir.create(root)
  tmp <- file.path(root, "testpkg")
  suppressMessages(usethis::create_package(tmp, open = FALSE))

  suppressWarnings(suppressMessages(
    use_miniextendr(path = tmp, agent_skills = FALSE)
  ))

  expect_false(dir.exists(file.path(tmp, ".agents")))
})

test_that("scaffolded package excludes .agents from the built tarball", {
  skip_on_cran()
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")

  tmp <- tempfile("agent-skills-tarball-")
  on.exit(unlink(tmp, recursive = TRUE), add = TRUE)
  dir.create(tmp)
  pkg_path <- file.path(tmp, "tarpkg")
  suppressMessages(usethis::create_package(pkg_path, open = FALSE))
  suppressWarnings(suppressMessages(use_miniextendr(path = pkg_path)))

  expect_true(dir.exists(file.path(pkg_path, ".agents", "skills")))

  # R CMD build only stages files; the bootstrap/vendor machinery is
  # pkgbuild-driven and does not run here, so this stays fast and offline.
  # Use R.home("bin") rather than bare "R": under `R CMD check` the bare name
  # resolves to a wrapper on PATH that exits non-zero with "'R' should not be
  # used without a path -- see par. 1.6 of the manual" (see test-system.R).
  result <- withr::with_dir(tmp, {
    system2(file.path(R.home("bin"), "R"),
            c("CMD", "build", "--no-build-vignettes", "tarpkg"),
            stdout = TRUE, stderr = TRUE)
  })
  status <- attr(result, "status")
  expect_true(is.null(status) || status == 0,
              info = paste(result, collapse = "\n"))

  tarball <- list.files(tmp, pattern = "^tarpkg_.*\\.tar\\.gz$",
                        full.names = TRUE)
  expect_length(tarball, 1L)
  contents <- untar(tarball, list = TRUE)
  expect_false(any(grepl("\\.agents", contents)))
  expect_false("tarpkg/AGENTS.md" %in% contents)
})

test_that("existing links share one skill tree in either direction", {
  skip_on_os("windows")
  for (real in c(".claude", ".agents")) {
    root <- withr::local_tempdir()
    usethis::local_project(root, force = TRUE, setwd = FALSE, quiet = TRUE)
    other <- if (real == ".agents") ".claude" else ".agents"
    dest <- file.path(root, real, "skills")
    link <- file.path(root, other, "skills")
    dir.create(dest, recursive = TRUE)
    dir.create(dirname(link))
    expect_true(file.symlink(dest, link))
    suppressMessages(use_agent_skills(root))
    suppressMessages(use_agent_skills(root))
    expect_true(fs::link_exists(link))
    expect_setequal(list.files(dest), expected_skill_slugs)
    expect_identical(normalizePath(dest), normalizePath(link))
  }
})

test_that("ambiguous skill trees fail before either is changed", {
  root <- withr::local_tempdir()
  usethis::local_project(root, force = TRUE, setwd = FALSE, quiet = TRUE)
  files <- file.path(root, c(".agents", ".claude"), "skills", "miniextendr-guide", "SKILL.md")
  for (file in files) {
    dir.create(dirname(file), recursive = TRUE)
    writeLines(file, file)
  }
  before <- tools::md5sum(files)
  expect_error(use_agent_skills(root), "Reconcile")
  expect_identical(tools::md5sum(files), before)
})

test_that("linked external skill trees are never modified", {
  skip_on_os("windows")
  root <- withr::local_tempdir()
  usethis::local_project(root, force = TRUE, setwd = FALSE, quiet = TRUE)
  dir.create(file.path(root, ".agents"))
  external <- withr::local_tempdir()
  expect_true(file.symlink(external, file.path(root, ".agents", "skills")))
  expect_error(use_agent_skills(root), "link")
  expect_length(list.files(external), 0L)
})
