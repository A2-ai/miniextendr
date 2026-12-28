# Use a fresh process for every DLL, just as the scaffold's wrapper writer does.
args <- as.integer(commandArgs(trailingOnly = TRUE))
dll <- dyn.load('src/mxbench.so')
ns <- list2env(getDLLRegisteredRoutines(dll)$.Call, parent = baseenv())
sys.source('R/mxbench-wrappers.R', ns)
ids <- seq_len(args[1L])
names <- sprintf('bench_%05d', ids)
stopifnot(identical(sort(ls(ns, pattern = '^bench_[0-9]+$')), sort(names)))
# A changed first center detects a stale link even when the count is unchanged.
if (length(ids)) ids[1L] <- ids[1L] + args[2L]
x <- c(0, 1, 2)
actual <- vapply(names, function(name) ns[[name]](x), numeric(1), USE.NAMES = FALSE)
stopifnot(identical(actual, vapply(ids, function(i) sum((x - i)^2), numeric(1))))
