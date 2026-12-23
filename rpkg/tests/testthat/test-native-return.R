test_that("the package threshold counts live bytes, not elements", {
  alt <- miniextendr:::unsafe_C_altrep_sexp_is_altrep
  scale <- miniextendr:::stem_scale
  expect_false(alt(scale(numeric(), 2)))
  expect_false(alt(scale(numeric(16383), 2)))
  expect_true(alt(scale(numeric(16384), 2)))
  expect_true(alt(miniextendr:::rvector_owned(numeric(16384))))
  expect_false(alt(box_slice_i32_roundtrip(integer(32767))))
  expect_true(alt(box_slice_i32_roundtrip(integer(32768))))
  expect_true(alt(box_slice_raw_roundtrip(raw(131072))))
  expect_false(alt(box_slice_bool_roundtrip(logical(131072))))
  expect_false(alt(bench_vec_copy(100000L)))
  expect_true(alt(bench_vec_altrep(1L)))
})

test_that("transferred results preserve NA, edits, aliases and portable serialization", {
  values <- rep(c(NA_real_, NaN, -Inf, 2.5), 4096L)
  x <- miniextendr:::stem_scale(values, 2)
  y <- x
  y[4] <- -1
  gc()
  expect_identical(x, values * 2)
  expect_identical(y[4], -1)
  saved <- unserialize(serialize(list(x, y), NULL))
  expect_identical(saved, list(x, y))
  expect_false(miniextendr:::unsafe_C_altrep_sexp_is_altrep(saved[[1]]))
})

test_that("an optional native return transfers its owner under forced collection", {
  skip_gc_stress_if_disabled()
  x <- with_gc_torture(miniextendr:::gc_stress_native_return())
  gc()
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(x))
  expect_identical(x[[32768L]], 32767L)
})

test_that("the transfer budget follows owners, not R bindings or element types", {
  alt <- miniextendr:::unsafe_C_altrep_sexp_is_altrep
  scale <- miniextendr:::stem_scale
  gc()
  # Four 8 MiB allocations fill this package's 32 MiB budget exactly.
  source <- rep(1.5, 1048576L)
  held <- lapply(1:4, function(i) scale(source, as.double(i)))
  expect_true(all(vapply(held, alt, logical(1))))
  alias <- held[[4L]]
  held[[4L]] <- NULL
  gc()
  ints <- rep(42L, 32768L)
  fallback <- box_slice_i32_roundtrip(ints)
  expect_false(alt(fallback))
  expect_identical(fallback, ints)
  expect_identical(alias[[1L]], 6)
  alias <- NULL
  gc()
  expect_true(alt(box_slice_i32_roundtrip(ints)))
  expect_identical(held[[2L]][[1L]], 3)
})
