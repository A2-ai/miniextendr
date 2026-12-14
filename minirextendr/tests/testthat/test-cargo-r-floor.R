test_that("the R floor is the major.minor lower bound in Depends", {
  file <- withr::local_tempfile()
  read_floor <- function(depends) {
    writeLines(c("Package: testpkg", "Imports: Rcpp (>= 4.9)", depends), file)
    mx_desc_r_floor(file)
  }
  expect_identical(read_floor(c("Depends: methods,", "    R (>= 4.4.2),", "    utils")), "4.4")
  expect_identical(read_floor("Depends: R (> 4.5)"), "4.5")
  expect_identical(read_floor("Depends: R(==4.6-1)"), "4.6")
  expect_identical(read_floor("Depends: R (>= 4.5), R (< 4.7)"), "4.5")
  expect_error(read_floor(NULL), "No R version floor")
  expect_error(read_floor("Depends: Rcpp (>= 4.6), R"), "No R version floor")
  expect_error(read_floor("Depends: R (<= 4.5)"), "No R version floor")
  expect_error(read_floor("Depends: R (>= 4.x)"), "No R version floor")
  expect_error(read_floor("Depends: R (>= 4.3)"), "miniextendr supports R")
})

test_that("cargo_check scopes the floor to a single configured package check", {
  root <- withr::local_tempdir()
  rust <- file.path(root, "src", "rust")
  dir.create(rust, recursive = TRUE)
  writeLines(c("Package: testpkg", "Depends: R (>= 4.5.1)"), file.path(root, "DESCRIPTION"))
  manifest <- file.path(rust, "Cargo.toml")
  file.create(manifest)
  command <- NULL
  local_mocked_bindings(
    check_rust = function() invisible(TRUE),
    run_with_logging = function(...) {
      command <<- list(...)
      list(success = TRUE)
    },
    .package = "minirextendr"
  )

  expect_true(suppressMessages(cargo_check(root, features = "connections", r_floor = TRUE)))
  expect_equal(normalizePath(command$wd), normalizePath(rust))
  expect_identical(command$env, c(MINIEXTENDR_CHECK_R_FLOOR = "4.5"))
  expect_equal(command[[2]][-(1:3)], c("--features", "connections",
                                       "--features", "miniextendr-api/check-r-floor"))
  expect_true(suppressMessages(cargo_check(root)))
  expect_identical(command$env, character())
  expect_false("miniextendr-api/check-r-floor" %in% command[[2]])
})
