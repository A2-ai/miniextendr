# DataFrame group-level iteration (group_by / GroupedDataFrame / group_rows).
#
# Parity target: R split() + lapply(). Documented deviation: NA keys form one
# trailing "NA" group instead of being dropped.

# split()'s sub-frames keep parent row.names; group_by_frames() resets them to
# compact 1:n. Normalize both sides before comparing.
reset_rownames <- function(frames) {
  lapply(frames, function(d) {
    rownames(d) <- NULL
    d
  })
}

test_that("group_by_frames matches split() on a factor key (level order, empty levels kept)", {
  df <- data.frame(
    g = factor(c("b", "a", "b", "a"), levels = c("b", "a", "z")),
    v = c(1, 2, 3, 4)
  )
  ours <- group_by_frames(df, "g")
  ref <- reset_rownames(split(df, df$g))

  expect_identical(names(ours), c("b", "a", "z"))
  expect_identical(names(ours), names(ref))
  expect_identical(reset_rownames(ours), ref)
  # empty level yields an empty frame with the full column set
  expect_identical(nrow(ours$z), 0L)
  expect_identical(names(ours$z), c("g", "v"))
  # factor column keeps class + levels in sub-frames
  expect_identical(levels(ours$b$g), c("b", "a", "z"))
})

test_that("group_by_frames matches split() on a character key (sorted order)", {
  df <- data.frame(
    g = c("banana", "apple", "banana", "cherry"),
    v = 1:4
  )
  ours <- group_by_frames(df, "g")
  ref <- reset_rownames(split(df, df$g))

  expect_identical(names(ours), c("apple", "banana", "cherry"))
  expect_identical(reset_rownames(ours), ref)
})

test_that("group_by_frames matches split() on an integer key (numeric sort)", {
  df <- data.frame(g = c(10L, 2L, 10L, -1L), v = c("w", "x", "y", "z"))
  ours <- group_by_frames(df, "g")
  ref <- reset_rownames(split(df, df$g))

  expect_identical(names(ours), c("-1", "2", "10"))
  expect_identical(reset_rownames(ours), ref)
})

test_that("classed integer keys keep numeric groups and R-formatted labels", {
  d <- structure(c(19724L, NA_integer_, 19723L, 19724L), class = "Date")
  df <- data.frame(d = d, v = seq_along(d))
  labels <- c("2024-01-01", "2024-01-02", "NA")
  expect_identical(group_by_keys(df, "d"), labels)
  expect_identical(group_by_sizes(df, "d"), c(1L, 2L, 1L))
  expect_identical(group_by_frames(df, "d")[[labels[2]]]$v, c(1L, 4L))
  df$k <- 1L
  expect_identical(group_by_multi_keys(df, c("d", "k")), paste0(labels, ".1"))
  expect_identical(group_by_keys(df[FALSE, ], "d"), character())
  expect_identical(group_by_keys(df[2L, , drop = FALSE], "d"), "NA")

  df$h <- as.hexmode(c(16L, 10L, 16L, 10L))
  expect_identical(group_by_keys(df, "h"), as.character(as.hexmode(c(10L, 16L))))
})

test_that("group_by_frames orders logical keys FALSE, TRUE like split()", {
  df <- data.frame(g = c(TRUE, FALSE, TRUE), v = 1:3)
  ours <- group_by_frames(df, "g")
  ref <- reset_rownames(split(df, df$g))

  expect_identical(names(ours), c("FALSE", "TRUE"))
  expect_identical(reset_rownames(ours), ref)
})

test_that("NA keys form one trailing group (deviation from split(), which drops them)", {
  df <- data.frame(g = c("a", NA, "b", NA), v = 1:4)
  ours <- group_by_frames(df, "g")
  ref <- reset_rownames(split(df, df$g))

  # split() drops the NA rows; we append them as one trailing "NA" group
  expect_identical(names(ours), c(names(ref), "NA"))
  expect_identical(reset_rownames(ours[names(ref)]), ref)
  expect_identical(ours$`NA`$v, c(2L, 4L))
  expect_true(all(is.na(ours$`NA`$g)))

  # same trailing-NA placement for factor codes and integer keys
  fdf <- data.frame(g = factor(c("a", NA, "a")), v = 1:3)
  expect_identical(group_by_keys(fdf, "g"), c("a", "NA"))
  expect_identical(group_by_sizes(fdf, "g"), c(2L, 1L))
  idf <- data.frame(g = c(1L, NA, 1L), v = 1:3)
  expect_identical(group_by_keys(idf, "g"), c("1", "NA"))
  ldf <- data.frame(g = c(TRUE, NA, FALSE), v = 1:3)
  expect_identical(group_by_keys(ldf, "g"), c("FALSE", "TRUE", "NA"))
})

test_that("group_by_keys / group_by_sizes report group order and sizes", {
  df <- data.frame(g = c("b", "a", "b"), v = 1:3)
  expect_identical(group_by_keys(df, "g"), c("a", "b"))
  expect_identical(group_by_sizes(df, "g"), c(1L, 2L))
})

test_that("empty frames and single groups are handled", {
  # empty frame, character key: no groups
  edf <- data.frame(g = character(0), v = integer(0))
  expect_identical(group_by_keys(edf, "g"), character(0))
  expect_identical(length(group_by_frames(edf, "g")), 0L)

  # empty frame, factor key: one (empty) group per level, like split()
  efdf <- data.frame(g = factor(character(0), levels = c("a", "b")), v = integer(0))
  expect_identical(group_by_keys(efdf, "g"), c("a", "b"))
  expect_identical(group_by_sizes(efdf, "g"), c(0L, 0L))

  # single group: everything in it
  sdf <- data.frame(g = c("x", "x", "x"), v = 1:3)
  frames <- group_by_frames(sdf, "g")
  expect_identical(names(frames), "x")
  expect_identical(frames$x$v, 1:3)
})

test_that("list, integer64 and missing key columns are errors", {
  df <- data.frame(v = 1:2)
  df$l <- list(1, 2)
  expect_error(group_by_keys(df, "l"), "cannot group by column \"l\" \\(VECSXP\\)")
  # bit64's integer64 keeps int64 bits in a double vector; grouping it as
  # doubles would mis-order it and merge its NA (the bits of -0) with 0.
  i64 <- data.frame(v = 1:2)
  i64$g <- structure(c(0, 1), class = "integer64")
  expect_error(group_by_keys(i64, "g"), "cannot group by column \"g\" \\(integer64\\)")
  expect_error(group_by_keys(df, "nope"), "no such column")
})

# --- double keys (plain, Date, POSIXct) ---------------------------------------

test_that("double keys sort numerically, NaN after every number, NA last", {
  df <- data.frame(k = c(NaN, NA, 1, -0, 0, -Inf, Inf, 2.5, NA, NaN), v = 1:10)
  expect_identical(
    group_by_keys(df, "k"),
    c("-Inf", "0", "1", "2.5", "Inf", "NaN", "NA")
  )
  expect_identical(group_by_sizes(df, "k"), c(1L, 2L, 1L, 1L, 1L, 2L, 2L))
  frames <- group_by_frames(df, "k")
  expect_identical(frames[["0"]]$v, 4:5) # -0 and 0 are one key
  expect_identical(frames[["NaN"]]$v, c(1L, 10L)) # NaN is not NA ...
  expect_identical(frames[["NA"]]$v, c(2L, 9L)) # ... and NA trails
  # A computed NA (NA_real_ * 1 changes the NaN's high bits) is still NA.
  computed <- data.frame(k = c(NA_real_ * 1, NA, 1))
  expect_identical(group_by_keys(computed, "k"), c("1", "NA"))
  expect_identical(group_by_sizes(computed, "k"), c(1L, 2L))
})

test_that("double keys match dplyr's grouping (order, NaN vs NA, -0 == 0)", {
  skip_if_not_installed("dplyr")
  df <- data.frame(k = c(NaN, NA, 1, -0, 0, -Inf, Inf, 2.5, NA, NaN), v = 1:10)
  gd <- dplyr::group_data(dplyr::group_by(df, k))
  frames <- group_by_frames(df, "k")
  expect_identical(
    unname(lapply(frames, function(f) f$v)),
    lapply(gd$.rows, as.integer)
  )
})

test_that("double key labels are R's as.character() of the key", {
  set.seed(1)
  x <- c(
    0.1, 1 / 3, 1e5, 123456, 1e15, 1e-5, 100, 0.1 + 0.2, 1e22, -2.5,
    1234567890123456, 99999.99999999999, .Machine$double.xmin, 5e-324,
    runif(40) * 10^sample(-30:30, 40, replace = TRUE),
    -runif(10) * 10^sample(-10:10, 10, replace = TRUE)
  )
  df <- data.frame(k = x)
  expect_identical(group_by_keys(df, "k"), as.character(sort(unique(x))))
})

test_that("Date and POSIXct keys label as R prints them", {
  d <- as.Date(c("2024-01-02", "2023-12-31", NA, "2024-01-02"))
  ddf <- data.frame(d = d, v = 1:4)
  expect_identical(group_by_keys(ddf, "d"), c("2023-12-31", "2024-01-02", "NA"))
  expect_identical(group_by_sizes(ddf, "d"), c(1L, 2L, 1L))
  expect_identical(group_by_frames(ddf, "d")[["2024-01-02"]]$v, c(1L, 4L))

  p <- as.POSIXct(
    c("2024-01-01 10:00:00", "2024-01-01 00:00:00", "2024-01-01 10:00:00"),
    tz = "UTC"
  )
  pdf <- data.frame(p = p, v = 1:3)
  # as.character() drops the time at midnight.
  expect_identical(group_by_keys(pdf, "p"), c("2024-01-01", "2024-01-01 10:00:00"))
  expect_identical(group_by_sizes(pdf, "p"), c(1L, 2L))

  # The label follows the column's time zone, as as.character() does.
  ny <- as.POSIXct("2024-01-01 10:00:00", tz = "America/New_York")
  expect_identical(group_by_keys(data.frame(p = ny), "p"), as.character(ny))
})

test_that("group_by_multi accepts double keys (interaction() order)", {
  df <- data.frame(g = c("a", "b", "a", "b"), x = c(2.5, 2.5, 1, NaN))
  expect_identical(
    group_by_multi_keys(df, c("g", "x")),
    levels(interaction(df$g, df$x, drop = TRUE))
  )
  expect_identical(group_by_multi_sizes(df, c("g", "x")), c(1L, 1L, 1L, 1L))
  dates <- data.frame(
    d = as.Date("2024-01-01") + c(1, 0, 1, 0),
    k = c(1L, 1L, 1L, 2L)
  )
  expect_identical(
    group_by_multi_keys(dates, c("d", "k")),
    c("2024-01-01.1", "2024-01-02.1", "2024-01-01.2")
  )
  expect_identical(group_by_multi_sizes(dates, c("d", "k")), c(1L, 2L, 1L))
})

test_that("group_by_extract_sums partitions one typed extraction by group", {
  df <- data.frame(
    g = c("b", "a", "b", "a", "c"),
    v = c(1, 2, 3, 4, 5)
  )
  out <- group_by_extract_sums(df)
  expect_s3_class(out, "data.frame")
  expect_identical(out$key, c("a", "b", "c"))
  ref <- tapply(df$v, df$g, sum)
  expect_identical(out$sum, as.numeric(ref[out$key]))
  expect_identical(out$n, c(2L, 2L, 1L))
})

test_that("group_rows_summary groups typed rows Rust-side (Option key, None first)", {
  out <- group_rows_summary()
  expect_s3_class(out, "data.frame")
  # v = 0..11; i %% 4 -> a: 0+4+8, b: 1+5+9, c: 2+6+10, None: 3+7+11
  expect_identical(out$key, c("NA", "a", "b", "c"))
  expect_identical(out$sum, c(21, 12, 15, 18))
  expect_identical(out$n, rep(3L, 4))
})

test_that("gc_stress_group_by smoke-runs and returns the expected partitions", {
  out <- miniextendr:::gc_stress_group_by()
  expect_identical(names(out), c("a", "b", "c", "NA"))
  expect_identical(sum(vapply(out, nrow, integer(1))), 60L)
})

# --- group_by_multi: composite keys ------------------------------------------
#
# Parity target for non-NA groups: split(df, interaction(..., drop = TRUE)).
# The R output IS the spec — these tests compute the reference from base R
# rather than hard-coding it. Documented deviation: NA-containing tuples form
# trailing per-tuple groups (first-encounter order) instead of being dropped.

test_that("group_by_multi_frames matches split(interaction()) on two character keys", {
  df <- data.frame(
    a = c("x", "y", "x", "y", "x"),
    b = c("p", "p", "q", "q", "p"),
    v = 1:5,
    stringsAsFactors = FALSE
  )
  ours <- group_by_multi_frames(df, c("a", "b"))
  ref <- reset_rownames(split(df, interaction(df$a, df$b, drop = TRUE)))

  expect_identical(names(ours), names(ref)) # first column varies fastest
  expect_identical(reset_rownames(ours), ref)
})

test_that("group_by_multi honours factor level order (not label order)", {
  df <- data.frame(
    a = factor(c("lo", "hi", "lo", "hi"), levels = c("lo", "hi")),
    b = factor(c("A", "A", "B", "B"), levels = c("B", "A")),
    v = 1:4
  )
  ours <- group_by_multi_frames(df, c("a", "b"))
  ref <- reset_rownames(split(df, interaction(df$a, df$b, drop = TRUE)))

  expect_identical(names(ours), names(ref)) # lo.B, hi.B, lo.A, hi.A
  expect_identical(reset_rownames(ours), ref)
})

test_that("group_by_multi matches split(interaction()) on integer x character keys", {
  df <- data.frame(
    a = c(10L, 2L, 10L, 2L, -1L),
    b = c("z", "z", "y", "y", "z"),
    v = 1:5,
    stringsAsFactors = FALSE
  )
  ours <- group_by_multi_frames(df, c("a", "b"))
  ref <- reset_rownames(split(df, interaction(df$a, df$b, drop = TRUE)))

  expect_identical(names(ours), names(ref)) # 2.y, 10.y, -1.z, 2.z, 10.z
  expect_identical(reset_rownames(ours), ref)
})

test_that("group_by_multi matches split(interaction()) on three keys", {
  df <- data.frame(
    a = c("x", "x", "y", "y", "x", "y"),
    b = c(TRUE, FALSE, TRUE, FALSE, TRUE, TRUE),
    c = c(1L, 1L, 2L, 2L, 2L, 1L),
    v = 1:6,
    stringsAsFactors = FALSE
  )
  ours <- group_by_multi_frames(df, c("a", "b", "c"))
  ref <- reset_rownames(split(df, interaction(df$a, df$b, df$c, drop = TRUE)))

  expect_identical(names(ours), names(ref))
  expect_identical(reset_rownames(ours), ref)
})

test_that("group_by_multi keys/sizes report labels joined with '.' in group order", {
  df <- data.frame(
    a = c("x", "y", "x", "y", "x"),
    b = c("p", "p", "q", "q", "p"),
    v = 1:5,
    stringsAsFactors = FALSE
  )
  expect_identical(group_by_multi_keys(df, c("a", "b")), c("x.p", "y.p", "x.q", "y.q"))
  expect_identical(group_by_multi_sizes(df, c("a", "b")), c(2L, 1L, 1L, 1L))
})

test_that("NA-containing tuples form trailing per-tuple groups (first-encounter order)", {
  df <- data.frame(
    a = c("x", NA, "y", "x", NA),
    b = c("p", "p", NA, "q", NA),
    v = 1:5,
    stringsAsFactors = FALSE
  )
  ours <- group_by_multi_frames(df, c("a", "b"))
  ref <- reset_rownames(split(df, interaction(df$a, df$b, drop = TRUE)))

  # non-NA subset matches split(interaction()); split() drops the NA rows
  expect_identical(reset_rownames(ours[names(ref)]), ref)

  na_names <- setdiff(names(ours), names(ref))
  expect_identical(na_names, c("NA.p", "y.NA", "NA.NA")) # first-encounter order
  # ...and they trail the non-NA groups
  expect_identical(tail(names(ours), length(na_names)), na_names)
  expect_identical(ours[["NA.p"]]$v, 2L)
  expect_identical(ours[["y.NA"]]$v, 3L)
  expect_identical(ours[["NA.NA"]]$v, 5L)
})

test_that("single-column slice delegates to the scalar group_by path (no 1-tuples)", {
  df <- data.frame(g = c("b", "a", "b"), v = 1:3)
  expect_identical(group_by_multi_keys(df, "g"), group_by_keys(df, "g"))
  expect_identical(group_by_multi_sizes(df, "g"), group_by_sizes(df, "g"))
  # scalar keys, not "a"/"b" wrapped as 1-tuples
  expect_identical(group_by_multi_keys(df, "g"), c("a", "b"))
})

test_that("group_by_multi validates its column slice and unsupported types", {
  df <- data.frame(a = c("x", "y"), b = 1:2)
  df$l <- list(1.5, 2.5)
  expect_error(group_by_multi_keys(df, character(0)), "at least one column")
  expect_error(group_by_multi_keys(df, c("a", "nope")), "no such column")
  expect_error(group_by_multi_keys(df, c("a", "l")), "cannot group by column \"l\"")
})

test_that("gc_stress_group_by_double smoke-runs and partitions every row", {
  out <- miniextendr:::gc_stress_group_by_double()
  # 42 rows, each partition covering every row once: x, d, (p, x), metadata.
  for (prefix in c("x=", "d=", "px=", "meta=")) {
    parts <- out[startsWith(names(out), prefix)]
    expect_identical(sum(vapply(parts, nrow, integer(1))), 42L, info = prefix)
  }
  expect_identical(
    names(out)[startsWith(names(out), "x=")],
    paste0("x=", c("-Inf", "0", "2.5", "1e+05", "NaN", "NA"))
  )
  expect_identical(
    names(out)[startsWith(names(out), "meta=")],
    paste0("meta=", c("2024-01-01", "2024-01-02", "2024-01-03", "NA"))
  )
})

test_that("double-key grouping survives gctorture", {
  skip_gc_stress_if_disabled()
  ref <- miniextendr:::gc_stress_group_by_double()
  out <- with_gc_torture(miniextendr:::gc_stress_group_by_double())
  expect_identical(out, ref)
})

test_that("gc_stress_group_by_multi smoke-runs and preserves all rows", {
  out <- miniextendr:::gc_stress_group_by_multi()
  expect_identical(sum(vapply(out, nrow, integer(1))), 60L)
  # NA-containing tuples (g == NA) trail the non-NA groups
  na_names <- grep("^NA[.]|[.]NA$", names(out), value = TRUE)
  expect_true(length(na_names) > 0)
  expect_identical(tail(names(out), length(na_names)), na_names)
})

test_that("select_rows keeps every column attribute, not just class and levels", {
  df <- data.frame(
    t = as.POSIXct(c("2026-01-01 08:00", "2026-01-02 09:00", "2026-01-03 10:00"), tz = "UTC"),
    d = as.difftime(c(1, 2, 3), units = "hours"),
    f = factor(c("b", "a", "b"), levels = c("b", "a")),
    x = c(10, 20, 30)
  )
  attr(df$x, "label") <- "a label"

  out <- miniextendr:::dataframe_select_rows(df, c(3L, 1L))

  expect_identical(attr(out$t, "tzone"), "UTC")
  expect_identical(format(out$t), format(df$t[c(3, 1)]))
  expect_identical(attr(out$d, "units"), "hours")
  expect_identical(levels(out$f), c("b", "a"))
  expect_identical(attr(out$x, "label"), "a label")
  expect_identical(as.numeric(out$x), c(30, 10))
  expect_equal(out, df[c(3, 1), , drop = FALSE], ignore_attr = c("row.names", "label"))
})

test_that("select_rows subsets element names with the values", {
  # `$<-.data.frame` strips element names, so build the frame directly.
  df <- structure(
    list(x = c(a = 1L, b = 2L, c = 3L)),
    class = "data.frame",
    row.names = c(NA_integer_, -3L)
  )
  out <- miniextendr:::dataframe_select_rows(df, c(2L, 3L))
  expect_identical(names(out$x), c("b", "c"))
  expect_identical(unname(out$x), c(2L, 3L))
})

# A frame with every column kind whose rows are not its elements, next to
# plain columns. Base `[.data.frame` is the reference for all of them.
row_shaped_frame <- function() {
  df <- data.frame(id = 1:4)
  df$m <- I(matrix(1:8, nrow = 4))
  m <- matrix(c(1.5, 2.5, 3.5, 4.5, 10, 20, 30, 40), nrow = 4,
              dimnames = list(rows = c("a", "b", "c", "d"), cols = c("x", "y")))
  df$named <- I(m)
  df$l <- I(list(1, "two", NULL, 4:5))
  df$packed <- data.frame(p = c(10, 20, 30, 40), q = c("w", "x", "y", "z"))
  df
}

test_that("select_rows keeps matrix, list and packed data.frame columns row-aligned", {
  df <- row_shaped_frame()
  # The input really carries the shapes under test.
  expect_identical(dim(df$m), c(4L, 2L))
  expect_identical(rownames(df$named), c("a", "b", "c", "d"))
  expect_identical(names(dimnames(df$named)), c("rows", "cols"))
  expect_s3_class(df$packed, "data.frame")

  idx <- c(3L, 1L, 3L)
  out <- miniextendr:::dataframe_select_rows(df, idx)
  ref <- df[idx, , drop = FALSE]

  expect_identical(out$m, ref$m)
  expect_identical(out$named, ref$named)
  expect_identical(dimnames(out$named), list(rows = c("c", "a", "c"), cols = c("x", "y")))
  expect_identical(out$l, ref$l)
  expect_identical(out$packed$p, ref$packed$p)
  expect_identical(out$packed$q, ref$packed$q)
  expect_identical(nrow(out$packed), 3L)
  expect_equal(out, ref, ignore_attr = "row.names")
})

test_that("select_rows slices arrays along their first dimension", {
  df <- data.frame(id = 1:3)
  df$a <- I(array(1:12, dim = c(3, 2, 2)))
  out <- miniextendr:::dataframe_select_rows(df, c(2L, 3L))
  expect_identical(dim(out$a), c(2L, 2L, 2L))
  expect_identical(unclass(out$a), array(1:12, dim = c(3, 2, 2))[2:3, , , drop = FALSE])
})

test_that("select_rows keeps large dimensions of an empty array column", {
  # The trailing extents would overflow even a 64-bit product.
  d <- c(0L, 4194304L, 4194304L, 4194304L)
  x <- structure(integer(), dim = d)
  df <- structure(list(x = x), class = "data.frame", row.names = integer())
  expect_identical(miniextendr:::dataframe_select_rows(df, integer())$x, x)

  df <- data.frame(id = 1:3)
  df$x <- I(array(integer(), c(3L, 0L, 2L)))
  out <- miniextendr:::dataframe_select_rows(df, c(2L, 1L, 2L, 3L))
  expect_identical(dim(out$x), c(4L, 0L, 2L))
})

test_that("select_rows with matrix columns survives gctorture", {
  skip_gc_stress_if_disabled()
  df <- row_shaped_frame()
  ref <- df[c(4L, 2L), , drop = FALSE]
  out <- with_gc_torture(miniextendr:::dataframe_select_rows(df, c(4L, 2L)))
  expect_equal(out, ref, ignore_attr = "row.names")
})

test_that("group_by sub-frames keep a POSIXct column's time zone", {
  df <- data.frame(
    g = c("a", "b", "a"),
    t = as.POSIXct(c("2026-01-01 08:00", "2026-01-02 09:00", "2026-01-03 10:00"), tz = "UTC")
  )
  ours <- group_by_frames(df, "g")
  expect_identical(attr(ours$a$t, "tzone"), "UTC")
  expect_identical(attr(ours$b$t, "tzone"), "UTC")
})
