test_that("numeric ALTREP summaries agree with ordinary R vectors", {
  for (plain in list(
    integer(), NA_integer_, c(NA_integer_, NA_integer_), c(3L, 1L, 2L),
    c(-2147483647L, -1L), c(2147483647L, 1L), c(2L, NA_integer_, -5L),
    c(2L, 2L, 1L), c(1L, 1L, 3L), c(3L, 3L, 3L),
    c(NA_integer_, 7L, -2L), c(NA_real_, NaN, -0, 0), c(NaN, NA_real_, 0, -0),
    numeric(), NaN, c(NA_real_, NaN), c(NaN, 1, NA_real_ * 1),
    c(-Inf, Inf), c(-0, 0), c(0, -0), c(1e16, 1, -1e16),
    c(.Machine$double.xmax, .Machine$double.xmax, -.Machine$double.xmax)
  )) {
    inputs <- if (is.integer(plain)) {
      list(buffer = altrep_buffer_ints(plain), deque = altrep_deque_integers(plain, 0L))
    } else {
      list(vec = vec_real_altrep_from(plain), buffer = altrep_buffer_reals(plain),
           deque = altrep_deque_reals(plain, 0L))
    }
    for (provider in names(inputs)) {
      x <- inputs[[provider]]
      case <- paste(provider, deparse(plain))
      expect_identical(anyNA(x), anyNA(plain))
      for (remove in c(FALSE, TRUE)) {
        expect_identical(sum(x, na.rm = remove), sum(plain, na.rm = remove), label = case)
        for (strict in c(FALSE, TRUE)) {
          expect_identical(is.unsorted(x, na.rm = remove, strictly = strict),
                           is.unsorted(plain, na.rm = remove, strictly = strict))
        }
        for (op in list(min, max)) {
          if (!length(plain) || (remove && all(is.na(plain)))) {
            expect_warning(result <- op(x, na.rm = remove), "no non-missing")
            expect_identical(result, suppressWarnings(op(plain, na.rm = remove)))
          } else {
            expect_true(identical(op(x, na.rm = remove), op(plain, na.rm = remove),
                                  num.eq = FALSE), label = case)
          }
        }
      }
    }
  }
})

test_that("projected summaries follow edits but do not leak them to aliases", {
  frame <- test_lazy_readings(4L)
  edited <- frame
  edited$record.id[1] <- 9L
  edited$pair_1[3] <- NaN
  edited$score[2:4] <- c(2, 1, 3)
  for (x in list(edited, unserialize(serialize(edited, NULL)))) {
    expect_identical(sum(x$record.id), 15L)
    expect_identical(min(x$record.id), 1L)
    expect_identical(max(x$record.id), 9L)
    expect_true(is.unsorted(x$record.id))
    expect_true(anyNA(x$pair_1))
    expect_true(is.nan(min(x$pair_1)))
    expect_identical(sum(x$pair_1, na.rm = TRUE), 4)
    expect_false(anyNA(x$score))
    expect_identical(min(x$score), -2147483648)
    expect_true(is.unsorted(x$score))
  }
  expect_false(is.unsorted(frame$record.id))
  expect_identical(sum(frame$record.id), 6L)
  expect_false(anyNA(frame$pair_1))
  expect_true(anyNA(frame$score))
  expect_identical(sum(frame$score, na.rm = TRUE), -2147483648)
})

test_that("summary callbacks survive collection between reads and writes", {
  skip_gc_stress_if_disabled()
  results <- with_gc_torture({
    x <- test_lazy_readings(8L)$record.id
    y <- x
    y[1] <- NA_integer_
    list(sum(x), max(x), min(y, na.rm = TRUE), anyNA(y), is.unsorted(x))
  })
  expect_identical(results, list(28L, 7L, 1L, TRUE, FALSE))
})
