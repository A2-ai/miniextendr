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

test_that("a failing provider in a fused nullable chain keeps its condition and releases the readers", {
  for (read in list(function(x) miniextendr:::rvector_read(x, 7L),
                    function(x) miniextendr:::rvector_copy(x, 5L, 10L))) {
    source <- miniextendr:::rarray_region_matrix(FALSE, TRUE)
    scaled <- miniextendr:::rvector_map(source, 2)
    paired <- miniextendr:::rvector_nullable_sum(rep(1, 10), scaled)
    result <- miniextendr:::rvector_nullable_sqrt(paired)
    err <- tryCatch(read(result), error = identity)
    expect_s3_class(err, "matrix_provider_error")
    expect_identical(err$offset, 7L)
    gc()
    expect_identical(miniextendr:::rvector_copy(result, 5L, 10L), sqrt(1 + 2 * (5:9)))
    expect_identical(scaled[[8L]], 14)
    expect_identical(paired[[8L]], 15)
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

test_that("lazy zip pairs by position and only broadcasts scalars", {
  sub <- miniextendr:::rvector_zip_sub
  x <- c(a = 10, b = 20, c = NA_real_, d = NaN)
  y <- c(1, 2, 3, 4)
  z <- sub(x, y)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(z))
  expect_null(attributes(z))
  x[1L] <- 100
  y[2L] <- 200
  alias <- z
  z[1L] <- 0
  expect_identical(alias, c(9, 18, NA_real_, NaN))
  expect_identical(z, c(0, 18, NA_real_, NaN))
  expect_identical(sub(10, alias), c(1, -8, NA_real_, NaN))
  expect_identical(sub(z, 8), c(-8, 10, NA_real_, NaN))
  expect_identical(sub(numeric(), 1), numeric())
  expect_identical(sub(1, numeric()), numeric())
  expect_error(sub(x, c(1, 2)), "equal lengths or a scalar.*4 and 2")
  path <- tempfile(fileext = ".rds")
  saveRDS(list(z, alias), path)
  expect_identical(readRDS(path), list(c(0, 18, NA_real_, NaN), c(9, 18, NA_real_, NaN)))
})

test_that("paired folds reduce only matching vectors or scalar broadcasts", {
  dot <- miniextendr:::rvector_dot
  x <- as.double(seq_len(513L))
  y <- miniextendr:::rvector_map(x, 2)
  expect_identical(dot(x, y), sum(x * y))
  expect_identical(dot(y, y), sum(y * y))
  expect_identical(dot(2, y), sum(2 * y))
  expect_identical(dot(y, 2), sum(y * 2))
  expect_identical(dot(numeric(), 1), 0)
  expect_identical(dot(1, numeric()), 0)
  expect_error(dot(x, c(1, 2)), "equal lengths or a scalar.*513 and 2")
})

test_that("both zip operands participate in mutable borrow checks", {
  x <- c(4, 8)
  y <- c(1, 2)
  z <- miniextendr:::rvector_zip_sub(x, miniextendr:::rvector_map(y, 2))
  read <- miniextendr:::rvector_beside_slice
  expect_error(read(z, x), "independent vectors")
  expect_error(read(z, y), "independent vectors")
  expect_identical(x, c(4, 8))
  expect_identical(y, c(1, 2))
  expect_identical(read(z, c(10, 11)), 2)
})

test_that("a failing second provider preserves its condition and can be retried", {
  for (read in list(function(z) miniextendr:::rvector_read(z, 7L),
                    function(z) miniextendr:::rvector_copy(z, 5L, 10L))) {
    right <- miniextendr:::rarray_region_matrix(FALSE, TRUE)
    z <- miniextendr:::rvector_zip_sub(rep(10, 10), right)
    expect_identical(z[[1L]], 10)
    err <- tryCatch(read(z), error = identity)
    expect_s3_class(err, "matrix_provider_error")
    expect_identical(err$offset, 7L)
    expect_identical(miniextendr:::rvector_copy(z, 5L, 10L), as.double(5:1))
  }
})

test_that("R collects a cycle through the second zip operand", {
  observed <- new.env(parent = emptyenv())
  observed$done <- FALSE
  finalized <- function(x) observed$done <- TRUE
  local({
    link <- new.env(parent = emptyenv())
    reg.finalizer(link, finalized)
    x <- structure(c(2, 3), link = link)
    link$mapped <- miniextendr:::rvector_zip_sub(10, x)
    gc()
    expect_identical(link$mapped[[2L]], 7)
    expect_false(observed$done)
  })
  gc()
  gc()
  expect_true(observed$done)
})

test_that("nested zip inputs and shaped output survive forced collection", {
  skip_gc_stress_if_disabled()
  expect_null(with_gc_torture(miniextendr:::gc_stress_rvector_zip()))
})

test_that("nullable maps distinguish absent vectors, empty vectors and missing slots", {
  id <- miniextendr:::rvector_nullable_id
  expect_null(id(NULL))
  expect_identical(id(integer()), numeric())
  expect_identical(id(NA_integer_), NA_real_)
  expect_identical(id(c(1L, NA, 3L)), c(1, NA, 3))
  x <- id(c(-2147483648, NA, 7))
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(x))
  y <- id(x)
  x[[1L]] <- 12
  expect_identical(y, c(-2147483648, NA, 7))
  expect_identical(id(x), c(12, NA, 7))
  expect_identical(unserialize(serialize(y, NULL)), c(-2147483648, NA, 7))
  expect_error(id("1"))
})

test_that("a lazy integer conversion only validates the requested region", {
  source <- rep(1, 600)
  source[c(300, 305)] <- c(1.5, NaN)
  x <- miniextendr:::rvector_nullable_id(source)
  expect_identical(x[[600L]], 1)
  expect_error(x[[300L]], "element 300")
  expect_error(miniextendr:::rvector_copy(x, 290L, 310L), "300.*305")
  expect_identical(miniextendr:::rvector_copy(x, 305L, 307L), c(1, 1))
})

test_that("nullable operators preserve NaN, propagate NA and respect array shape", {
  add <- miniextendr:::rvector_nullable_sum
  roots <- miniextendr:::rvector_nullable_sqrt
  x <- c(4, NA, NaN, 16)
  expect_identical(roots(x), c(2, NA, NaN, 4))
  expect_identical(add(roots(x), 2), c(4, NA, NaN, 6))
  expect_identical(add(2, roots(x)), c(4, NA, NaN, 6))
  expect_identical(add(x, NA_real_), rep(NA_real_, 4))
  expect_identical(add(x, c(NA, 1, 1, 2)), c(NA, NA, NaN, 18))
  expect_error(add(x, c(1, 2)), "equal lengths or a scalar")
  matrix_roots <- miniextendr:::rmatrix_nullable_sqrt
  expect_null(matrix_roots(NULL))
  expect_error(matrix_roots(x))
  m <- matrix(x, 2L, dimnames = list(c("a", "b"), c("x", "y")))
  expect_identical(matrix_roots(m), sqrt(m))
  expect_identical(matrix_roots(matrix(numeric(), 0L, 2L)), matrix(numeric(), 0L, 2L))
})

test_that("nullable sources survive GC through a widened intermediate", {
  skip_gc_stress_if_disabled()
  expect_null(with_gc_torture(miniextendr:::gc_stress_nullable_map()))
})


test_that("iterator results are ordinary R vectors with independent storage", {
  x <- c(NA_real_, NaN, -0, Inf, 3)
  y <- miniextendr:::collect_scale(x, 2)
  expect_identical(y, x * 2)
  expect_false(miniextendr:::unsafe_C_altrep_sexp_is_altrep(y))
  expect_identical(miniextendr:::collect_scale(numeric(), 2), numeric())
  z <- y
  z[5] <- -1
  expect_identical(y[5], 6)
  expect_identical(x[5], 3)
})

test_that("iterator destinations survive collection during a partial fill", {
  skip_gc_stress_if_disabled()
  gctorture(TRUE)
  out <- tryCatch(miniextendr:::gc_stress_rvector_collect(), finally = gctorture(FALSE))
  expect_identical(out, seq.int(0L, 14L, 2L))
})

test_that("make_mut preserves attributes and never edits an R alias", {
  x <- structure(matrix(as.double(1:6), 2, dimnames = list(c("a", "b"), NULL)), unit = "ms")
  alias <- x
  out <- miniextendr:::detached_scale(x, 2)
  expect_identical(attributes(out), attributes(x))
  expect_identical(as.vector(out), 2 * (1:6))
  expect_identical(as.vector(alias), as.double(1:6))
  expect_identical(as.vector(x), as.double(1:6))
  named <- c(a = 3, b = 4)
  expect_identical(miniextendr:::detached_scale(named, -1), -named)
  expect_identical(named, c(a = 3, b = 4))
  expect_identical(miniextendr:::detached_scale(numeric(), 1), numeric())
  values <- c(NA_real_, NaN, -Inf, 3.5)
  expect_identical(miniextendr:::collect_optional_doubles(values), values)
})

test_that("typed collectors keep children rooted and preserve unused levels", {
  run <- function() {
    out <- miniextendr:::gc_stress_rvector_children()
    gc()
    labels <- paste0("é", seq.int(0L, 18L, 2L))
    labels[5L] <- NA_character_
    expect_identical(out, list(labels, factor(c("Green", NA, "Red"), levels = c("Red", "Green", "Blue")),
                               c(NA_real_, -2147483648, 3), c(FALSE, NA, TRUE)))
  }
  run()
  skip_gc_stress_if_disabled()
  with_gc_torture(run())
})

test_that("decoded updates detach without losing attributes or forcing a compact source", {
  x <- structure(c(NA_real_, NaN, 4, Inf), names = letters[1:4], unit = "ms")
  alias <- x
  out <- miniextendr:::rvector_update_sqrt(x)
  expect_identical(out, sqrt(x))
  expect_identical(unname(as.vector(alias)), c(NA_real_, NaN, 4, Inf))
  m <- miniextendr:::rarray_compact_matrix(3L, 5L, TRUE)
  updated <- miniextendr:::rvector_update_sqrt(m)
  expect_false(miniextendr:::rarray_matrix_has_buffer(m))
  expect_identical(updated, sqrt(m))
  words <- c(first = "héllo", second = "world")
  expect_identical(miniextendr:::rvector_update_upper(words), c(first = "HÉLLO", second = "WORLD"))
  expect_identical(words[[1]], "héllo")
  expect_error(miniextendr:::rvector_update_upper(c(NA_character_, "ok", NA_character_)), "NA")
})

test_that("nested list and text updates survive GC between elements", {
  run <- function() {
    out <- miniextendr:::gc_stress_rvector_update()
    gc()
    expect_identical(out, lapply(0:3, function(i) c(paste0("É", i), NA_character_)))
  }
  run()
  skip_gc_stress_if_disabled()
  with_gc_torture(run())
})

test_that("rooted character edits reuse unchanged encodings and preserve shape", {
  latin <- rawToChar(as.raw(c(0x63, 0x61, 0x66, 0xe9)))
  Encoding(latin) <- "latin1"
  x <- matrix(c(latin, "  café  ", "", NA_character_), 2L,
              dimnames = list(c("a", "b"), c("x", "y")))
  y <- miniextendr:::rvector_trim(x)
  expect_identical(dimnames(y), dimnames(x))
  expect_identical(Encoding(y[[1L]]), "latin1")
  expect_identical(charToRaw(y[[1L]]), charToRaw(latin))
  expect_identical(as.vector(y), c(latin, "café", "", NA_character_))
  expect_identical(x[[2L]], "  café  ")
  expect_identical(miniextendr:::rvector_trim(as.character(1:500)), as.character(1:500))
  expect_identical(miniextendr:::rvector_trim(character()), character())
  expect_identical(Encoding(miniextendr:::rstring_required(latin)), "latin1")
  expect_identical(miniextendr:::rstring_echo(""), "")
  for (missing in list(NA, NA_character_, NULL)) {
    expect_identical(miniextendr:::rstring_echo(missing), NA_character_)
  }
  expect_error(miniextendr:::rstring_required(NA_character_), "NA")
  expect_error(miniextendr:::rstring_required(c("a", "b")))
  Encoding(latin) <- "bytes"
  expect_error(miniextendr:::rvector_trim(c(latin, "ok", latin)), "1, 3")
})

test_that("retained character elements survive GC without the source vector", {
  run <- function() {
    expect_identical(miniextendr:::gc_stress_rstring(), paste0("é", 31:0))
  }
  run()
  skip_gc_stress_if_disabled()
  with_gc_torture(run())
})

test_that("scoped text scans match retained reads on ordinary and lazy vectors", {
  for (x in list(character(), c("héllo", NA_character_, "", "hi", "other"),
                 matrix(c("hello", "world"), 1L), as.character(1:500))) {
    expected <- sum(startsWith(x, "h"), na.rm = TRUE)
    expect_equal(miniextendr:::rvector_scan_text(x), expected)
    expect_equal(miniextendr:::rvector_scan_retained(x), expected)
  }
  bytes <- rawToChar(as.raw(c(0x68, 0xff)))
  Encoding(bytes) <- "bytes"
  expect_error(miniextendr:::rvector_scan_text(c("hello", bytes)), "marked as bytes")
})

test_that("scoped list and text visits survive GC in nested callbacks", {
  expect_equal(miniextendr:::gc_stress_scoped_reads(), 3)
  skip_gc_stress_if_disabled()
  with_gc_torture(expect_equal(miniextendr:::gc_stress_scoped_reads(), 3))
})

test_that("borrowed edits preserve labels, encodings, aliases and missing values", {
  latin <- rawToChar(as.raw(c(0x63, 0x61, 0x66, 0xe9)))
  Encoding(latin) <- "latin1"
  x <- matrix(c(latin, "  café  ", "", NA_character_), 2L,
              dimnames = list(c("a", "b"), c("x", "y")))
  y <- miniextendr:::rvector_trim_scoped(x)
  expect_identical(dimnames(y), dimnames(x))
  expect_identical(Encoding(y[[1L]]), "latin1")
  expect_identical(as.vector(y), c(latin, "café", "", NA_character_))
  expect_identical(x[[2L]], "  café  ")
  expect_identical(miniextendr:::rvector_trim_scoped(as.character(1:500)), as.character(1:500))
  expect_identical(miniextendr:::rvector_trim_scoped(character()), character())
  Encoding(latin) <- "bytes"
  expect_error(miniextendr:::rvector_trim_scoped(c(latin, "ok", latin)), "1, 3")
})

test_that("scoped edits protect borrowed elements across nested GC", {
  run <- function() {
    out <- miniextendr:::gc_stress_scoped_edits()
    gc()
    expect_identical(out, lapply(c(" é0 ", "é1", " é2 ", "é3"), c, NA_character_))
  }
  run()
  skip_gc_stress_if_disabled()
  with_gc_torture(run())
})

test_that("standard Rust iterators return live ALTREP vectors and serialize as values", {
  x <- miniextendr:::rvector_lazy_squares(600L)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(x))
  expect_identical(length(x), 600L)
  expect_identical(x[[7L]], 36)
  expect_identical(miniextendr:::rvector_copy(x, 4L, 9L), (4:8)^2)
  alias <- x
  x[[7L]] <- -1
  expect_identical(alias[[7L]], 36)
  expect_identical(x[[7L]], -1)
  path <- tempfile(fileext = ".rds")
  z <- miniextendr:::rvector_lazy_prefix(5L)
  saveRDS(list(x, alias, z), path)
  expect_identical(readRDS(path), list(replace((0:599)^2, 7L, -1), (0:599)^2,
                                       c(-2147483648, NA, 7, -2147483648, NA)))
  expect_identical(miniextendr:::rvector_lazy_prefix(0L), numeric())
})

test_that("short iterator prefixes error instead of fabricating values", {
  x <- miniextendr:::rvector_lazy_short()
  expect_identical(x[[2L]], 2)
  expect_error(x[[4L]], "ended before element 3")
  expect_error(miniextendr:::rvector_copy(x, 0L, 4L), "ended before element 3")
  expect_identical(x[[1L]], 1)
})

test_that("the iterator cache survives collection during advancement", {
  skip_gc_stress_if_disabled()
  expect_null(with_gc_torture(miniextendr:::gc_stress_rvector_lazy()))
})

test_that("regular projections select names, survive GC and detach on edit", {
  project <- miniextendr:::rvector_project
  x <- setNames(as.double(1:600), paste0("x", 1:600))
  y <- project(x, 3L, 100L)
  expected <- x[seq.int(600L, by = -3L, length.out = 100L)]
  gc()
  expect_identical(y[[100L]], 303)
  expect_identical(unserialize(serialize(y, NULL)), expected)
  z <- y
  z[[2L]] <- -1
  expect_identical(y, expected)
  expect_identical(z[[2L]], -1)
  expect_identical(x[[597L]], 597)
  expect_identical(project(x, 1L, 0L), x[integer()])
  expect_error(project(x, 0L, 1L), "step must be positive")
})

test_that("projected maps retain their source under GC torture", {
  skip_gc_stress_if_disabled()
  run <- function() {
    result <- miniextendr:::rvector_project(miniextendr:::rvector_map(as.double(1:12), 2), 3L, 4L)
    gc()
    expect_identical(result, c(24, 18, 12, 6))
    project <- miniextendr:::rvector_project
    x <- setNames(as.double(1:12), letters[1:12])
    a <- project(x, 2L, 6L)
    b <- project(a, 2L, 3L)
    names(a)[6] <- "changed"
    gc()
    expect_identical(b, x[c(2L, 6L, 10L)])
    expect_identical(unserialize(serialize(b, NULL)), b)
  }
  with_gc_torture(run())
})

test_that("coerce reads numeric storage lazily and returns a plain vector", {
  real <- miniextendr:::rvector_coerce_real
  for (x in list(1:5, c(1L, NA_integer_), c(TRUE, NA, FALSE), as.raw(c(1, 255)),
                 c(NA_real_, NaN, Inf), numeric(), c(label = 2), matrix(1:4, 2),
                 matrix(as.double(1:4), 2), as.Date("2020-01-01"))) {
    expect_identical(real(x), as.double(x))
  }
  expect_error(real(factor("1")))
  expect_error(real("1"))
  x <- miniextendr:::rarray_compact_matrix(500L, 500L, FALSE)
  y <- real(x)
  expect_null(dim(y))
  expect_identical(y[[250000L]], 250000)
  expect_false(miniextendr:::rarray_int_matrix_has_buffer(x))
  expect_false(miniextendr:::rarray_matrix_has_buffer(y))
})

test_that("returned narrowing validates requested elements, including R reads", {
  x <- miniextendr:::rvector_coerce_integer(c(0.5, 2, 3.25, NA_real_, -2147483648))
  expect_identical(x[[2]], 2)
  expect_error(x[[1]], "precision loss")
  expect_error(sum(x), "elements 1, 3")
  expect_identical(x[[4]], NA_real_)
  expect_identical(x[[5]], -2147483648)
  expect_identical(miniextendr:::rvector_coerce_present(c(1, 2)), 1:2)
  expect_error(miniextendr:::rvector_coerce_present(c(1, NA)), "must not contain NA")
  flag <- miniextendr:::rvector_coerce_flag(c(1L, 2L, 0L))
  expect_true(flag[[1]])
  expect_error(flag[[2]], "element 2")
  expect_false(flag[[3]])
  expect_error(miniextendr:::rvector_coerce_flag(c(TRUE, NA))[[2]], "NA")
  flags <- miniextendr:::rvector_coerce_missing
  expect_null(flags())
  expect_identical(flags(c(1L, NA_integer_, 0L)), c(TRUE, NA, FALSE))
})

test_that("coerced vectors still borrow the original arguments", {
  read <- miniextendr:::rvector_coerce_beside_slice
  x <- c(1L, 2L)
  expect_error(read(x, x), "independent vectors")
  expect_error(read(miniextendr:::rvector_coerce_real(x), x), "independent vectors")
  expect_identical(x, 1:2)
  expect_identical(read(x, c(3L, 4L)), 1)
})

test_that("a lazy conversion retains the source across GC", {
  skip_gc_stress_if_disabled()
  gctorture(TRUE)
  tryCatch({
    x <- miniextendr:::gc_stress_rvector_coercion()
    gc()
    expect_identical(x, c(-2147483648, NA_real_, 11))
  }, finally = gctorture(FALSE))
})
