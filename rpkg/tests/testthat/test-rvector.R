test_that("lazy signatures preserve shape, storage and typed zero-length vectors", {
  x <- miniextendr:::rarray_compact_matrix(500L, 500L, TRUE)
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  expect_identical(miniextendr:::rvector_read(x, 249999L), 250000)
  expect_identical(miniextendr:::rvector_copy(x, 249996L, 250000L), as.double(249997:250000))
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  expect_identical(miniextendr:::rvector_copy(numeric(), 0L, 0L), numeric())
  expect_error(miniextendr:::rvector_read(numeric(), 0L), "bounds")
  expect_error(miniextendr:::rvector_copy(x, 3L, 1L), "bounds")
  expect_error(miniextendr:::rvector_read(1L, 0L))
  expect_error(miniextendr:::rvector_return(factor("42")), "factor")
  x <- miniextendr:::rarray_compact_matrix(3L, 5L, FALSE)
  y <- miniextendr:::rvector_return(x)
  expect_false(miniextendr:::rarray_int_matrix_has_buffer(y))
  expect_identical(dim(y), c(3L, 5L))
  expect_identical(y, x)
})

test_that("native generation returns an independent vector without forcing the source", {
  x <- miniextendr:::rarray_region_matrix(FALSE)
  y <- miniextendr:::rvector_squares(x)
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  expect_identical(y, as.double(0:9)^2)
  expect_identical(miniextendr:::rvector_squares(numeric()), numeric())
  expect_identical(miniextendr:::rvector_squares(c(NA_real_, NaN)), c(NA_real_, NaN))
  z <- y
  y[1] <- -1
  expect_identical(z[1], 0)
  expect_identical(miniextendr:::rvector_read(x, 0L), 0)
})

test_that("owned vectors and selected regions retry short reads and preserve provider conditions", {
  x <- miniextendr:::rarray_region_matrix(FALSE)
  expect_identical(miniextendr:::rvector_copy(x, 4L, 10L), as.double(4:9))
  expect_identical(miniextendr:::rvector_owned(x), as.double(0:9))
  expect_false(miniextendr:::rarray_matrix_has_buffer(x))
  x <- miniextendr:::rarray_region_matrix(TRUE)
  expect_identical(miniextendr:::rvector_read(x, 9L), 9)
  expect_identical(miniextendr:::rvector_copy(x, 0L, 5L), as.double(0:4))
  expect_error(miniextendr:::rvector_copy(x, 5L, 10L), "returned 0 values")
  expect_error(miniextendr:::rvector_owned(x), "returned 0 values")
  for (read in list(function(x) miniextendr:::rvector_read(x, 7L),
                    function(x) miniextendr:::rvector_copy(x, 5L, 10L),
                    miniextendr:::rvector_owned,
                    miniextendr:::rvector_squares)) {
    x <- miniextendr:::rarray_region_matrix(FALSE, TRUE)
    err <- tryCatch(read(x), error = identity)
    expect_s3_class(err, "matrix_provider_error")
    expect_identical(err$offset, 7L)
    expect_identical(miniextendr:::rvector_read(x, 7L), 7)
  }
})

test_that("enum access uses current values, including the fallback after R writes", {
  colors <- miniextendr:::altrep_owned_colors()
  expect_identical(miniextendr:::rvector_color(colors, 1L), "Blue")
  expect_identical(miniextendr:::rvector_red_count(colors), 1L)
  colors[1L] <- "Red"
  expect_identical(miniextendr:::rvector_red_count(colors), 2L)
  ordinary <- factor(c("Blue", NA), levels = c("Red", "Green", "Blue"))
  expect_identical(miniextendr:::rvector_color(ordinary, 0L), "Blue")
  expect_error(miniextendr:::rvector_red_count(ordinary), "NA")
  expect_error(miniextendr:::rvector_red_count(factor("Blue")), "levels")
  modes <- miniextendr:::altrep_owned_modes()
  expect_identical(miniextendr:::rvector_mode_names(modes), c("Safe", "Debug", "Fast"))
  modes[2L] <- "Fast"
  expect_identical(miniextendr:::rvector_mode_names(modes), c("Safe", "Fast", "Fast"))
  expect_identical(miniextendr:::rvector_mode_names(factor(c("Sa", "De"))), c("Safe", "Debug"))
  expect_error(miniextendr:::rvector_mode_names(c("bad", "Fast", "wrong")), "bad[[:space:][:print:]]*wrong")
})

test_that("character NA, NULL list elements and lazy children stay distinct", {
  text <- c("", "α", NA_character_)
  expect_identical(miniextendr:::rvector_strings(text), text)
  expect_error(miniextendr:::rvector_flags(c(NA, TRUE, NA)), "NA")
  expect_identical(miniextendr:::rvector_child(list(NULL), 0L), NULL)
  expect_identical(miniextendr:::rvector_child(list(text), 0L), text)
  x <- miniextendr:::altrep_list_cache(5L, 5L)
  expect_identical(miniextendr:::rvector_child(x, 3L), c(3L, 13L))
})

test_that("optional factors and choices keep NA and report every invalid code", {
  codes <- function(x) structure(x, levels = c("Red", "Green", "Blue"), class = "factor")
  expect_identical(miniextendr:::rvector_optional_colors(codes(c(3L, NA, 1L))), c("Blue", NA, "Red"))
  expect_identical(miniextendr:::rvector_optional_colors(codes(integer())), character())
  expect_error(miniextendr:::rvector_optional_colors(codes(c(1L, 9L, NA, 0L))), "9")
  colors <- miniextendr:::altrep_owned_colors()
  expect_identical(miniextendr:::rvector_optional_colors(colors), c("Green", "Blue", "Red"))
  colors[2L] <- NA
  expect_identical(miniextendr:::rvector_optional_colors(colors), c("Green", NA, "Red"))
  levels(colors) <- c("Blue", "Green", "Red")
  expect_error(miniextendr:::rvector_optional_colors(colors), "level 1: expected 'Red', got 'Blue'")

  expect_identical(miniextendr:::rvector_optional_modes(c("Fast", NA, "De")), c("Fast", NA, "Debug"))
  modes <- miniextendr:::altrep_owned_modes()
  modes[1L] <- NA
  expect_identical(miniextendr:::rvector_optional_modes(modes), c(NA, "Debug", "Fast"))
  expect_identical(miniextendr:::rvector_optional_modes(factor(c("Safe", NA))), c("Safe", NA))
  expect_error(miniextendr:::rvector_optional_modes(1L))
})

test_that("optional integers read a widened minimum and refuse what does not fit", {
  read <- miniextendr:::rvector_optional_integers
  expect_identical(read(c(1L, NA, -1L)), c(1, NA, -1))
  expect_identical(read(c(-2147483648, NA, 7)), c(-2147483648, NA, 7))
  expect_error(read(c(1, 1.5)), "element 2")
  expect_error(read(c(2147483648, 1, NaN)), "1.*3")
  expect_error(read("1"))
})

test_that("a missing element, NaN and NULL are three things", {
  describe <- miniextendr:::rvector_describe
  expect_identical(describe(c(NA, NaN, 1.5)), c("missing", "not a number", "1.5"))
  expect_identical(describe(NULL), "no vector")
  expect_identical(describe(numeric()), character())
  expect_identical(miniextendr:::rvector_complete(c(1, 2)), 2L)
  expect_error(miniextendr:::rvector_complete(c(1, NA)), "NA")
})

test_that("a provider's condition passes through a block scan and drops Rust values", {
  scan <- miniextendr:::rvector_guarded_sum
  expect_identical(scan(miniextendr:::rarray_region_matrix(FALSE)), 45)
  expect_error(scan(miniextendr:::rarray_region_matrix(TRUE)), "returned 0 values")
  drops <- miniextendr:::quoted_sentinel_drops()
  err <- tryCatch(scan(miniextendr:::rarray_region_matrix(FALSE, TRUE)), error = identity)
  expect_s3_class(err, "matrix_provider_error")
  expect_identical(err$offset, 7L)
  expect_identical(miniextendr:::quoted_sentinel_drops(), drops + 1L)
})

test_that("a lazy argument and a mutable slice cannot share storage", {
  read <- miniextendr:::rvector_beside_slice
  walk <- miniextendr:::robject_beside_slice
  x <- c(1, 2)
  expect_error(read(x, x), "independent vectors")
  expect_error(walk(x, list(1, list(x))), "independent vectors")
  expect_identical(x, c(1, 2))
  expect_identical(read(x, c(5, 6)), 1)
  expect_identical(walk(c(5, 6), list(1, list(x))), 2L)

  # Checking the pair does not expand the lazy one.
  compact <- miniextendr:::rarray_compact_matrix(500L, 500L, TRUE)
  expect_identical(read(compact, c(5, 6)), 1)
  expect_false(miniextendr:::rarray_matrix_has_buffer(compact))
})

test_that("pooled roots survive forced collections", {
  skip_gc_stress_if_disabled()
  gctorture(TRUE)
  tryCatch(miniextendr:::gc_stress_rvector(), finally = gctorture(FALSE))
  succeed()
})

test_that("lazy maps compose, retain inputs and isolate R writes", {
  scale <- miniextendr:::rvector_map
  source <- miniextendr:::rarray_compact_matrix(500L, 500L, TRUE)
  mapped <- scale(scale(source, 2), 3)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(mapped))
  expect_null(attributes(mapped))
  expect_identical(mapped[[250000L]], 1500000)
  expect_identical(miniextendr:::rvector_copy(mapped, 20L, 23L), c(126, 132, 138))
  expect_false(miniextendr:::rarray_matrix_has_buffer(source))
  x <- c(1, NA_real_, NaN, -4)
  y <- scale(x, 2)
  x[[1L]] <- 12
  expect_identical(y[[1L]], 2)
  alias <- y
  y[[4L]] <- 8
  expect_identical(alias, c(2, NA_real_, NaN, -8))
  expect_identical(x[[4L]], -4)
  expect_identical(miniextendr:::rvector_owned(y), c(2, NA_real_, NaN, 8))
  expect_identical(scale(y, 3), c(6, NA_real_, NaN, 24))
  expect_identical(scale(numeric(), 2), numeric())
  path <- tempfile(fileext = ".rds")
  saveRDS(list(alias, y), path)
  expect_identical(readRDS(path), list(c(2, NA_real_, NaN, -8), c(2, NA_real_, NaN, 8)))
})

test_that("lazy maps preserve source conditions on scalar and region reads", {
  for (read in list(function(x) miniextendr:::rvector_read(x, 7L),
                    function(x) miniextendr:::rvector_copy(x, 5L, 10L))) {
    source <- miniextendr:::rarray_region_matrix(FALSE, TRUE)
    mapped <- miniextendr:::rvector_map(source, 2)
    expect_identical(mapped[[1L]], 0)
    err <- tryCatch(read(mapped), error = identity)
    expect_s3_class(err, "matrix_provider_error")
    expect_identical(err$offset, 7L)
    expect_identical(miniextendr:::rvector_read(mapped, 7L), 14)
    expect_identical(miniextendr:::rvector_owned(mapped), as.double(0:9) * 2)
  }
})

test_that("mutable slices cannot alias a still-lazy map's source", {
  source <- c(1, 2)
  first <- miniextendr:::rvector_map(source, 3)
  second <- miniextendr:::rvector_map(first, 4)
  read <- miniextendr:::rvector_beside_slice
  expect_error(read(second, source), "independent vectors")
  expect_error(read(first, source), "independent vectors")
  expect_identical(source, c(1, 2))
  expect_identical(read(second, c(20, 40)), 12)
})

test_that("the GC can trace and collect cycles through mapped sources", {
  observed <- new.env(parent = emptyenv())
  observed$done <- FALSE
  finalized <- function(x) observed$done <- TRUE
  local({
    link <- new.env(parent = emptyenv())
    reg.finalizer(link, finalized)
    x <- structure(c(2, 3), link = link)
    link$mapped <- miniextendr:::rvector_map(x, 4)
    gc()
    expect_identical(link$mapped[[2L]], 12)
    expect_false(observed$done)
  })
  gc()
  gc()
  expect_true(observed$done)
})

test_that("chained maps stay rooted during callbacks and materialization", {
  skip_gc_stress_if_disabled()
  expect_null(with_gc_torture(miniextendr:::gc_stress_rvector_map()))
})
