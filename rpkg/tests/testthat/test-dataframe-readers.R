# Non-scalar FromDataFrame readers (#782): column-expansion + struct-flatten.
# Each `*_roundtrip()` reads a data.frame into Vec<Row> with the generated reader,
# then rebuilds it with the writer. `roundtrip(input) == input` proves the reader
# reconstructs rows that re-serialise to the identical frame; the explicit column
# assertions pin the ground truth.

test_that("fixed-array [T; N] reader round-trips", {
  df <- data.frame(
    id = c(1L, 2L),
    coords_1 = c(1, 4),
    coords_2 = c(2, 5),
    coords_3 = c(3, 6)
  )
  out <- reader_fixed_roundtrip(df)
  expect_s3_class(out, "data.frame")
  expect_equal(nrow(out), 2L)
  expect_equal(out$id, df$id)
  expect_equal(out$coords_1, df$coords_1)
  expect_equal(out$coords_2, df$coords_2)
  expect_equal(out$coords_3, df$coords_3)
})

test_that("fixed readers preserve first matches and declaration-order errors", {
  df <- structure(list(3, 99, 2, 1, 7L), class = "data.frame", row.names = 1L,
                  names = c("coords_3", "coords_3", "coords_2", "coords_1", "id"))
  out <- reader_fixed_roundtrip(df)
  expect_identical(out$id, 7L)
  expect_identical(out$coords_3, 3)
  names(df)[3] <- "unused"
  expect_error(reader_fixed_roundtrip(df), "column `coords_2` is missing", fixed = TRUE)
  df$id <- "wrong"
  expect_error(reader_fixed_roundtrip(df), "column `id` could not be converted", fixed = TRUE)
})

test_that("pinned-width Vec<f64> reader round-trips (trailing NA padding preserved)", {
  df <- data.frame(
    name = c("a", "b", "c"),
    scores_1 = c(1, 4, NA),
    scores_2 = c(2, NA, NA),
    scores_3 = c(3, NA, NA),
    stringsAsFactors = FALSE
  )
  out <- reader_pinned_roundtrip(df)
  expect_equal(out$name, df$name)
  expect_equal(out$scores_1, df$scores_1)
  expect_equal(out$scores_2, df$scores_2)
  expect_equal(out$scores_3, df$scores_3)
})

test_that("pinned-width Box<[f64]> reader round-trips (.into() conversion)", {
  df <- data.frame(
    k = c(10L, 20L),
    vals_1 = c(1, 3),
    vals_2 = c(2, NA)
  )
  out <- reader_box_pinned_roundtrip(df)
  expect_equal(out$k, df$k)
  expect_equal(out$vals_1, df$vals_1)
  expect_equal(out$vals_2, df$vals_2)
})

test_that("auto-expand Vec<f64> reader round-trips (ragged)", {
  # Row a = [1,2,3], b = [4], c = [5,6] → max width 3.
  df <- data.frame(
    name = c("a", "b", "c"),
    values_1 = c(1, 4, 5),
    values_2 = c(2, NA, 6),
    values_3 = c(3, NA, NA),
    stringsAsFactors = FALSE
  )
  out <- reader_auto_roundtrip(df)
  expect_equal(out$name, df$name)
  expect_equal(out$values_1, df$values_1)
  expect_equal(out$values_2, df$values_2)
  expect_equal(out$values_3, df$values_3)
})

test_that("expanded readers compact internal missing cells and keep all-empty rows", {
  out <- reader_auto_roundtrip(data.frame(
    name = c("a", "b", "c"), values_1 = c(1, NA, NA),
    values_2 = c(NA, 2, NA), values_3 = c(3, NA, NA)
  ))
  expect_identical(out$name, c("a", "b", "c"))
  expect_identical(out$values_1, c(1, 2, NA))
  expect_identical(out$values_2, c(3, NA, NA))
  expect_null(out$values_3)

  empty <- reader_auto_box_roundtrip(data.frame(tag = c("x", "y"), xs_2 = 1:2))
  expect_identical(names(empty), "tag")
  expect_identical(empty$tag, c("x", "y"))
})

test_that("expanded fields use the first match in numeric order and stop at gaps", {
  # The first missing suffix is 3. Neither invalid aliases nor later columns
  # should be decoded, even when they have an incompatible type.
  df <- structure(
    list("a", 2, 1, "duplicate", "gap", "zero", "padded", "signed", "overflow", "sparse"),
    names = c("name", "values_2", "values_1", "values_1", "values_4", "values_0",
              "values_03", "values_+3", "values_18446744073709551616", "values_999999999"),
    class = "data.frame", row.names = 1L
  )
  out <- reader_auto_roundtrip(df)
  expect_identical(names(out), c("name", "values_1", "values_2"))
  expect_identical(out$values_1, 1)
  expect_identical(out$values_2, 2)

  bad <- structure(list(name = "a", values_2 = c(2, 3), values_1 = 1),
                   class = "data.frame", row.names = 1L)
  expect_error(reader_auto_roundtrip(bad), "column `values_2` has length 2 but data.frame has 1 rows")
  bad[["values_1"]] <- "not numeric"
  expect_error(reader_auto_roundtrip(bad), "column `values_1` could not be converted to the expected type")
})

test_that("auto-expand Box<[i32]> reader round-trips (.into() conversion)", {
  df <- data.frame(
    tag = c("x", "y"),
    xs_1 = c(7L, 8L),
    xs_2 = c(9L, NA),
    stringsAsFactors = FALSE
  )
  out <- reader_auto_box_roundtrip(df)
  expect_equal(out$tag, df$tag)
  expect_equal(out$xs_1, df$xs_1)
  expect_equal(out$xs_2, df$xs_2)
})

test_that("struct-flatten reader round-trips nested-DataFrameRow fields", {
  df <- data.frame(
    id = c(1L, 2L, 3L),
    origin_x = c(1, 3, 5),
    origin_y = c(2, 4, 6)
  )
  out <- reader_flatten_roundtrip(df)
  expect_equal(out$id, df$id)
  expect_equal(out$origin_x, df$origin_x)
  expect_equal(out$origin_y, df$origin_y)
})

test_that("nested projection keeps the first match and validates sibling names together", {
  df <- structure(
    list(1L, 2, 3, "ignored", 4),
    names = c("id", "origin_x", "origin_y", "origin_x", NA_character_),
    class = "data.frame", row.names = 1L
  )
  out <- reader_flatten_roundtrip(df)
  expect_identical(out$origin_x, 2)
  expect_identical(out$origin_y, 3)

  bad <- rawToChar(as.raw(0xff))
  Encoding(bad) <- "bytes"
  names(df)[4:5] <- bad
  expect_error(reader_flatten_roundtrip(df), "column names: .*marked as bytes.*elements 4, 5")
})

test_that("struct-flatten reader handles a non-numeric inner column", {
  df <- data.frame(
    id = c(1L, 2L),
    owner_label = c("ada", "linus"),
    owner_age = c(30L, 50L),
    stringsAsFactors = FALSE
  )
  out <- reader_flatten_mixed_roundtrip(df)
  expect_equal(out$id, df$id)
  expect_equal(out$owner_label, df$owner_label)
  expect_equal(out$owner_age, df$owner_age)
})

test_that("struct-flatten reader recurses three levels", {
  df <- data.frame(
    id = c(1L, 2L),
    mid_a = c(10, 20),
    mid_leaf_z = c(100, 200)
  )
  out <- reader_flatten_nested_roundtrip(df)
  expect_equal(out$id, df$id)
  expect_equal(out$mid_a, df$mid_a)
  expect_equal(out$mid_leaf_z, df$mid_leaf_z)
})

test_that("qualified scalar spellings keep the reader and NA columns (#2036)", {
  df <- data.frame(
    id = c(1L, 2L, 3L),
    label = c("a", "b", "c"),
    note = c("x", NA, "z"),
    weight = c(1.5, 2.5, NA),
    stringsAsFactors = FALSE
  )
  out <- reader_qualified_roundtrip(df)
  expect_equal(names(out), names(df))
  expect_identical(out$id, df$id)
  expect_identical(out$label, df$label)
  expect_identical(out$note, c("x", NA, "z"))
  expect_identical(out$weight, c(1.5, 2.5, NA))
})

test_that("readers handle a zero-row data.frame", {
  df <- data.frame(
    id = integer(0),
    coords_1 = numeric(0),
    coords_2 = numeric(0),
    coords_3 = numeric(0)
  )
  out <- reader_fixed_roundtrip(df)
  expect_s3_class(out, "data.frame")
  expect_equal(nrow(out), 0L)
})

test_that("reader gctorture fixtures drive the struct-flatten read path", {
  expect_no_error(miniextendr:::gc_stress_reader_struct_flatten())
  expect_no_error(miniextendr:::gc_stress_reader_nested_flatten())
  expect_no_error(miniextendr:::gc_stress_reader_nested_siblings())
})

# region: opaque list-column readers (#809) ------------------------------------

test_that("opaque Vec<f64> list-column reader round-trips (ragged)", {
  df <- data.frame(id = c(1L, 2L, 3L))
  df$data <- I(list(c(1, 2, 3), c(4), c(5, 6)))
  out <- reader_list_vec_roundtrip(df)
  expect_s3_class(out, "data.frame")
  expect_equal(out$id, df$id)
  expect_equal(unclass(out$data), list(c(1, 2, 3), c(4), c(5, 6)))
})

test_that("opaque Box<[i32]> list-column reader round-trips (.into() conversion)", {
  df <- data.frame(tag = c("a", "b"), stringsAsFactors = FALSE)
  df$xs <- I(list(c(7L, 8L), c(9L)))
  out <- reader_list_box_roundtrip(df)
  expect_equal(out$tag, df$tag)
  expect_equal(unclass(out$xs), list(c(7L, 8L), c(9L)))
})

test_that("opaque multi-list-column reader round-trips (Vec<i32> + Vec<String>)", {
  df <- data.frame(
    ids   = I(list(c(1L, 2L), c(3L), integer(0))),
    names = I(list(c("a", "b"), c("c"), character(0)))
  )
  out <- reader_list_multi_roundtrip(df)
  expect_equal(unclass(out$ids),   list(c(1L, 2L), c(3L), integer(0)))
  expect_equal(unclass(out$names), list(c("a", "b"), c("c"), character(0)))
})

test_that("opaque list-column reader handles empty per-row collections", {
  df <- data.frame(id = c(1L, 2L))
  df$data <- I(list(numeric(0), numeric(0)))
  out <- reader_list_vec_roundtrip(df)
  expect_equal(out$id, df$id)
  expect_equal(unclass(out$data), list(numeric(0), numeric(0)))
})

test_that("reader gctorture fixtures drive the list-column read path", {
  expect_no_error(miniextendr:::gc_stress_reader_list_column())
})

# region: map-column readers (#764) --------------------------------------------

test_that("BTreeMap<String, i32> map-column reader round-trips", {
  df <- data.frame(id = c(1L, 2L, 3L))
  # Each element is a named list — the write shape of a struct-path map column.
  # BTreeMap writes back sorted by key, so keep inputs pre-sorted for equality.
  df$opts <- I(list(
    list(a = 1L, b = 2L),
    list(z = 9L),
    structure(list(), names = character(0))
  ))
  out <- reader_map_roundtrip(df)
  expect_s3_class(out, "data.frame")
  expect_equal(out$id, df$id)
  expect_equal(unclass(out$opts)[[1]], list(a = 1L, b = 2L))
  expect_equal(unclass(out$opts)[[2]], list(z = 9L))
  expect_length(unclass(out$opts)[[3]], 0L)
})

test_that("HashMap<String, f64> map-column reader round-trips (order-insensitive)", {
  df <- data.frame(label = c("x", "y"), stringsAsFactors = FALSE)
  df$weights <- I(list(
    list(w1 = 0.5, w2 = 1.5),
    list(solo = 2.5)
  ))
  out <- reader_hashmap_roundtrip(df)
  expect_equal(out$label, df$label)
  # HashMap iteration order is non-deterministic — compare sorted by name.
  sort_by_name <- function(x) x[order(names(x))]
  expect_equal(sort_by_name(unclass(out$weights)[[1]]), list(w1 = 0.5, w2 = 1.5))
  expect_equal(sort_by_name(unclass(out$weights)[[2]]), list(solo = 2.5))
})

test_that("map-column reader rejects named atomic vectors", {
  # Strict shape: each element must be a VECSXP named list; c(a = 1L) is INTSXP.
  df <- data.frame(id = 1L)
  df$opts <- I(list(c(a = 1L)))
  expect_error(reader_map_roundtrip(df), "opts")
})

test_that("map-column reader handles a zero-row data.frame", {
  df <- data.frame(id = integer(0))
  df$opts <- I(list())
  out <- reader_map_roundtrip(df)
  expect_s3_class(out, "data.frame")
  expect_equal(nrow(out), 0L)
})

test_that("reader gctorture fixture drives the map-column read path", {
  expect_no_error(miniextendr:::gc_stress_reader_map_column())
})

# region: non-String-keyed map readers (#919) -----------------------------------

test_that("BTreeMap<i32, f64> parallel list-columns round-trip (sequential)", {
  df <- data.frame(id = c(1L, 2L, 3L))
  # tally_keys: list of integer vectors; tally_values: list of double vectors.
  # BTreeMap writes keys sorted, so we keep inputs pre-sorted for equality.
  df$tally_keys   <- I(list(c(1L, 2L), c(10L), integer(0)))
  df$tally_values <- I(list(c(1.0, 2.0), c(10.0), double(0)))
  out <- with_int_map_roundtrip(df)
  expect_s3_class(out, "data.frame")
  expect_equal(out$id, df$id)
  expect_equal(unclass(out$tally_keys),   list(c(1L, 2L), c(10L), integer(0)))
  expect_equal(unclass(out$tally_values), list(c(1.0, 2.0), c(10.0), double(0)))
})

test_that("BTreeMap<i32, f64> parallel list-columns round-trip (parallel)", {
  skip_if_missing_feature("rayon")
  df <- data.frame(id = c(1L, 2L))
  df$tally_keys   <- I(list(c(3L, 5L), c(7L)))
  df$tally_values <- I(list(c(0.3, 0.5), c(0.7)))
  out_seq <- with_int_map_roundtrip(df)
  out_par <- with_int_map_roundtrip_par(df)
  expect_equal(out_par$id, out_seq$id)
  expect_equal(unclass(out_par$tally_keys),   unclass(out_seq$tally_keys))
  expect_equal(unclass(out_par$tally_values), unclass(out_seq$tally_values))
})

test_that("edited companion maps report the same failures as the reader", {
  err <- tryCatch(miniextendr:::edited_map_companion(), error = identity)
  expect_identical(err$kind, "result_err")
  msg <- paste0(
    "map column `tally`: key count 2, value count 1 (rows 1, 3); ",
    "map column `tally`: duplicate keys (row 2)"
  )
  expect_match(conditionMessage(err), msg, fixed = TRUE)
  df <- data.frame(id = 1:3)
  df$tally_keys <- I(list(1:2, c(7L, 7L), 3:4))
  df$tally_values <- I(list(10, c(20, 30), 40))
  expect_error(with_int_map_roundtrip(df), msg, fixed = TRUE)
})

test_that("paired map columns reject unequal lengths instead of dropping entries", {
  df <- data.frame(id = 1:5)
  df$tally_keys <- I(list(1:2, 3L, integer(), 5:6, 7:8))
  df$tally_values <- I(list(10, c(20, 30), numeric(), NULL, 40))
  message <- paste0(
    "map column `tally`: key count 2, value count 1 (rows 1, 5); ",
    "map column `tally`: key count 1, value count 2 (row 2); ",
    "map column `tally`: key count 2, value count 0 (row 4)"
  )
  expect_error(with_int_map_roundtrip(df), message, fixed = TRUE)
  if (exists("with_int_map_roundtrip_par", mode = "function")) {
    expect_error(with_int_map_roundtrip_par(df), message, fixed = TRUE)
  }
  df$tally_keys <- df$tally_values <- I(list(NULL, NULL, NULL, NULL, NULL))
  expect_equal(lengths(with_int_map_roundtrip(df)$tally_keys), integer(5))
})

test_that("map keys must be unique within a row, not across rows", {
  df <- data.frame(id = 1:4)
  df$tally_keys <- I(list(c(7L, 7L), 1:10, c(4L, 5L, 4L), c(1:10, 1L)))
  df$tally_values <- I(lapply(df$tally_keys, as.double))
  msg <- "map column `tally`: duplicate keys (rows 1, 3, 4)"
  expect_error(with_int_map_roundtrip(df), msg, fixed = TRUE)
  if (exists("with_int_map_roundtrip_par", mode = "function")) {
    expect_error(with_int_map_roundtrip_par(df), msg, fixed = TRUE)
  }
  df$tally_keys <- I(list(7:8, 1:10, 4:6, 1:11))
  expect_identical(unclass(with_int_map_roundtrip(df)$tally_keys), unclass(df$tally_keys))
})

test_that("non-String-keyed map gctorture fixture exercises empty-map row", {
  expect_no_error(miniextendr:::gc_stress_reader_int_map())
})

# endregion

test_that("parallel readers match the sequential result", {
  skip_if_missing_feature("rayon")

  fixed <- data.frame(
    id = c(1L, 2L),
    coords_1 = c(1, 4),
    coords_2 = c(2, 5),
    coords_3 = c(3, 6)
  )
  out_par <- reader_fixed_roundtrip_par(fixed)
  expect_equal(out_par$id, fixed$id)
  expect_equal(out_par$coords_1, fixed$coords_1)
  expect_equal(out_par$coords_3, fixed$coords_3)

  flat <- data.frame(
    id = c(1L, 2L, 3L),
    origin_x = c(1, 3, 5),
    origin_y = c(2, 4, 6)
  )
  out_flat_par <- reader_flatten_roundtrip_par(flat)
  expect_equal(out_flat_par$id, flat$id)
  expect_equal(out_flat_par$origin_x, flat$origin_x)
  expect_equal(out_flat_par$origin_y, flat$origin_y)

  # list-column _par: real off-thread index assembly (#809)
  lv <- data.frame(id = c(1L, 2L))
  lv$data <- I(list(c(1.1, 2.2), c(3.3)))
  out_lv_par <- reader_list_vec_roundtrip_par(lv)
  expect_equal(out_lv_par$id, lv$id)
  expect_equal(unclass(out_lv_par$data), list(c(1.1, 2.2), c(3.3)))

  # map-column _par: same Vec<map> pull, off-thread by-index assembly (#764)
  mp <- data.frame(id = c(1L, 2L))
  mp$opts <- I(list(list(a = 1L, b = 2L), list(c = 3L)))
  out_mp_seq <- reader_map_roundtrip(mp)
  out_mp_par <- reader_map_roundtrip_par(mp)
  expect_equal(out_mp_par$id, out_mp_seq$id)
  expect_equal(unclass(out_mp_par$opts), unclass(out_mp_seq$opts))
})

