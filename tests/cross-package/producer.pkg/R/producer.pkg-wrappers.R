# ---- AUTO-GENERATED FILE - DO NOT EDIT ----
# miniextendr-api 0.1.0 | fnv1a-64 of the normalized lines below: a93b1ac60911abdb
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

# Internal helper for resolving the call supplied to a wrapper.
.miniextendr_caller_call <- function(call = NULL, own = FALSE) {
  wrapper <- sys.parent(1L)
  if (is.environment(call)) {
    frames <- sys.frames()
    i <- match(TRUE, vapply(frames, identical, NA, call))
    if (!is.na(i) && typeof(sys.function(i)) == "closure") return(sys.call(i))
  } else if (is.call(call)) {
    return(call)
  } else if (!is.null(call)) {
    .miniextendr_arg_error(".call", "must be NULL, an environment or a call", sys.call(wrapper))
  }
  if (!own) {
    parent <- sys.parent(2L)
    if (parent > 0L && typeof(sys.function(parent)) == "closure") return(sys.call(parent))
  }
  call <- sys.call(wrapper)
  call$.call <- NULL
  call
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

# Internal helper for matching one choice and attributing errors to the wrapper.
.miniextendr_match_arg <- function(arg, choices, arg_name, call = sys.call(-1L), aliases = NULL, listed = "", label = NULL) {
  if (is.null(arg)) return(choices[[1L]])
  if (is.factor(arg)) arg <- as.character(arg)
  if (!is.character(arg)) .miniextendr_arg_error(arg_name, if (is.atomic(arg) && anyNA(arg)) "must not be NA" else "must be NULL or a character vector", call, label = label)
  if (identical(arg, choices)) return(arg[[1L]])
  if (length(arg) != 1L) .miniextendr_arg_error(arg_name, if (anyNA(arg) && !pmatch(NA_character_, choices, nomatch = 0L)) "must not be NA" else "must be of length 1", call, label = label)
  if (!is.null(aliases) && !is.na(a <- match(arg, names(aliases)))) return(aliases[[a]])
  i <- pmatch(arg, choices, nomatch = 0L, duplicates.ok = TRUE)
  if (is.na(i) || i == 0L) {
    if (is.na(arg)) .miniextendr_arg_error(arg_name, "must not be NA", call, label = label)
    .miniextendr_arg_error(arg_name, sprintf("should be one of %s%s", paste(dQuote(choices, FALSE), collapse = ", "), listed), call, label = label)
  }
  choices[[i]]
}

# Package classes prepended to argument errors.
.miniextendr_conversion_error_class <- c("producer_error_argument", "producer_error")

# Generated from Rust impl `SharedData` (lib.rs:46:6)
#' @rdname SharedData
#' @title SharedData (Env-style)
#' @name SharedData
#' @description A point with label using Env-style class system.
#' @source Generated by miniextendr from Rust type `SharedData`
#' @export
SharedData <- new.env(parent = emptyenv())

# SharedData::create (lib.rs:48:8)
#' @description \code{SharedData$new()}: Create a new SharedData
#' @name SharedData$new
#' @rdname SharedData
#' @source Generated by miniextendr from `SharedData::create`
SharedData$new <- function(x, y, label) {
  .val <- .Call(C_producer_pkg_SharedData__create, .call = sys.call(), x, y, label)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  self <- .val
  class(self) <- "SharedData"
  self
}

# SharedData::get_x (lib.rs:53:8)
#' @description \code{SharedData$get_x()}: Get the x coordinate
#' @name SharedData$get_x
#' @rdname SharedData
#' @source Generated by miniextendr from `SharedData::get_x`
SharedData$get_x <- function() {
  .val <- .Call(C_producer_pkg_SharedData__get_x, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# SharedData::get_y (lib.rs:58:8)
#' @description \code{SharedData$get_y()}: Get the y coordinate
#' @name SharedData$get_y
#' @rdname SharedData
#' @source Generated by miniextendr from `SharedData::get_y`
SharedData$get_y <- function() {
  .val <- .Call(C_producer_pkg_SharedData__get_y, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# SharedData::get_label (lib.rs:63:8)
#' @description \code{SharedData$get_label()}: Get the label
#' @name SharedData$get_label
#' @rdname SharedData
#' @source Generated by miniextendr from `SharedData::get_label`
SharedData$get_label <- function() {
  .val <- .Call(C_producer_pkg_SharedData__get_label, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# SharedData::create (lib.rs:48:8)
#' @description \code{SharedData$create()}: `SharedData$create()` is another name for the constructor `SharedData$new()`.
#' @name SharedData$create
#' @rdname SharedData
#' @source Generated by miniextendr from `SharedData::create`
SharedData$create <- function(x, y, label) {
  .val <- .Call(C_producer_pkg_SharedData__create, .call = sys.call(), x, y, label)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  class(.val) <- "SharedData"
  .val
}

#' @rdname SharedData
#' @param self The object instance.
#' @param name Method name for dispatch.
#' @export
`$.SharedData` <- function(self, name) {
  .miniextendr_env_method(self, name, SharedData)
}
#' @rdname SharedData
#' @param ... Refused: `[[` takes one name.
#' @param exact Ignored: names match exactly.
#' @export
`[[.SharedData` <- function(self, name, ..., exact = TRUE) {
  if (...length()) .miniextendr_check_dots(...names(), ...length(), c("self", "name", "exact"), call = environment())
  .miniextendr_env_method(self, name, SharedData)
}

# Generated from Rust impl `EnvPoint` (lib.rs:79:6)
#' @rdname EnvPoint
#' @title EnvPoint (Env-style)
#' @name EnvPoint
#' @description A 2D point using the default Env-style class system.
#' @source Generated by miniextendr from Rust type `EnvPoint`
#' @export
EnvPoint <- new.env(parent = emptyenv())

# EnvPoint::new (lib.rs:81:8)
#' @description \code{EnvPoint$new()}: Create a new point
#' @name EnvPoint$new
#' @rdname EnvPoint
#' @source Generated by miniextendr from `EnvPoint::new`
EnvPoint$new <- function(x, y) {
  .val <- .Call(C_producer_pkg_EnvPoint__new, .call = sys.call(), x, y)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  self <- .val
  class(self) <- "EnvPoint"
  self
}

# EnvPoint::x (lib.rs:86:8)
#' @description \code{EnvPoint$x()}: Get x coordinate
#' @name EnvPoint$x
#' @rdname EnvPoint
#' @source Generated by miniextendr from `EnvPoint::x`
EnvPoint$x <- function() {
  .val <- .Call(C_producer_pkg_EnvPoint__x, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# EnvPoint::y (lib.rs:91:8)
#' @description \code{EnvPoint$y()}: Get y coordinate
#' @name EnvPoint$y
#' @rdname EnvPoint
#' @source Generated by miniextendr from `EnvPoint::y`
EnvPoint$y <- function() {
  .val <- .Call(C_producer_pkg_EnvPoint__y, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# EnvPoint::distance_from_origin (lib.rs:96:8)
#' @description \code{EnvPoint$distance_from_origin()}: Calculate distance from origin
#' @name EnvPoint$distance_from_origin
#' @rdname EnvPoint
#' @source Generated by miniextendr from `EnvPoint::distance_from_origin`
EnvPoint$distance_from_origin <- function() {
  .val <- .Call(C_producer_pkg_EnvPoint__distance_from_origin, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# EnvPoint::add (lib.rs:101:8)
#' @description \code{EnvPoint$add()}: Add another point's coordinates
#' @name EnvPoint$add
#' @rdname EnvPoint
#' @source Generated by miniextendr from `EnvPoint::add`
EnvPoint$add <- function(dx, dy) {
  .val <- .Call(C_producer_pkg_EnvPoint__add, .call = sys.call(), .mx_self, dx, dy)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}

#' @rdname EnvPoint
#' @param self The object instance.
#' @param name Method name for dispatch.
#' @export
`$.EnvPoint` <- function(self, name) {
  .miniextendr_env_method(self, name, EnvPoint)
}
#' @rdname EnvPoint
#' @param ... Refused: `[[` takes one name.
#' @param exact Ignored: names match exactly.
#' @export
`[[.EnvPoint` <- function(self, name, ..., exact = TRUE) {
  if (...length()) .miniextendr_check_dots(...names(), ...length(), c("self", "name", "exact"), call = environment())
  .miniextendr_env_method(self, name, EnvPoint)
}

# Generated from Rust impl `R6Point` (lib.rs:121:6)
#' @rdname R6Point
#' @title R6Point (R6-style)
#' @name R6Point
#' @description A 2D point using R6-style class system.
#' @source Generated by miniextendr from Rust type `R6Point`
#' @importFrom R6 R6Class
#' @param .ptr Internal pointer (used by static methods, not for direct use).
#' @export
R6Point <- R6::R6Class("R6Point",
  public = list(
    # R6Point::new (lib.rs:125:12)
    #' @description Create a new point
    #' @param x X coordinate.
    #' @param y Y coordinate.
    initialize = function(x, y, .ptr = NULL) {
      if (!is.null(.ptr)) {
        private$.ptr <- .ptr
      } else {
        .val <- .Call(C_producer_pkg_R6Point__new, .call = sys.call(), x, y)
        if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
        private$.ptr <- .val
      }
    }
  ),
  private = list(
    .ptr = NULL
  ),
  lock_objects = TRUE,
  lock_class = FALSE,
  cloneable = FALSE
)

# R6Point::x (lib.rs:130:12)
#' @description Get x coordinate
R6Point$set("public", "x", function() {
  .val <- .Call(C_producer_pkg_R6Point__x, .call = sys.call(), private$.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

# R6Point::y (lib.rs:135:12)
#' @description Get y coordinate
R6Point$set("public", "y", function() {
  .val <- .Call(C_producer_pkg_R6Point__y, .call = sys.call(), private$.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

# R6Point::distance_from_origin (lib.rs:140:12)
#' @description Calculate distance from origin
R6Point$set("public", "distance_from_origin", function() {
  .val <- .Call(C_producer_pkg_R6Point__distance_from_origin, .call = sys.call(), private$.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

# R6Point::add (lib.rs:147:12)
#' @description Add to coordinates
#' @param dx Amount to add to x.
#' @param dy Amount to add to y.
R6Point$set("public", "add", function(dx, dy) {
  .val <- .Call(C_producer_pkg_R6Point__add, .call = sys.call(), private$.ptr, dx, dy)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  self
})

# Generated from Rust impl `S3Point` (lib.rs:168:6)
# S3Point::new (lib.rs:172:12)
#' @rdname S3Point
#' @title S3Point (S3-style)
#' @name S3Point
#' @description A 2D point using S3-style class system.
#' @aliases new_s3point s3point_x s3point_y s3point_distance
#' @description Create a new point
#' @param x X coordinate.
#' @param y Y coordinate.
#' @source Generated by miniextendr from Rust type `S3Point`
#' @export
new_s3point <- function(x, y) {
  .val <- .Call(C_producer_pkg_S3Point__new, .call = sys.call(), x, y)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  structure(.val, class = "S3Point")
}

# S3Point::s3point_x (lib.rs:177:12)
#' @title S3 generic for `s3point_x`
#' @description S3 generic for `s3point_x`
#' @name s3point_x.S3Point
#' @rdname S3Point
#' @param x An object
#' @param ... Additional arguments passed to methods
#' @source Generated by miniextendr from `S3Point::s3point_x`
#' @export s3point_x
if (!base::exists("s3point_x", mode = "function")) {
  s3point_x <- function(x, ...) UseMethod("s3point_x")
} else if (local({ .mx_gen <- base::get("s3point_x", mode = "function"); !(is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric("s3point_x") || inherits(.mx_gen, "S7_generic")) })) {
  # `s3point_x` is a plain closure that UseMethod dispatch will never consult.
  # Shadow it with a package-local generic. The default method delegating to
  # the masked closure is registered via registerS3method() so it lives ONLY
  # in the namespace's S3 methods table: a literal `s3point_x.default` binding
  # would trip roxygen2's dynamic S3 scan (warn_missing_s3_exports), and a
  # static NAMESPACE S3method(s3point_x, default) would break package load
  # whenever this branch does not fire.
  .mx_shadow_default <- local({
    .mx_masked <- base::get("s3point_x", mode = "function")
    function(x, ...) .mx_masked(x, ...)
  })
  s3point_x <- function(x, ...) UseMethod("s3point_x")
  base::registerS3method("s3point_x", "default", .mx_shadow_default, envir = base::environment())
  base::rm(.mx_shadow_default)
}
# else: existing usable generic (primitive/S3/S4/S7) — reuse as-is.

#' @description Get x coordinate
#' @name s3point_x.S3Point
#' @rdname S3Point
#' @source Generated by miniextendr from `S3Point::s3point_x`
#' @method s3point_x S3Point
#' @param x An object.
#' @param ... Additional arguments.
#' @export
s3point_x.S3Point <- function(x, ...) {
  .val <- .Call(C_producer_pkg_S3Point__s3point_x, .call = environment(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, environment()) else .val
}

# S3Point::s3point_y (lib.rs:182:12)
#' @title S3 generic for `s3point_y`
#' @description S3 generic for `s3point_y`
#' @name s3point_y.S3Point
#' @rdname S3Point
#' @param x An object
#' @param ... Additional arguments passed to methods
#' @source Generated by miniextendr from `S3Point::s3point_y`
#' @export s3point_y
if (!base::exists("s3point_y", mode = "function")) {
  s3point_y <- function(x, ...) UseMethod("s3point_y")
} else if (local({ .mx_gen <- base::get("s3point_y", mode = "function"); !(is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric("s3point_y") || inherits(.mx_gen, "S7_generic")) })) {
  # `s3point_y` is a plain closure that UseMethod dispatch will never consult.
  # Shadow it with a package-local generic. The default method delegating to
  # the masked closure is registered via registerS3method() so it lives ONLY
  # in the namespace's S3 methods table: a literal `s3point_y.default` binding
  # would trip roxygen2's dynamic S3 scan (warn_missing_s3_exports), and a
  # static NAMESPACE S3method(s3point_y, default) would break package load
  # whenever this branch does not fire.
  .mx_shadow_default <- local({
    .mx_masked <- base::get("s3point_y", mode = "function")
    function(x, ...) .mx_masked(x, ...)
  })
  s3point_y <- function(x, ...) UseMethod("s3point_y")
  base::registerS3method("s3point_y", "default", .mx_shadow_default, envir = base::environment())
  base::rm(.mx_shadow_default)
}
# else: existing usable generic (primitive/S3/S4/S7) — reuse as-is.

#' @description Get y coordinate
#' @name s3point_y.S3Point
#' @rdname S3Point
#' @source Generated by miniextendr from `S3Point::s3point_y`
#' @method s3point_y S3Point
#' @param x An object.
#' @param ... Additional arguments.
#' @export
s3point_y.S3Point <- function(x, ...) {
  .val <- .Call(C_producer_pkg_S3Point__s3point_y, .call = environment(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, environment()) else .val
}

# S3Point::s3point_distance (lib.rs:187:12)
#' @title S3 generic for `s3point_distance`
#' @description S3 generic for `s3point_distance`
#' @name s3point_distance.S3Point
#' @rdname S3Point
#' @param x An object
#' @param ... Additional arguments passed to methods
#' @source Generated by miniextendr from `S3Point::s3point_distance`
#' @export s3point_distance
if (!base::exists("s3point_distance", mode = "function")) {
  s3point_distance <- function(x, ...) UseMethod("s3point_distance")
} else if (local({ .mx_gen <- base::get("s3point_distance", mode = "function"); !(is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric("s3point_distance") || inherits(.mx_gen, "S7_generic")) })) {
  # `s3point_distance` is a plain closure that UseMethod dispatch will never consult.
  # Shadow it with a package-local generic. The default method delegating to
  # the masked closure is registered via registerS3method() so it lives ONLY
  # in the namespace's S3 methods table: a literal `s3point_distance.default` binding
  # would trip roxygen2's dynamic S3 scan (warn_missing_s3_exports), and a
  # static NAMESPACE S3method(s3point_distance, default) would break package load
  # whenever this branch does not fire.
  .mx_shadow_default <- local({
    .mx_masked <- base::get("s3point_distance", mode = "function")
    function(x, ...) .mx_masked(x, ...)
  })
  s3point_distance <- function(x, ...) UseMethod("s3point_distance")
  base::registerS3method("s3point_distance", "default", .mx_shadow_default, envir = base::environment())
  base::rm(.mx_shadow_default)
}
# else: existing usable generic (primitive/S3/S4/S7) — reuse as-is.

#' @description Calculate distance from origin
#' @name s3point_distance.S3Point
#' @rdname S3Point
#' @source Generated by miniextendr from `S3Point::s3point_distance`
#' @method s3point_distance S3Point
#' @param x An object.
#' @param ... Additional arguments.
#' @export
s3point_distance.S3Point <- function(x, ...) {
  .val <- .Call(C_producer_pkg_S3Point__s3point_distance, .call = environment(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, environment()) else .val
}

# S3Point::s3point_add (lib.rs:192:12)
#' The `s3point_add()` generic
#'
#' @description
#' `s3point_add()` is an S3 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link[=s3point_add.S3Point]{S3Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s3point_add
NULL
#' @title S3 generic for `s3point_add`
#' @description S3 generic for `s3point_add`
#' @name s3point_add.S3Point
#' @rdname S3Point
#' @param x An object
#' @param ... Additional arguments passed to methods
#' @source Generated by miniextendr from `S3Point::s3point_add`
#' @export s3point_add
if (!base::exists("s3point_add", mode = "function")) {
  s3point_add <- function(x, ...) UseMethod("s3point_add")
} else if (local({ .mx_gen <- base::get("s3point_add", mode = "function"); !(is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric("s3point_add") || inherits(.mx_gen, "S7_generic")) })) {
  # `s3point_add` is a plain closure that UseMethod dispatch will never consult.
  # Shadow it with a package-local generic. The default method delegating to
  # the masked closure is registered via registerS3method() so it lives ONLY
  # in the namespace's S3 methods table: a literal `s3point_add.default` binding
  # would trip roxygen2's dynamic S3 scan (warn_missing_s3_exports), and a
  # static NAMESPACE S3method(s3point_add, default) would break package load
  # whenever this branch does not fire.
  .mx_shadow_default <- local({
    .mx_masked <- base::get("s3point_add", mode = "function")
    function(x, ...) .mx_masked(x, ...)
  })
  s3point_add <- function(x, ...) UseMethod("s3point_add")
  base::registerS3method("s3point_add", "default", .mx_shadow_default, envir = base::environment())
  base::rm(.mx_shadow_default)
}
# else: existing usable generic (primitive/S3/S4/S7) — reuse as-is.

#' @description Add to coordinates
#' @param dx (undocumented)
#' @param dy (undocumented)
#' @name s3point_add.S3Point
#' @rdname S3Point
#' @source Generated by miniextendr from `S3Point::s3point_add`
#' @method s3point_add S3Point
#' @param x An object.
#' @param ... Additional arguments.
#' @export
s3point_add.S3Point <- function(x, dx, dy, ...) {
  .val <- .Call(C_producer_pkg_S3Point__s3point_add, .call = environment(), x, dx, dy)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, environment()))
  x
}

#' @rdname S3Point
#' @export
S3Point <- new.env(parent = emptyenv())

S3Point$new <- new_s3point

# Generated from Rust impl `S4Point` (lib.rs:213:6)
#' @rdname S4Point
#' @title S4Point (S4-style)
#' @name S4Point
#' @description A 2D point using S4-style class system.
#' @aliases S4Point s4point_x s4point_y s4point_distance
#' @source Generated by miniextendr from Rust type `S4Point`
#' @importFrom methods setClass setGeneric setMethod new
#' @slot ptr External pointer to Rust `S4Point` struct
methods::setClass("S4Point", slots = c(ptr = "externalptr"))

# S4Point::new (lib.rs:215:12)
#' @description Create a new point
#' @param x (undocumented)
#' @param y (undocumented)
#' @name S4Point
#' @rdname S4Point
#' @source Generated by miniextendr from `S4Point::new`
#' @export
S4Point <- function(x, y) {
  .val <- .Call(C_producer_pkg_S4Point__new, .call = sys.call(), x, y)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  methods::new("S4Point", ptr = .val)
}

#' The `s4_x()` generic
#'
#' @description
#' `s4_x()` is an S4 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link{S4Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s4_x
#' @exportMethod s4_x
NULL
# S4Point::x (lib.rs:220:12)
#' @description Get x coordinate
#' @name S4Point-s4_x
#' @rdname S4Point
#' @source Generated by miniextendr from `S4Point::x`
#' @aliases s4_x,S4Point-method
if (!exists("s4_x", where = topenv(environment()), inherits = FALSE)) methods::setGeneric("s4_x", function(x, ...) standardGeneric("s4_x"))
#' @exportMethod s4_x
methods::setMethod("s4_x", "S4Point", function(x, ...) {
  .val <- .Call(C_producer_pkg_S4Point__x, .call = sys.call(), x@ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

#' The `s4_y()` generic
#'
#' @description
#' `s4_y()` is an S4 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link{S4Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s4_y
#' @exportMethod s4_y
NULL
# S4Point::y (lib.rs:225:12)
#' @description Get y coordinate
#' @name S4Point-s4_y
#' @rdname S4Point
#' @source Generated by miniextendr from `S4Point::y`
#' @aliases s4_y,S4Point-method
if (!exists("s4_y", where = topenv(environment()), inherits = FALSE)) methods::setGeneric("s4_y", function(x, ...) standardGeneric("s4_y"))
#' @exportMethod s4_y
methods::setMethod("s4_y", "S4Point", function(x, ...) {
  .val <- .Call(C_producer_pkg_S4Point__y, .call = sys.call(), x@ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

#' The `s4_distance()` generic
#'
#' @description
#' `s4_distance()` is an S4 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link{S4Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s4_distance
#' @exportMethod s4_distance
NULL
# S4Point::distance (lib.rs:230:12)
#' @description Calculate distance from origin
#' @name S4Point-s4_distance
#' @rdname S4Point
#' @source Generated by miniextendr from `S4Point::distance`
#' @aliases s4_distance,S4Point-method
if (!exists("s4_distance", where = topenv(environment()), inherits = FALSE)) methods::setGeneric("s4_distance", function(x, ...) standardGeneric("s4_distance"))
#' @exportMethod s4_distance
methods::setMethod("s4_distance", "S4Point", function(x, ...) {
  .val <- .Call(C_producer_pkg_S4Point__distance, .call = sys.call(), x@ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

#' The `s4_add()` generic
#'
#' @description
#' `s4_add()` is an S4 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link{S4Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s4_add
#' @exportMethod s4_add
NULL
# S4Point::add (lib.rs:235:12)
#' @description Add to coordinates
#' @name S4Point-s4_add
#' @rdname S4Point
#' @source Generated by miniextendr from `S4Point::add`
#' @aliases s4_add,S4Point-method
if (!exists("s4_add", where = topenv(environment()), inherits = FALSE)) methods::setGeneric("s4_add", function(x, ...) standardGeneric("s4_add"))
#' @exportMethod s4_add
methods::setMethod("s4_add", "S4Point", function(x, dx, dy, ...) {
  .val <- .Call(C_producer_pkg_S4Point__add, .call = sys.call(), x@ptr, dx, dy)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  x
})

# Generated from Rust impl `S7Point` (lib.rs:255:6)
#' @rdname S7Point
#' @title S7Point (S7-style)
#' @name S7Point
#' @description A 2D point using S7-style class system.
#' @source Generated by miniextendr from Rust type `S7Point`
#' @importFrom S7 new_class class_any new_object S7_object new_generic method
#' @export
#' @param x (undocumented)
#' @param y (undocumented)
#' @param .ptr Internal pointer (used by static methods, not for direct use).
S7Point <- S7::new_class("S7Point",
  properties = list(
    .ptr = S7::class_any
  ),
  constructor = function(x, y, .ptr = NULL) {
    if (!is.null(.ptr)) {
      S7::new_object(S7::S7_object(), .ptr = .ptr)
    } else {
      .val <- .Call(C_producer_pkg_S7Point__new, .call = sys.call(), x, y)
      if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
      S7::new_object(S7::S7_object(), .ptr = .val)
    }
  }
)

#' The `s7point_x()` generic
#'
#' @description
#' `s7point_x()` is an S7 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link{S7Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s7point_x
#' @eval if (!base::exists("s7point_x", inherits = FALSE)) "@noRd" else base::character()
NULL
# S7Point::s7point_x (lib.rs:262:12)
#' @description Get x coordinate
#' @name S7Point-s7point_x
#' @rdname S7Point
#' @source Generated by miniextendr from `S7Point::s7point_x`
#' @aliases S7Point$s7point_x
#' @evalNamespace if (base::exists("s7point_x", inherits = FALSE)) "export(s7point_x)" else base::character()
if (!base::exists("s7point_x", mode = "function")) {
  # No existing binding; define a plain package-local S7 generic.
  s7point_x <- S7::new_generic("s7point_x", "x", function(x, ...) S7::S7_dispatch())
} else if (local({ .mx_gen <- base::get("s7point_x", mode = "function"); !(inherits(.mx_gen, "S7_generic") || is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric("s7point_x")) })) {
  # `s7point_x` resolves to a plain (non-generic) function S7 cannot
  # attach a method to. Define a package-local S7 generic that shadows it,
  # with a class_any fallback delegating to the masked function so ordinary
  # (non-S7) calls (e.g. var(1:10)) keep working. S4 generics also take this
  # path; the fallback preserves their dispatch.
  s7point_x <- local({
    .mx_masked <- base::get("s7point_x", mode = "function")
    .mx_g <- S7::new_generic("s7point_x", "x", function(x, ...) S7::S7_dispatch())
    S7::method(.mx_g, S7::class_any) <- function(x, ...) .mx_masked(x, ...)
    .mx_g
  })
}
# else: existing usable generic (S7/primitive/S3/S4) — reuse as-is.
S7::`method<-`(s7point_x, S7Point, value = function(x, ...) {
  .val <- .Call(C_producer_pkg_S7Point__s7point_x, .call = sys.call(), x@.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

#' Fast-path shortcut for the `s7point_x` S7 method on `S7Point`.
#'
#' Calls the underlying Rust routine directly, bypassing `S7::S7_dispatch()`
#' (the class walk + method-table lookup). Use in hot loops where the
#' per-call dispatch overhead matters. **Footgun:** this shortcut does not
#' perform subclass dispatch: a method override defined on a child class
#' will *not* be honoured. Use the generic when subclassing is possible.
#' @param .mx_self A `S7Point` object.
#' @param ... Additional arguments; ignored by the fast-path shortcut.
#' @name S7Point_s7point_x
#' @rdname S7Point
#' @source Generated by miniextendr from `S7Point::s7point_x`
#' @export S7Point_s7point_x
S7Point_s7point_x <- function(.mx_self, ...) {
  .val <- .Call(C_producer_pkg_S7Point__s7point_x, .call = sys.call(), .mx_self@.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

#' The `s7point_y()` generic
#'
#' @description
#' `s7point_y()` is an S7 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link{S7Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s7point_y
#' @eval if (!base::exists("s7point_y", inherits = FALSE)) "@noRd" else base::character()
NULL
# S7Point::s7point_y (lib.rs:267:12)
#' @description Get y coordinate
#' @name S7Point-s7point_y
#' @rdname S7Point
#' @source Generated by miniextendr from `S7Point::s7point_y`
#' @aliases S7Point$s7point_y
#' @evalNamespace if (base::exists("s7point_y", inherits = FALSE)) "export(s7point_y)" else base::character()
if (!base::exists("s7point_y", mode = "function")) {
  # No existing binding; define a plain package-local S7 generic.
  s7point_y <- S7::new_generic("s7point_y", "x", function(x, ...) S7::S7_dispatch())
} else if (local({ .mx_gen <- base::get("s7point_y", mode = "function"); !(inherits(.mx_gen, "S7_generic") || is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric("s7point_y")) })) {
  # `s7point_y` resolves to a plain (non-generic) function S7 cannot
  # attach a method to. Define a package-local S7 generic that shadows it,
  # with a class_any fallback delegating to the masked function so ordinary
  # (non-S7) calls (e.g. var(1:10)) keep working. S4 generics also take this
  # path; the fallback preserves their dispatch.
  s7point_y <- local({
    .mx_masked <- base::get("s7point_y", mode = "function")
    .mx_g <- S7::new_generic("s7point_y", "x", function(x, ...) S7::S7_dispatch())
    S7::method(.mx_g, S7::class_any) <- function(x, ...) .mx_masked(x, ...)
    .mx_g
  })
}
# else: existing usable generic (S7/primitive/S3/S4) — reuse as-is.
S7::`method<-`(s7point_y, S7Point, value = function(x, ...) {
  .val <- .Call(C_producer_pkg_S7Point__s7point_y, .call = sys.call(), x@.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

#' Fast-path shortcut for the `s7point_y` S7 method on `S7Point`.
#'
#' Calls the underlying Rust routine directly, bypassing `S7::S7_dispatch()`
#' (the class walk + method-table lookup). Use in hot loops where the
#' per-call dispatch overhead matters. **Footgun:** this shortcut does not
#' perform subclass dispatch: a method override defined on a child class
#' will *not* be honoured. Use the generic when subclassing is possible.
#' @param .mx_self A `S7Point` object.
#' @param ... Additional arguments; ignored by the fast-path shortcut.
#' @name S7Point_s7point_y
#' @rdname S7Point
#' @source Generated by miniextendr from `S7Point::s7point_y`
#' @export S7Point_s7point_y
S7Point_s7point_y <- function(.mx_self, ...) {
  .val <- .Call(C_producer_pkg_S7Point__s7point_y, .call = sys.call(), .mx_self@.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

#' The `s7point_distance()` generic
#'
#' @description
#' `s7point_distance()` is an S7 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link{S7Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s7point_distance
#' @eval if (!base::exists("s7point_distance", inherits = FALSE)) "@noRd" else base::character()
NULL
# S7Point::s7point_distance (lib.rs:272:12)
#' @description Calculate distance from origin
#' @name S7Point-s7point_distance
#' @rdname S7Point
#' @source Generated by miniextendr from `S7Point::s7point_distance`
#' @aliases S7Point$s7point_distance
#' @evalNamespace if (base::exists("s7point_distance", inherits = FALSE)) "export(s7point_distance)" else base::character()
if (!base::exists("s7point_distance", mode = "function")) {
  # No existing binding; define a plain package-local S7 generic.
  s7point_distance <- S7::new_generic("s7point_distance", "x", function(x, ...) S7::S7_dispatch())
} else if (local({ .mx_gen <- base::get("s7point_distance", mode = "function"); !(inherits(.mx_gen, "S7_generic") || is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric("s7point_distance")) })) {
  # `s7point_distance` resolves to a plain (non-generic) function S7 cannot
  # attach a method to. Define a package-local S7 generic that shadows it,
  # with a class_any fallback delegating to the masked function so ordinary
  # (non-S7) calls (e.g. var(1:10)) keep working. S4 generics also take this
  # path; the fallback preserves their dispatch.
  s7point_distance <- local({
    .mx_masked <- base::get("s7point_distance", mode = "function")
    .mx_g <- S7::new_generic("s7point_distance", "x", function(x, ...) S7::S7_dispatch())
    S7::method(.mx_g, S7::class_any) <- function(x, ...) .mx_masked(x, ...)
    .mx_g
  })
}
# else: existing usable generic (S7/primitive/S3/S4) — reuse as-is.
S7::`method<-`(s7point_distance, S7Point, value = function(x, ...) {
  .val <- .Call(C_producer_pkg_S7Point__s7point_distance, .call = sys.call(), x@.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
})

#' Fast-path shortcut for the `s7point_distance` S7 method on `S7Point`.
#'
#' Calls the underlying Rust routine directly, bypassing `S7::S7_dispatch()`
#' (the class walk + method-table lookup). Use in hot loops where the
#' per-call dispatch overhead matters. **Footgun:** this shortcut does not
#' perform subclass dispatch: a method override defined on a child class
#' will *not* be honoured. Use the generic when subclassing is possible.
#' @param .mx_self A `S7Point` object.
#' @param ... Additional arguments; ignored by the fast-path shortcut.
#' @name S7Point_s7point_distance
#' @rdname S7Point
#' @source Generated by miniextendr from `S7Point::s7point_distance`
#' @export S7Point_s7point_distance
S7Point_s7point_distance <- function(.mx_self, ...) {
  .val <- .Call(C_producer_pkg_S7Point__s7point_distance, .call = sys.call(), .mx_self@.ptr)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

#' The `s7point_add()` generic
#'
#' @description
#' `s7point_add()` is an S7 generic generated by miniextendr. Methods in this
#' package are available for:
#' \itemize{
#'   \item \code{\link{S7Point}}
#' }
#' @param x An object.
#' @param ... Passed on to methods.
#' @name s7point_add
#' @eval if (!base::exists("s7point_add", inherits = FALSE)) "@noRd" else base::character()
NULL
# S7Point::s7point_add (lib.rs:277:12)
#' @description Add to coordinates
#' @name S7Point-s7point_add
#' @rdname S7Point
#' @source Generated by miniextendr from `S7Point::s7point_add`
#' @aliases S7Point$s7point_add
#' @evalNamespace if (base::exists("s7point_add", inherits = FALSE)) "export(s7point_add)" else base::character()
if (!base::exists("s7point_add", mode = "function")) {
  # No existing binding; define a plain package-local S7 generic.
  s7point_add <- S7::new_generic("s7point_add", "x", function(x, ...) S7::S7_dispatch())
} else if (local({ .mx_gen <- base::get("s7point_add", mode = "function"); !(inherits(.mx_gen, "S7_generic") || is.primitive(.mx_gen) || isTRUE(utils::isS3stdGeneric(.mx_gen)) || methods::isGeneric("s7point_add")) })) {
  # `s7point_add` resolves to a plain (non-generic) function S7 cannot
  # attach a method to. Define a package-local S7 generic that shadows it,
  # with a class_any fallback delegating to the masked function so ordinary
  # (non-S7) calls (e.g. var(1:10)) keep working. S4 generics also take this
  # path; the fallback preserves their dispatch.
  s7point_add <- local({
    .mx_masked <- base::get("s7point_add", mode = "function")
    .mx_g <- S7::new_generic("s7point_add", "x", function(x, ...) S7::S7_dispatch())
    S7::method(.mx_g, S7::class_any) <- function(x, ...) .mx_masked(x, ...)
    .mx_g
  })
}
# else: existing usable generic (S7/primitive/S3/S4) — reuse as-is.
S7::`method<-`(s7point_add, S7Point, value = function(x, dx, dy, ...) {
  .val <- .Call(C_producer_pkg_S7Point__s7point_add, .call = sys.call(), x@.ptr, dx, dy)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  x
})

#' Fast-path shortcut for the `s7point_add` S7 method on `S7Point`.
#'
#' Calls the underlying Rust routine directly, bypassing `S7::S7_dispatch()`
#' (the class walk + method-table lookup). Use in hot loops where the
#' per-call dispatch overhead matters. **Footgun:** this shortcut does not
#' perform subclass dispatch: a method override defined on a child class
#' will *not* be honoured. Use the generic when subclassing is possible.
#' @param .mx_self A `S7Point` object.
#' @param ... Additional arguments; ignored by the fast-path shortcut.
#' @param dx (undocumented)
#' @param dy (undocumented)
#' @name S7Point_s7point_add
#' @rdname S7Point
#' @source Generated by miniextendr from `S7Point::s7point_add`
#' @export S7Point_s7point_add
S7Point_s7point_add <- function(.mx_self, dx, dy, ...) {
  .val <- .Call(C_producer_pkg_S7Point__s7point_add, .call = sys.call(), .mx_self@.ptr, dx, dy)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}

# Generated from Rust impl `SimpleCounter` (lib.rs:301:6)
#' @title SimpleCounter Class
#' @name SimpleCounter
#' @rdname SimpleCounter
#' @source Generated by miniextendr from Rust type `SimpleCounter`
#' @export
SimpleCounter <- new.env(parent = emptyenv())

# SimpleCounter::get_value (lib.rs:303:8)
#' @description \code{SimpleCounter$get_value()}: Get current value (inherent method)
#' @name SimpleCounter$get_value
#' @rdname SimpleCounter
#' @source Generated by miniextendr from `SimpleCounter::get_value`
SimpleCounter$get_value <- function() {
  .val <- .Call(C_producer_pkg_SimpleCounter__get_value, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

#' @rdname SimpleCounter
#' @param self The object instance.
#' @param name Method name for dispatch.
#' @export
`$.SimpleCounter` <- function(self, name) {
  .miniextendr_env_method(self, name, SimpleCounter)
}
#' @rdname SimpleCounter
#' @param ... Refused: `[[` takes one name.
#' @param exact Ignored: names match exactly.
#' @export
`[[.SimpleCounter` <- function(self, name, ..., exact = TRUE) {
  if (...length()) .miniextendr_check_dots(...names(), ...length(), c("self", "name", "exact"), call = environment())
  .miniextendr_env_method(self, name, SimpleCounter)
}

# Generated from Rust impl `StatefulCounter` (lib.rs:450:6)
#' @title StatefulCounter Class
#' @name StatefulCounter
#' @rdname StatefulCounter
#' @source Generated by miniextendr from Rust type `StatefulCounter`
#' @export
StatefulCounter <- new.env(parent = emptyenv())

# StatefulCounter::get_value (lib.rs:452:8)
#' @description \code{StatefulCounter$get_value()}: Get current value (inherent method)
#' @name StatefulCounter$get_value
#' @rdname StatefulCounter
#' @source Generated by miniextendr from `StatefulCounter::get_value`
StatefulCounter$get_value <- function() {
  .val <- .Call(C_producer_pkg_StatefulCounter__get_value, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# StatefulCounter::history_len (lib.rs:457:8)
#' @description \code{StatefulCounter$history_len()}: Get how many history entries exist
#' @name StatefulCounter$history_len
#' @rdname StatefulCounter
#' @source Generated by miniextendr from `StatefulCounter::history_len`
StatefulCounter$history_len <- function() {
  .val <- .Call(C_producer_pkg_StatefulCounter__history_len, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

#' @rdname StatefulCounter
#' @param self The object instance.
#' @param name Method name for dispatch.
#' @export
`$.StatefulCounter` <- function(self, name) {
  .miniextendr_env_method(self, name, StatefulCounter)
}
#' @rdname StatefulCounter
#' @param ... Refused: `[[` takes one name.
#' @param exact Ignored: names match exactly.
#' @export
`[[.StatefulCounter` <- function(self, name, ..., exact = TRUE) {
  if (...length()) .miniextendr_check_dots(...names(), ...length(), c("self", "name", "exact"), call = environment())
  .miniextendr_env_method(self, name, StatefulCounter)
}

# Generated from Rust impl `LabelledValue` (lib.rs:607:6)
#' @rdname LabelledValue
#' @title LabelledValue (Env-style)
#' @name LabelledValue
#' @description Labels kept in a sidecar, reached through the `Tagged` trait.
#' @source Generated by miniextendr from Rust type `LabelledValue`
#' @export
LabelledValue <- new.env(parent = emptyenv())

# LabelledValue::new (lib.rs:610:8)
#' @description \code{LabelledValue$new()}: Create a LabelledValue with one label
#'
#' \describe{
#'   \item{\code{first}}{The first label}
#' }
#' @name LabelledValue$new
#' @rdname LabelledValue
#' @source Generated by miniextendr from `LabelledValue::new`
LabelledValue$new <- function(first) {
  .val <- .Call(C_producer_pkg_LabelledValue__new, .call = sys.call(), first)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  self <- .val
  class(self) <- "LabelledValue"
  self
}

#' @rdname LabelledValue
#' @param self The object instance.
#' @param name Method name for dispatch.
#' @export
`$.LabelledValue` <- function(self, name) {
  .miniextendr_env_method(self, name, LabelledValue)
}
#' @rdname LabelledValue
#' @param ... Refused: `[[` takes one name.
#' @param exact Ignored: names match exactly.
#' @export
`[[.LabelledValue` <- function(self, name, ..., exact = TRUE) {
  if (...length()) .miniextendr_check_dots(...names(), ...length(), c("self", "name", "exact"), call = environment())
  .miniextendr_env_method(self, name, LabelledValue)
}

# Generated from Rust fn `new_stateful_counter` (lib.rs:562:8)
#' @title new_stateful_counter
#' @description Create a new StatefulCounter with cross-package trait dispatch support
#' @param initial Initial counter value
#' @return An external pointer to the wrapped stateful counter
#' @export
#' @source Generated by miniextendr from Rust fn `new_stateful_counter`
new_stateful_counter <- function(initial) {
  .val <- .Call(C_producer_pkg_new_stateful_counter, .call = sys.call(), initial)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `new_counter` (lib.rs:573:8)
#' @title new_counter
#' @description Create a new counter with cross-package trait dispatch support
#' @param initial Initial counter value
#' @return An external pointer to the wrapped counter
#' @export
#' @source Generated by miniextendr from Rust fn `new_counter`
new_counter <- function(initial) {
  .val <- .Call(C_producer_pkg_new_counter, .call = sys.call(), initial)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `counter_get_value` (lib.rs:584:8)
#' @title counter_get_value
#' @description Get the value from a trait-wrapped counter
#' @param counter_sexp An external pointer from new_counter()
#' @return The counter's current value
#' @export
#' @source Generated by miniextendr from Rust fn `counter_get_value`
counter_get_value <- function(counter_sexp) {
  .val <- .Call(C_producer_pkg_counter_get_value, .call = sys.call(), counter_sexp)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `new_labelled` (lib.rs:639:8)
#' @title new_labelled
#' @description Create a LabelledValue for cross-package trait dispatch
#'
#' The label starts as a pending sidecar value, which wrapping moves into the
#' object's protection list.
#' @param first The first label
#' @return An external pointer to the wrapped value
#' @export
#' @source Generated by miniextendr from Rust fn `new_labelled`
new_labelled <- function(first) {
  .val <- .Call(C_producer_pkg_new_labelled, .call = sys.call(), first)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `debug_tag_counter` (lib.rs:652:8)
#' @title debug_tag_counter
#' @description Debug: Get TAG_Counter as hex string
#' @export
#' @source Generated by miniextendr from Rust fn `debug_tag_counter`
debug_tag_counter <- function() {
  .val <- .Call(C_producer_pkg_debug_tag_counter, .call = sys.call())
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `debug_tag_resettable` (lib.rs:659:8)
#' @title debug_tag_resettable
#' @description Debug: Get TAG_Resettable as hex string
#' @export
#' @source Generated by miniextendr from Rust fn `debug_tag_resettable`
debug_tag_resettable <- function() {
  .val <- .Call(C_producer_pkg_debug_tag_resettable, .call = sys.call())
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `debug_shared_data_type_name` (lib.rs:666:8)
#' @title debug_shared_data_type_name
#' @description Debug: Get the ExternalPtr type name for SharedData
#' @export
#' @source Generated by miniextendr from Rust fn `debug_shared_data_type_name`
debug_shared_data_type_name <- function() {
  .val <- .Call(C_producer_pkg_debug_shared_data_type_name, .call = sys.call())
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `get_r_class` (lib.rs:676:8)
#' @title get_r_class
#' @description Get class of any R object (for cross-package testing)
#' @param x Any R object
#' @return Character vector of class names
#' @export
#' @source Generated by miniextendr from Rust fn `get_r_class`
get_r_class <- function(x) {
  .val <- .Call(C_producer_pkg_get_r_class, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `new_temperature` (lib.rs:722:8)
#' @title new_temperature
#' @description Create a `producer_temp` vctrs vector (Celsius temperatures).
#'
#' This is the exported constructor consumer.pkg imports via
#' `importFrom(producer.pkg, new_temperature)` to build a producer-owned vctrs
#' type. Dispatch (format/coercion/`vec_c`) then resolves through R's S3 method
#' registry once producer.pkg is loaded.
#' @param x Numeric temperatures in Celsius.
#' @return A `producer_temp` vctrs vector.
#' @export
#' @source Generated by miniextendr from Rust fn `new_temperature`
new_temperature <- function(x) {
  .val <- .Call(C_producer_pkg_new_temperature, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `new_oven_temperature` (lib.rs:763:8)
#' @title new_oven_temperature
#' @description Create a `producer_oven_temp` vctrs vector that inherits from `producer_temp`.
#'
#' Exercises `extends` (#1039): the child inherits the parent's format/abbr S3
#' methods through the class vector, and coercion between the two resolves to
#' the parent (the supertype). consumer.pkg imports this constructor to verify
#' inheritance dispatches across the package boundary.
#' @param x Numeric oven temperatures in Celsius.
#' @return A `producer_oven_temp` vctrs vector inheriting from `producer_temp`.
#' @export
#' @source Generated by miniextendr from Rust fn `new_oven_temperature`
new_oven_temperature <- function(x) {
  .val <- .Call(C_producer_pkg_new_oven_temperature, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_internal_probe` (lib.rs:775:8)
#' @description Internal entry point named through the crate default: `Cargo.toml` sets
#' `[package.metadata.miniextendr] noexport_postfix = "_impl"`, so the R
#' wrapper is `producer_internal_probe_impl` while the C symbol keeps the
#' Rust name.
#' @source Generated by miniextendr from Rust fn `producer_internal_probe`
#' @noRd
producer_internal_probe_impl <- function(.call = NULL) {
  .mx_call <- .miniextendr_caller_call(.call)
  .val <- .Call(C_producer_pkg_producer_internal_probe, .call = .mx_call)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, .mx_call) else .val
}

# Generated from Rust fn `producer_internal_probe_explicit` (lib.rs:781:8)
#' @description The per-item `postfix` wins over the crate default.
#' @source Generated by miniextendr from Rust fn `producer_internal_probe_explicit`
#' @noRd
producer_internal_probe_explicit_own <- function(.call = NULL) {
  .mx_call <- .miniextendr_caller_call(.call)
  .val <- .Call(C_producer_pkg_producer_internal_probe_explicit, .call = .mx_call)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, .mx_call) else .val
}

# Generated from Rust fn `producer_internal_probe_r_name` (lib.rs:787:8)
#' @description `r_name` wins over the crate default.
#' @source Generated by miniextendr from Rust fn `producer_internal_probe_r_name`
#' @noRd
producer_internal_probe_renamed <- function(.call = NULL) {
  .mx_call <- .miniextendr_caller_call(.call)
  .val <- .Call(C_producer_pkg_producer_internal_probe_r_name, .call = .mx_call)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, .mx_call) else .val
}

# Generated from Rust fn `producer_exported_probe` (lib.rs:794:8)
#' @title producer_exported_probe
#' @description Exported functions keep their Rust name; the default is for internal entry
#' points only.
#' @source Generated by miniextendr from Rust fn `producer_exported_probe`
#' @export
producer_exported_probe <- function() {
  .val <- .Call(C_producer_pkg_producer_exported_probe, .call = sys.call())
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_attributed_probe` (lib.rs:807:8)
#' @description Internal entry point attributed through the crate default: `Cargo.toml`
#' sets `call_attribution = "caller"`, so this wrapper binds `.mx_call` and
#' reports its hand-written caller (`producer_attributed()` in
#' `R/call-attribution.R`) without a per-item `call = caller`.
#' @source Generated by miniextendr from Rust fn `producer_attributed_probe`
#' @noRd
producer_attributed_probe_impl <- function(x, .call = NULL) {
  .mx_call <- .miniextendr_caller_call(.call)
  .val <- .Call(C_producer_pkg_producer_attributed_probe, .call = .mx_call, x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, .mx_call) else .val
}

# Generated from Rust fn `producer_self_attributed_probe` (lib.rs:817:8)
#' @description The per-item attribute wins over the crate default: this one keeps the
#' wrapper's own call.
#' @source Generated by miniextendr from Rust fn `producer_self_attributed_probe`
#' @noRd
producer_self_attributed_probe_impl <- function(x) {
  .val <- .Call(C_producer_pkg_producer_self_attributed_probe, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_exported_attributed_probe` (lib.rs:827:8)
#' @title producer_exported_attributed_probe
#' @description A crate default of `caller` never applies to an exported function: its
#' caller is arbitrary user code, so it falls back to `wrapper`.
#' @param x (no documentation available)
#' @source Generated by miniextendr from Rust fn `producer_exported_attributed_probe`
#' @export
producer_exported_attributed_probe <- function(x) {
  .val <- .Call(C_producer_pkg_producer_exported_attributed_probe, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_count_twice` (lib.rs:882:8)
#' @title producer_count_twice
#' @description Classed conversion error plus the crate default: a bad `n` raises
#' `c("producer_error_not_positive", "producer_error", "producer_error_argument", "rust_error", ...)`.
#' @param n A positive integer count.
#' @source Generated by miniextendr from Rust fn `producer_count_twice`
#' @export
producer_count_twice <- function(n) {
  .val <- .Call(C_producer_pkg_producer_count_twice, .call = sys.call(), n)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_int_twice` (lib.rs:890:8)
#' @title producer_int_twice
#' @description Plain `SexpError` conversion (no R-side precondition): a bad `x` gets only
#' the crate default, `c("producer_error_argument", "producer_error", "rust_error", ...)`.
#' @param x An integer scalar.
#' @source Generated by miniextendr from Rust fn `producer_int_twice`
#' @export
producer_int_twice <- function(x) {
  .val <- .Call(C_producer_pkg_producer_int_twice, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_ratio` (lib.rs:902:8)
#' @description Scalar `AsNumeric` arguments: two values for `num` fail its R-side length
#' check, which raises the crate classes like a failed conversion (#1591).
#' The crate default `preconditions = false` drops the R-side checks, so
#' `num` keeps its own with `Checked` (#1566); `den` leaves them to the
#' conversion. The crate default `call = caller` names the delegate
#' `producer_ratio_caller()` (`R/call-attribution.R`).
#' @param num,den A number, string or factor label of length 1.
#' @source Generated by miniextendr from Rust fn `producer_ratio`
#' @noRd
producer_ratio_impl <- function(num, den, .call = NULL) {
  .mx_call <- .miniextendr_caller_call(.call)
  if (!isTRUE(is.numeric(num) || is.logical(num) || is.character(num) || is.factor(num))) .miniextendr_arg_error("num", "must be numeric, logical, character, or factor", .mx_call)
  if (!isTRUE(length(num) == 1L)) .miniextendr_arg_error("num", "must have length 1", .mx_call)
  .val <- .Call(C_producer_pkg_producer_ratio, .call = .mx_call, num, den)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, .mx_call) else .val
}

# Generated from Rust fn `producer_peak` (lib.rs:910:8)
#' @description An `AsNumericVec` argument: `"BLQ"` passes the R-side type check and fails
#' the Rust conversion, with the same classes as the length check above.
#' @param dv Numbers, strings or factor labels.
#' @source Generated by miniextendr from Rust fn `producer_peak`
#' @noRd
producer_peak_impl <- function(dv, .call = NULL) {
  .mx_call <- .miniextendr_caller_call(.call)
  .val <- .Call(C_producer_pkg_producer_peak, .call = .mx_call, dv)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, .mx_call) else .val
}

# Generated from Rust fn `producer_named_checks` (lib.rs:919:8)
#' @description `no_na`, `inherits` and `choices` failures carry the crate classes too;
#' `call = wrapper` keeps the helpers' default call, the wrapper's own.
#' @param x A classed double vector without NA.
#' @param mode One of `"fast"`, `"slow"`.
#' @source Generated by miniextendr from Rust fn `producer_named_checks`
#' @noRd
producer_named_checks_impl <- function(x, mode = c("fast", "slow")) {
  if (!isTRUE(!anyNA(x))) .miniextendr_arg_error("x", "must not contain NA")
  if (!isTRUE(inherits(x, "producer_num"))) .miniextendr_arg_error("x", "must inherit from 'producer_num'")
  mode <- .miniextendr_match_arg(mode, c("fast", "slow"), "mode")
  .val <- .Call(C_producer_pkg_producer_named_checks, .call = sys.call(), x, mode)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_named_checks_msg` (lib.rs:933:8)
#' @description `no_na` / `inherits` with the author's messages: the message is the
#' author's, the classes still the crate's. `x` keeps its type check under
#' the crate's `preconditions = false`, so the class message covers it.
#' @param x A classed double vector without NA.
#' @source Generated by miniextendr from Rust fn `producer_named_checks_msg`
#' @noRd
producer_named_checks_msg_impl <- function(x) {
  if (!isTRUE(!anyNA(x))) .miniextendr_arg_error("x", message = "`x` must not contain NA")
  if (!isTRUE(inherits(x, "producer_num"))) .miniextendr_arg_error("x", message = "`x` must be a `producer_num`")
  if (!is.double(x)) .miniextendr_arg_error("x", message = "`x` must be a `producer_num`")
  .val <- .Call(C_producer_pkg_producer_named_checks_msg, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_no_na_dv` (lib.rs:946:8)
#' @description `no_na` on a reading marker: the text `"NA"` passes `anyNA()` and is
#' refused after the conversion, with the crate classes like the R guard.
#' @param dv Numbers, strings or factor labels, none of them missing.
#' @source Generated by miniextendr from Rust fn `producer_no_na_dv`
#' @noRd
producer_no_na_dv_impl <- function(dv) {
  if (!isTRUE(!anyNA(dv))) .miniextendr_arg_error("dv", "must not contain NA")
  .val <- .Call(C_producer_pkg_producer_no_na_dv, .call = sys.call(), dv)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_arg_error` (lib.rs:963:8)
#' @description `arg_error!` from a body (#1740): `mode` is checked by the body, which
#' raises the condition `producer_named_checks()`'s choices check raises,
#' crate classes included (the generated R fills them in).
#' @param mode A string; anything but `"fast"` or `"slow"` raises.
#' @source Generated by miniextendr from Rust fn `producer_arg_error`
#' @noRd
producer_arg_error_impl <- function(mode) {
  .val <- .Call(C_producer_pkg_producer_arg_error, .call = sys.call(), mode)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_match_arg_param` (lib.rs:974:8)
#' @description `match_arg_param()` on a raw `mode` (#1741): the result and the argument
#' error of `producer_named_checks()`'s check.
#' @param mode One of `"fast"`, `"slow"`, matched by the body.
#' @source Generated by miniextendr from Rust fn `producer_match_arg_param`
#' @noRd
producer_match_arg_param_impl <- function(mode) {
  .val <- .Call(C_producer_pkg_producer_match_arg_param, .call = sys.call(), mode)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_arg_error_attributed` (lib.rs:984:8)
#' @description `producer_arg_error` under the crate default `call = caller`: the
#' condition names the call the wrapper's checks name.
#' @param mode A string; anything but `"fast"` or `"slow"` raises.
#' @source Generated by miniextendr from Rust fn `producer_arg_error_attributed`
#' @noRd
producer_arg_error_attributed_impl <- function(mode, .call = NULL) {
  .mx_call <- .miniextendr_caller_call(.call)
  .val <- .Call(C_producer_pkg_producer_arg_error_attributed, .call = .mx_call, mode)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, .mx_call) else .val
}

# Generated from Rust fn `producer_arg_error_guard` (lib.rs:996:8)
#' @description `arg_error!` inside the raising guard ALTREP `RUnwind` callbacks use: no
#' generated R raises it, so Rust fills in the crate classes that
#' `miniextendr_init!` registered.
#' @param mode A string; anything but `"fast"` or `"slow"` raises.
#' @source Generated by miniextendr from Rust fn `producer_arg_error_guard`
#' @noRd
producer_arg_error_guard_impl <- function(mode) {
  .val <- .Call(C_producer_pkg_producer_arg_error_guard, .call = sys.call(), mode)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `producer_prose_links_probe` (lib.rs:1021:8)
#' @title producer_prose_links_probe
#' @description Leading prose written for roxygen2: `Cargo.toml` sets
#' `roxygen_prose_links = "keep"`, so [producer_int_twice()] and
#' [producer_count_twice()] stay links on the generated page, as in the
#' `@param` below. Under the default they would lose their brackets.
#' @param x An integer scalar, doubled by [producer_int_twice()].
#' @source Generated by miniextendr from Rust fn `producer_prose_links_probe`
#' @export
producer_prose_links_probe <- function(x) {
  .val <- .Call(C_producer_pkg_producer_prose_links_probe, .call = sys.call(), x)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `new_counter_external` (lib.rs:1042:8)
#' @title new_counter_external
#' @description Create an ordinary external pointer for inherited-wrapper tests.
#' @param initial Initial counter value.
#' @return A SimpleCounter external pointer.
#' @source Generated by miniextendr from Rust fn `new_counter_external`
#' @export
new_counter_external <- function(initial) {
  .val <- .Call(C_producer_pkg_new_counter_external, .call = sys.call(), initial)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `new_weight` (lib.rs:1072:8)
#' @title new_weight
#' @description Make a weight, the value the Weighs trait's methods borrow
#' @param value Integer scalar.
#' @return An external pointer to the weight
#' @export
#' @source Generated by miniextendr from Rust fn `new_weight`
new_weight <- function(value) {
  .val <- .Call(C_producer_pkg_new_weight, .call = sys.call(), value)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust fn `weight_value` (lib.rs:1081:8)
#' @title weight_value
#' @description Read a weight's value
#' @param weight A weight from new_weight()
#' @return The weight's value
#' @export
#' @source Generated by miniextendr from Rust fn `weight_value`
weight_value <- function(weight) {
  .val <- .Call(C_producer_pkg_weight_value, .call = sys.call(), weight)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# Generated from Rust impl `Counter` for `SimpleCounter` (lib.rs:309:18)
# Trait methods and consts for SimpleCounter implementing Counter
# Generated by #[miniextendr] impl Counter for SimpleCounter

SimpleCounter$Counter <- new.env(parent = emptyenv())

#' @description \code{SimpleCounter$Counter$value()}: Get the current counter value.
#' @name SimpleCounter$Counter$value
#' @rdname SimpleCounter
SimpleCounter$Counter$value <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__value, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$Counter$value, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$increment()}: Increment the counter by its default step.
#' @name SimpleCounter$Counter$increment
#' @rdname SimpleCounter
SimpleCounter$Counter$increment <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__increment, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$increment, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$add()}: Add a specific value to the counter.
#' @name SimpleCounter$Counter$add
#' @rdname SimpleCounter
SimpleCounter$Counter$add <- function(.mx_self, n) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__add, .call = sys.call(), .mx_self, n)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$add, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$panic_plain()}: Panic with a plain message so the consumer can test rust_error class layering.
#' @name SimpleCounter$Counter$panic_plain
#' @rdname SimpleCounter
SimpleCounter$Counter$panic_plain <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__panic_plain, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$panic_plain, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$error_with_class()}: Use error!() with a custom class so the consumer can test user-class layering.
#' @name SimpleCounter$Counter$error_with_class
#' @rdname SimpleCounter
SimpleCounter$Counter$error_with_class <- function(.mx_self, class_name) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__error_with_class, .call = sys.call(), .mx_self, class_name)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$error_with_class, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_error()}: Bare error!() — no user class, so the consumer verifies plain rust_error.
#' @name SimpleCounter$Counter$raise_error
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_error <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_error, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_error, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_warning()}: warning!() — consumer verifies rust_warning + e$kind round-trip.
#' @name SimpleCounter$Counter$raise_warning
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_warning <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_warning, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_warning, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_warning_without_call()}: Raise a `warning!(call = none, ...)` — verifies that the "no call"
#' marker survives the trait-ABI re-panic, so the consumer's warning has
#' `conditionCall() = NULL` (#1725).
#' @name SimpleCounter$Counter$raise_warning_without_call
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_warning_without_call <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_warning_without_call, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_warning_without_call, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_warning_with_call()}: Raise a `warning!(call = <expr>, ...)` with the call
#' `x$table <- value` — verifies that a given call survives the
#' trait-ABI re-panic, so the consumer's warning reports it instead of
#' the consumer's own call (#1852).
#' @name SimpleCounter$Counter$raise_warning_with_call
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_warning_with_call <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_warning_with_call, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_warning_with_call, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_message()}: message!() — consumer verifies rust_message + e$kind round-trip.
#' @name SimpleCounter$Counter$raise_message
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_message <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_message, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_message, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_condition_classed()}: condition!() with a custom class — consumer verifies catchability + kind.
#' @name SimpleCounter$Counter$raise_condition_classed
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_condition_classed <- function(.mx_self, class_name, msg) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_condition_classed, .call = sys.call(), .mx_self, class_name, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_condition_classed, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_error_with_data()}: Raise an error with structured data fields — tests ConditionData
#' round-trip through from_tagged_sexp slot \[4\] (issue #996 path-1).
#' @name SimpleCounter$Counter$raise_error_with_data
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_error_with_data <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_error_with_data, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_error_with_data, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_arg_error()}: arg_error!() — consumer verifies kind, param and its own crate classes.
#' @name SimpleCounter$Counter$raise_arg_error
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_arg_error <- function(.mx_self, mode) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_arg_error, .call = sys.call(), .mx_self, mode)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_arg_error, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Counter$raise_error_with_parents()}: Raise an error whose cause is a Rust condition with its own call,
#' whose own cause is the condition R raised: verifies that both kinds of
#' cause (`e$parent`, #1874) survive the trait-ABI re-panic, the given
#' call included.
#' @name SimpleCounter$Counter$raise_error_with_parents
#' @rdname SimpleCounter
SimpleCounter$Counter$raise_error_with_parents <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Counter__raise_error_with_parents, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Counter$raise_error_with_parents, ".__mx_instance__") <- TRUE

# Generated from Rust impl `CallsBack` for `SimpleCounter` (lib.rs:398:20)
# Trait methods and consts for SimpleCounter implementing CallsBack
# Generated by #[miniextendr] impl CallsBack for SimpleCounter

SimpleCounter$CallsBack <- new.env(parent = emptyenv())

#' @description \code{SimpleCounter$CallsBack$add_around()}: Call the R function `f` with no arguments while holding the object
#' mutably, then add 1 to it and return the new value.
#' @name SimpleCounter$CallsBack$add_around
#' @rdname SimpleCounter
SimpleCounter$CallsBack$add_around <- function(.mx_self, f) {
  .val <- .Call(C_producer_pkg_SimpleCounter__CallsBack__add_around, .call = sys.call(), .mx_self, f)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$CallsBack$add_around, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$CallsBack$warn_and_add()}: Queue a warning, then add 1 to the object and return the new value.
#' The implementing package's shim signals the warning as it returns.
#' @name SimpleCounter$CallsBack$warn_and_add
#' @rdname SimpleCounter
SimpleCounter$CallsBack$warn_and_add <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__CallsBack__warn_and_add, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$CallsBack$warn_and_add, ".__mx_instance__") <- TRUE

# Generated from Rust impl `Resettable` for `SimpleCounter` (lib.rs:417:21)
# Trait methods and consts for SimpleCounter implementing Resettable
# Generated by #[miniextendr] impl Resettable for SimpleCounter

SimpleCounter$Resettable <- new.env(parent = emptyenv())

#' @description \code{SimpleCounter$Resettable$reset()}: Reset to the default state.
#' @name SimpleCounter$Resettable$reset
#' @rdname SimpleCounter
SimpleCounter$Resettable$reset <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Resettable__reset, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Resettable$reset, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Resettable$is_default()}: Check if the object is in its default state.
#' @name SimpleCounter$Resettable$is_default
#' @rdname SimpleCounter
SimpleCounter$Resettable$is_default <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Resettable__is_default, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$Resettable$is_default, ".__mx_instance__") <- TRUE

# Generated from Rust impl `Counter` for `StatefulCounter` (lib.rs:463:18)
# Trait methods and consts for StatefulCounter implementing Counter
# Generated by #[miniextendr] impl Counter for StatefulCounter

StatefulCounter$Counter <- new.env(parent = emptyenv())

#' @description \code{StatefulCounter$Counter$value()}: Get the current counter value.
#' @name StatefulCounter$Counter$value
#' @rdname StatefulCounter
StatefulCounter$Counter$value <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__value, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(StatefulCounter$Counter$value, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$increment()}: Increment the counter by its default step.
#' @name StatefulCounter$Counter$increment
#' @rdname StatefulCounter
StatefulCounter$Counter$increment <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__increment, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$increment, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$add()}: Add a specific value to the counter.
#' @name StatefulCounter$Counter$add
#' @rdname StatefulCounter
StatefulCounter$Counter$add <- function(.mx_self, n) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__add, .call = sys.call(), .mx_self, n)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$add, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$panic_plain()}: Panic with a plain message — used by spike tests to verify rust_error class.
#' @name StatefulCounter$Counter$panic_plain
#' @rdname StatefulCounter
StatefulCounter$Counter$panic_plain <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__panic_plain, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$panic_plain, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$error_with_class()}: Panic with a custom class via error!() — used to verify user-class layering.
#' @name StatefulCounter$Counter$error_with_class
#' @rdname StatefulCounter
StatefulCounter$Counter$error_with_class <- function(.mx_self, class_name) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__error_with_class, .call = sys.call(), .mx_self, class_name)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$error_with_class, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_error()}: Raise a bare `error!()` (no user class) — verifies `rust_error` layering
#' and `e$kind == "error"` across the trait-ABI boundary.
#' @name StatefulCounter$Counter$raise_error
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_error <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_error, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_error, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_warning()}: Raise a `warning!()` — verifies `rust_warning` layering and
#' `e$kind == "warning"` across the trait-ABI boundary.
#' @name StatefulCounter$Counter$raise_warning
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_warning <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_warning, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_warning, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_warning_without_call()}: Raise a `warning!(call = none, ...)` — verifies that the "no call"
#' marker survives the trait-ABI re-panic, so the consumer's warning has
#' `conditionCall() = NULL` (#1725).
#' @name StatefulCounter$Counter$raise_warning_without_call
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_warning_without_call <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_warning_without_call, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_warning_without_call, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_warning_with_call()}: Raise a `warning!(call = <expr>, ...)` with the call
#' `x$table <- value` — verifies that a given call survives the
#' trait-ABI re-panic, so the consumer's warning reports it instead of
#' the consumer's own call (#1852).
#' @name StatefulCounter$Counter$raise_warning_with_call
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_warning_with_call <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_warning_with_call, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_warning_with_call, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_message()}: Raise a `message!()` — verifies `rust_message` layering and
#' `e$kind == "message"` across the trait-ABI boundary.
#' @name StatefulCounter$Counter$raise_message
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_message <- function(.mx_self, msg) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_message, .call = sys.call(), .mx_self, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_message, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_condition_classed()}: Raise a classed `condition!()` — verifies the custom class is catchable
#' and `e$kind == "condition"` across the trait-ABI boundary.
#' @name StatefulCounter$Counter$raise_condition_classed
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_condition_classed <- function(.mx_self, class_name, msg) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_condition_classed, .call = sys.call(), .mx_self, class_name, msg)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_condition_classed, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_error_with_data()}: Raise an `error!()` with structured `data =` fields — verifies that
#' `ConditionData` survives the trait-ABI vtable re-panic path
#' (`from_tagged_sexp` slot 4 round-trip, issue #996 path-1).
#' @name StatefulCounter$Counter$raise_error_with_data
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_error_with_data <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_error_with_data, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_error_with_data, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_arg_error()}: Raise an `arg_error!()` for argument `mode` — verifies that the
#' argument error keeps `e$kind == "conversion"` and `e$param` across the
#' trait-ABI boundary and takes the implementing package's
#' `conversion_error_class`, whichever package calls it.
#' @name StatefulCounter$Counter$raise_arg_error
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_arg_error <- function(.mx_self, mode) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_arg_error, .call = sys.call(), .mx_self, mode)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_arg_error, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Counter$raise_error_with_parents()}: Raise an error whose cause is a Rust condition with its own call,
#' whose own cause is the condition R raised: verifies that both kinds of
#' cause (`e$parent`, #1874) survive the trait-ABI re-panic, the given
#' call included.
#' @name StatefulCounter$Counter$raise_error_with_parents
#' @rdname StatefulCounter
StatefulCounter$Counter$raise_error_with_parents <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Counter__raise_error_with_parents, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Counter$raise_error_with_parents, ".__mx_instance__") <- TRUE

# Generated from Rust impl `Resettable` for `StatefulCounter` (lib.rs:545:21)
# Trait methods and consts for StatefulCounter implementing Resettable
# Generated by #[miniextendr] impl Resettable for StatefulCounter

StatefulCounter$Resettable <- new.env(parent = emptyenv())

#' @description \code{StatefulCounter$Resettable$reset()}: Reset to the default state.
#' @name StatefulCounter$Resettable$reset
#' @rdname StatefulCounter
StatefulCounter$Resettable$reset <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Resettable__reset, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(StatefulCounter$Resettable$reset, ".__mx_instance__") <- TRUE

#' @description \code{StatefulCounter$Resettable$is_default()}: Check if the object is in its default state.
#' @name StatefulCounter$Resettable$is_default
#' @rdname StatefulCounter
StatefulCounter$Resettable$is_default <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_StatefulCounter__Resettable__is_default, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(StatefulCounter$Resettable$is_default, ".__mx_instance__") <- TRUE

# Generated from Rust impl `Tagged` for `LabelledValue` (lib.rs:618:17)
# Trait methods and consts for LabelledValue implementing Tagged
# Generated by #[miniextendr] impl Tagged for LabelledValue

LabelledValue$Tagged <- new.env(parent = emptyenv())

#' @description \code{LabelledValue$Tagged$labels()}: The labels kept in the implementor's sidecar.
#' @name LabelledValue$Tagged$labels
#' @rdname LabelledValue
LabelledValue$Tagged$labels <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_LabelledValue__Tagged__labels, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(LabelledValue$Tagged$labels, ".__mx_instance__") <- TRUE

#' @description Arguments of \code{LabelledValue$Tagged$add_label()}:
#'
#' \describe{
#'   \item{\code{label}}{The label to append}
#' }
#' @name LabelledValue$Tagged$add_label
#' @rdname LabelledValue
LabelledValue$Tagged$add_label <- function(.mx_self, label) {
  .val <- .Call(C_producer_pkg_LabelledValue__Tagged__add_label, .call = sys.call(), .mx_self, label)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(LabelledValue$Tagged$add_label, ".__mx_instance__") <- TRUE

# Generated from Rust impl `AliasedValues` for `SimpleCounter` (lib.rs:1032:44)
# Trait methods and consts for SimpleCounter implementing AliasedValues
# Generated by #[miniextendr] impl AliasedValues for SimpleCounter

SimpleCounter$AliasedValues <- new.env(parent = emptyenv())

#' @name SimpleCounter$AliasedValues$count
#' @rdname SimpleCounter
SimpleCounter$AliasedValues$count <- function(.mx_self) {
  .val <- .Call(C_producer_pkg_SimpleCounter__AliasedValues__count, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$AliasedValues$count, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$AliasedValues$echo()}: Return the supplied values unchanged.
#' @name SimpleCounter$AliasedValues$echo
#' @rdname SimpleCounter
SimpleCounter$AliasedValues$echo <- function(.mx_self, values) {
  .val <- .Call(C_producer_pkg_SimpleCounter__AliasedValues__echo, .call = sys.call(), .mx_self, values)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$AliasedValues$echo, ".__mx_instance__") <- TRUE

# Generated from Rust impl `Weighs` for `SimpleCounter` (lib.rs:1050:32)
# Trait methods and consts for SimpleCounter implementing Weighs
# Generated by #[miniextendr] impl Weighs for SimpleCounter

SimpleCounter$Weighs <- new.env(parent = emptyenv())

#' @description \code{SimpleCounter$Weighs$weigh()}: The implementor's value plus the weight's.
#' @name SimpleCounter$Weighs$weigh
#' @rdname SimpleCounter
SimpleCounter$Weighs$weigh <- function(.mx_self, weight) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Weighs__weigh, .call = sys.call(), .mx_self, weight)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$Weighs$weigh, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Weighs$load()}: Add the implementor's value to the weight, held mutably for the call.
#' @name SimpleCounter$Weighs$load
#' @rdname SimpleCounter
SimpleCounter$Weighs$load <- function(.mx_self, weight) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Weighs__load, .call = sys.call(), .mx_self, weight)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .mx_self
}
attr(SimpleCounter$Weighs$load, ".__mx_instance__") <- TRUE

#' @description \code{SimpleCounter$Weighs$count_dots()}: How many arguments the dots hold.
#' @name SimpleCounter$Weighs$count_dots
#' @rdname SimpleCounter
SimpleCounter$Weighs$count_dots <- function(.mx_self, ...) {
  if (...length()) .miniextendr_check_dots(...names(), ...length(), character(), allow = "trace")
  .val <- .Call(C_producer_pkg_SimpleCounter__Weighs__count_dots, .call = sys.call(), .mx_self, list(...))
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$Weighs$count_dots, ".__mx_instance__") <- TRUE

# Generated from Rust impl `Captures` for `SimpleCounter` (lib.rs:1089:34)
# Trait methods and consts for SimpleCounter implementing Captures
# Generated by #[miniextendr] impl Captures for SimpleCounter

SimpleCounter$Captures <- new.env(parent = emptyenv())

SimpleCounter$Captures$capture <- function(.mx_self, cond, tidy, environment) {
  .val <- .Call(C_producer_pkg_SimpleCounter__Captures__capture, .call = sys.call(), .mx_self, if (missing(cond)) quote(expr=) else list(substitute(cond), if ((base::identical(base::sys.call()[[1L]], quote(.local)) && base::inherits(base::sys.function(base::sys.parent()), "MethodDefinition")) || (base::inherits(base::sys.function(), "S7_method") && base::inherits(base::sys.function(base::sys.parent()), "S7_generic"))) parent.frame(2L) else parent.frame()), if (missing(tidy)) quote(expr=) else rlang::enquo(tidy), environment)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
attr(SimpleCounter$Captures$capture, ".__mx_instance__") <- TRUE

# Generated from Rust derive(Vctrs) on `ProducerTemp` (lib.rs:705:12)
#' @export
format.producer_temp <- function(x, ...) {
  format(unclass(x), ...)
}

#' @importFrom vctrs vec_ptype_abbr
#' @export
vec_ptype_abbr.producer_temp <- function(x, ...) {
  "degC"
}

#' @importFrom vctrs vec_ptype_full
#' @export
vec_ptype_full.producer_temp <- function(x, ...) {
  "producer_temp"
}

#' @importFrom vctrs vec_proxy
#' @export
vec_proxy.producer_temp <- function(x, ...) {
  unclass(x)
}

#' @importFrom vctrs vec_restore new_vctr
#' @export
vec_restore.producer_temp <- function(x, to, ...) {
  vctrs::new_vctr(x, class = "producer_temp", inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.producer_temp.producer_temp <- function(x, y, ...) {
  vctrs::new_vctr(double(0), class = "producer_temp", inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_cast
#' @export
vec_cast.producer_temp.producer_temp <- function(x, to, ...) {
  x
}

#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.producer_temp.double <- function(x, y, ...) {
  vctrs::new_vctr(double(0), class = "producer_temp", inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.double.producer_temp <- function(x, y, ...) {
  vctrs::new_vctr(double(0), class = "producer_temp", inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_cast new_vctr
#' @export
vec_cast.producer_temp.double <- function(x, to, ...) {
  vctrs::new_vctr(as.double(x), class = "producer_temp", inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_cast vec_data
#' @export
vec_cast.double.producer_temp <- function(x, to, ...) {
  vctrs::vec_data(x)
}

# Generated from Rust derive(Vctrs) on `ProducerOvenTemp` (lib.rs:746:12)
#' @export
format.producer_oven_temp <- function(x, ...) {
  format(unclass(x), ...)
}

#' @importFrom vctrs vec_ptype_full
#' @export
vec_ptype_full.producer_oven_temp <- function(x, ...) {
  "producer_oven_temp"
}

#' @importFrom vctrs vec_proxy
#' @export
vec_proxy.producer_oven_temp <- function(x, ...) {
  unclass(x)
}

#' @importFrom vctrs vec_restore new_vctr
#' @export
vec_restore.producer_oven_temp <- function(x, to, ...) {
  vctrs::new_vctr(x, class = c("producer_oven_temp", "producer_temp"), inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.producer_oven_temp.producer_oven_temp <- function(x, y, ...) {
  vctrs::new_vctr(double(0), class = c("producer_oven_temp", "producer_temp"), inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_cast
#' @export
vec_cast.producer_oven_temp.producer_oven_temp <- function(x, to, ...) {
  x
}

#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.producer_oven_temp.producer_temp <- function(x, y, ...) {
  vctrs::new_vctr(double(0), class = "producer_temp", inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_ptype2 new_vctr
#' @export
vec_ptype2.producer_temp.producer_oven_temp <- function(x, y, ...) {
  vctrs::new_vctr(double(0), class = "producer_temp", inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_cast new_vctr vec_data
#' @export
vec_cast.producer_temp.producer_oven_temp <- function(x, to, ...) {
  vctrs::new_vctr(vctrs::vec_data(x), class = "producer_temp", inherit_base_type = FALSE)
}

#' @importFrom vctrs vec_cast new_vctr vec_data
#' @export
vec_cast.producer_oven_temp.producer_temp <- function(x, to, ...) {
  vctrs::new_vctr(vctrs::vec_data(x), class = c("producer_oven_temp", "producer_temp"), inherit_base_type = FALSE)
}

# nocov end
# nolint end
