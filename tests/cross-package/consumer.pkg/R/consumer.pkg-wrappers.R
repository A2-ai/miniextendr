# ---- AUTO-GENERATED FILE - DO NOT EDIT ----
# miniextendr-api 0.1.0 | fnv1a-64 of the normalized lines below: 43f3df82b1f060e6
# Rebuild the package to regenerate these wrappers.
# nolint start
# nocov start

.miniextendr_namespace <- base::environment()

# Internal helper for signalling a tagged Rust condition in R.
.miniextendr_raise_condition <- function(.val, .call_default) {
  .cond <- function(.v) {
    if (inherits(.v$error, "condition")) return(.v$error)
    .msg <- .v$error
    .call <- if (isFALSE(.v$call)) NULL else if (is.null(.v$call)) .call_default else .v$call
    if (is.environment(.call)) .call <- .miniextendr_frame_call(.call)
    if (identical(.v$kind, "none_err") && is.call(.call) && isTRUE(attr(.v, ".mx_method_none", exact = TRUE))) {
      .method <- sys.parent(2L)
      if (.method > 0L && inherits(sys.function(.method), "S7_method") && identical(.call, sys.call(.method))) {
        .generic <- sys.parents()[[.method]]
        if (.generic > 0L && inherits(sys.function(.generic), "S7_generic")) .call <- sys.call(.generic)
      }
      .entry <- .call[[1L]]
      if (identical(.entry, quote(`<-`)) && length(.call) == 3L && is.call(.call[[2L]]) && is.symbol(.call[[2L]][[1L]])) {
        .entry <- paste0(as.character(.call[[2L]][[1L]]), "<-")
      }
      if (is.call(.entry) && length(.entry) == 3L && is.symbol(.entry[[1L]]) &&
          as.character(.entry[[1L]]) %in% c("$", "::", ":::")) .entry <- .entry[[3L]]
      if ((is.symbol(.entry) || is.character(.entry) && length(.entry) == 1L) && !identical(.entry, quote(.Call))) {
        .msg <- paste0("`", as.character(.entry), "()` returned no value")
      }
    }
    .class <- .v$class
    .at <- match(".miniextendr_conversion_error_class", .class)
    if (!is.na(.at)) {
      .class <- unique(append(.class[-.at], get0(".miniextendr_conversion_error_class", ifnotfound = NULL), after = .at - 1L))
    }
    .data <- .v$data
    if (is.list(.data) && !is.null(.data[[".mx_parent", exact = TRUE]])) {
      .parent <- .cond(.data[[".mx_parent", exact = TRUE]])
      .data[[".mx_parent"]] <- NULL
      .data[["parent"]] <- .parent
    }
    if (is.list(.data) && !is.null(.data[[".mx_errors", exact = TRUE]])) {
      .errors <- lapply(.data[[".mx_errors", exact = TRUE]], function(.e) {
        .e$condition <- .cond(.e$condition)
        .e
      })
      .data[[".mx_errors"]] <- NULL
      .data[["errors"]] <- .errors
    }
    .cond_fields <- function(base) {
      if (is.null(.data) || !is.list(.data) || is.null(names(.data))) {
        base
      } else {
        utils::modifyList(base, .data, keep.null = TRUE)
      }
    }
    switch(.v$kind,
      warning = structure(.cond_fields(list(message = .msg, call = .call, kind = "warning")),
        class = c(.class, "rust_warning", "simpleWarning", "warning", "condition")),
      message = structure(.cond_fields(list(message = paste0(.msg, "\n"), call = NULL, kind = "message")),
        class = c(.class, "rust_message", "simpleMessage", "message", "condition")),
      condition = structure(.cond_fields(list(message = .msg, call = .call, kind = "condition")),
        class = c(.class, "rust_condition", "simpleCondition", "condition")),
      panic = structure(list(message = .msg, call = .call, kind = "panic"),
        class = c("rust_error", "simpleError", "error", "condition")),
      structure(.cond_fields(list(message = .msg, call = .call, kind = .v$kind)),
        class = c(.class, "rust_error", "simpleError", "error", "condition")))
  }
  .c <- .cond(.val)
  switch(.val$kind,
    warning = warning(.c),
    message = message(.c),
    condition = signalCondition(.c),
    stop(.c)
  )
  invisible(NULL)
}

# Internal helper for recovering the generic call from an S3 method frame.
.miniextendr_frame_call <- function(env) {
  frames <- sys.frames()
  i <- length(frames)
  while (i > 0L && !identical(frames[[i]], env)) i <- i - 1L
  if (i == 0L) return(NULL)
  call <- sys.call(i)
  generic <- env[[".Generic"]]
  if (is.null(generic) && length(call) == 3L && identical(call[[2L]], quote(deparse.level)) && identical(call[[3L]], quote(...))) {
    bind <- if (identical(call[[1L]], quote(rbind))) base::rbind else if (identical(call[[1L]], quote(cbind))) base::cbind
    p <- sys.parents()[[i]]
    if (!is.null(bind) && p > 0L && identical(sys.function(p), bind)) {
      user <- sys.call(p)
      user[[1L]] <- call[[1L]]
      return(user)
    }
  }
  if (!is.character(generic) || length(generic) != 1L) return(call)
  if (length(call) > 1L && identical(call[[2L]], quote(`*tmp*`))) {
    call[[2L]] <- as.name(names(formals(sys.function(i)))[[1L]])
  }
  if (!endsWith(generic, "<-")) {
    call[[1L]] <- as.name(generic)
    return(call)
  }
  call$value <- NULL
  call[[1L]] <- as.name(substr(generic, 1L, nchar(generic) - 2L))
  call("<-", call, quote(value))
}

.miniextendr_value <- function(.val, .call_default) {
  if (isTRUE(attr(.val, "__rust_condition__"))) .miniextendr_raise_condition(.val, .call_default) else .val
}

# Internal helper for binding a method to its receiver.
.miniextendr_env_method <- function(self, name, methods) {
  obj <- methods[[name]]
  if (is.environment(obj)) {
    bound <- new.env(parent = emptyenv())
    for (method_name in names(obj)) {
      method <- obj[[method_name]]
      if (is.function(method)) {
        if (isTRUE(attr(method, ".__mx_instance__"))) {
          local({
            m <- method
            bound[[method_name]] <<- function(...) m(self, ...)
          })
        } else {
          bound[[method_name]] <- method
        }
      }
    }
    bound
  } else if (is.null(obj)) {
    matches <- list()
    for (ns_name in names(methods)) {
      ns <- methods[[ns_name]]
      if (is.environment(ns) && exists(name, envir = ns, inherits = FALSE)) {
        method <- ns[[name]]
        if (is.function(method)) matches[[ns_name]] <- method
      }
    }
    if (!length(matches)) return(NULL)
    if (length(matches) > 1L) {
      traits <- sort(names(matches))
      stop(errorCondition(
        sprintf("Method '%s' is provided by multiple traits (%s). Use obj$Trait to select a trait explicitly.", name, paste(traits, collapse = ", ")),
        class = "miniextendr_ambiguous_method", method = name, traits = traits,
        call = .miniextendr_frame_call(parent.frame())
      ))
    }
    m <- matches[[1L]]
    if (isTRUE(attr(m, ".__mx_instance__"))) {
      s <- self
      function(...) m(s, ...)
    } else {
      m
    }
  } else {
    environment(obj) <- list2env(list(.mx_self = self), parent = environment(obj))
    obj
  }
}

# Internal helper for reporting unused arguments in `...` without forcing them.
.miniextendr_check_dots <- function(names, n, formals, allow = character(), forward = FALSE, class = character(), call = sys.call(-1L)) {
  if (is.null(names)) names <- character(n)
  names[is.na(names)] <- ""
  unnamed <- !nzchar(names)
  bad <- !unnamed & !(names %in% allow)
  if (!forward) bad <- bad | (unnamed & cumsum(unnamed) > length(setdiff(allow, names)))
  bad <- which(bad)
  if (!length(bad)) return(invisible())
  if (is.environment(call)) call <- .miniextendr_frame_call(call)
  candidates <- c(formals, allow)
  distance <- function(a, b) {
    a <- strsplit(a, "", fixed = TRUE)[[1L]]
    b <- strsplit(b, "", fixed = TRUE)[[1L]]
    d <- matrix(0L, length(a) + 1L, length(b) + 1L)
    d[, 1L] <- seq.int(0L, length(a))
    d[1L, ] <- seq.int(0L, length(b))
    for (i in seq_along(a)) for (j in seq_along(b)) {
      d[i + 1L, j + 1L] <- min(d[i, j + 1L] + 1L, d[i + 1L, j] + 1L, d[i, j] + (a[[i]] != b[[j]]))
      if (i > 1L && j > 1L && a[[i]] == b[[j - 1L]] && a[[i - 1L]] == b[[j]]) {
        d[i + 1L, j + 1L] <- min(d[i + 1L, j + 1L], d[i - 1L, j - 1L] + 1L)
      }
    }
    d[[length(a) + 1L, length(b) + 1L]]
  }
  suggest <- function(name) {
    if (!nzchar(name) || !length(candidates)) return(NA_character_)
    prefixed <- candidates[startsWith(candidates, name)]
    if (length(prefixed) == 1L) return(prefixed)
    edits <- vapply(candidates, distance, 0L, b = name, USE.NAMES = FALSE)
    best <- which(edits == min(edits) & edits <= max(1L, nchar(name) %/% 3L) & edits < nchar(name))
    if (length(best)) candidates[[best[[1L]]]] else NA_character_
  }
  unnamed <- !nzchar(names[bad])
  argument <- ifelse(unnamed, paste0("..", bad), names[bad])
  suggestion <- vapply(names[bad], suggest, "", USE.NAMES = FALSE)
  what <- sprintf("'%s'%s", argument, ifelse(unnamed, " (unnamed)", ""))
  hint <- !is.na(suggestion)
  what[hint] <- sprintf("%s (did you mean '%s'?)", what[hint], suggestion[hint])
  message <- sprintf("unused argument%s %s", if (length(bad) > 1L) "s" else "", paste(what, collapse = ", "))
  stop(structure(
    list(message = message, call = call, kind = "conversion", param = "...", argument = argument, suggestion = suggestion),
    class = unique(c(class, "miniextendr_error_unused_argument", .miniextendr_conversion_error_class, "rust_error", "simpleError", "error", "condition"))
  ))
}

# Internal helper for raising a type or value error on a named argument.
.miniextendr_arg_error <- function(param, what, call = sys.call(-1L), message = NULL, index = NULL, label = NULL) {
  if (is.null(message)) message <- if (is.null(label)) sprintf("'%s' %s", param, what) else sprintf("%s %s", label, what)
  if (is.environment(call)) call <- .miniextendr_frame_call(call)
  fields <- list(message = message, call = call, kind = "conversion", param = param)
  if (length(index)) fields$index <- unname(index)
  stop(structure(
    fields,
    class = c(.miniextendr_conversion_error_class, "rust_error", "simpleError", "error", "condition")
  ))
}

# Package classes prepended to argument errors.
.miniextendr_conversion_error_class <- c("consumer_error_argument", "consumer_error")

# Generated from Rust impl `DoubleCounter` (lib.rs:85:6)
#' @title DoubleCounter Class
#' @name DoubleCounter
#' @rdname DoubleCounter
#' @export
DoubleCounter <- new.env(parent = emptyenv())

# DoubleCounter::create (lib.rs:86:8)
#' @name DoubleCounter$new
#' @rdname DoubleCounter
DoubleCounter$new <- function(initial) {
  if (!is.integer(initial)) .miniextendr_arg_error("initial", "must be integer")
  if (!isTRUE(length(initial) == 1L)) .miniextendr_arg_error("initial", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__create, .call = sys.call(), initial)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  self <- .val
  class(self) <- "DoubleCounter"
  self
}

# DoubleCounter::get_value (lib.rs:91:8)
#' @description \code{DoubleCounter$get_value()}: Get the current value (inherent method)
#' @name DoubleCounter$get_value
#' @rdname DoubleCounter
DoubleCounter$get_value <- function() {
  .val <- .Call(C_consumer_pkg_DoubleCounter__get_value, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# DoubleCounter::create (lib.rs:86:8)
#' @description \code{DoubleCounter$create()}: `DoubleCounter$create()` is another name for the constructor `DoubleCounter$new()`.
#' @name DoubleCounter$create
#' @rdname DoubleCounter
DoubleCounter$create <- function(initial) {
  if (!is.integer(initial)) .miniextendr_arg_error("initial", "must be integer")
  if (!isTRUE(length(initial) == 1L)) .miniextendr_arg_error("initial", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__create, .call = sys.call(), initial)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  class(.val) <- "DoubleCounter"
  .val
}

#' @rdname DoubleCounter
#' @param self The object instance.
#' @param name Method name for dispatch.
#' @export
`$.DoubleCounter` <- function(self, name) {
  .miniextendr_env_method(self, name, DoubleCounter)
}
#' @rdname DoubleCounter
#' @param ... Refused: `[[` takes one name.
#' @param exact Ignored: names match exactly.
#' @export
`[[.DoubleCounter` <- function(self, name, ..., exact = TRUE) {
  if (...length()) .miniextendr_check_dots(...names(), ...length(), c("self", "name", "exact"), call = environment())
  .miniextendr_env_method(self, name, DoubleCounter)
}

# Generated from Rust fn `passthrough_ptr` (lib.rs:30:8)
#' @title passthrough_ptr
#' @description Pass an ExternalPtr through consumer without knowing its type.
#' This tests that ExternalPtr can cross package boundaries as opaque SEXP.
#' @param ptr An ExternalPtr from any package
#' @return The same ExternalPtr (pass-through)
#' @export
passthrough_ptr <- function(ptr) {
  .val <- .Call(C_consumer_pkg_passthrough_ptr, .call = sys.call(), ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `is_external_ptr` (lib.rs:39:8)
#' @title is_external_ptr
#' @description Check if a SEXP is an ExternalPtr (type-agnostic check)
#' @param sexp Any R object
#' @return TRUE if it's an ExternalPtr
#' @export
is_external_ptr <- function(sexp) {
  .val <- .Call(C_consumer_pkg_is_external_ptr, .call = sys.call(), sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `consumer_get_class` (lib.rs:49:8)
#' @title consumer_get_class
#' @description Get class of any R object (for cross-package testing)
#' @param x Any R object
#' @return Character vector of class names
#' @export
consumer_get_class <- function(x) {
  .val <- .Call(C_consumer_pkg_consumer_get_class, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `has_class` (lib.rs:59:8)
#' @title has_class
#' @description Check if an object has a specific class
#' @param x Any R object
#' @param class_name Class name to check for
#' @return TRUE if object has the specified class
#' @export
has_class <- function(x, class_name) {
  if (!is.character(class_name)) .miniextendr_arg_error("class_name", "must be character")
  if (!isTRUE(length(class_name) == 1L)) .miniextendr_arg_error("class_name", "must have length 1")
  .val <- .Call(C_consumer_pkg_has_class, .call = sys.call(), x, class_name)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `new_double_counter` (lib.rs:185:8)
#' @title new_double_counter
#' @description Create a new DoubleCounter (consumer's own Counter implementation)
#' DoubleCounter increments by 2, demonstrating a different implementation.
#' @param initial Initial counter value
#' @return An external pointer to the wrapped DoubleCounter
#' @export
new_double_counter <- function(initial) {
  if (!is.integer(initial)) .miniextendr_arg_error("initial", "must be integer")
  if (!isTRUE(length(initial) == 1L)) .miniextendr_arg_error("initial", "must have length 1")
  .val <- .Call(C_consumer_pkg_new_double_counter, .call = sys.call(), initial)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `increment_twice` (lib.rs:200:8)
#' @title increment_twice
#' @description Increment a counter twice (generic over Counter trait)
#' This function works with Counter objects from ANY package.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @return The counter's value after incrementing twice
#' @export
increment_twice <- function(counter_sexp) {
  .val <- .Call(C_consumer_pkg_increment_twice, .call = sys.call(), counter_sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `add_and_get` (lib.rs:213:8)
#' @title add_and_get
#' @description Add a value to a counter and return the new value
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param n Value to add
#' @return The counter's value after adding n
#' @export
add_and_get <- function(counter_sexp, n) {
  if (!is.integer(n)) .miniextendr_arg_error("n", "must be integer")
  if (!isTRUE(length(n) == 1L)) .miniextendr_arg_error("n", "must have length 1")
  .val <- .Call(C_consumer_pkg_add_and_get, .call = sys.call(), counter_sexp, n)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `peek_value` (lib.rs:224:8)
#' @title peek_value
#' @description Get value without modifying (uses immutable reference)
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @return The counter's current value
#' @export
peek_value <- function(counter_sexp) {
  .val <- .Call(C_consumer_pkg_peek_value, .call = sys.call(), counter_sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `counter_add_raw` (lib.rs:236:8)
#' @title counter_add_raw
#' @description Call `Counter::add` through the vtable with an R value, as a caller that
#' skips the View would: nothing converts the argument on this side, so the
#' implementing package's shim converts whatever it is given.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param n Any R value, passed to the shim as is
#' @export
counter_add_raw <- function(counter_sexp, n) {
  .val <- .Call(C_consumer_pkg_counter_add_raw, .call = sys.call(), counter_sexp, n)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `add_around` (lib.rs:261:8)
#' @title add_around
#' @description Call `CallsBack::add_around` through the View
#'
#' The implementing package calls `f()` while it holds the object mutably, so
#' a callback that reaches the same object gets a
#' `miniextendr_borrow_conflict` error.
#' @param obj An ExternalPtr to any type implementing CallsBack
#' @param f An R function of no arguments
#' @return The object's value after the call
#' @export
add_around <- function(obj, f) {
  .val <- .Call(C_consumer_pkg_add_around, .call = sys.call(), obj, f)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `weigh` (lib.rs:275:8)
#' @title weigh
#' @description Call `Weighs::weigh` through the View
#'
#' The View takes the weight as its R object; the implementing package
#' converts it and borrows it for the call (#2134).
#' @param obj An ExternalPtr to any type implementing Weighs
#' @param weight A weight the implementing package made
#' @return The object's value plus the weight's
#' @export
weigh <- function(obj, weight) {
  .val <- .Call(C_consumer_pkg_weigh, .call = sys.call(), obj, weight)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `load_weight` (lib.rs:288:8)
#' @title load_weight
#' @description Call `Weighs::load` through the View
#'
#' The implementing package holds the weight mutably for the call.
#' @param obj An ExternalPtr to any type implementing Weighs
#' @param weight A weight the implementing package made
#' @return NULL, invisibly
#' @export
load_weight <- function(obj, weight) {
  .val <- .Call(C_consumer_pkg_load_weight, .call = sys.call(), obj, weight)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `count_dots` (lib.rs:301:8)
#' @title count_dots
#' @description Call `Weighs::count_dots` through the View
#'
#' The View passes the dots as their list.
#' @param obj An ExternalPtr to any type implementing Weighs
#' @param ... Any arguments
#' @return How many arguments the dots hold
#' @export
count_dots <- function(obj, ...) {
  .val <- .Call(C_consumer_pkg_count_dots, .call = sys.call(), obj, list(...))
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `frame_drops` (lib.rs:324:8)
#' @title frame_drops
#' @description How many values the `*_holding` functions kept around a View call have
#' dropped
#' @return An integer count
#' @export
frame_drops <- function() {
  .val <- .Call(C_consumer_pkg_frame_drops, .call = sys.call())
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `add_around_holding` (lib.rs:337:8)
#' @title add_around_holding
#' @description `add_around` with a value in this frame across the View call
#'
#' An R exit leaving the implementing package's shim (an error or a restart
#' from `f`) unwinds this frame, so the value drops.
#' @param obj An ExternalPtr to any type implementing CallsBack
#' @param f An R function of no arguments
#' @return The object's value after the call
#' @export
add_around_holding <- function(obj, f) {
  .val <- .Call(C_consumer_pkg_add_around_holding, .call = sys.call(), obj, f)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `warn_and_add_holding` (lib.rs:351:8)
#' @title warn_and_add_holding
#' @description `CallsBack::warn_and_add` with a value in this frame across the View call
#'
#' A `tryCatch(warning = )` around the call leaves the implementing
#' package's shim as it signals the warning, which unwinds this frame.
#' @param obj An ExternalPtr to any type implementing CallsBack
#' @return The object's value after the call
#' @export
warn_and_add_holding <- function(obj) {
  .val <- .Call(C_consumer_pkg_warn_and_add_holding, .call = sys.call(), obj)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `is_counter` (lib.rs:362:8)
#' @title is_counter
#' @description Check if an object implements the Counter trait
#' @param sexp Any R object
#' @return TRUE if the object implements Counter trait
#' @export
is_counter <- function(sexp) {
  .val <- .Call(C_consumer_pkg_is_counter, .call = sys.call(), sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `view_value_after_gc` (lib.rs:375:8)
#' @title view_value_after_gc
#' @description Make a Counter, keep it only through a View, collect, then read the View
#'
#' The factory's result is reachable from nothing in R, so once the stack
#' roots used to build the View end, the View's own root is the only one.
#' A full collection then finalizes the Counter unless the View keeps it.
#' @param make_counter A function of no arguments that returns a Counter
#' @return The counter's value, or `NA` if the collection finalized it
#' @export
view_value_after_gc <- function(make_counter) {
  .val <- .Call(C_consumer_pkg_view_value_after_gc, .call = sys.call(), make_counter)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `tagged_add_and_read` (lib.rs:418:8)
#' @title tagged_add_and_read
#' @description Add a label through a `Tagged` View, collect, then read the labels back
#'
#' The View passes the owner it roots to the implementing package's
#' owner-receiver methods, which reach the labels in that owner's sidecar.
#' @param obj An object implementing Tagged, from any package
#' @param label The label to add
#' @return The labels after the addition
#' @export
tagged_add_and_read <- function(obj, label) {
  if (!is.character(label)) .miniextendr_arg_error("label", "must be character")
  if (!isTRUE(length(label) == 1L)) .miniextendr_arg_error("label", "must have length 1")
  .val <- .Call(C_consumer_pkg_tagged_add_and_read, .call = sys.call(), obj, label)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `reset_and_check` (lib.rs:435:8)
#' @title reset_and_check
#' @description Reset an object and check if it's in default state
#' This function works with Resettable objects from ANY package.
#' @param sexp An ExternalPtr to any type implementing Resettable
#' @return TRUE if the object is in default state after reset
#' @export
reset_and_check <- function(sexp) {
  .val <- .Call(C_consumer_pkg_reset_and_check, .call = sys.call(), sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `check_is_default` (lib.rs:446:8)
#' @title check_is_default
#' @description Check if an object is in its default state (without resetting)
#' @param sexp An ExternalPtr to any type implementing Resettable
#' @return TRUE if the object is in default state
#' @export
check_is_default <- function(sexp) {
  .val <- .Call(C_consumer_pkg_check_is_default, .call = sys.call(), sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `is_resettable` (lib.rs:456:8)
#' @title is_resettable
#' @description Check if an object implements the Resettable trait
#' @param sexp Any R object
#' @return TRUE if the object implements Resettable trait
#' @export
is_resettable <- function(sexp) {
  .val <- .Call(C_consumer_pkg_is_resettable, .call = sys.call(), sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `increment_then_reset` (lib.rs:469:8)
#' @title increment_then_reset
#' @description Increment a Counter twice, then reset it via Resettable, return is_default
#' Tests combined trait usage on the same object across packages.
#' @param sexp An ExternalPtr to a type implementing BOTH Counter and Resettable
#' @return TRUE if the object is in default state after increment+reset
#' @export
increment_then_reset <- function(sexp) {
  .val <- .Call(C_consumer_pkg_increment_then_reset, .call = sys.call(), sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `get_reset_get` (lib.rs:487:8)
#' @title get_reset_get
#' @description Get the value of a Counter, reset it, then get the value again
#' Returns the value after reset.
#' @param sexp An ExternalPtr to a type implementing BOTH Counter and Resettable
#' @return The counter value after reset
#' @export
get_reset_get <- function(sexp) {
  .val <- .Call(C_consumer_pkg_get_reset_get, .call = sys.call(), sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `debug_consumer_tag_resettable` (lib.rs:500:8)
#' @title debug_consumer_tag_resettable
#' @description Debug: Get TAG_Resettable as hex string
#' @export
debug_consumer_tag_resettable <- function() {
  .val <- .Call(C_consumer_pkg_debug_consumer_tag_resettable, .call = sys.call())
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `counter_panic_plain` (lib.rs:514:8)
#' @title counter_panic_plain
#' @description Call panic_plain() on any Counter object via trait dispatch.
#'
#' Used by spike tests to verify rust_error class layering across the
#' trait-ABI boundary.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @export
counter_panic_plain <- function(counter_sexp) {
  .val <- .Call(C_consumer_pkg_counter_panic_plain, .call = sys.call(), counter_sexp)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_error_with_class` (lib.rs:527:8)
#' @title counter_error_with_class
#' @description Call error_with_class() on any Counter object via trait dispatch.
#'
#' Used by spike tests to verify user-class layering across the trait-ABI
#' boundary.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param class_name The class name to use with error!()
#' @export
counter_error_with_class <- function(counter_sexp, class_name) {
  if (!is.character(class_name)) .miniextendr_arg_error("class_name", "must be character")
  if (!isTRUE(length(class_name) == 1L)) .miniextendr_arg_error("class_name", "must have length 1")
  .val <- .Call(C_consumer_pkg_counter_error_with_class, .call = sys.call(), counter_sexp, class_name)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_error` (lib.rs:541:8)
#' @title counter_raise_error
#' @description Raise a bare error!() through a Counter trait method via trait dispatch.
#'
#' Verifies that a producer-side `error!()` round-trips to `rust_error` /
#' `e$kind == "error"` across the trait-ABI boundary, matching the in-process
#' matrix's free-fn / R6 error rows.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param msg The error message
#' @export
counter_raise_error <- function(counter_sexp, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_counter_raise_error, .call = sys.call(), counter_sexp, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_warning` (lib.rs:555:8)
#' @title counter_raise_warning
#' @description Raise a warning!() through a Counter trait method via trait dispatch.
#'
#' Verifies that a producer-side `warning!()` round-trips to `rust_warning` /
#' `e$kind == "warning"` across the trait-ABI boundary, matching the in-process
#' matrix's R6/S3/S4/S7 warning rows.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param msg The warning message
#' @export
counter_raise_warning <- function(counter_sexp, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_counter_raise_warning, .call = sys.call(), counter_sexp, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_warning_without_call` (lib.rs:571:8)
#' @title counter_raise_warning_without_call
#' @description Raise a call-less warning!() through a Counter trait method via trait
#' dispatch.
#'
#' Verifies that the producer's `warning!(call = none, ...)` keeps no call
#' across the trait-ABI boundary: the "no call" marker in the tagged value's
#' call slot survives the re-panic, so the consumer's wrapper does not attach
#' its own call (#1725).
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param msg The warning message
#' @export
counter_raise_warning_without_call <- function(counter_sexp, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_counter_raise_warning_without_call, .call = sys.call(), counter_sexp, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_warning_with_call` (lib.rs:587:8)
#' @title counter_raise_warning_with_call
#' @description Raise a warning!() with a given call through a Counter trait method via
#' trait dispatch.
#'
#' Verifies that the producer's `warning!(call = <expr>, ...)` keeps its call
#' across the trait-ABI boundary: the call in the tagged value's call slot is
#' read back as the given call and survives the re-panic, so the consumer's
#' wrapper reports it, not its own call (#1852).
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param msg The warning message
#' @export
counter_raise_warning_with_call <- function(counter_sexp, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_counter_raise_warning_with_call, .call = sys.call(), counter_sexp, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_arg_error` (lib.rs:602:8)
#' @title counter_raise_arg_error
#' @description Raise an arg_error!() through a Counter trait method via trait dispatch.
#'
#' Verifies that a producer-side `arg_error!()` reaches the consumer as an
#' argument error: `e$kind == "conversion"`, `e$param`, the consumer wrapper's
#' call, and the implementing package's `conversion_error_class`, as from that
#' package's own wrapper for the method.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param mode The value reported as a bad `mode` argument
#' @export
counter_raise_arg_error <- function(counter_sexp, mode) {
  if (!is.character(mode)) .miniextendr_arg_error("mode", "must be character")
  if (!isTRUE(length(mode) == 1L)) .miniextendr_arg_error("mode", "must have length 1")
  .val <- .Call(C_consumer_pkg_counter_raise_arg_error, .call = sys.call(), counter_sexp, mode)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_message` (lib.rs:616:8)
#' @title counter_raise_message
#' @description Raise a message!() through a Counter trait method via trait dispatch.
#'
#' Verifies that a producer-side `message!()` round-trips to `rust_message` /
#' `e$kind == "message"` across the trait-ABI boundary, matching the in-process
#' matrix's message rows.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param msg The message body
#' @export
counter_raise_message <- function(counter_sexp, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_counter_raise_message, .call = sys.call(), counter_sexp, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_condition_classed` (lib.rs:632:8)
#' @title counter_raise_condition_classed
#' @description Raise a classed condition!() through a Counter trait method via trait
#' dispatch.
#'
#' Verifies that a producer-side `condition!(class = …)` is catchable by the
#' user class and round-trips to `e$kind == "condition"` across the trait-ABI
#' boundary, matching the in-process matrix's condition!() rows.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @param class_name The class name to use with condition!()
#' @param msg The condition message
#' @export
counter_raise_condition_classed <- function(counter_sexp, class_name, msg) {
  if (!is.character(class_name)) .miniextendr_arg_error("class_name", "must be character")
  if (!isTRUE(length(class_name) == 1L)) .miniextendr_arg_error("class_name", "must have length 1")
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_counter_raise_condition_classed, .call = sys.call(), counter_sexp, class_name, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_error_with_data` (lib.rs:650:8)
#' @title counter_raise_error_with_data
#' @description Raise an error!() with structured `data =` fields through a Counter trait
#' method via trait dispatch.
#'
#' Exercises the `from_tagged_sexp` slot 4 round-trip path (issue #996 path-1):
#' producer raises `error!(class = "data_bearing_error", data = [...], "msg")`,
#' the vtable shim returns a tagged SEXP, `repanic_if_rust_error` reconstructs
#' the `RCondition` (including data), and the consumer's `with_r_unwind_protect`
#' guard re-emits a new tagged SEXP with the data intact.
#'
#' R handlers can then access `e$field_a`, `e$field_b`, `e$flag`, `e$score`.
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @export
counter_raise_error_with_data <- function(counter_sexp) {
  .val <- .Call(C_consumer_pkg_counter_raise_error_with_data, .call = sys.call(), counter_sexp)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `counter_raise_error_with_parents` (lib.rs:660:8)
#' @title counter_raise_error_with_parents
#' @description Call `raise_error_with_parents` on any Counter
#' @param counter_sexp An ExternalPtr to any type implementing Counter
#' @export
counter_raise_error_with_parents <- function(counter_sexp) {
  .val <- .Call(C_consumer_pkg_counter_raise_error_with_parents, .call = sys.call(), counter_sexp)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.val)
}

# Generated from Rust fn `consumer_greet` (lib.rs:674:8)
#' @title consumer_greet
#' @description Greet with a message demonstrating consumer package is working
#' @param name Name to greet
#' @return A greeting string
#' @export
consumer_greet <- function(name) {
  if (!is.character(name)) .miniextendr_arg_error("name", "must be character")
  if (!isTRUE(length(name) == 1L)) .miniextendr_arg_error("name", "must have length 1")
  .val <- .Call(C_consumer_pkg_consumer_greet, .call = sys.call(), name)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `consumer_magic_number` (lib.rs:682:8)
#' @title consumer_magic_number
#' @description Return a constant to verify the package is loaded
#' @return The number 42
#' @export
consumer_magic_number <- function() {
  .val <- .Call(C_consumer_pkg_consumer_magic_number, .call = sys.call())
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `debug_consumer_tag_counter` (lib.rs:689:8)
#' @title debug_consumer_tag_counter
#' @description Debug: Get TAG_Counter as hex string
#' @export
debug_consumer_tag_counter <- function() {
  .val <- .Call(C_consumer_pkg_debug_consumer_tag_counter, .call = sys.call())
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `inherited_values` (lib.rs:699:8)
#' @title inherited_values
#' @description Call an inherited generic default through the producer's ABI callback.
#' @param object A producer SimpleCounter pointer.
#' @param values An integer vector to pass to the default method.
#' @return The integer vector returned by the producer.
#' @export
inherited_values <- function(object, values) {
  .val <- .Call(C_consumer_pkg_inherited_values, .call = sys.call(), object, values)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `view_capture` (lib.rs:718:8)
#' @description Forward both kinds of unevaluated argument and a later allocating
#' conversion through the View (#1839).
#' @noRd
view_capture <- function(obj, cond, tidy, environment) {
  if (!is.logical(environment)) .miniextendr_arg_error("environment", "must be logical")
  if (!isTRUE(length(environment) == 1L)) .miniextendr_arg_error("environment", "must have length 1")
  .val <- .Call(C_consumer_pkg_view_capture, .call = sys.call(), obj, if (missing(cond)) quote(expr=) else list(substitute(cond), parent.frame()), if (missing(tidy)) quote(expr=) else rlang::enquo(tidy), environment)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust impl `Counter` for `DoubleCounter` (lib.rs:97:18)
# Trait methods and consts for DoubleCounter implementing Counter
# Generated by #[miniextendr] impl Counter for DoubleCounter

DoubleCounter$Counter <- new.env(parent = emptyenv())

#' @description \code{DoubleCounter$Counter$value()}: Get the current counter value.
#' @name DoubleCounter$Counter$value
#' @rdname DoubleCounter
DoubleCounter$Counter$value <- function(.mx_self) {
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__value, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(DoubleCounter$Counter$value, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$increment()}: Increment the counter by its default step.
#' @name DoubleCounter$Counter$increment
#' @rdname DoubleCounter
DoubleCounter$Counter$increment <- function(.mx_self) {
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__increment, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$increment, ".__mx_instance__") <- TRUE

#' @description Arguments of \code{DoubleCounter$Counter$add()}:
#'
#' \describe{
#'   \item{\code{n}}{The amount to add.}
#' }
#' @name DoubleCounter$Counter$add
#' @rdname DoubleCounter
DoubleCounter$Counter$add <- function(.mx_self, n) {
  if (!is.integer(n)) .miniextendr_arg_error("n", "must be integer")
  if (!isTRUE(length(n) == 1L)) .miniextendr_arg_error("n", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__add, .call = sys.call(), .mx_self, n)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$add, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$panic_plain()}: Panic with a plain message — used by spike tests to verify rust_error class.
#' @name DoubleCounter$Counter$panic_plain
#' @rdname DoubleCounter
DoubleCounter$Counter$panic_plain <- function(.mx_self) {
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__panic_plain, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$panic_plain, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$error_with_class()}: Panic with a custom class via error!() — used to verify user-class layering.
#' @name DoubleCounter$Counter$error_with_class
#' @rdname DoubleCounter
DoubleCounter$Counter$error_with_class <- function(.mx_self, class_name) {
  if (!is.character(class_name)) .miniextendr_arg_error("class_name", "must be character")
  if (!isTRUE(length(class_name) == 1L)) .miniextendr_arg_error("class_name", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__error_with_class, .call = sys.call(), .mx_self, class_name)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$error_with_class, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_error()}: Raise a bare `error!()` (no user class) — verifies `rust_error` layering
#' and `e$kind == "error"` across the trait-ABI boundary.
#' @name DoubleCounter$Counter$raise_error
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_error <- function(.mx_self, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_error, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_error, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_warning()}: Raise a `warning!()` — verifies `rust_warning` layering and
#' `e$kind == "warning"` across the trait-ABI boundary.
#' @name DoubleCounter$Counter$raise_warning
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_warning <- function(.mx_self, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_warning, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_warning, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_warning_without_call()}: Raise a `warning!(call = none, ...)` — verifies that the "no call"
#' marker survives the trait-ABI re-panic, so the consumer's warning has
#' `conditionCall() = NULL` (#1725).
#' @name DoubleCounter$Counter$raise_warning_without_call
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_warning_without_call <- function(.mx_self, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_warning_without_call, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_warning_without_call, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_warning_with_call()}: Raise a `warning!(call = <expr>, ...)` with the call
#' `x$table <- value` — verifies that a given call survives the
#' trait-ABI re-panic, so the consumer's warning reports it instead of
#' the consumer's own call (#1852).
#' @name DoubleCounter$Counter$raise_warning_with_call
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_warning_with_call <- function(.mx_self, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_warning_with_call, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_warning_with_call, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_message()}: Raise a `message!()` — verifies `rust_message` layering and
#' `e$kind == "message"` across the trait-ABI boundary.
#' @name DoubleCounter$Counter$raise_message
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_message <- function(.mx_self, msg) {
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_message, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_message, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_condition_classed()}: Raise a classed `condition!()` — verifies the custom class is catchable
#' and `e$kind == "condition"` across the trait-ABI boundary.
#' @name DoubleCounter$Counter$raise_condition_classed
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_condition_classed <- function(.mx_self, class_name, msg) {
  if (!is.character(class_name)) .miniextendr_arg_error("class_name", "must be character")
  if (!isTRUE(length(class_name) == 1L)) .miniextendr_arg_error("class_name", "must have length 1")
  if (!is.character(msg)) .miniextendr_arg_error("msg", "must be character")
  if (!isTRUE(length(msg) == 1L)) .miniextendr_arg_error("msg", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_condition_classed, .call = sys.call(), .mx_self, class_name, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_condition_classed, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_error_with_data()}: Raise an `error!()` with structured `data =` fields — verifies that
#' `ConditionData` survives the trait-ABI vtable re-panic path
#' (`from_tagged_sexp` slot 4 round-trip, issue #996 path-1).
#' @name DoubleCounter$Counter$raise_error_with_data
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_error_with_data <- function(.mx_self) {
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_error_with_data, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_error_with_data, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_arg_error()}: Raise an `arg_error!()` for argument `mode` — verifies that the
#' argument error keeps `e$kind == "conversion"` and `e$param` across the
#' trait-ABI boundary and takes the implementing package's
#' `conversion_error_class`, whichever package calls it.
#' @name DoubleCounter$Counter$raise_arg_error
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_arg_error <- function(.mx_self, mode) {
  if (!is.character(mode)) .miniextendr_arg_error("mode", "must be character")
  if (!isTRUE(length(mode) == 1L)) .miniextendr_arg_error("mode", "must have length 1")
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_arg_error, .call = sys.call(), .mx_self, mode)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_arg_error, ".__mx_instance__") <- TRUE

#' @description \code{DoubleCounter$Counter$raise_error_with_parents()}: Raise an error whose cause is a Rust condition with its own call,
#' whose own cause is the condition R raised: verifies that both kinds of
#' cause (`e$parent`, #1874) survive the trait-ABI re-panic, the given
#' call included.
#' @name DoubleCounter$Counter$raise_error_with_parents
#' @rdname DoubleCounter
DoubleCounter$Counter$raise_error_with_parents <- function(.mx_self) {
  .val <- .Call(C_consumer_pkg_DoubleCounter__Counter__raise_error_with_parents, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(DoubleCounter$Counter$raise_error_with_parents, ".__mx_instance__") <- TRUE

# nocov end
# nolint end
