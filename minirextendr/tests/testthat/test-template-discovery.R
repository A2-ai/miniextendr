test_that("a new package helper reaches both R scaffolds without registration", {
  skip_if_no_local_repo()
  skip_if_not(nzchar(Sys.which("just")))
  skip_if_not(nzchar(Sys.which("python3")))
  repo <- find_miniextendr_repo()
  root <- withr::local_tempdir()
  withr::local_dir(root)
  for (dir in c("scripts", "rpkg/tools/nested", "patches", "miniextendr-cli")) {
    dir.create(dir, recursive = TRUE)
  }
  file.copy(file.path(repo, "justfile"), "justfile")
  discovery <- "scripts/template-sources.py"
  file.copy(file.path(repo, discovery), discovery)
  file.create("patches/templates.patch")
  helper <- "tools/nested/test helper.R"
  master <- file.path("rpkg", helper)
  writeLines("value <- 42L", master)
  run <- function(recipe) {
    log <- tempfile(tmpdir = root)
    status <- system2("just", recipe, stdout = log, stderr = log)
    list(status = status, output = readLines(log))
  }

  # Approving intentional layout differences must not bless a missing helper.
  expect_false(run("templates-approve")$status == 0L)
  expect_equal(run("templates-sync")$status, 0L)
  layouts <- c("rpkg", "monorepo/rpkg")
  copies <- file.path("minirextendr/inst/templates", layouts, helper)
  for (copy in copies) expect_identical(readLines(copy), "value <- 42L")
  expect_equal(run("templates-check")$status, 0L)
  writeLines("value <- 43L", master)
  expect_false(run("templates-check")$status == 0L)
  expect_equal(run("templates-sync")$status, 0L)

  # Exercise the same R copy path used by new packages, monorepos and upgrades.
  local_mocked_bindings(template_path = function(name, subdir = NULL) {
    base <- file.path(root, "minirextendr/inst/templates", get_template_type())
    if (!is.null(subdir)) base <- file.path(base, subdir)
    file.path(base, name)
  })
  old <- get_template_type()
  on.exit(set_template_type(old), add = TRUE)
  for (layout in layouts) {
    monorepo <- layout == "monorepo/rpkg"
    set_template_type(if (monorepo) "monorepo" else "rpkg")
    dest <- file.path(root, "output", layout, "tools")
    fs::dir_create(dest)
    copy_config_scripts(dest, display_prefix = NULL,
                        tools_subdir = if (monorepo) "rpkg/tools" else "tools")
    expect_identical(readLines(file.path(dirname(dest), helper)), "value <- 43L")
  }
})
