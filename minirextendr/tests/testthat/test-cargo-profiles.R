# Cargo validates the rendered manifests without fetching any dependencies.
# Its metadata omits profile settings, so check which tables own the keys too.
expect_bridge_profiles <- function(path, bridge, core = NULL) {
  manifest <- file.path(path, "src", "rust", "Cargo.toml")
  metadata <- minirextendr:::read_workspace_metadata(manifest)
  expect_identical(metadata$packages[[1L]]$name, bridge)

  lines <- trimws(readLines(manifest))
  header <- startsWith(lines, "[")
  section <- c("", lines[header])[1L + cumsum(header)]
  packages <- c(bridge, "miniextendr-api", core)
  expect_setequal(section[lines == "codegen-units = 1"], c(
    sprintf('[profile.dev.package."%s"]', packages),
    sprintf('[profile.release.package."%s"]', packages)
  ))
  expect_identical(section[lines == "debug = 0"], "[profile.dev]")
}

test_that("bridge profiles keep native registrations together and leave other dependencies free", {
  skip_if_not(nzchar(Sys.which("cargo")), "Rust toolchain not available")
  skip_if_not_installed("jsonlite")
  local_mocked_bindings(miniextendr_autoconf = function(...) invisible(),
                        .package = "minirextendr")
  root <- withr::local_tempdir()
  usethis::local_project(root, force = TRUE, setwd = FALSE)
  standalone <- file.path(root, "some.dice")
  suppressMessages(create_miniextendr_package(standalone, open = FALSE, rstudio = FALSE))
  expect_bridge_profiles(standalone, "some_dice")

  mono <- file.path(root, "mono")
  suppressMessages(create_miniextendr_monorepo(
    mono, package = "some.dice", crate_name = "dice-core", rpkg_name = "bindings",
    open = FALSE
  ))
  expect_bridge_profiles(file.path(mono, "bindings"), "some_dice-r", "dice-core")

  repo <- find_miniextendr_repo()
  if (!is.null(repo)) expect_bridge_profiles(file.path(repo, "rpkg"), "miniextendr")
})
