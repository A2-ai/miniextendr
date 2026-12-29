# `s3(r_data_accessors, lookup = "list", list_methods)` (#2896): `length`,
# `[`, `c`, `unlist` and `with` give for a pointer what they give for
# `as.list(x)`.
#
# Fixtures: `ListRecord` (`list_record`) and `ListPoint` (`list_point`) in
# `src/rust/rdata_list_methods_tests.rs`; `SidecarS3Get` has the list lookup
# without the option.

caught <- function(expr) tryCatch(expr, error = identity)

record <- function(level = 1L, child = c(u = "a", v = "b")) {
  new_list_record(level, child)
}

test_that("length() counts the elements of as.list()", {
  x <- record()
  expect_identical(length(x), 4L)
  expect_identical(length(x), length(as.list(x)))
  expect_identical(length(x), length(names(x)))
  expect_identical(length(new_list_point(1)), 1L)
  expect_identical(seq_along(x), 1:4)
})

test_that("`[` takes the indices a list takes and returns a plain list", {
  x <- record()
  l <- as.list(x)
  expect_null(l$label)
  expect_identical(x[2:3], l[2:3])
  expect_identical(x[-1], l[-1])
  expect_identical(x[c(TRUE, FALSE)], l[c(TRUE, FALSE)])
  expect_identical(x[], l)
  expect_identical(x[integer()], l[integer()])
  expect_identical(x[NULL], l[NULL])
  expect_identical(x[0], l[0])
  expect_identical(x[NA], l[NA])
  expect_identical(x[9], l[9])
  expect_identical(x[c("child", "level")], l[c("child", "level")])
  # An unknown name, and a name only the fallback answers, as `as.list()`
  # has it.
  expect_identical(x$extra, 99L)
  expect_identical(x[c("level", "nope", "extra")], l[c("level", "nope", "extra")])
  expect_identical(class(x[1]), "list")
  expect_error(x[list(1)], "invalid subscript type 'list'")
  e <- caught(x[1, 2])
  expect_s3_class(e, "miniextendr_error_unused_argument")
  expect_equal(conditionCall(e), quote(x[1, 2]))
})

test_that("rev(), head(), tail(), Map() and Filter() work as on the list", {
  x <- record()
  l <- as.list(x)
  expect_identical(rev(x), rev(l))
  expect_identical(head(x, 2), head(l, 2))
  expect_identical(head(x, -1), head(l, -1))
  expect_identical(tail(x, 2), tail(l, 2))
  expect_identical(Map(list, x, 1:4), Map(list, l, 1:4))
  expect_identical(Map(identity, x), Map(identity, l))
  expect_identical(Filter(is.integer, x), Filter(is.integer, l))
  expect_identical(lapply(x, class), lapply(l, class))
})

test_that("c() combines as the list does, with later pointers of such a class", {
  x <- record()
  l <- as.list(x)
  p <- new_list_point(2)
  expect_identical(c(x), l)
  expect_identical(c(x, 1, z = 2, NULL), c(l, 1, z = 2, NULL))
  expect_identical(c(k = x, 1), c(k = l, 1))
  expect_identical(c(x, p), c(l, as.list(p)))
  expect_identical(c(a = x, b = p), c(a = l, b = as.list(p)))
  expect_identical(c(x, x), c(l, l))
  expect_identical(c(x, list(p)), c(l, list(p)))
  expect_identical(c(x, mean), c(l, mean))
  expect_identical(c(x, p, use.names = FALSE), c(l, as.list(p), use.names = FALSE))
  expect_identical(c(x, p, recursive = TRUE), c(l, as.list(p), recursive = TRUE))
  # A pointer of a class without the methods stays one element.
  s <- new_sidecars3get(1L)
  expect_identical(c(x, s = s), c(l, s = s))
  # A language object among the fields is not evaluated.
  q <- record(child = quote(undefined_name + 1))
  expect_identical(c(q, 1), c(as.list(q), 1))
})

test_that("unlist() flattens as the list does and keeps a nested pointer whole", {
  x <- record()
  l <- as.list(x)
  expect_identical(unlist(x), unlist(l))
  expect_identical(unlist(x), c(level = "1", double = "2", child.u = "a", child.v = "b"))
  expect_identical(unlist(x, use.names = FALSE), unlist(l, use.names = FALSE))
  deep <- record(child = list(a = list(1, 2)))
  expect_identical(unlist(deep, recursive = FALSE), unlist(as.list(deep), recursive = FALSE))

  outer <- record(2L, child = x)
  flat <- unlist(outer)
  expect_identical(flat, unlist(as.list(outer)))
  expect_type(flat, "list")
  expect_identical(names(flat), c("level", "double", "child"))
  expect_identical(flat$child, x)
})

test_that("a nested pointer is one element of `[`, c() and as.list()", {
  x <- record()
  outer <- record(2L, child = x)
  l <- as.list(outer)
  expect_identical(outer["child"], list(child = x))
  expect_identical(c(outer, 1), c(l, 1))
  expect_identical(length(outer), 4L)
  expect_identical(with(outer, child$level), 1L)
})

test_that("with() sees the fields first, then the caller's variables", {
  x <- record(3L)
  f <- function() {
    level <- 100L
    other <- 10L
    with(x, level + other)
  }
  expect_identical(f(), 13L)
  expect_identical(f(), {
    other <- 10L
    with(as.list(x), level + other)
  })
  g <- function(data, k) with(data, k)
  expect_identical(g(x, 5), 5)
  # An assignment stays in the evaluation, as for a list.
  expect_identical(with(x, {
    level <- 7L
    level
  }), 7L)
  expect_identical(x$level, 3L)
  expect_error(with(x, no_such_variable), "no_such_variable")
})

test_that("the object still prints, compares and passes to Rust", {
  x <- record(5L)
  expect_output(print(x), "pointer")
  expect_output(str(x), "list_record")
  expect_true(identical(x, x))
  expect_false(is.null(x) || length(x) == 0)
  expect_identical(miniextendr:::list_record_level(x), 5L)
  expect_identical(miniextendr:::list_record_identity(x), x)
  p <- new_list_point(1)
  expect_error(miniextendr:::list_record_level(p), "list_record|ListRecord")
  x$level <- 6L
  expect_identical(x[["level"]], 6L)
  expect_identical(x["level"], list(level = 6L))
})

test_that("selection skips unused fields and reads repeated computed fields once", {
  x <- record(6L)
  expect_identical(x[c("level", "missing")], structure(list(6L, NULL), names = c("level", NA_character_)))
  expect_identical(miniextendr:::list_record_reads(x), 0L)
  forced <- 0L
  expect_identical(x[{forced <- forced + 1L; c(2L, 1L, 2L)}],
                   list(double = 12L, level = 6L, double = 12L))
  expect_identical(forced, 1L)
  expect_identical(miniextendr:::list_record_reads(x), 1L)
  x$level <- .Machine$integer.max
  expect_identical(x["level"], list(level = .Machine$integer.max))
})

test_that("the native projection holds just the distinct, known positions", {
  x <- record(6L)
  subset <- getS3method("[", "list_record")
  probe <- new.env(parent = environment(subset))
  get_fields <- get(".rdata_list_ListRecord", envir = probe)
  probe$.rdata_list_ListRecord <- function(x, index) {
    out <- get_fields(x, index)
    observed <<- list(index, length(out))
    out
  }
  environment(subset) <- probe
  observed <- NULL
  for (i in list(c(4L, 3L, 4L, NA_integer_), c("absent", "label", "label"),
                 c(NA_integer_, 100L), integer())) {
    expect_identical(subset(x, i), as.list(x)[i])
    positions <- seq_along(names(x))
    names(positions) <- names(x)
    expected <- unname(which(positions %in% positions[i]))
    expect_identical(observed, list(expected, length(expected)))
  }
})

test_that("batch replacement commits Rust and sidecar fields in one operation", {
  x <- record()
  alias <- x
  y <- new.env()
  x[c(4L, 1L, 3L)] <- list(y, 8L, "new")
  expect_identical(as.list(alias), list(level = 8L, double = 16L, label = "new", child = y))
  x[c("label", "child")] <- list(NULL, NULL)
  expect_identical(as.list(alias), list(level = 8L, double = 16L, label = NULL, child = NULL))
  x[integer()] <- list()
  expect_identical(x$level, 8L)
})

test_that("all failed replacements are reported before any field changes", {
  x <- record()
  before <- as.list(x)
  err <- caught(x[c("child", "level", "label", "double", "unknown")] <-
                  list(new.env(), "wrong", list(1L), 0L, 1L))
  expect_s3_class(err, "miniextendr_field_assignment")
  expect_identical(err$fields, c("level", "label", "double", "unknown"))
  expect_identical(err$reason, c("conversion", "conversion", "read_only", "unknown"))
  expect_identical(err$expected, c("i32", "Option<String>", "writable field", "known field"))
  expect_identical(err$actual, c("character", "list", "integer", "integer"))
  expect_false(is.null(conditionCall(err)))
  for (name in c("level", "label", "double", "unknown")) {
    expect_match(conditionMessage(err), name, fixed = TRUE)
  }
  expect_error(x[c(1L, 3L)] <- list(7L, list(1L)), "label")
  expect_error(x[c(1, 1)] <- list(2L, 3L), "twice")
  expect_error(x[NA_integer_] <- list(2L), "missing")
  expect_error(x[1:2] <- list(1L), "one replacement")
  expect_error(x[1] <- 1L, "list")
  expect_identical(as.list(x), before)
})

test_that("non-conversion failures have the same diagnostic columns", {
  x <- record()
  err <- caught(x[c(1L, 1L, NA_integer_)] <- list(4L, 7L, NULL))
  expect_identical(err$fields, c("level", NA_character_))
  expect_identical(err$reason, c("duplicate", "unknown"))
  expect_identical(err$expected, c("unique field", "known field"))
  expect_identical(err$actual, c("integer", "NULL"))
  expect_identical(x$level, 1L)
  err <- caught(x[1:2] <- list(4L))
  expect_identical(err$fields, NA_character_)
  expect_identical(err$reason, "shape")
  expect_identical(err$expected, "list of length 2")
  expect_identical(err$actual, "list of length 1")
})

test_that("a list or environment carrying the pointer keeps R's own methods", {
  l <- list(.ptr = record(), own = 1)
  x <- structure(l, class = "list_record")
  expect_identical(length(x), 2L)
  expect_identical(x["own"], list(own = 1))
  expect_identical(c(x, z = 2), c(l, z = 2))
  expect_identical(unlist(x), unlist(l))
  k <- 2
  expect_identical(with(x, own + k), 3)
  x["own"] <- list(4)
  expect_identical(x["own"], list(own = 4))
  expect_identical(as.list(l$.ptr)$level, 1L)

  e <- list2env(l, envir = new.env())
  class(e) <- "list_record"
  expect_identical(length(e), 2L)
  expect_identical(with(e, own + k), 3)
})

test_that("a restored pointer refused on every read is refused here too", {
  p <- unserialize(serialize(new_list_point(1), NULL))
  for (read in alist(length(p), p[1], c(p, 1), unlist(p), with(p, px))) {
    expect_s3_class(caught(eval(read)), "list_point_saved")
  }
  l <- structure(list(px = 1), class = "list_point")
  for (read in alist(length(l), l[1], c(l, 1), unlist(l), with(l, px))) {
    expect_s3_class(caught(eval(read)), "list_point_saved")
  }
})

test_that("a class without the option behaves as before", {
  x <- new_sidecars3get(1L)
  expect_identical(length(x), 1L)
  expect_error(x[1], "not subsettable")
  expect_error(rev(x), "not subsettable")
  expect_identical(c(x, 1), list(x, 1))
  expect_identical(unlist(x), x)
  expect_error(with(x, level), "envir")
  expect_null(utils::getS3method("[<-", "list_point", optional = TRUE))
  for (generic in c("length", "[", "[<-", "c", "unlist", "with")) {
    expect_null(utils::getS3method(generic, "SidecarS3Get", optional = TRUE))
    expect_type(utils::getS3method(generic, "list_record", optional = TRUE), "closure")
  }
})

test_that("setting an attribute changes the caller's pointer", {
  # R never copies an external pointer (docs/CLASS_SYSTEMS.md).
  relabel <- function(o) {
    attr(o, "note") <- "set"
    invisible()
  }
  x <- record()
  relabel(x)
  expect_identical(attr(x, "note"), "set")
  y <- structure(x, tag = 1)
  expect_identical(attr(x, "tag"), 1)
  reclass <- function(o) {
    class(o) <- "other"
    invisible()
  }
  reclass(x)
  expect_identical(class(x), "other")
})

test_that("a staged write and mixed read survive collection on allocation", {
  skip_gc_stress_if_disabled()
  with_gc_torture(miniextendr:::gc_stress_sidecar_projection())
  succeed()
})
