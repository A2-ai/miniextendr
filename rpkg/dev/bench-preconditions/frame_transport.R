# What does passing the frame save per call? A wrapper with a frame entry is
# `.Call(C_<pkg>__mx_frame_<fn>, environment())`; before, it was
# `.val <- .Call(C_<pkg>_<fn>, .call = sys.call(), <formals>)` and a check of
# `.val`. The C wrapper is the same routine either way, so the old body is
# rebuilt here from the installed one (same R checks, then the call with
# arguments and the value check), byte-compiled as installed wrappers are, and
# both are timed in one session.
#
# Usage, from the repository root:
#   Rscript rpkg/dev/bench-preconditions/frame_transport.R > frame_transport.log
suppressPackageStartupMessages(library(bench))
suppressPackageStartupMessages(library(miniextendr))
ns <- asNamespace("miniextendr")

# The body `name` had before frame entries: its body with the last statement,
# the frame call, replaced by the call with arguments and the check of its
# value.
old_wrapper <- function(name) {
  new <- get(name, envir = ns)
  formal_names <- names(formals(new))
  statements <- as.list(body(new))[-1L]
  frame_call <- statements[[length(statements)]]
  stopifnot(identical(frame_call[[3L]], quote(environment())))
  routine <- as.name(sub("__mx_frame_", "_", as.character(frame_call[[2L]]), fixed = TRUE))
  call <- as.call(c(
    list(as.name(".Call"), routine, .call = quote(sys.call())),
    lapply(formal_names, as.name)
  ))
  tail <- list(
    bquote(.val <- .(call)),
    quote(if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val)
  )
  old <- new
  body(old) <- as.call(c(list(as.name("{")), statements[-length(statements)], tail))
  environment(old) <- ns
  compiler::cmpfun(old)
}

# Median ns per call of `f(...)`, over loops of `n` calls.
per_call <- function(f, ..., n = 2000L) {
  args <- list(...)
  loop <- switch(
    as.character(length(args)),
    "0" = function() for (i in seq_len(n)) f(),
    "1" = { a <- args[[1L]]; function() for (i in seq_len(n)) f(a) },
    "2" = { a <- args[[1L]]; b <- args[[2L]]; function() for (i in seq_len(n)) f(a, b) }
  )
  loop <- compiler::cmpfun(loop)
  timing <- bench::mark(loop(), min_iterations = 300L, check = FALSE, filter_gc = FALSE)
  as.numeric(timing$median) * 1e9 / n
}

x10 <- as.numeric(1:10)
cases <- list(
  list("pcb_i32_u", "i32, no R checks", 2L),
  list("pcb_i32", "i32", 2L),
  list("pcb_f64", "f64", 2),
  list("pcb_str", "&str", "abc"),
  list("pcb_opt_i32", "Option<i32>", 2L),
  list("pcb_two_u", "i32 + f64, no R checks", 2L, 3),
  list("pcb_two", "i32 + f64", 2L, 3),
  list("pcb_slice_f64", "&[f64], length 10", x10),
  list("pcb_vec_f64", "Vec<f64>, length 10", x10)
)

empty <- compiler::cmpfun(function(a) NULL)
floor_ns <- per_call(empty, 2L)

rows <- lapply(cases, function(case) {
  name <- case[[1L]]
  args <- case[-(1:2)]
  new <- get(name, envir = ns)
  old <- old_wrapper(name)
  stopifnot(identical(do.call(new, args), do.call(old, args)))
  before <- do.call(per_call, c(list(old), args))
  after <- do.call(per_call, c(list(new), args))
  data.frame(
    fn = name, arguments = case[[2L]],
    before_ns = round(before), after_ns = round(after),
    saved_ns = round(before - after),
    saved_pct = round(100 * (before - after) / before)
  )
})
out <- do.call(rbind, rows)
cat(R.version.string, "\n")
cat("loop floor (an empty closure, one argument):", round(floor_ns), "ns per call, included in every number\n\n")
print(out, row.names = FALSE)

cat("\nold body rebuilt for pcb_two:\n")
print(body(old_wrapper("pcb_two")))
cat("\nnew body of pcb_two:\n")
print(body(get("pcb_two", envir = ns)))
