# ALTREP ownership policies: duplication, native buffers, iterator caches.
# Fixtures: src/rust/altrep_ownership_tests.rs.

is_altrep <- function(x) miniextendr:::unsafe_C_altrep_sexp_is_altrep(x)

# region: duplicate = "clone" -------------------------------------------------

test_that("a generated ALTREP handle roots data1 under gctorture", {
  skip_gc_stress_if_disabled()
  result <- with_gc_torture(miniextendr:::gc_stress_altrep_checked_borrow())
  expect_identical(result, 37L)
})

test_that("ALTREP callbacks release checked data1 borrows on every exit", {
  x <- miniextendr:::altrep_cloned_ints(c(10L, 20L))
  visit <- miniextendr:::altrep_visit_cloned_ints
  expect_identical(visit(x, function() length(x), FALSE), 2L)
  expect_error(visit(x, function() length(x), TRUE), class = "miniextendr_borrow_conflict")
  expect_error(visit(x, function() stop("provider exit"), FALSE), "provider exit")
  expect_identical(visit(x, function() 17L, TRUE), 17L)
  got <- withRestarts(visit(x, function() invokeRestart("leave", 8L), TRUE), leave = identity)
  expect_identical(got, 8L)
  expect_identical(x[[2L]], 20L)
})

test_that("a clone-policy copy takes the write and stays ALTREP", {
  x <- miniextendr:::altrep_cloned_ints(c(10L, 20L, 30L))
  y <- x
  y[1L] <- 0L
  expect_identical(x, c(10L, 20L, 30L))
  expect_identical(y, c(0L, 20L, 30L))
  expect_true(is_altrep(x))
  expect_true(is_altrep(y))
})

test_that("a clone-policy copy keeps its own attributes", {
  x <- miniextendr:::altrep_cloned_ints(c(10L, 20L, 30L))
  names(x) <- c("a", "b", "c")
  y <- x
  names(y)[1L] <- "z"
  class(y) <- "tagged"
  expect_identical(names(x), c("a", "b", "c"))
  expect_identical(class(x), "integer")
  v <- as.vector(x)
  expect_null(names(v))
  expect_identical(names(x), c("a", "b", "c"))
  expect_true(is_altrep(y))
})

test_that("modifying a clone-policy argument leaves the caller's vector alone", {
  x <- miniextendr:::altrep_cloned_ints(c(10L, 20L, 30L))
  f <- function(v) {
    v[2L] <- -5L
    v
  }
  out <- f(x)
  expect_identical(x, c(10L, 20L, 30L))
  expect_identical(out, c(10L, -5L, 30L))
  expect_true(is_altrep(out))
})

test_that("a clone-policy string copy keeps the partial cache and its writes", {
  x <- miniextendr:::altrep_cloned_strings(c("a", "b", NA))
  expect_identical(x[[1L]], "a")
  y <- x
  y[2L] <- "q"
  expect_identical(x, c("a", "b", NA))
  expect_identical(y, c("a", "q", NA))
  expect_true(is_altrep(y))
  z <- y
  z[3L] <- "r"
  expect_identical(y, c("a", "q", NA))
  expect_identical(z, c("a", "q", "r"))
  expect_true(is_altrep(z))
})

test_that("gc_stress_altrep_clone_cache returns the copied written values", {
  x <- miniextendr:::gc_stress_altrep_clone_cache()
  expected <- sprintf("cache-%d", 0:23)
  expected[0:23 %% 5 == 0] <- NA
  expected[1:2] <- c("written", NA)
  expect_identical(x, expected)
  expect_true(is_altrep(x))
})

test_that("gc_stress_altrep_clone_cache keeps cached strings under gctorture", {
  skip_gc_stress_if_disabled()
  with_gc_torture({
    x <- miniextendr:::gc_stress_altrep_clone_cache()
    y <- x
    y[3] <- "assigned"
    z <- y[c(1:4, 11L)]
  })
  expect_identical(z, c("written", NA, "assigned", "cache-3", NA))
  expect_identical(x[3], "cache-2")
})

# endregion

# region: duplicate = "shared"

test_that("a live view shares writes but not names or classes", {
  x <- miniextendr:::altrep_shared_ints(c(10L, 20L))
  y <- x
  y[1L] <- 99L
  expect_identical(x, c(99L, 20L))
  names(y) <- c("a", "b")
  class(y) <- "view"
  expect_null(names(x))
  expect_false(is.object(x))
  expect_identical(names(y), c("a", "b"))
  expect_s3_class(y, "view")
  x[2L] <- 42L
  expect_identical(y[[2L]], 42L)
  expect_true(is_altrep(y))
  expect_identical(as.vector(y), c(99L, 42L))
  expect_identical(names(y), c("a", "b"))
})

test_that("serialized live views restore independently", {
  x <- miniextendr:::altrep_shared_ints(c(1L, 2L))
  y <- x
  y[1L] <- 7L
  pair <- unserialize(serialize(list(x, y), NULL))
  expect_true(is_altrep(pair[[1L]]))
  pair[[2L]][1L] <- 8L
  expect_identical(pair[[1L]], c(7L, 2L))
  expect_identical(pair[[2L]], c(8L, 2L))
  expect_identical(x, c(7L, 2L))
})

test_that("a numeric cache is shared whether created before or after duplication", {
  for (materialize in c(FALSE, TRUE)) {
    x <- miniextendr:::altrep_shared_constant(3L, 5L)
    if (materialize) invisible(altrep_sexp_materialize_int(x))
    y <- x
    y[2L] <- 11L
    expect_identical(x, c(5L, 11L, 5L))
    x[1L] <- 4L
    expect_identical(y, c(4L, 11L, 5L))
    expect_identical(unserialize(serialize(x, NULL)), c(4L, 11L, 5L))
  }
})

test_that("a partial string cache and a list first written after duplication stay live", {
  x <- miniextendr:::altrep_shared_strings(c("a", "b", "c"))
  expect_identical(x[[1L]], "a")
  y <- x
  y[2L] <- NA_character_
  expect_identical(x, c("a", NA_character_, "c"))
  x[1L] <- "new"
  expect_identical(y[[1L]], "new")
  a <- miniextendr:::altrep_shared_list(c(1L, 2L))
  b <- a
  b[[2L]] <- "two"
  expect_identical(a, list(1L, "two"))
  a[[1L]] <- 10L
  expect_identical(b, list(10L, "two"))
})

test_that("a live cache survives GC across multiple headers", {
  skip_gc_stress_if_disabled()
  x <- with_gc_torture(miniextendr:::gc_stress_altrep_shared_cache())
  expect_identical(x, c("written", NA_character_, "c"))
})

# endregion

# region: AltrepBuffer --------------------------------------------------------

test_that("R writes into a native buffer reach reads, copies and serialization", {
  x <- miniextendr:::altrep_buffer_ints(c(1L, 2L, 3L))
  x[2L] <- 99L
  expect_true(is_altrep(x))
  expect_identical(x, c(1L, 99L, 3L))
  expect_identical(sum(x), 103L)
  y <- x
  y[1L] <- 0L
  expect_identical(x, c(1L, 99L, 3L))
  expect_identical(y, c(0L, 99L, 3L))
  expect_true(is_altrep(y))
  restored <- unserialize(serialize(x, NULL))
  expect_true(is_altrep(restored))
  expect_identical(restored, c(1L, 99L, 3L))
})

test_that("a buffer edit after R took its pointer keeps R's writes", {
  x <- miniextendr:::altrep_buffer_ints(c(1L, 2L, 3L))
  invisible(x + 0L)
  x[3L] <- 30L
  miniextendr:::altrep_buffer_extend(x, c(4L, 5L))
  expect_true(is_altrep(x))
  expect_identical(x, c(1L, 2L, 30L, 4L, 5L))
  expect_identical(x + 0L, c(1L, 2L, 30L, 4L, 5L))
  y <- x
  y[5L] <- 50L
  miniextendr:::altrep_buffer_extend(x, 6L)
  expect_identical(x, c(1L, 2L, 30L, 4L, 5L, 6L))
  expect_identical(y, c(1L, 2L, 30L, 4L, 50L))
})

test_that("real and logical buffers read, copy and serialize their values", {
  r <- miniextendr:::altrep_buffer_reals(c(1.5, NA, 3))
  r[1L] <- 2.5
  expect_identical(r, c(2.5, NA, 3))
  expect_true(is_altrep(unserialize(serialize(r, NULL))))
  l <- miniextendr:::altrep_buffer_logicals(c(TRUE, NA, FALSE))
  expect_identical(l, c(TRUE, NA, FALSE))
  expect_identical(l[[2L]], NA)
  m <- l
  m[2L] <- TRUE
  expect_identical(l, c(TRUE, NA, FALSE))
  expect_identical(m, c(TRUE, TRUE, FALSE))
  expect_true(is_altrep(m))
  expect_identical(unserialize(serialize(m, NULL)), c(TRUE, TRUE, FALSE))
})

# endregion

# region: native-read guards --------------------------------------------------

test_that("a non-default native-read guard keeps the materializing data pointer", {
  x <- miniextendr:::altrep_rust_unwind_ints(3L, 7L)
  expect_identical(x + 1L, c(8L, 8L, 8L))
  expect_identical(sort(x), c(7L, 7L, 7L))
  x[2L] <- 0L
  expect_identical(x, c(7L, 0L, 7L))
  s <- miniextendr:::altrep_unsafe_strings(c("b", "a", "c"))
  expect_identical(sort(s), c("a", "b", "c"))
  expect_identical(paste0(s, "!"), c("b!", "a!", "c!"))
  t <- s
  t[1L] <- "z"
  expect_identical(s, c("b", "a", "c"))
  expect_identical(t, c("z", "a", "c"))
  expect_true(is_altrep(t))
})

test_that("a panic in a string element read is an R error under any guard", {
  s <- miniextendr:::altrep_unsafe_strings(c("a", "boom", "c"))
  expect_identical(s[[1L]], "a")
  expect_error(s[[2L]], "refuses element 2")
  expect_identical(s[[3L]], "c")
  expect_error(paste0(s, ""), "refuses element 2")
})

test_that("gc_stress_altrep_guarded_bridges returns the bridged values", {
  res <- miniextendr:::gc_stress_altrep_guarded_bridges()
  expect_identical(res$ints, rep(7L, 64L))
  expect_identical(res$strings, c("written", sprintf("s%d", 1:31)))
  expect_true(is_altrep(res$strings))
})

test_that("allocating bridges stay protected under a non-default guard", {
  skip_gc_stress_if_disabled()
  with_gc_torture({
    res <- miniextendr:::gc_stress_altrep_guarded_bridges()
    x <- miniextendr:::altrep_rust_unwind_ints(16L, 2L)
    y <- x + 1L
    s <- miniextendr:::altrep_unsafe_strings(sprintf("v%d", 1:16))
    t <- s
    t[3L] <- "w"
    u <- paste0(t, "")
  })
  expect_identical(res$ints, rep(7L, 64L))
  expect_identical(y, rep(3L, 16L))
  expect_identical(u[1:4], c("v1", "v2", "w", "v4"))
  expect_identical(s[3L], "v3")
})

# endregion

# region: iterator caches -----------------------------------------------------

test_that("an iterator cache survives a clone-policy copy", {
  x <- miniextendr:::altrep_range_cache(10L, 16L)
  expect_identical(x[[3L]], 12L)
  y <- x
  y[1L] <- 0L
  expect_true(is_altrep(y))
  expect_identical(y, c(0L, 11:15))
  expect_identical(x, 10:15)
  expect_true(is_altrep(x))
})

test_that("reading a range buffer preserves its compact serialized state", {
  x <- range_int_altrep(1L, 101L)
  before <- serialize(x, NULL)
  expect_identical(altrep_sexp_materialize_int(x), 1:100)
  expect_identical(serialize(x, NULL), before)
  restored <- unserialize(before)
  expect_true(is_altrep(restored))
  expect_identical(restored, 1:100)

  x[1L] <- 500L
  expect_identical(unserialize(serialize(x, NULL)), c(500L, 2:100))
})

test_that("an iterator cache round-trips through serialization", {
  x <- miniextendr:::altrep_range_cache(10L, 16L)
  expect_identical(x[[2L]], 11L)
  restored <- unserialize(serialize(x, NULL))
  expect_true(is_altrep(restored))
  expect_identical(restored, 10:15)
  copy <- restored
  copy[6L] <- 0L
  expect_true(is_altrep(copy))
  expect_identical(restored, 10:15)
})

test_that("serialization after an R write saves the written values", {
  x <- miniextendr:::altrep_range_cache(10L, 16L)
  x[2L] <- 99L
  restored <- unserialize(serialize(x, NULL))
  expect_identical(restored, c(10L, 99L, 12:15))
})

test_that("a short iterator source saves what its element reads give", {
  x <- miniextendr:::altrep_short_real_cache(c(1, 2), 4L)
  expect_identical(x[1:2], c(1, 2))
  expect_identical(x[3:4], c(NA_real_, NA_real_))
  restored <- unserialize(serialize(x, NULL))
  expect_identical(restored, x[seq_along(x)])
})

# endregion

# region: list iterator caches ------------------------------------------------

list_values <- function(n) lapply(seq_len(n) - 1L, function(i) c(i, i + 10L))

test_that("a list iterator cache stays ALTREP through a clone-policy copy", {
  x <- miniextendr:::altrep_list_cache(4L, 4L)
  expect_true(is_altrep(x))
  expect_identical(x[[3L]], c(2L, 12L))
  expect_identical(x, list_values(4L))
  y <- x
  names(y) <- letters[1:4]
  expect_true(is_altrep(y))
  expect_null(names(x))
  expect_identical(unname(y), x)
})

test_that("a list iterator cache round-trips through serialization", {
  x <- miniextendr:::altrep_list_cache(4L, 4L)
  expect_identical(x[[1L]], c(0L, 10L))
  restored <- unserialize(serialize(x, NULL))
  expect_true(is_altrep(restored))
  expect_identical(restored, list_values(4L))
})

test_that("a short list source saves NULL where it produced nothing", {
  x <- miniextendr:::altrep_list_cache(2L, 4L)
  expect_identical(x, c(list_values(2L), list(NULL, NULL)))
  restored <- unserialize(serialize(x, NULL))
  expect_true(is_altrep(restored))
  expect_identical(restored, x)
})

# endregion

# region: list writes ---------------------------------------------------------

# A derive list keeps its values in Rust until R first writes to it; that write
# copies the values into data2, which holds them from then on.
list_makers <- list(
  allocating = function() miniextendr:::integer_sequence_list(4L),
  "clone-policy cache" = function() miniextendr:::altrep_list_cache(4L, 4L)
)
elements <- function(x) lapply(seq_along(x), function(i) x[[i]])

for (kind in names(list_makers)) {
  make <- list_makers[[kind]]

  test_that(paste("an unshared", kind, "list takes writes"), {
    # Read a separate list: `elements(x)` would leave `x` referenced, so the
    # writes below would go to a copy.
    expected <- elements(make())
    expected[[1L]] <- 0L
    expected[[2L]][1L] <- 99L
    x <- make()
    x[[1L]] <- 0L
    x[[2L]][1L] <- 99L
    expect_true(is_altrep(x))
    expect_identical(elements(x), expected)

    grown <- make()
    grown$new <- 1
    expect_length(grown, 5L)
    expect_identical(grown$new, 1)
  })

  test_that(paste("a write to a copy of a", kind, "list leaves the original alone"), {
    x <- make()
    before <- elements(x)
    y <- x
    y[[1L]] <- 0L
    expect_identical(y[[1L]], 0L)
    z <- x
    z[[2L]][1L] <- 99L
    expect_identical(z[[2L]][1L], 99L)
    # R's deep duplicate as well as the shallow one `y <- x` triggers.
    d <- rlang::duplicate(x, shallow = FALSE)
    d[[3L]][1L] <- 99L
    expect_identical(d[[3L]][1L], 99L)
    expect_identical(elements(x), before)
  })
}

test_that("a write to a list cache's copy leaves the original's elements alone", {
  # The copy shares its cached elements with the original; R copies an
  # element both lists hold before changing it.
  x <- miniextendr:::altrep_list_cache(4L, 4L)
  before <- elements(x)
  y <- x
  expect_true(is_altrep(y))
  y[[2L]][1L] <- 99L
  expect_true(is_altrep(y))
  expect_identical(elements(x), before)
  expect_identical(y[[2L]], c(99L, 11L))
})

test_that("serialization after a write saves R's values", {
  x <- miniextendr:::altrep_list_cache(4L, 4L)
  x[[2L]] <- "written"
  restored <- unserialize(serialize(x, NULL))
  expect_identical(restored, c(list_values(1L), list("written"), list_values(4L)[3:4]))
})

# endregion
