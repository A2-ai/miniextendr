# What changes for a caller between two builds of miniextendr when an argument
# is refused? Every standalone wrapper that passes its frame is called with bad
# (and good) values for each argument that has a type check in the old build,
# and the two answers are compared: message, classes, e$kind, e$param,
# e$rust_type, the call, and whether the arguments after it were evaluated.
#
# The two builds live in two libraries and run in separate R sessions. Usage,
# from the repository root, with the library of the build in MX_LIB:
#   MX_LIB=<old> Rscript rpkg/dev/bench-preconditions/compare_builds.R plan plan.rds
#   MX_LIB=<old> Rscript rpkg/dev/bench-preconditions/compare_builds.R run plan.rds old.rds
#   MX_LIB=<new> Rscript rpkg/dev/bench-preconditions/compare_builds.R run plan.rds new.rds
#   Rscript rpkg/dev/bench-preconditions/compare_builds.R diff old.rds new.rds
#
# An argument before the checked one gets a value that passes; every argument
# after it is `{ later <<- TRUE; stop("later") }`. A value the last argument
# accepts runs the function's body, so each function runs in a fork.

args <- commandArgs(trailingOnly = TRUE)
mode <- if (length(args)) args[[1L]] else ""

if (mode %in% c("plan", "run")) {
  .libPaths(c(Sys.getenv("MX_LIB"), .libPaths()))
  suppressPackageStartupMessages(library(miniextendr))
  cat("package:", find.package("miniextendr"), "\n")
  ns <- asNamespace("miniextendr")
}

if (mode == "plan") {
  body_text <- function(f) deparse(body(f), width.cutoff = 500L)
  fns <- Filter(function(name) {
    f <- get(name, envir = ns)
    is.function(f) && !is.primitive(f) &&
      any(grepl("C_miniextendr__mx_frame_", body_text(f), fixed = TRUE))
  }, ls(ns, all.names = TRUE))
  # A value that passes the guards of an argument, from their messages. An
  # argument without guards gets an integer, or what its name says.
  passing <- function(name, requirements) {
    if (name == "env") return(quote(globalenv()))
    text <- paste(requirements, collapse = " ")
    kinds <- list(
      "integer vector|must be (NULL or )?integer" = 1L, "double" = 1, "a list" = quote(list(a = 1)),
      "numeric" = 1, "a function" = quote(sum), "logical" = TRUE, "character|atomic" = "a",
      "raw" = quote(as.raw(1)), "complex" = 1i
    )
    hit <- Position(function(pattern) grepl(pattern, text), names(kinds))
    if (is.na(hit)) 1L else kinds[[hit]]
  }
  walk <- function(expr, visit) {
    if (!is.call(expr)) return(invisible())
    visit(expr)
    for (part in as.list(expr)) if (is.call(part)) walk(part, visit)
  }
  plan <- lapply(fns, function(name) {
    f <- get(name, envir = ns)
    guards <- list()
    walk(body(f), function(expr) {
      if (!identical(expr[[1L]], as.name(".miniextendr_arg_error"))) return()
      requirement <- if (length(expr) >= 3L && is.character(expr[[3L]])) expr[[3L]] else ""
      guards[[expr[[2L]]]] <<- c(guards[[expr[[2L]]]], requirement)
    })
    list(fn = name, formals = names(formals(f)), guards = guards,
         passing = lapply(names(formals(f)), function(p) passing(p, guards[[p]])))
  })
  saveRDS(plan, args[[2L]])
  cat(length(plan), "wrappers pass their frame;",
      sum(vapply(plan, function(p) length(p$guards), 1L)), "of their arguments have an R guard\n")
}

if (mode == "run") {
  length.mx_two <- function(x) 2L
  length.mx_na <- function(x) NA_integer_
  is.numeric.mx_no <- function(x) FALSE
  is.numeric.mx_yes <- function(x) TRUE
  is.numeric.mx_stop <- function(x) stop("method error")
  is.na.mx_never <- function(x) FALSE
  inputs <- alist(
    "1L" = 1L, "1" = 1, "1.5" = 1.5, "-1" = -1, "TRUE" = TRUE, "NA" = NA, "NA_integer_" = NA_integer_,
    "NA_real_" = NA_real_, "NA_character_" = NA_character_, "\"a\"" = "a", "as.raw(1)" = as.raw(1),
    "1i" = 1i, "NULL" = NULL, "1:2" = 1:2, "c(1, 2)" = c(1, 2), "c(1, 2.5)" = c(1, 2.5),
    "c(-1, 2)" = c(-1, 2), "integer(0)" = integer(0), "numeric(0)" = numeric(0),
    "character(0)" = character(0), "logical(0)" = logical(0), "c(\"a\", \"b\")" = c("a", "b"),
    "c(TRUE, NA)" = c(TRUE, NA), "list(1)" = list(1), "list()" = list(), "pairlist(1)" = pairlist(1),
    "data.frame" = data.frame(a = 1), "expression" = expression(1), "sum" = sum,
    "symbol" = quote(a), "call" = quote(a + b), "globalenv()" = globalenv(),
    "factor" = factor("a"), "Date" = as.Date("2024-01-01"), "integer Date" = structure(19723L, class = "Date"),
    "POSIXct" = as.POSIXct(0), "difftime" = as.difftime(1, units = "secs"),
    "classed double" = structure(1, class = "mx_plain"), "classed integer" = structure(1L, class = "mx_plain"),
    "classed string" = structure("a", class = "mx_plain"), "classed NA" = structure(NA, class = "mx_plain"),
    "classed NA, is.na() FALSE" = structure(NA, class = "mx_never"),
    "integer, length() 2" = structure(1L, class = "mx_two"), "double, length() NA" = structure(1, class = "mx_na"),
    "integer, not numeric" = structure(1L, class = "mx_no"), "double, not numeric" = structure(1, class = "mx_no"),
    "string, numeric" = structure("a", class = "mx_yes"), "double, method fails" = structure(1, class = "mx_stop"),
    "omitted" = , "stop()" = stop("in the argument")
  )
  answer <- function(case, k, label) {
    later <- FALSE
    values <- case$passing
    names(values) <- case$formals
    for (j in seq_along(values)[seq_along(values) > k]) {
      values[[j]] <- quote({
        later <<- TRUE
        stop("later")
      })
    }
    if (label == "omitted") {
      values[[k]] <- NULL
    } else if (label == "NULL") {
      values[k] <- list(NULL)
    } else {
      values[[k]] <- inputs[[label]]
    }
    call <- as.call(c(as.name(case$fn), values))
    env <- new.env(parent = environment())
    assign(case$fn, get(case$fn, envir = ns), envir = env)
    cond <- tryCatch({
      eval(call, env)
      NULL
    }, condition = identity)
    if (is.null(cond)) return(c("accepted", "", "", "", "", "", as.character(later)))
    field <- function(name) paste(as.character(unclass(cond)[[name]]), collapse = " ")
    c(conditionMessage(cond)[[1L]], paste(class(cond), collapse = "/"), field("kind"), field("param"),
      field("rust_type"), identical(deparse(conditionCall(cond)), deparse(call)), later)
  }
  jobs <- do.call(c, lapply(readRDS(args[[2L]]), function(case) {
    if (!exists(case$fn, envir = ns)) return(NULL)
    lapply(intersect(case$formals, names(case$guards)), function(p) list(case = case, k = match(p, case$formals)))
  }))
  run_job <- function(job) {
    out <- vapply(names(inputs), function(label) {
      setTimeLimit(elapsed = 10, transient = TRUE)
      tryCatch(answer(job$case, job$k, label), error = function(e) c(paste("not run:", conditionMessage(e)), rep("", 6L)))
    }, character(7L))
    data.frame(fn = job$case$fn, formal = job$case$formals[[job$k]], input = names(inputs),
               guards = paste(job$case$guards[[job$case$formals[[job$k]]]], collapse = "; "),
               message = out[1L, ], class = out[2L, ], kind = out[3L, ], param = out[4L, ],
               rust_type = out[5L, ], own_call = out[6L, ], later = out[7L, ], row.names = NULL)
  }
  sink(nullfile())
  results <- parallel::mclapply(jobs, run_job, mc.cores = 4L, mc.preschedule = FALSE)
  sink()
  done <- vapply(results, is.data.frame, NA)
  cat(length(jobs), "arguments;", sum(!done), "ended their process:",
      vapply(jobs[!done], function(job) job$case$fn, ""), "\n")
  results <- do.call(rbind, results[done])
  saveRDS(results, args[[3L]])
  cat(nrow(results), "calls\n")
  # A fork that exits moves the shared position in this file, so don't read on.
  quit(save = "no")
}

if (mode == "diff") {
  both <- merge(readRDS(args[[2L]]), readRDS(args[[3L]]), by = c("fn", "formal", "input"), suffixes = c(".old", ".new"))
  outcome <- function(message) ifelse(message == "accepted", "accepted", ifelse(message == "later", "later", "refused"))
  both$old <- outcome(both$message.old)
  both$new <- outcome(both$message.new)
  cat(nrow(both), "calls compared,", length(unique(both$fn)), "functions\n\n")
  cat("Outcome (old in rows, new in columns; `later`: a later argument was evaluated first)\n")
  print(table(old = both$old, new = both$new))
  refused <- both[both$old == "refused" & both$new == "refused", ]
  cat("\nRefused by both:", nrow(refused), "\n")
  for (field in c("message", "class", "kind", "param", "rust_type", "own_call", "later")) {
    cat(sprintf("  %-9s differs in %d\n", field, sum(refused[[paste0(field, ".old")]] != refused[[paste0(field, ".new")]])))
  }
  show <- function(title, rows) {
    cat("\n", title, ": ", nrow(rows), "\n", sep = "")
    if (!nrow(rows)) return(invisible())
    groups <- aggregate(fn ~ input + guards.old + message.old + message.new, rows, function(f) paste0(length(f), " (", f[[1L]], ")"))
    print(groups[order(groups$guards.old, groups$input), ], right = FALSE, row.names = FALSE)
  }
  old_width <- options(width = 400L)
  odd <- refused[refused$class.old != refused$class.new | refused$kind.old != refused$kind.new |
                   refused$param.old != refused$param.new | refused$own_call.old != refused$own_call.new |
                   refused$later.old != refused$later.new, ]
  show("Refused by both, with another class, kind, parameter, call or evaluation order", odd)
  show("Another outcome", both[both$old != both$new, ])
  show("Refused by both, in other words", refused[refused$message.old != refused$message.new, ])
  options(old_width)
}
