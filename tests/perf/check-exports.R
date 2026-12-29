# Use a fresh process for every DLL, just as the scaffold's wrapper writer does.
argv <- commandArgs(trailingOnly = TRUE)
args <- as.integer(argv[1:2])
dll <- dyn.load('src/mxbench.so')
calls <- getDLLRegisteredRoutines(dll)$.Call
writers <- c("miniextendr_write_wrappers", "miniextendr_write_wasm_registry")
if (identical(argv[3L], "split-writers")) {
  stopifnot(!any(writers %in% names(calls)))
} else if (length(argv) >= 3L) {
  stopifnot(all(writers %in% names(calls)))
}
ns <- new.env(parent = baseenv())
if (length(calls)) invisible(list2env(calls, envir = ns))
sys.source('R/mxbench-wrappers.R', ns)
ids <- seq_len(args[1L])
names <- sprintf('bench_%05d', ids)
stopifnot(identical(sort(ls(ns, pattern = '^bench_[0-9]+$')), sort(names)))
# A changed first center detects a stale link even when the count is unchanged.
if (length(ids)) ids[1L] <- ids[1L] + args[2L]
x <- c(0, 1, 2)
actual <- vapply(names, function(name) ns[[name]](x), numeric(1), USE.NAMES = FALSE)
stopifnot(identical(actual, vapply(ids, function(i) sum((x - i)^2), numeric(1))))
