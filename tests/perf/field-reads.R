# Run with `just bench-fields` on an installed miniextendr. The normal R suite
# enforces call counts; elapsed time, memory and GC frequency are observations.
library(miniextendr)
iterations <- as.integer(Sys.getenv("MX_BENCH_ITERATIONS", "20000"))
stopifnot(iterations > 0L)
direct <- miniextendr:::new_sidecarbatch(1:10)
mixed <- new_list_record(7L)
fallback <- new_fallback_rec(7L)
stopifnot(identical(direct$items, 1:10), identical(mixed$double, 14L),
          identical(mixed["level"], list(level = 7L)), !is.null(fallback$alpha))
# Keep GC iterations: they are part of the cost of accessing a field.
runs <- bench::mark(
  dollar = direct$items,
  named = direct[["items"]],
  positional = direct[[1L]],
  rust = mixed$level,
  computed = mixed$double,
  fallback = fallback$alpha,
  direct_list = as.list(direct),
  mixed_list = as.list(mixed),
  subset = mixed["level"],
  iterations = iterations, check = FALSE, filter_gc = FALSE,
  memory = capabilities("profmem")
)
allocations <- vapply(runs$memory, function(profile) {
  if (is.null(profile)) return(NA_integer_)
  sum(!is.na(profile$bytes))
}, integer(1))
results <- data.frame(
  operation = names(runs$expression), median_ns = round(as.numeric(runs$median) * 1e9),
  bytes = as.numeric(runs$mem_alloc), allocations = allocations,
  iterations = runs$n_itr, collections = runs$n_gc,
  commit = Sys.getenv("GITHUB_SHA", "local"), R = as.character(getRversion())
)
write.csv(results, stdout(), row.names = FALSE)
