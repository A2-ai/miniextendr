test_that("a saved verbose log explains changes by package and version", {
  file <- withr::local_tempfile()
  writeLines(c("configure: CARGO_TARGET_DIR     = /shared target",
    "    Running `not for display`", "   Fresh a v0.1.1", " Fresh a v0.1.2",
    "    Dirty a v0.1.2 (C:/path (local)): the rustflags changed",
    "   \033[32mCompiling\033[0m a v0.1.2 (C:/path (local))",
    "  Dirty sample v1.2.3: source changed: src/lib.rs",
    "Compiling sample v1.2.3", "Compiling sample v1.2.3"), file)
  output <- capture.output(x <- miniextendr_build_report(file, "sample"))
  expect_identical(attr(x, "target_dir"), "/shared target")
  expect_identical(x$reason, c("the rustflags changed", "source changed: src/lib.rs", NA_character_))
  expect_true(any(grepl("Dependencies: 1 fresh, 1 compiled", output, fixed = TRUE)))
  expect_false(any(grepl("not for display", output)))
})

test_that("missing diagnostics are not inferred", {
  expect_output(x <- miniextendr_build_report("Compiling demo v0.1.0\n"), "unknown fresh")
  expect_true(is.na(x$reason))
  expect_output(miniextendr_build_report("Checking sample v1.2.3"), "reason not reported")
  expect_error(miniextendr_build_report(c("Finished", "")), "No Cargo")
})

test_that("a mistyped path is named", {
  expect_error(miniextendr_build_report("no-such-install.log"), "no-such-install.log")
})

test_that("bytes that are not valid text do not disturb the report", {
  file <- withr::local_tempfile()
  writeBin(c(charToRaw("Compiling a v1.0.0\nnote: "), as.raw(c(0xe9, 0xff)),
             charToRaw("\nFresh b v2.0.0\n")), file)
  expect_no_warning(expect_output(x <- miniextendr_build_report(file), "1 fresh, 1 compiled"))
  expect_identical(x$crate, c("a", "b"))
})
