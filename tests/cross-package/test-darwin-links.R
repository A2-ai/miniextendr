# Relink the already built trait fixtures. Leave the source DLLs, installed
# packages and their wrapper files alone. Each probe gets a fresh R process.
stopifnot(Sys.info()[["sysname"]] == "Darwin")
standard <- normalizePath(commandArgs(trailingOnly = TRUE)[[1L]])
helper <- normalizePath("rpkg/tools/link-rust.R")
rscript <- file.path(R.home("bin"), "Rscript")
exports <- function(dll) system2("nm", c("-gUj", shQuote(dll)), stdout = TRUE)

localize <- function(pkg) {
  src <- file.path("tests/cross-package", pkg, "src")
  config <- readLines(file.path(src, "Makevars"))
  setting <- function(name) {
    line <- grep(paste0("^", name, " +="), config, value = TRUE)
    stopifnot(length(line) == 1L)
    sub("^[^=]+= *", "", line)
  }
  archive <- file.path(setting("CARGO_LIBDIR"), paste0("lib", setting("CARGO_STATICLIB_NAME"), ".a"))
  lib <- tempfile("localized-")
  package <- file.path(lib, pkg)
  libs <- file.path(package, "libs")
  files <- list.files(file.path(standard, pkg), full.names = TRUE)
  stopifnot(dir.create(libs, recursive = TRUE), file.exists(archive),
            file.copy(files[basename(files) != "libs"], package, recursive = TRUE),
            file.copy(file.path(src, "stub.c"), lib))

  old <- setwd(lib)
  on.exit(setwd(old))
  dll <- paste0(pkg, .Platform$dynlib.ext)
  stopifnot(system2(rscript, c("--vanilla", shQuote(helper), shQuote(archive), "link.rsp", "darwin")) == 0L)
  hidden <- readLines("link.rsp.symbols")
  writeLines(paste("PKG_LIBS = @link.rsp", shQuote(archive)), "Makevars")
  stopifnot(system2(file.path(R.home("bin"), "R"), c("CMD", "SHLIB", "-o", dll, "stub.c")) == 0L)
  original <- file.path(standard, pkg, "libs", dll)
  public <- exports(original)
  stopifnot(length(intersect(public, hidden)) > 0L,
            setequal(exports(dll), setdiff(public, hidden)), file.copy(dll, libs))
  message(pkg, ": ", file.size(original), " -> ", file.size(dll), " bytes")
  lib
}

producer <- localize("producer.pkg")
consumer <- localize("consumer.pkg")
for (libs in list(c(producer, standard), c(consumer, standard), c(producer, consumer))) {
  # A single-package library must precede the ordinary library, which holds both.
  code <- '
    libs <- commandArgs(TRUE)
    .libPaths(libs)
    source("tests/cross-package/test-mx-abi.R")
    for (pkg in c("producer.pkg", "consumer.pkg")) {
      expected <- file.path(libs, pkg, "libs", paste0(pkg, .Platform$dynlib.ext))
      expected <- expected[file.exists(expected)][1L]
      stopifnot(normalizePath(getLoadedDLLs()[[pkg]][["path"]]) == normalizePath(expected))
    }'
  stopifnot(system2(rscript, c("-e", shQuote(code), shQuote(libs))) == 0L)
}
