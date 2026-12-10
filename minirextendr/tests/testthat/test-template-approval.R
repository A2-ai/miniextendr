test_that("a failed template comparison preserves the approved patch", {
  skip_if_not(nzchar(Sys.which("just")), "just not available")
  root <- normalizePath(testthat::test_path("..", "..", ".."), mustWork = FALSE)
  skip_if_not(file.exists(file.path(root, "justfile")), "requires the maintainer checkout")
  withr::local_dir(root)

  tmp <- withr::local_tempdir()
  patch <- file.path(tmp, "saved approval.patch")
  approved <- charToRaw("previous approval\n")
  writeBin(approved, patch)

  # diff can write part of the output before it reports a comparison error.
  diff <- file.path(tmp, "diff")
  writeLines(c("#!/bin/sh", "echo partial", "exit 2"), diff)
  Sys.chmod(diff, "0755")
  withr::local_path(tmp)
  result <- suppressWarnings(system2("just", c(
    "--set", "patch_file", shQuote(patch), "templates-approve"
  ), stdout = TRUE, stderr = TRUE))

  expect_false(is.null(attr(result, "status")))
  expect_identical(readBin(patch, "raw", n = file.size(patch)), approved)
})
