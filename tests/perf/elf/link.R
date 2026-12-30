# Test-only candidate for the existing archive-to-response-file step.
# Neither an end-user Python dependency nor a preliminary DLL is needed.
elf_symbols <- function(archive) {
  if (any(!nzchar(Sys.which(c("nm", "c++filt"))))) return(character())
  names_file <- tempfile()
  decoded <- tempfile()
  status <- system2("nm", c("-g", "--defined-only", "-j", shQuote(archive)),
                    stdout = names_file, stderr = FALSE)
  if (status != 0L) return(character())
  names <- readLines(names_file, encoding = "bytes")
  names <- unique(grep("^_R[A-Za-z0-9_]+$", names, value = TRUE, useBytes = TRUE))
  if (!length(names)) return(character())
  writeLines(names, names_file)
  status <- system2("c++filt", c("-s", "rust", "-n"), stdin = names_file,
                    stdout = decoded, stderr = FALSE)
  if (status != 0L) return(character())
  plain <- readLines(decoded, encoding = "bytes")
  if (length(plain) != length(names)) return(character())
  names[plain != names]
}

elf_response <- function(archive, response) {
  private <- elf_symbols(archive)
  flags <- character()
  if (length(private)) {
    listing <- paste0(response, ".map")
    writeLines(c("{ local:", paste0("  ", private, ";"), "};"), listing)
    flags <- paste0("-Wl,--gc-sections,--version-script=", listing)
  }
  # Always replace a response from an earlier build, even on fallback.
  writeLines(flags, response)
}

if (sys.nframe() == 0L) {
  args <- commandArgs(TRUE)
  elf_response(args[[1L]], args[[2L]])
}
