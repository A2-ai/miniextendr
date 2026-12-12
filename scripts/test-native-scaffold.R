repo <- normalizePath(".")
parent <- tempfile("mx-native-", tmpdir = Sys.getenv("RUNNER_TEMP", tempdir()))
dir.create(parent)
pkg <- file.path(parent, "nativeprobe")
lib <- file.path(parent, "lib")
dir.create(lib)
minirextendr::create_miniextendr_package(pkg, open = FALSE, rstudio = FALSE)
minirextendr::use_local_miniextendr(repo, path = pkg)
result <- minirextendr::use_native_package("cli", headers = "cli/progress.h", path = pkg)
if (!isTRUE(result$success)) stop(result$error)
stopifnot(file.exists(result$ffi_rs), file.exists(result$static_wrappers_c))
cat("\n#[miniextendr]\npub fn active_bars() -> i32 {\n    unsafe { native::cli_ffi::cli_progress_num() }\n}\n",
    file = file.path(pkg, "src", "rust", "lib.rs"), append = TRUE)
# Ship a C++ header in the consumer so its installed headers exercise the
# standard library of the same toolchain that built the R package.
writeLines(c(
  "#include <vector>",
  "#if defined(_WIN32) && !defined(__MINGW32__)",
  "#error The Windows bindings must use the Rtools ABI",
  "#endif",
  "using nativeprobe_size = std::vector<int>::size_type;"
), file.path(pkg, "inst", "include", "nativeprobe.hpp"))
withr::with_dir(pkg, {
  bash <- Sys.getenv("RTOOLS_BASH", "bash")
  stopifnot(system2(bash, c("-c", "autoconf")) == 0L)
})
install <- function() {
  result <- callr::rcmd("INSTALL", c(paste0("--library=", lib), pkg), show = TRUE)
  stopifnot(result$status == 0L)
}
install()
roxygen2::roxygenise(pkg, load_code = roxygen2::load_source)
install()
.libPaths(c(lib, .libPaths()))
invisible(loadNamespace("cli"))
result <- nativeprobe::active_bars()
stopifnot(identical(result, 0L))
cat("Rust called the cli progress shim in the installed package.\n")
headers <- minirextendr::check_native_package("nativeprobe")
if (!headers$success) stop(headers$error)
stopifnot(identical(headers$mode, "cpp"), headers$n_lines > 0L)
cat("Parsed the installed consumer's C++ standard-library header.\n")
