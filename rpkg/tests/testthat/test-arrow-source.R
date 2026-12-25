# Arrow arrays that remember the R vector they came from (RPrimitive,
# RStringArray, RSourced), driven by src/rust/arrow_source_tests.rs.

skip_if_missing_feature("arrow")

test_that("an unchanged array hands back the vector it was read from", {
  # Attributes other than the values belong to the vector, not to Arrow, so
  # only the same vector still has them.
  x <- structure(c(1.5, NA, NaN), names = c("a", "b", "c"), unit = "kg")
  expect_identical(arrow_source_f64(x), x)
  i <- structure(c(1L, NA), unit = "kg")
  expect_identical(arrow_source_i32(i), i)
  r <- structure(as.raw(0:3), unit = "kg")
  expect_identical(arrow_source_u8(r), r)
  s <- structure(c("caf\u00e9", NA, ""), names = c("a", "b", "c"))
  expect_identical(arrow_source_strings(s), s)
})

test_that("an empty vector comes back with its attributes", {
  expect_identical(
    arrow_source_f64(structure(numeric(), unit = "kg")),
    structure(numeric(), unit = "kg")
  )
  expect_identical(
    arrow_source_strings(structure(character(), unit = "kg")),
    structure(character(), unit = "kg")
  )
})

test_that("a computed array is a new vector", {
  x <- structure(c(1.5, NA, 0), unit = "kg")
  expect_identical(arrow_source_doubled(x), c(3, NA, 0))
  expect_identical(x, structure(c(1.5, NA, 0), unit = "kg"))
  expect_identical(arrow_source_upper(c(a = "x", b = NA)), c("X", NA))
})

test_that("provenance is known for arrays read from R only", {
  facts <- matrix(
    arrow_source_facts(c(1, NA, NA), c("a", NA)),
    ncol = 3, byrow = TRUE,
    dimnames = list(
      c("doubles", "computed doubles", "strings", "computed strings"),
      c("source", "nulls are NA", "nulls")
    )
  )
  expect_identical(facts[, "source"], c(
    doubles = 1L, `computed doubles` = 0L, strings = 1L, `computed strings` = 0L
  ))
  expect_identical(unname(facts[, "nulls are NA"]), c(1L, 0L, 1L, 0L))
  expect_identical(unname(facts[, "nulls"]), c(2L, 2L, 1L, 1L))
})

test_that("an array kept in a pointer keeps its R vector alive", {
  # The vectors are reachable from Rust only once the call returns.
  held <- arrow_source_hold(numeric(), paste0("value ", 1:5))
  for (i in 1:20) {
    gc()
    filler <- lapply(1:200, function(j) paste("filler", i, j, 1:5))
  }
  expect_identical(arrow_source_held(held, "strings"), paste0("value ", 1:5))
  expect_identical(arrow_source_held(held, "doubles"), numeric())
})

test_that("arrays kept across allocations stay intact", {
  expected <- c("alpha", "beta", "gamma")
  expect_identical(miniextendr:::gc_stress_arrow_sources(), expected)
  skip_gc_stress_if_disabled()
  expect_identical(with_gc_torture(miniextendr:::gc_stress_arrow_sources()), expected)
})
