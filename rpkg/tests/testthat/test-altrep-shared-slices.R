# Rc<[T]> / Arc<[T]> returned as ALTREP.
# Fixtures: src/rust/altrep_shared_slice_tests.rs.

is_altrep <- function(x) miniextendr:::unsafe_C_altrep_sexp_is_altrep(x)

test_that("a write copies a buffer Rust still shares, and leaves Rust's copy alone", {
  x <- miniextendr:::shared_slice_int()
  expect_true(is_altrep(x))
  expect_identical(x, 1:3)
  x[2] <- 20L
  expect_identical(x, c(1L, 20L, 3L))
  expect_identical(miniextendr:::shared_slice_held(), 1:3)
})

test_that("copies are independent and serialize their current values", {
  x <- miniextendr:::shared_slice_int()
  y <- x
  y[1] <- 10L
  expect_identical(x, 1:3)
  expect_identical(y, c(10L, 2L, 3L))
  restored <- unserialize(serialize(y, NULL))
  expect_false(is_altrep(restored))
  expect_identical(restored, c(10L, 2L, 3L))
})

test_that("a string vector takes writes, NA included, and copies keep their own", {
  x <- miniextendr:::shared_slice_strings()
  expect_true(is_altrep(x))
  expect_identical(x[2], "b")
  y <- x
  y[3] <- NA
  x[1] <- "z"
  expect_identical(x, c("z", "b", "c"))
  expect_identical(y, c("a", "b", NA))
  expect_identical(unserialize(serialize(y, NULL)), c("a", "b", NA))
  # A partial string cache is also saved as an ordinary R vector.
  r <- miniextendr:::shared_slice_strings()
  expect_identical(r[3], "c")
  restored <- unserialize(serialize(r, NULL))
  expect_false(is_altrep(restored))
  expect_identical(restored, c("a", "b", "c"))
})

test_that("a logical vector takes NA", {
  x <- miniextendr:::shared_slice_logicals()
  expect_true(is_altrep(x))
  x[2] <- NA
  expect_identical(x, c(TRUE, NA))
  expect_identical(unserialize(serialize(x, NULL)), c(TRUE, NA))
})

test_that("shared slices survive writes and copies under gctorture", {
  skip_gc_stress_if_disabled()
  with_gc_torture({
    s <- miniextendr:::shared_slice_strings()
    first <- s[1]
    t <- s
    t[2] <- NA
    s[3] <- "written"
    i <- miniextendr:::shared_slice_int()
    j <- i
    j[3] <- 30L
  })
  expect_identical(first, "a")
  expect_identical(s, c("a", "b", "written"))
  expect_identical(t, c("a", NA, "c"))
  expect_identical(i, 1:3)
  expect_identical(j, c(1L, 2L, 30L))
})

# Derived snapshots share the Rust source, never the R write target.
test_that("snapshot assignment preserves the RHS and sort does not change its input", {
  for (make in list(miniextendr:::altrep_roll_snapshot, miniextendr:::altrep_score_snapshot)) {
    for (expose in c(FALSE, TRUE)) {
      x <- make()
      expect_true(is_altrep(x))
      if (expose) invisible(altrep_sexp_materialize_int(x))
      x[3:1] <- x
      expect_identical(x, 3:1)
      expect_identical(sort.int(x, method = "quick"), 1:3)
      expect_identical(x, 3:1)

      x <- make()
      if (expose) invisible(altrep_sexp_materialize_int(x))
      y <- x
      names(y) <- letters[1:3]
      expect_true(is_altrep(y))
      x[3:1] <- y
      expect_identical(x, 3:1)
      expect_identical(y, c(a = 1L, b = 2L, c = 3L))
      y[1L] <- 99L
      expect_identical(x, 3:1)
      expect_identical(unserialize(serialize(y, NULL)), c(a = 99L, b = 2L, c = 3L))
    }
  }
})

test_that("string snapshot copies isolate writes even with a partial cache", {
  x <- miniextendr:::altrep_word_snapshot()
  expect_identical(x[[1L]], "a")
  y <- x
  y[2L] <- NA_character_
  x[3:1] <- x
  expect_identical(x, c("c", "b", "a"))
  expect_identical(y, c("a", NA_character_, "c"))
})

test_that("a snapshot roots its source and private cache under gctorture", {
  skip_gc_stress_if_disabled()
  x <- with_gc_torture(miniextendr:::gc_stress_altrep_snapshot())
  expect_identical(x, c("a", NA_character_, "c"))
})
