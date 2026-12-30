# Each call runs in its own R process against an installed package.
args <- commandArgs(TRUE)
pkg <- args[[1L]]
lib <- normalizePath(args[[2L]], mustWork = TRUE)
out <- args[[3L]]
.libPaths(c(lib, .libPaths()))
ns <- loadNamespace(pkg, lib.loc = lib)
dll <- getLoadedDLLs()[[pkg]]
stopifnot(identical(normalizePath(dll[["path"]]), file.path(lib, pkg, "libs", paste0(pkg, ".so"))))
calls <- getDLLRegisteredRoutines(dll)$.Call
stopifnot(length(calls) > 0L, !anyDuplicated(names(calls)))
writeLines(sort(paste(names(calls), vapply(calls, `[[`, integer(1), "numParameters"))),
           file.path(out, "calls"))
writeLines(sort(getNamespaceExports(ns)), file.path(out, "exports"))
message(pkg, ": ", length(calls), " native routines, ", length(getNamespaceExports(ns)), " exports")
