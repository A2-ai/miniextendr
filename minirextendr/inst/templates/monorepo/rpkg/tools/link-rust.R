# Run from src/ after Cargo, before the native shared-library link. Archive
# extraction keeps linkme's registrations, but exported Rust definitions are
# also roots for the linker's dead-code pass.
rust_definitions <- function(archive, darwin) {
  if (darwin) {
    # Inspect native symbols, not embedded bitcode from a different LLVM release.
    nm <- demangler <- "xcrun"
    nm_args <- c("llvm-nm", "--no-llvm-bc", "--defined-only", "--extern-only", "--just-symbol-name")
    decode_args <- c("llvm-cxxfilt", "--no-strip-underscore")
  } else {
    nm <- "nm"
    demangler <- "c++filt"
    nm_args <- c("-g", "--defined-only", "-j")
    decode_args <- c("-s", "rust", "-n")
  }
  if (any(!nzchar(Sys.which(c(nm, demangler))))) return(character())

  # Files avoid system2(stdout = TRUE)'s line-length limit on long Rust types.
  symbols <- tempfile()
  status <- system2(nm, c(nm_args, shQuote(archive)), stdout = symbols, stderr = FALSE)
  if (status != 0L) return(character())
  names <- readLines(symbols, encoding = "bytes")
  # The C export _ReaderForPackage starts with _R too. Use exact demangled
  # v0 names, never linker patterns. Mach-O adds one leading underscore.
  pattern <- if (darwin) "^__R[A-Za-z0-9_]+$" else "^_R[A-Za-z0-9_]+$"
  names <- unique(grep(pattern, names, value = TRUE, useBytes = TRUE))
  if (!length(names)) return(character())
  mangled <- if (darwin) substring(names, 2L) else names
  writeLines(mangled, symbols)
  decoded <- tempfile()
  status <- system2(demangler, decode_args, stdin = symbols, stdout = decoded, stderr = FALSE)
  if (status != 0L) return(character())
  demangled <- readLines(decoded, encoding = "bytes")
  if (length(demangled) != length(mangled)) return(character())
  names[demangled != mangled]
}

# Missing or incompatible tools leave the ordinary link intact. Replace even
# a previously successful response so stale flags never reach the driver.
args <- commandArgs(trailingOnly = TRUE)
darwin <- identical(args[[3L]], "darwin")
private <- rust_definitions(args[[1L]], darwin)
response <- args[[2L]]
flags <- character()
if (length(private)) {
  listing <- paste0(response, ".symbols")
  if (darwin) {
    writeLines(private, listing)
    flags <- paste0("-Wl,-dead_strip,-unexported_symbols_list,", listing)
  } else {
    writeLines(c("{ local:", paste0("  ", private, ";"), "};"), listing)
    # lld drops linkme's registration tables otherwise: before SHF_GNU_RETAIN
    # (Rust 1.88, for one) only their __start_ symbols refer to them.
    flags <- paste0("-Wl,--gc-sections,-z,nostart-stop-gc,--version-script=", listing)
  }
}
writeLines(flags, response)
