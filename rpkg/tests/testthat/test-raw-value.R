# Raw and RawTagged values, from src/rust/raw_value_tests.rs.

skip_if_missing_feature("raw_conversions")

test_that("a plain value is its bytes", {
  bytes <- raw_value_write(c(1L, NA))
  expect_identical(bytes, writeBin(c(1L, NA), raw()))
  expect_identical(raw_value_read(bytes), c(1L, NA))
  expect_error(raw_value_read(bytes[-1]), "length mismatch: expected 8 bytes, got 7")
  expect_error(raw_value_read(raw()), "length mismatch: expected 8 bytes, got 0")
  expect_error(raw_value_read(1:2), "raw", ignore.case = TRUE)
})

test_that("a tagged value refuses bytes of another type", {
  bytes <- raw_value_write_tagged(c(-1L, 2L))
  expect_type(bytes, "raw")
  expect_identical(raw_value_read_tagged(bytes), c(-1L, 2L))
  # The header comes first, so the value's own bytes are the last eight.
  expect_identical(tail(as.vector(bytes), 8), as.vector(raw_value_write(c(-1L, 2L))))
  expect_error(raw_value_read_tagged_f32(bytes), "type mismatch")

  broken <- bytes
  broken[1] <- as.raw(0)
  expect_error(raw_value_read_tagged(broken), "invalid magic")
  cut <- structure(bytes[1:10], mx_raw_type = attr(bytes, "mx_raw_type"))
  expect_error(raw_value_read_tagged(cut), "at least 16 bytes for header, got 10")
})

test_that("RawError reaches R as the function's error", {
  expect_identical(raw_value_from_bytes(writeBin(7L, raw())), 7L)
  expect_error(
    raw_value_from_bytes(as.raw(1:3)), "length mismatch: expected 4 bytes, got 3"
  )
})
