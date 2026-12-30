# Use a single-package prefix for each side so the consumer's imports cannot
# cause a different copy of the producer to load first.
libs <- normalizePath(commandArgs(TRUE), mustWork = TRUE)
.libPaths(c(libs, .libPaths()))
source("tests/cross-package/test-mx-abi.R")
for (i in seq_along(libs)) {
  pkg <- c("producer.pkg", "consumer.pkg")[[i]]
  actual <- normalizePath(getLoadedDLLs()[[pkg]][["path"]])
  stopifnot(identical(actual, file.path(libs[[i]], pkg, "libs", paste0(pkg, ".so"))))
}
