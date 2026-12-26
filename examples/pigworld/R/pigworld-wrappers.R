# ---- AUTO-GENERATED FILE - DO NOT EDIT ----
# miniextendr-api 0.1.0 | fnv1a-64 of the normalized lines below: d4497fa6af925ddd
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
  i <- length(frames) - 1L
  while (i > 0L && !identical(frames[[i]], env)) i <- i - 1L
  if (i == 0L) return(NULL)
  call <- sys.call(i)
  generic <- env[[".Generic"]]
  bind <- if (is.null(generic)) {
    if (length(call) != 3L || !identical(call[[2L]], quote(deparse.level))) return(call)
    call[[1L]]
  } else if (!is.character(generic) || length(generic) != 1L) {
    return(call)
  } else switch(generic, rbind = quote(rbind), cbind = quote(cbind))
  if (!is.null(bind)) {
    p <- sys.parents()[[i]]
    if (p > 0L && is.name(bind) && identical(sys.function(p), baseenv()[[as.character(bind)]])) {
      user <- sys.call(p)
      user[[1L]] <- bind
      return(user)
    }
    if (is.null(generic)) return(call)
  }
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
.miniextendr_conversion_error_class <- NULL

# Generated from Rust impl `World` (world.rs:58:6)
#' @name World
#' @rdname World
#' @title A world of pigs
#' @description
#' A `World` holds the pigs, the clock, the random number generator and the
#' parameters of one simulation. Create one with `World$new()`, move it
#' forward with `$step()` or `$run()`, and look at it with the other methods.
#'
#' A world changes in place: after `b <- a`, both names stand for the same
#' pigs.
#' @export
World <- new.env(parent = emptyenv())

# World::new (world.rs:84:12)
#' @description \code{World$new()}: Create a world. The pigs start around the origin with 50 energy each.
#' @return `World$new()`: a `World`.
#' @examples
#' world <- World$new(
#'   n_initial = 50,
#'   food_per_tick = 4,
#'   move_cost = 1,
#'   reproduction_threshold = 80,
#'   max_age = 100,
#'   interaction_radius = 2,
#'   seed = 42
#' )
#' world$run(100)
#' world$summary()
#' head(world$snapshot())
#' @details
#' \describe{
#'   \item{\code{n_initial}}{Number of pigs at the start.}
#'   \item{\code{food_per_tick}}{Energy each pig gains per tick.}
#'   \item{\code{move_cost}}{Energy each pig spends per tick.}
#'   \item{\code{reproduction_threshold}}{A pig with more energy than this has a
#'   piglet.}
#'   \item{\code{max_age}}{Age, in ticks, at which a pig dies.}
#'   \item{\code{interaction_radius}}{Pigs closer than this compete for food.}
#'   \item{\code{seed}}{Seed of the random number generator. The same seed gives the
#'   same world.}
#' }
#' @name World$new
#' @rdname World
World$new <- function(n_initial, food_per_tick, move_cost, reproduction_threshold, max_age, interaction_radius, seed) {
  if (!isTRUE(is.numeric(n_initial) || is.logical(n_initial) || is.raw(n_initial))) .miniextendr_arg_error("n_initial", "must be numeric, logical, or raw")
  if (!isTRUE(length(n_initial) == 1L)) .miniextendr_arg_error("n_initial", "must have length 1")
  if (!isTRUE(is.raw(n_initial) || n_initial >= 0)) .miniextendr_arg_error("n_initial", "must be non-negative")
  if (!is.double(food_per_tick)) .miniextendr_arg_error("food_per_tick", "must be double")
  if (!isTRUE(length(food_per_tick) == 1L)) .miniextendr_arg_error("food_per_tick", "must have length 1")
  if (!is.double(move_cost)) .miniextendr_arg_error("move_cost", "must be double")
  if (!isTRUE(length(move_cost) == 1L)) .miniextendr_arg_error("move_cost", "must have length 1")
  if (!is.double(reproduction_threshold)) .miniextendr_arg_error("reproduction_threshold", "must be double")
  if (!isTRUE(length(reproduction_threshold) == 1L)) .miniextendr_arg_error("reproduction_threshold", "must have length 1")
  if (!isTRUE(is.numeric(max_age) || is.logical(max_age) || is.raw(max_age))) .miniextendr_arg_error("max_age", "must be numeric, logical, or raw")
  if (!isTRUE(length(max_age) == 1L)) .miniextendr_arg_error("max_age", "must have length 1")
  if (!isTRUE(is.raw(max_age) || max_age >= 0)) .miniextendr_arg_error("max_age", "must be non-negative")
  if (!is.double(interaction_radius)) .miniextendr_arg_error("interaction_radius", "must be double")
  if (!isTRUE(length(interaction_radius) == 1L)) .miniextendr_arg_error("interaction_radius", "must have length 1")
  if (!isTRUE(is.numeric(seed) || is.logical(seed) || is.raw(seed))) .miniextendr_arg_error("seed", "must be numeric, logical, or raw")
  if (!isTRUE(length(seed) == 1L)) .miniextendr_arg_error("seed", "must have length 1")
  if (!isTRUE(is.raw(seed) || seed >= 0)) .miniextendr_arg_error("seed", "must be non-negative")
  .val <- .Call(C_pigworld_World__new, .call = sys.call(), n_initial, food_per_tick, move_cost, reproduction_threshold, max_age, interaction_radius, seed)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  class(.val) <- "World"
  .val
}

# World::step (world.rs:120:12)
#' @description \code{World$step()}: Move the world forward by one tick.
#' @return `$step()` and `$run()`: the world itself, invisibly.
#' @name World$step
#' @rdname World
World$step <- function() {
  .val <- .Call(C_pigworld_World__step, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.mx_self)
}

# World::run (world.rs:175:12)
#' @description \code{World$run()}: Move the world forward by several ticks, in one call from R to Rust.
#'
#' \describe{
#'   \item{\code{steps}}{Number of ticks.}
#' }
#' @name World$run
#' @rdname World
World$run <- function(steps) {
  if (!isTRUE(is.numeric(steps) || is.logical(steps) || is.raw(steps))) .miniextendr_arg_error("steps", "must be numeric, logical, or raw")
  if (!isTRUE(length(steps) == 1L)) .miniextendr_arg_error("steps", "must have length 1")
  if (!isTRUE(is.raw(steps) || steps >= 0)) .miniextendr_arg_error("steps", "must be non-negative")
  .val <- .Call(C_pigworld_World__run, .call = sys.call(), .mx_self, steps)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  invisible(.mx_self)
}

# World::get_tick (world.rs:185:12)
#' @description \code{World$get_tick()}: The number of ticks so far.
#' @return `$get_tick()` and `$population()`: an integer.
#' @name World$get_tick
#' @rdname World
World$get_tick <- function() {
  .val <- .Call(C_pigworld_World__get_tick, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# World::population (world.rs:190:12)
#' @description \code{World$population()}: The number of living pigs.
#' @name World$population
#' @rdname World
World$population <- function() {
  .val <- .Call(C_pigworld_World__population, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# World::x_positions (world.rs:198:12)
#' @description \code{World$x_positions()}: The x coordinates of the living pigs.
#' @return `$x_positions()`, `$y_positions()`, `$energies()` and `$ages()`: a
#'   numeric vector with one element per pig.
#' @name World$x_positions
#' @rdname World
World$x_positions <- function() {
  .val <- .Call(C_pigworld_World__x_positions, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# World::y_positions (world.rs:203:12)
#' @description \code{World$y_positions()}: The y coordinates of the living pigs.
#' @name World$y_positions
#' @rdname World
World$y_positions <- function() {
  .val <- .Call(C_pigworld_World__y_positions, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# World::energies (world.rs:208:12)
#' @description \code{World$energies()}: The energy of the living pigs.
#' @name World$energies
#' @rdname World
World$energies <- function() {
  .val <- .Call(C_pigworld_World__energies, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# World::ages (world.rs:213:12)
#' @description \code{World$ages()}: The ages of the living pigs, in ticks.
#' @name World$ages
#' @rdname World
World$ages <- function() {
  .val <- .Call(C_pigworld_World__ages, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# World::age_histogram (world.rs:221:12)
#' @description \code{World$age_histogram()}: The number of living pigs per ten ticks of age.
#' @return `$age_histogram()`: an integer vector with the pigs aged 0 to 9, 10
#'   to 19 and so on, up to the oldest pig. It is empty when no pig is alive.
#' @name World$age_histogram
#' @rdname World
World$age_histogram <- function() {
  .val <- .Call(C_pigworld_World__age_histogram, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

# World::snapshot (world.rs:233:12)
#' @description \code{World$snapshot()}: All living pigs as a data frame.
#' @return `$snapshot()`: a data frame with one row per pig and the columns
#'   `id`, `x`, `y`, `energy` and `age`. Later ticks don't change it.
#' @name World$snapshot
#' @rdname World
World$snapshot <- function() {
  .val <- .Call(C_pigworld_World__snapshot, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value") && isTRUE(attr(.val, "__rust_condition__"))) return(.miniextendr_raise_condition(.val, sys.call()))
  .val
}

# World::summary (world.rs:240:12)
#' @description \code{World$summary()}: The tick, the number of pigs and their mean energy in one line of text.
#' @return `$summary()`: a string.
#' @name World$summary
#' @rdname World
World$summary <- function() {
  .val <- .Call(C_pigworld_World__summary, .call = sys.call(), .mx_self)
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}

#' @rdname World
#' @param self The object instance.
#' @param name Method name for dispatch.
#' @export
`$.World` <- function(self, name) {
  .miniextendr_env_method(self, name, World)
}
#' @rdname World
#' @param ... Refused: `[[` takes one name.
#' @param exact Ignored: names match exactly.
#' @export
`[[.World` <- function(self, name, ..., exact = TRUE) {
  if (...length()) .miniextendr_check_dots(...names(), ...length(), c("self", "name", "exact"), call = environment())
  .miniextendr_env_method(self, name, World)
}

# Generated from Rust fn `distance` (lib.rs:21:8)
#' @title Distance between two points
#' @description The length of a straight line between two points on a plane.
#' @param x1,y1 Coordinates of the first point.
#' @param x2,y2 Coordinates of the second point.
#' @return The distance, a single number.
#' @examples
#' distance(0, 0, 3, 4)
#' @export
distance <- function(x1, y1, x2, y2) {
  if (!is.double(x1)) .miniextendr_arg_error("x1", "must be double")
  if (!isTRUE(length(x1) == 1L)) .miniextendr_arg_error("x1", "must have length 1")
  if (!is.double(y1)) .miniextendr_arg_error("y1", "must be double")
  if (!isTRUE(length(y1) == 1L)) .miniextendr_arg_error("y1", "must have length 1")
  if (!is.double(x2)) .miniextendr_arg_error("x2", "must be double")
  if (!isTRUE(length(x2) == 1L)) .miniextendr_arg_error("x2", "must have length 1")
  if (!is.double(y2)) .miniextendr_arg_error("y2", "must be double")
  if (!isTRUE(length(y2) == 1L)) .miniextendr_arg_error("y2", "must have length 1")
  .Call(C_pigworld__mx_frame_distance, environment())
}

# nocov end
# nolint end
