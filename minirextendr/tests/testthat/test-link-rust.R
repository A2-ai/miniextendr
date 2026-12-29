test_that("the Darwin linker hides only confirmed Rust definitions", {
  skip_on_os("windows")
  helper <- system.file("templates/rpkg/tools/link-rust.R", package = "minirextendr",
                        mustWork = TRUE)
  root <- withr::local_tempdir()
  withr::local_dir(root)
  withr::local_path(root)
  # Simulate both Xcode tools so that the fallback also runs on Linux CI.
  writeLines(c(
    "#!/bin/sh",
    'case "$1" in',
    '  llvm-nm)',
    '    test "$MODE" != unavailable || exit 1',
    '    printf "%s\\n" __Rdemo __ReaderForPackage _R_init_pkg __Rdemo "__R*" ;;',
    '  llvm-cxxfilt)',
    '    test "$MODE" != truncated || exit 0',
    "    sed 's/^_Rdemo$/crate::demo/' ;;",
    '  *) exit 1 ;;',
    'esac'
  ), "xcrun")
  Sys.chmod("xcrun", "0755")
  link <- function(mode, split = "0") {
    withr::local_envvar(c(MODE = mode))
    status <- system2(file.path(R.home("bin"), "Rscript"),
                      c("--vanilla", shQuote(helper), "libtest.a", "link.rsp", split))
    expect_equal(status, 0L)
    readLines("link.rsp")
  }
  expect_identical(link("ok"), "-Wl,-dead_strip,-unexported_symbols_list,link.rsp.symbols")
  expect_identical(readLines("link.rsp.symbols"), "__Rdemo")
  bridge <- c("_miniextendr_init_writers", "_miniextendr_write_wrappers",
              "_miniextendr_write_wasm_registry")
  expect_identical(link("ok", "1"), "-Wl,-dead_strip,-unexported_symbols_list,link.rsp.symbols")
  expect_identical(readLines("link.rsp.symbols"), c("__Rdemo", bridge))
  expect_identical(link("unavailable", "1"), "-Wl,-dead_strip,-unexported_symbols_list,link.rsp.symbols")
  expect_identical(readLines("link.rsp.symbols"), bridge)
  # Do not keep using the previous successful invocation's list.
  expect_identical(link("unavailable"), character())
  expect_identical(link("truncated"), character())
})
