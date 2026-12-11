# Run from the repository root, against the installed package.
test_dir <- "rpkg/tests/testthat"
source(file.path(test_dir, "helper-gc-stress.R"))
paths <- list.files(test_dir, pattern = "^test-.*[.]R$", full.names = TRUE)
gated <- vapply(paths, function(path) {
  any(grepl("skip_gc_stress_if_disabled(", readLines(path, warn = FALSE), fixed = TRUE))
}, logical(1))
files <- sort(sub("[.]R$", "", sub("^test-", "", basename(paths[gated]))), method = "radix")

# The no-arg sweep partitions its fixtures internally. Each other file runs
# once. Distribute the six explicit fixture groups separately from the other
# files so each shard gets one of the larger groups.
sweep <- "gc-stress-fixtures"
stopifnot(sweep %in% files)
groups <- files[startsWith(files, paste0(sweep, "-"))]
other <- setdiff(files, c(sweep, groups))
selected <- c(sweep, gc_stress_shard_subset(groups), gc_stress_shard_subset(other))
message("GC stress files: ", paste(selected, collapse = ", "))

testthat::test_dir(test_dir, filter = paste(utils::glob2rx(selected), collapse = "|"),
                   package = "miniextendr", load_package = "installed", stop_on_failure = TRUE)
