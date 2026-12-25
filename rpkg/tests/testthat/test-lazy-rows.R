test_that("Lazy<Vec<Row>> gives ordinary frames with independently lazy fields", {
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
