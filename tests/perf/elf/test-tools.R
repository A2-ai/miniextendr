source("tests/perf/elf/link.R")
local({
  root <- withr::local_tempdir()
  withr::local_dir(root)
  tool <- function(name, body) {
    writeLines(c("#!/bin/sh", body), name)
    Sys.chmod(name, "0755")
  }
  nm <- 'printf "%s\\n" _Rabc _Rdef _Rabc _ReaderFromArchive _Rbad\\* R_init_mxbench'
  demangle <- 'printf "%s\\n" crate::abc crate::def _ReaderFromArchive'
  withr::local_envvar(PATH = root)
  check <- function(flags = character()) {
    writeLines("stale", "link.rsp")
    elf_response("libtest.a", "link.rsp")
    stopifnot(identical(readLines("link.rsp"), flags))
  }
  check() # Both missing
  tool("nm", nm)
  check() # No demangler
  tool("c++filt", demangle)
  check("-Wl,--gc-sections,--version-script=link.rsp.map")
  stopifnot(identical(readLines("link.rsp.map"), c("{ local:", "  _Rabc;", "  _Rdef;", "};")))
  tool("c++filt", 'echo crate::abc') # truncated output
  check()
  tool("c++filt", 'exit 1')
  check()
  tool("c++filt", demangle)
  tool("nm", c(nm, "exit 1"))
  check()
  tool("nm", "echo R_init_only")
  check()
})
message("ELF symbol filtering and missing, failed, empty and truncated tools passed")
