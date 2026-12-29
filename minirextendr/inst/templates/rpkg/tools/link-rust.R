# Run from src/ after Cargo, before the Darwin shared-library link. Archive
# extraction keeps linkme's registrations, but exporting every Rust definition
# also makes those definitions roots for ld's dead-strip pass.
rust_definitions <- function(archive) {
  if (!nzchar(Sys.which("xcrun"))) return(character())

  # Files avoid system2(stdout = TRUE)'s line-length limit on long Rust types.
  # Inspect native symbols, not embedded bitcode from a different LLVM release.
  symbols <- tempfile()
  status <- system2("xcrun", c("llvm-nm", "--no-llvm-bc", "--defined-only",
                              "--extern-only", "--just-symbol-name", shQuote(archive)),
                    stdout = symbols, stderr = FALSE)
  if (status != 0L) return(character())
  names <- readLines(symbols, encoding = "bytes")
  # A Mach-O C export such as _ReaderForPackage also starts with __R.
  # Use only exact, demangled v0 names, never linker patterns.
  names <- unique(grep("^__R[A-Za-z0-9_]+$", names, value = TRUE, useBytes = TRUE))
  if (!length(names)) return(character())
  mangled <- substring(names, 2L)
  writeLines(mangled, symbols)
  decoded <- tempfile()
  status <- system2("xcrun", c("llvm-cxxfilt", "--no-strip-underscore"),
                    stdin = symbols, stdout = decoded, stderr = FALSE)
  if (status != 0L) return(character())
  demangled <- readLines(decoded, encoding = "bytes")
  if (length(demangled) != length(mangled)) return(character())
  names[demangled != mangled]
}

# Older command line tools may lack either LLVM program or the required flags.
# Write an empty response in that case, even if a previous build optimized.
args <- commandArgs(trailingOnly = TRUE)
private <- rust_definitions(args[[1L]])
response <- args[[2L]]
# These three stable C names are private in both split links. Only the
# generator gives the initializer an exported alias. Even when the optional
# LLVM scan fails, ld can still hide these exact names and dead-strip them.
if (identical(args[3L], "1")) {
  private <- c(private, "_miniextendr_init_writers", "_miniextendr_write_wrappers",
               "_miniextendr_write_wasm_registry")
}
flags <- character()
if (length(private)) {
  listing <- paste0(response, ".symbols")
  writeLines(private, listing)
  flags <- paste0("-Wl,-dead_strip,-unexported_symbols_list,", listing)
}
writeLines(flags, response)
