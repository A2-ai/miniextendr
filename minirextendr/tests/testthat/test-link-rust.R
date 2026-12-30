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
  link <- function(mode) {
    withr::local_envvar(c(MODE = mode))
    status <- system2(file.path(R.home("bin"), "Rscript"),
                      c("--vanilla", shQuote(helper), "libtest.a", "link.rsp", "darwin"))
    expect_equal(status, 0L)
    readLines("link.rsp")
  }
  expect_identical(link("ok"), "-Wl,-dead_strip,-unexported_symbols_list,link.rsp.symbols")
  expect_identical(readLines("link.rsp.symbols"), "__Rdemo")
  # Do not keep using the previous successful invocation's list.
  expect_identical(link("unavailable"), character())
  expect_identical(link("truncated"), character())
})

test_that("the ELF linker localizes exact names and clears stale flags on fallback", {
  skip_on_os("windows")
  helper <- system.file("templates/rpkg/tools/link-rust.R", package = "minirextendr",
                        mustWork = TRUE)
  root <- withr::local_tempdir()
  withr::local_dir(root)
  withr::local_path(root)
  tool <- function(name, body) {
    writeLines(c("#!/bin/sh", body), name)
    Sys.chmod(name, "0755")
  }
  tool("nm", c(
    'test "$1 $2 $3 $4" = "-g --defined-only -j libtest.a" || exit 1',
    'printf "%s\\n" _Rdemo _ReaderForPackage R_init_pkg _Rdemo "_R*" "_Rx;"',
    'test "$MODE" != failed'
  ))
  tool("c++filt", c(
    'test "$1 $2 $3" = "-s rust -n" || exit 1',
    'test "$MODE" != truncated || exit 0',
    "sed 's/^_Rdemo$/crate::demo/'"
  ))
  link <- function(mode) {
    withr::local_envvar(c(MODE = mode))
    status <- system2(file.path(R.home("bin"), "Rscript"),
                      c("--vanilla", shQuote(helper), "libtest.a", "link.rsp", "elf"))
    expect_equal(status, 0L)
    readLines("link.rsp")
  }
  expect_identical(link("ok"), "-Wl,--gc-sections,-z,nostart-stop-gc,--version-script=link.rsp.symbols")
  expect_identical(readLines("link.rsp.symbols"), c("{ local:", "  _Rdemo;", "};"))
  expect_identical(link("failed"), character())
  expect_identical(link("truncated"), character())
})
