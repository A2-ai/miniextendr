test_that("A plain Vec<Row> with lazy exports gives ordinary frames with independently lazy fields", {
  is_altrep <- miniextendr:::unsafe_C_altrep_sexp_is_altrep
  x <- miniextendr:::test_lazy_readings(2L)
  expect_false(is_altrep(x))
  expect_true(all(vapply(x, is_altrep, logical(1))))
  expected <- data.frame(
    record.id = 0:1, score = c(-2147483648, NA_real_),
    label = c(NA, "row 1"), pair_1 = c(0, 1), pair_2 = c(0, -1),
    quality = factor(c("High", NA), levels = c("Low", "High"))
  )
  expect_identical(x, expected)
  y <- x
  y$quality[1] <- "Low"
  y$label[2] <- "edited"
  expect_identical(x, expected)
  expect_identical(as.character(y$quality), c("Low", NA))
  expect_identical(unserialize(serialize(y, NULL)), y)
  empty <- miniextendr:::test_lazy_readings(0L)
  expect_identical(names(empty), names(expected))
  expect_identical(nrow(empty), 0L)
  expect_identical(levels(empty$quality), levels(expected$quality))
})

test_that("a lazy factor outlives the row frame under GC", {
  expect_identical(with_gc_torture(miniextendr:::gc_stress_lazy_readings()),
                   factor(c("High", NA), levels = c("Low", "High")))
})

test_that("projected rows, a detached range and generated values survive edits and RDS", {
  measurements <- miniextendr:::test_lazy_measurements
  is_altrep <- miniextendr:::unsafe_C_altrep_sexp_is_altrep
  x <- miniextendr:::test_lazy_readings(4L)
  expected <- cbind(c(-2147483648, NA_real_, NA_real_, NA_real_), as.double(0:3))
  original <- measurements(x)
  snapshot <- miniextendr:::rvector_copy(x$pair_1, 1L, 3L)
  expect_false(is_altrep(snapshot))
  expect_false(is_altrep(original))
  expect_identical(snapshot, c(1, 2))
  expect_identical(original, expected)
  expect_identical(dim(measurements(miniextendr:::test_lazy_readings(0L))), c(0L, 2L))

  y <- x
  y$score[3L] <- 42
  y$pair_1[2L] <- 8
  y$label[2L] <- "\u03b2"
  y$quality[1L] <- "Low"
  changed <- expected
  changed[3L, 1L] <- 42
  changed[2L, 2L] <- 8
  expect_identical(measurements(y), changed)
  expect_identical(measurements(x), expected)
  expect_identical(snapshot, c(1, 2))
  expect_identical(original, expected)
  expect_identical(miniextendr:::rvector_copy(y$pair_1, 1L, 3L), c(8, 2))

  path <- tempfile(fileext = ".rds")
  on.exit(unlink(path), add = TRUE)
  saveRDS(list(frame = y, matrix = measurements(y), snapshot = snapshot), path)
  restored <- readRDS(path)
  expect_identical(restored$frame, y)
  expect_identical(levels(restored$frame$quality), c("Low", "High"))
  expect_identical(miniextendr:::rvector_strings(restored$frame$label),
                   c(NA_character_, "\u03b2", "row 2", "row 3"))
  expect_identical(measurements(restored$frame), changed)
  expect_identical(miniextendr:::rarray_transpose(restored$matrix), t(changed))
  expect_identical(restored$snapshot, c(1, 2))
})

test_that("fallible lazy returns convert only successful rows", {
  err <- tryCatch(miniextendr:::test_lazy_checked_rows(-1L), error = identity)
  expect_s3_class(err, "error")
  expect_match(conditionMessage(err), "negative reading count")
  expect_identical(err$kind, "result_err")
  x <- miniextendr:::test_lazy_checked_rows(2L)
  expect_true(all(vapply(x, miniextendr:::unsafe_C_altrep_sexp_is_altrep, logical(1))))
  expect_identical(x, miniextendr:::test_lazy_readings(2L))
})
