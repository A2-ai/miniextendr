# Plain Rust return types with prefer = "lazy"

# region: Lazy Vec<T>

test_that("Lazy Vec<f64> returns correct numeric values", {
  result <- miniextendr:::test_lazy_vec_f64(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "double")
  expect_length(result, 5)
  expect_equal(result, sin(0:4))
})
test_that("Lazy Vec<i32> returns ALTREP integer", {
  result <- miniextendr:::test_lazy_vec_i32(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "integer")
  expect_equal(result, c(0L, 1L, 4L, 9L, 16L))
})

# endregion

# region: Lazy Arrow arrays

test_that("Lazy Float64Array returns ALTREP numeric", {
  result <- miniextendr:::test_lazy_arrow_f64(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "double")
  expect_length(result, 5)
  expect_equal(result, (0:4) * 1.5)
})

test_that("Lazy Int32Array returns ALTREP integer", {
  result <- miniextendr:::test_lazy_arrow_i32(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "integer")
  expect_equal(result, c(0L, 10L, 20L, 30L, 40L))
})

test_that("Lazy BooleanArray returns ALTREP logical", {
  result <- miniextendr:::test_lazy_arrow_bool(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "logical")
  expect_length(result, 5)
  expect_true(result[1])
  expect_false(result[2])
  expect_true(result[3])
})

test_that("Lazy Float64Array with nulls becomes NA", {
  result <- miniextendr:::test_lazy_arrow_f64_with_nulls()
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "double")
  expect_length(result, 5)
  expect_equal(result[1], 1.0)
  expect_true(is.na(result[2]))
  expect_equal(result[3], 3.0)
  expect_true(is.na(result[4]))
  expect_equal(result[5], 5.0)
})

test_that("Lazy StringArray returns character on demand", {
  result <- miniextendr:::test_lazy_arrow_string()
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "character")
  expect_length(result, 3)
  expect_equal(result, c("hello", "world", "foo"))
})

test_that("Lazy StringArray with nulls becomes NA_character_", {
  result <- miniextendr:::test_lazy_arrow_string_with_nulls()
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "character")
  expect_length(result, 3)
  expect_equal(result[1], "a")
  expect_true(is.na(result[2]))
  expect_equal(result[3], "c")
})

# endregion

# region: Lazy ndarray::Array1

test_that("Lazy Array1<f64> returns correct numeric values", {
  result <- miniextendr:::test_lazy_ndarray_f64(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "double")
  expect_length(result, 5)
  expect_equal(result, (0:4) * 0.5)
})

test_that("Lazy Array1<i32> returns correct integer values", {
  result <- miniextendr:::test_lazy_ndarray_i32(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "integer")
  expect_equal(result, 0L:4L)
})

# endregion

# region: Lazy nalgebra::DVector

test_that("Lazy DVector<f64> returns correct numeric values", {
  result <- miniextendr:::test_lazy_nalgebra_f64(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "double")
  expect_length(result, 5)
  expect_equal(result, (0:4) * 2.0)
})

test_that("Lazy DVector<i32> returns correct integer values", {
  result <- miniextendr:::test_lazy_nalgebra_i32(5L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(result))
  expect_type(result, "integer")
  expect_equal(result, 0L:4L)
})

# endregion

test_that("optional lazy returns distinguish an absent vector from an empty one", {
  expect_null(miniextendr:::test_lazy_optional(-1L))
  empty <- miniextendr:::test_lazy_optional(0L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(empty))
  expect_identical(empty, integer())
  x <- miniextendr:::test_lazy_optional(3L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(x))
  expect_identical(x, c(0L, 1L, 4L))
})

test_that("the Lazy<T> marker exports what prefer = \"lazy\" does", {
  expect_identical(miniextendr:::test_lazy_marker_vec(4L), c(0L, 1L, 4L, 9L))
  expect_identical(
    miniextendr:::test_lazy_marker_vec(4L),
    miniextendr:::test_lazy_vec_i32(4L)
  )
  expect_null(miniextendr:::test_lazy_marker_rows(-1L))
  rows <- miniextendr:::test_lazy_marker_rows(3L)
  expect_s3_class(rows, "data.frame", exact = TRUE)
  expect_identical(rows$id, 0:2)
  expect_identical(rows$label, c("r0", "r1", "r2"))
})
