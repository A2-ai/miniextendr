test_that("RMatrix dims returns nrow and ncol", {
  m <- matrix(1:6, nrow = 2, ncol = 3)
  expect_equal(rarray_matrix_dims(m * 1.0), c(2L, 3L))
})

test_that("RMatrix len returns total elements", {
  m <- matrix(1:12, nrow = 3, ncol = 4)
  expect_identical(rarray_matrix_len(m * 1.0), 12L)
})

test_that("RArray1D sum returns correct total", {
  expect_equal(rarray_vector_sum(c(1.0, 2.0, 3.0, 4.0)), 10.0)
  expect_equal(rarray_vector_sum(numeric(0)), 0.0)
})

test_that("RMatrix column extraction works", {
  m <- matrix(c(1, 2, 3, 4, 5, 6), nrow = 2, ncol = 3)
  # 1-based access
  expect_equal(rarray_matrix_column(m, 1L), c(1, 2))
  expect_equal(rarray_matrix_column(m, 2L), c(3, 4))
  expect_equal(rarray_matrix_column(m, 3L), c(5, 6))

  # Out of bounds / non-positive index errors
  expect_error(rarray_matrix_column(m, 0L), "positive 1-based")
  expect_error(rarray_matrix_column(m, 4L), "out of bounds")
})

test_that("matrix metadata, a cell and a column can leave compact real input unexpanded", {
  has_buffer <- miniextendr:::rarray_matrix_has_buffer
  for (direct in c(FALSE, TRUE)) {
    # A compact REALSXP with its dim set in place. structure() returns a wrapper,
    # and from R 4.6.2 the buffer probe expands a wrapper's shared compact data.
    x <- miniextendr:::rarray_compact_matrix(1025L, 3L, TRUE)
    expect_false(has_buffer(x))
    if (direct) {
      dims <- .Call(miniextendr:::C_miniextendr_rarray_matrix_dims, NULL, x)
      size <- .Call(miniextendr:::C_miniextendr_rarray_matrix_len, NULL, x)
      cell <- .Call(miniextendr:::C_miniextendr_rarray_matrix_cell, NULL, x, 1000L, 3L)
    } else {
      dims <- rarray_matrix_dims(x)
      size <- rarray_matrix_len(x)
      cell <- miniextendr:::rarray_matrix_cell(x, 1000L, 3L)
    }
    expect_identical(dims, c(1025L, 3L))
    expect_identical(size, 3075L)
    expect_identical(cell, 3050)
    expect_false(has_buffer(x))

    column <- if (direct) {
      .Call(miniextendr:::C_miniextendr_rarray_matrix_column, NULL, x, 2L)
    } else {
      rarray_matrix_column(x, 2L)
    }
    expect_identical(column, as.double(1025L + seq_len(1025L)))
    expect_false(has_buffer(x))
    expect_error(miniextendr:::rarray_matrix_cell(x, 1026L, 1L), "out of bounds")
    expect_error(miniextendr:::rarray_matrix_cell(x, 1L, 4L), "out of bounds")
    expect_error(rarray_matrix_column(x, 4L), "out of bounds")
    expect_false(has_buffer(x))
  }
})

test_that("a compact matrix with an existing buffer yields the same column", {
  x <- miniextendr:::rarray_compact_matrix(1025L, 3L, TRUE)
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  # The slice conversion deliberately requests contiguous data from this provider.
  expect_identical(miniextendr:::test_f64_slice_len(x), 3075L)
  expect_true(miniextendr:::rarray_matrix_has_buffer(x))
  expect_identical(rarray_matrix_column(x, 3L), as.double(2050L + seq_len(1025L)))
})

test_that("a returned column preserves double values and drops matrix attributes", {
  values <- c(NA_real_, NaN, -0, Inf, -Inf)
  x <- matrix(values, ncol = 1L, dimnames = list(letters[1:5], "column"))
  expect_true(miniextendr:::rarray_matrix_has_buffer(x))
  result <- rarray_matrix_column(x, 1L)
  expect_identical(result, values)
  expect_identical(1 / result[3L], -Inf)
  expect_null(attributes(result))
  expect_identical(dimnames(x), list(letters[1:5], "column"))
  expect_identical(rarray_matrix_column(matrix(numeric(), 0L, 2L), 2L), numeric())
  expect_error(rarray_matrix_column(matrix(numeric(), 3L, 0L), 1L), "out of bounds")
  expect_error(rarray_matrix_column(as.double(1:5), 1L), "length 1")
  expect_error(rarray_matrix_column(matrix(1:5), 1L), "integer")
})

test_that("direct matrix entry validates the current shape and returns a tagged Result error", {
  x <- miniextendr:::rarray_compact_matrix(1025L, 3L, TRUE)
  direct <- function(x, col) .Call(miniextendr:::C_miniextendr_rarray_matrix_column, NULL, x, col)
  expect_identical(direct(x, 3L), as.double(2050L + seq_len(1025L)))
  # The same compact values in another shape, which has no column 3.
  x <- miniextendr:::rarray_compact_matrix(3075L, 1L, TRUE)
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  bad <- direct(x, 3L)
  expect_s3_class(bad, "rust_condition_value")
  expect_identical(bad$kind, "result_err")
  expect_match(bad$error, "out of bounds")
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
})

test_that("a matrix column consumes short reads and reports an incomplete provider", {
  x <- miniextendr:::rarray_region_matrix(FALSE)
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  expect_identical(miniextendr:::rarray_matrix_cell(x, 3L, 2L), 7)
  expect_identical(rarray_matrix_column(x, 2L), c(5, 6, 7, 8, 9))
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))

  stalled <- miniextendr:::rarray_region_matrix(TRUE)
  expect_error(rarray_matrix_column(stalled, 2L), "returned 0 values")
  expect_identical(rarray_matrix_column(stalled, 1L), c(0, 1, 2, 3, 4))
  expect_false(miniextendr:::rarray_matrix_has_buffer(stalled))
})

test_that("RMatrix attribute getters return both dimname axes", {
  m <- miniextendr:::rarray_compact_matrix(1025L, 3L, TRUE, dimnames = list(
    paste0("row-", seq_len(1025L)),
    c("col-a", "col-b", "col-c")
  ))

  expect_false(miniextendr:::rarray_matrix_has_buffer(m))
  expect_identical(miniextendr:::rarray_axis_names(m, 0L), rownames(m))
  expect_identical(miniextendr:::rarray_axis_names(m, 1L), colnames(m))
  expect_false(miniextendr:::rarray_matrix_has_buffer(m))
})

test_that("List attribute getters return both dimname axes", {
  m <- matrix(as.list(1:6), nrow = 2L, dimnames = list(
    c("row-a", "row-b"),
    c("col-a", "col-b", "col-c")
  ))

  expect_identical(miniextendr:::list_axis_names(m, 0L), rownames(m))
  expect_identical(miniextendr:::list_axis_names(m, 1L), colnames(m))
})

test_that("axis labels distinguish absent axes, missing strings and empty strings", {
  labels <- c(NA_character_, "", "γ")
  m <- matrix(as.double(1:6), nrow = 2L, dimnames = list(NULL, labels))
  expect_null(miniextendr:::rarray_axis_names(m, 0L))
  result <- miniextendr:::rarray_axis_names(m, 1L)
  result[2] <- "changed"
  expect_identical(colnames(m), labels)
  expect_identical(miniextendr:::rarray_axis_names(m, 1L), labels)
  expect_error(miniextendr:::rarray_axis_names(m, 2L), "axis 2 out of bounds")

  x <- array(as.list(1:6), c(1L, 2L, 3L), dimnames = list(NULL, NULL, labels))
  expect_null(miniextendr:::list_axis_names(x, 0L))
  expect_identical(miniextendr:::list_axis_names(x, 2L), labels)
  one <- array(as.list(1:3), 3L, dimnames = list(labels))
  expect_identical(miniextendr:::list_axis_names(one, 0L), labels)
  expect_error(miniextendr:::list_axis_names(one, 1L), "axis 1 out of bounds")
  expect_identical(miniextendr:::list_axis_names(list(a = 1L), 0L), "a")
})

test_that("a column keeps the matrix's native type", {
  column <- miniextendr:::rarray_native_matrix_column
  expect_identical(column(matrix(1:6, 3L), 2L), 4:6)
  expect_identical(column(matrix(c(TRUE, NA, FALSE, TRUE), 2L), 1L), c(TRUE, NA))
  expect_identical(column(matrix(as.raw(1:6), 2L), 3L), as.raw(5:6))
  z <- complex(real = 1:4, imaginary = -(1:4))
  expect_identical(column(matrix(z, 2L), 2L), z[3:4])
  expect_identical(column(matrix(c(1.5, NA), 1L), 2L), NA_real_)
  expect_identical(column(matrix(integer(), 0L, 2L), 2L), integer())
  expect_error(column(matrix(1:6, 3L), 3L), "out of bounds")
  expect_error(column(matrix(1:6, 3L), 0L), "start at 1")
})

test_that("a compact integer matrix gives a column without a buffer", {
  x <- miniextendr:::rarray_compact_matrix(300L, 2L, FALSE)
  has_buffer <- miniextendr:::rarray_int_matrix_has_buffer
  expect_false(has_buffer(x))
  expect_identical(miniextendr:::rarray_int_matrix_column(x, 2L), 301:600)
  expect_false(has_buffer(x))
})


test_that("shaped outputs have ordinary R dimensions and column labels", {
  original <- miniextendr:::rarray_lazy_grid()
  ref <- matrix(1:6, 2L, 3L, dimnames = list(NULL, c("a", "b", "c")))
  expect_true(is.matrix(original))
  expect_identical(dim(original), c(2L, 3L))
  expect_identical(dimnames(original), dimnames(ref))
  expect_identical(original[, "b"], 3:4)
  expect_identical(unserialize(serialize(original, NULL)), ref)
  other <- original
  other[1L, "b"] <- 100L
  expect_identical(original, ref)
  expect_identical(other[1L, "b"], c(b = 100L))
  dim(other) <- c(3L, 2L)
  expect_identical(dim(original), c(2L, 3L))
  expect_identical(dim(other), c(3L, 2L))
  expect_null(dimnames(other))
})

test_that("row selection and column reduction do not expand compact matrices", {
  x <- miniextendr:::rarray_compact_matrix(1000L, 4L, TRUE)
  row <- miniextendr:::rarray_row
  total <- miniextendr:::rarray_column_sum
  expect_identical(row(x, 2L), c(3, 1003, 2003, 3003))
  expect_identical(total(x, 2L), sum(as.double(2001:3000)))
  expect_error(row(x, 1000L), "out of bounds")
  expect_error(total(x, 4L), "out of bounds")
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  expect_identical(row(matrix(numeric(0), 2L, 0L), 1L), numeric(0))
  expect_identical(total(matrix(numeric(0), 0L, 2L), 1L), 0)

  y <- miniextendr:::rarray_region_matrix(TRUE)
  expect_identical(row(y, 4L), c(4, 9))
  expect_identical(total(y, 0L), 10)
  expect_error(total(y, 1L), "returned 0 values")
  expect_false(miniextendr:::rarray_matrix_has_buffer(y))
})

test_that("a lazy matrix cannot alias a writable argument", {
  read <- miniextendr:::rarray_beside_slice
  x <- matrix(c(1, 2, 3, 4), 2L)
  expect_error(read(x, x), "independent vectors")
  expect_identical(x[1L, 1L], 1)
  expect_identical(read(x, c(0, 0)), 1)
})

test_that("lazy arrays keep their labels and selected rows rooted under GC", {
  skip_gc_stress_if_disabled()
  expect_null(with_gc_torture(miniextendr:::gc_stress_rarray_column()))
})

test_that("generated transposes read lazy cells and own their shape and values", {
  transpose <- miniextendr:::rarray_transpose
  x <- miniextendr:::rarray_region_matrix(FALSE)
  y <- transpose(x)
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  expect_identical(y, t(matrix(as.double(0:9), 5L, 2L)))
  expect_identical(dim(x), c(5L, 2L))
  copy <- y
  y[1L, 1L] <- -1
  expect_identical(copy[1L, 1L], 0)
  expect_identical(miniextendr:::rarray_matrix_cell(x, 1L, 1L), 0)
  for (m in list(matrix(numeric(), 0L, 3L), matrix(numeric(), 4L, 0L),
                 matrix(c(NA_real_, NaN, 1, Inf), 2L))) {
    expect_identical(transpose(m), t(m))
  }
  x <- miniextendr:::rarray_region_matrix(FALSE, TRUE)
  err <- tryCatch(transpose(x), error = identity)
  expect_s3_class(err, "matrix_provider_error")
  expect_identical(err$offset, 7L)
  expect_identical(transpose(x), copy)
})

test_that("a generated cube survives collection during and after construction", {
  skip_gc_stress_if_disabled()
  x <- with_gc_torture(miniextendr:::gc_stress_rarray_generate())
  expect_identical(x, array(c(0L, 1L, 10L, 11L, 20L, 21L,
                              100L, 101L, 110L, 111L, 120L, 121L), c(2L, 3L, 2L)))
})

test_that("mapped matrices keep the left axes without expanding either input", {
  labels <- list(rows = c("a", "b"), cols = c("X", "Y", "Z"))
  compact <- miniextendr:::rarray_compact_matrix
  buffer <- miniextendr:::rarray_matrix_has_buffer
  x <- compact(2L, 3L, TRUE, labels)
  y <- compact(2L, 3L, TRUE, list(NULL, rev(labels$cols)))
  neg <- miniextendr:::rarray_map_negate(x)
  z <- miniextendr:::rarray_zip_sub(neg, y)
  expect_identical(dimnames(neg), labels)
  expect_identical(dimnames(z), labels)
  expect_identical(dim(z), c(2L, 3L))
  expect_identical(z[[2L, 3L]], -12)
  for (v in list(x, y, neg, z)) expect_false(buffer(v))
  dimnames(z)[[1L]][1L] <- "edited"
  expect_identical(dimnames(x), labels)
  expect_identical(dimnames(neg), labels)
  expect_identical(as.vector(z), -2 * (1:6))
  expect_error(miniextendr:::rarray_zip_sub(x, t(y)), "equal dimensions")
  empty <- matrix(numeric(), 0L, 3L)
  expect_identical(miniextendr:::rarray_zip_sub(empty, empty), empty)
})
