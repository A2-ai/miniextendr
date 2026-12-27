test_that("one predicate selects every column without evaluating unrelated providers", {
  positive <- miniextendr:::dataframe_positive
  lazy <- miniextendr:::unsafe_C_altrep_sexp_is_altrep
  df <- data.frame(score = c(NA, 1, 0, NaN, 9, -2),
                   id = 1:6, flag = c(TRUE, FALSE, NA),
                   label = c("a", "é", "b", "c", NA, "d"),
                   group = factor(rep(c("a", "b"), 3), levels = c("a", "b", "unused")),
                   row.names = letters[1:6])
  df$mat <- I(matrix(1:12, 6, dimnames = list(letters[1:6], c("a", "b"))))
  df$packed <- data.frame(code = 10:15)
  df$items <- I(list(1, NULL, 3, 4, list(x = 5), 6))
  out <- positive(df)
  expect_identical(rownames(out), c("b", "e"))
  for (col in c("score", "id", "flag", "label", "group", "mat", "items")) {
    expect_true(lazy(out[[col]]), info = col)
  }
  expect_true(lazy(out$packed$code))
  expect_identical(out$score, c(1, 9))
  expect_identical(out$id, c(2L, 5L))
  expect_identical(out$group, df$group[c(2, 5)])
  expect_identical(out$mat, df$mat[c(2, 5), , drop = FALSE])
  expect_identical(out$packed$code, c(11L, 14L))
  expect_identical(out$label, c("é", NA_character_))
  expect_identical(out$items[[2]], list(x = 5))
  expect_null(out$items[[1]])
  expect_identical(positive(df[0, ]), df[0, ])
  expect_error(positive(df["id"]), "no column named")
  df$score <- I(matrix(as.double(1:12), 6L))
  expect_error(positive(df), "one value per row")
})

test_that("indexing preserves names, bytes, aliases, and independent replacement", {
  select <- miniextendr:::dataframe_select_rows
  bytes <- rawToChar(as.raw(0xff))
  Encoding(bytes) <- "bytes"
  x <- c(3, 5, 7)
  df <- structure(list(score = x, label = c("a", NA_character_, bytes),
                       items = list(1L, NULL, list(k = 3L))),
                  class = "data.frame", row.names = c(NA_integer_, -3L))
  out <- select(df, c(3L, 2L, 3L))
  # A run is a view of the source, which cannot stand beside a borrow of it.
  # A few irregular rows are a copy, which can.
  beside <- miniextendr:::rvector_beside_slice
  expect_error(beside(select(df, 2:3)$score, x), "independent vectors")
  y <- c(3, 5, 7)
  own <- structure(list(score = y), class = "data.frame", row.names = c(NA_integer_, -3L))
  expect_identical(beside(select(own, c(3L, 1L, 3L))$score, y), 7)
  expect_identical(Encoding(out$label[[1]]), "bytes")
  before <- out
  out$score[1] <- 8
  out$label[1] <- "changed"
  out$items[1] <- list("changed")
  expect_identical(out$score, c(8, 5, 7))
  expect_identical(before$score, c(7, 5, 7))
  expect_identical(out$label, c("changed", NA_character_, bytes))
  expect_identical(before$label, c(bytes, NA_character_, bytes))
  expect_identical(out$items, list("changed", NULL, list(k = 3L)))
  expect_identical(before$items, list(list(k = 3L), NULL, list(k = 3L)))
  expect_identical(df$score, c(3, 5, 7))
  expect_identical(df$items[[3]], list(k = 3L))
  path <- tempfile(fileext = ".rds")
  saveRDS(list(before, out), path)
  expect_identical(readRDS(path), list(before, out))
})

test_that("filter composes with lazy maps and fixes membership at construction", {
  positive <- miniextendr:::rvector_positive
  scale <- miniextendr:::rvector_map
  x <- c(a = -1, b = NA_real_, c = 4, d = NaN, e = 9)
  selected <- positive(x)
  expect_identical(names(selected), c("c", "e"))
  x[3] <- -2
  expect_identical(selected, c(c = 4, e = 9))
  expect_identical(scale(selected, 2), c(8, 18))
  expect_identical(positive(scale(x, 2)), 18)
  expect_identical(positive(c(0, NA_real_, -1)), numeric())
  expect_identical(positive(numeric()), numeric())
})

test_that("selection does not request a pointer or read skipped values", {
  select <- miniextendr:::dataframe_select_rows
  ints <- miniextendr:::element_only_ints(1:10)
  src <- miniextendr:::rarray_region_matrix(FALSE, TRUE)
  df <- structure(list(id = ints, value = miniextendr:::rvector_map(src, 2)),
                  class = "data.frame", row.names = c(NA_integer_, -10L))
  out <- select(df, c(10L, 1L, 10L))
  expect_identical(out$id, c(10L, 1L, 10L))
  expect_identical(out$value, c(18, 0, 18))
  selected <- select(df, 6:10)$value
  expect_error(miniextendr:::rvector_copy(selected, 0L, 5L), class = "matrix_provider_error")
  expect_identical(miniextendr:::rvector_copy(selected, 0L, 5L), 2 * (5:9))
})

test_that("selected columns survive collection of the source frame", {
  skip_gc_stress_if_disabled()
  with_gc_torture(miniextendr:::gc_stress_row_selection())
  succeed()
})

test_that("a dense filter can seek past empty pages and across array axes", {
  i <- seq_len(2053L)
  keep <- i %% 3L != 0L & (i <= 512L | i > 1536L)
  df <- data.frame(score = ifelse(keep, 1, -1), label = paste0("x", i),
                   row.names = paste0("r", i))
  df$items <- I(as.list(i))
  df$m <- I(matrix(as.double(seq_len(3L * length(i))), ncol = 3L,
                   dimnames = list(rownames(df), letters[1:3])))
  out <- miniextendr:::dataframe_positive(df)
  expect_identical(rownames(out), rownames(df)[keep])
  expect_identical(out$label, df$label[keep])
  expect_identical(out$items[[sum(keep)]], i[[length(i)]])
  expect_identical(out$m, df$m[keep, , drop = FALSE])
  expect_identical(out$items, df$items[keep])
})
