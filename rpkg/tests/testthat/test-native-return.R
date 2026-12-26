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

test_that("allocator-aware collections survive forced GC and return ordinary storage", {
  skip_gc_stress_if_disabled()
  x <- with_gc_torture(miniextendr:::gc_stress_r_workspace())
  gc()
  expect_identical(x, 4:67)
  expect_false(miniextendr:::unsafe_C_altrep_sexp_is_altrep(x))
  y <- x
  y[1] <- 99L
  expect_identical(x[[1]], 4L)
  expect_identical(unserialize(serialize(y, NULL)), y)
})
