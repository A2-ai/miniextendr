# What does one call cost in the installed build? Median ns per call over loops
# of 2000 calls, for wrappers whose type checks moved from R to the frame entry
# and for wrappers that keep them, and garbage collections per million calls,
# which grow with what a call allocates. Run it for two builds, in alternating
# sessions, then compare the files.
#
# Usage, from the repository root, with the library of the build in MX_LIB:
#   MX_LIB=<old> Rscript rpkg/dev/bench-preconditions/moved_guards.R old-1.csv
#   MX_LIB=<new> Rscript rpkg/dev/bench-preconditions/moved_guards.R new-1.csv
#   ... and so on, then
#   Rscript rpkg/dev/bench-preconditions/moved_guards.R compare <dir>
args <- commandArgs(trailingOnly = TRUE)
if (length(args) == 2L && args[[1L]] == "compare") {
  read <- function(build) {
    files <- list.files(args[[2L]], sprintf("^%s-[0-9]+[.]csv$", build), full.names = TRUE)
    do.call(rbind, lapply(files, read.csv))
  }
  of <- function(build, f) tapply(build$ns, build$case, f)
  old <- read("old")
  new <- read("new")
  cases <- unique(as.character(new$case))
  span <- function(build) sprintf("%.0f (%.0f to %.0f)", of(build, median)[cases], of(build, min)[cases], of(build, max)[cases])
  out <- data.frame(case = cases, old = span(old), new = span(new),
                    saved = round(as.vector(of(old, median)[cases]) - as.vector(of(new, median)[cases])),
                    gc_old = round(of(within(old, ns <- gc), mean)[cases], 1),
                    gc_new = round(of(within(new, ns <- gc), mean)[cases], 1))
  cat("Median ns per call over", length(unique(old$session)), "and", length(unique(new$session)),
      "sessions (smallest and largest session median)\n")
  loads <- function(build) unique(build[c("session", "load")])$load
  cat("Load average after each session, old:", loads(old), " new:", loads(new), "\n")
  print(out, row.names = FALSE, right = FALSE)
  quit(save = "no")
}
.libPaths(c(Sys.getenv("MX_LIB"), .libPaths()))
suppressPackageStartupMessages(library(bench))
suppressPackageStartupMessages(library(miniextendr))
cat("package:", find.package("miniextendr"), "\n")
ns <- asNamespace("miniextendr")
N <- 2000L

# An object without methods for the predicates: they still dispatch.
plain_class <- function(x) structure(x, class = "mx_plain")
counter <- ns$FastCounter$new(1L)
unchecked <- ns$FastCounterNoPreconditions$new(1L)
x10 <- as.numeric(1:10)
x1e5 <- as.numeric(1:1e5)

cases <- list(
  "i32" = list(ns$pcb_i32, 2L),
  "f64" = list(ns$pcb_f64, 2),
  "bool" = list(ns$pcb_bool, TRUE),
  "&str" = list(ns$pcb_str, "abc"),
  "Option<i32>, value" = list(ns$pcb_opt_i32, 2L),
  "Option<i32>, NULL" = list(ns$pcb_opt_i32, NULL),
  "Option<i32>, NA" = list(ns$pcb_opt_i32, NA),
  "u32" = list(ns$coerce_input_scalar_u32, 2),
  "i32 + f64" = list(ns$pcb_two, 2L, 3),
  "i32 x 3" = list(ns$fast_sum3_default, 1L, 2L, 3L),
  "&[f64], length 10" = list(ns$pcb_slice_f64, x10),
  "Vec<f64>, length 10" = list(ns$pcb_vec_f64, x10),
  "Vec<i32> coerced, length 10" = list(ns$pcb_coerce_vec_i32, x10),
  "Vec<u32>, length 10" = list(ns$coerce_input_vector_u32, x10),
  "List" = list(ns$pcb_list, list(1, 2)),
  "no guard to move (SEXP)" = list(ns$pcb_sexp_floor, 1),
  "object: i32" = list(ns$pcb_i32, plain_class(2L)),
  "object: u32" = list(ns$coerce_input_scalar_u32, plain_class(2)),
  "object: Vec<i32> coerced" = list(ns$pcb_coerce_vec_i32, plain_class(x10)),
  "guard stays: no_na, then type" = list(ns$pcb_nona_slice_f64, x10),
  "guard stays: match_arg" = list(ns$pcb_match_arg, "slow"),
  "method, guards in R" = list(counter$add, 0L),
  "method, no_preconditions" = list(unchecked$add, 0L)
)
# A build from before the change has the same functions without guards: what the
# frame entry's check itself costs.
unguarded <- function(name) get0(paste0(name, "_u"), envir = ns, ifnotfound = ns[[name]])
cases[["i32, no R guard in either build"]] <- list(unguarded("pcb_i32"), 2L)
cases[["i32 + f64, no R guard in either build"]] <- list(unguarded("pcb_two"), 2L, 3)
# The frame entry alone, from one frame whose variables are values already: no R
# call and no promise around it.
entry <- function(name, ...) {
  frame <- list2env(setNames(list(...), names(formals(ns[[name]]))), parent = ns)
  routine <- ns[[paste0("C_miniextendr__mx_frame_", name)]]
  compiler::cmpfun(function() for (i in seq_len(N)) .Call(routine, frame))
}
cases[["frame entry alone, i32"]] <- entry("pcb_i32", 2L)
cases[["frame entry alone, i32 + f64"]] <- entry("pcb_two", 2L, 3)
cases[["frame entry alone, i32 x 3"]] <- entry("fast_sum3_default", 1L, 2L, 3L)
cases[["frame entry alone, SEXP"]] <- entry("pcb_sexp_floor", 1)
# Ten checked arguments, and the guards their R wrapper used to have in front of
# the same call.
if (exists("frame_check_ten", envir = ns)) {
  ten <- as.list(as.numeric(1:10))
  guarded <- ns$frame_check_ten
  checks <- lapply(names(formals(guarded)), function(p) {
    p <- as.name(p)
    bquote({
      if (!is.double(.(p))) .miniextendr_arg_error(.(as.character(p)), "must be double")
      if (!isTRUE(length(.(p)) == 1L)) .miniextendr_arg_error(.(as.character(p)), "must have length 1")
    })
  })
  body(guarded) <- as.call(c(as.name("{"), checks, as.list(body(guarded))[-1L]))
  environment(guarded) <- ns
  cases[["f64 x 10"]] <- c(list(ns$frame_check_ten), ten)
  cases[["f64 x 10, R guards put back"]] <- c(list(compiler::cmpfun(guarded)), ten)
}

call_loop <- function(case) {
  f <- case[[1L]]
  values <- case[-1L]
  names(values) <- paste0("v", seq_along(values))
  env <- list2env(values, parent = environment())
  loop <- eval(call("function", NULL, bquote(for (i in seq_len(N)) .(as.call(c(quote(f), lapply(names(values), as.name)))))), env)
  compiler::cmpfun(loop)
}
per_call <- function(case) {
  loop <- if (is.function(case)) case else call_loop(case)
  loop()
  timing <- bench::mark(loop(), min_iterations = 100L, min_time = 0.4, check = FALSE, filter_gc = FALSE)
  c(ns = as.numeric(timing$median) * 1e9 / N, gc = timing$n_gc / (timing$n_itr * N) * 1e6)
}
out <- as.data.frame(t(vapply(cases, per_call, numeric(2L))))
out$case <- names(cases)
cat(R.version.string, "\n")
print(out[c("case", "ns", "gc")], row.names = FALSE, digits = 4)
load <- if (file.exists("/proc/loadavg")) sub(" .*", "", readLines("/proc/loadavg")) else NA
cat("load average:", load, "\n")
if (length(args)) write.csv(cbind(out, session = Sys.getpid(), load = load), args[[1L]], row.names = FALSE)
