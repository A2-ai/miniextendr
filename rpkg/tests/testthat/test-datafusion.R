# Tests for DataFusion integration (RSessionContext + RDataFrame)

make_test_df <- function() {
  data.frame(
    x = c(1L, 2L, 3L, 4L, 5L),
    y = c(10.0, 20.0, 30.0, 40.0, 50.0),
    name = c("a", "b", "c", "d", "e")
  )
}

# region: SQL queries

test_that("DataFusion SQL query works on data.frame", {
  df <- make_test_df()
  result <- miniextendr:::test_df_sql_query(df, "SELECT x, y FROM df WHERE x > 2")
  expect_true(is.data.frame(result))
  expect_equal(nrow(result), 3)
  expect_true(all(result$x > 2))
})

test_that("zero-row queries keep their projected names and column types", {
  df <- make_test_df()
  sql <- miniextendr:::test_df_sql_query(df, "SELECT name AS label, x AS id FROM df WHERE FALSE")
  expect_identical(sql, data.frame(label = character(), id = integer()))

  limited <- miniextendr:::test_df_sort_limit(df, "x", TRUE, 0L)
  expect_identical(limited, df[FALSE, , drop = FALSE])
})

test_that("DataFusion SQL aggregation works", {
  df <- make_test_df()
  result <- miniextendr:::test_df_sql_query(df, "SELECT SUM(y) as total FROM df")
  expect_equal(result$total, 150.0)
})

test_that("a POSIXct column keeps its fraction and time zone through SQL", {
  df <- data.frame(id = 1:3, at = .POSIXct(c(0.5, NA, 90.25), tz = "UTC"))
  result <- miniextendr:::test_df_sql_query(
    df,
    "SELECT id, at FROM df WHERE at > TIMESTAMP '1970-01-01 00:00:01'"
  )
  expect_identical(result, data.frame(id = 3L, at = .POSIXct(90.25, tz = "UTC")))
})

test_that("SQL computes with the values of an integer64 column", {
  # 3 and 4 as bit64 stores them: the bits of an int64 in a double.
  bits <- readBin(as.raw(c(3, rep(0, 7), 4, rep(0, 7))), "double", n = 2L, endian = "little")
  df <- list(id = structure(bits, class = "integer64"))
  result <- miniextendr:::test_df_sql_query(df, "SELECT SUM(id) AS total FROM df WHERE id > 2")
  expect_identical(result, data.frame(total = 7))
})

test_that("the types SQL computes return as R values", {
  df <- data.frame(id = 1:2, at = .POSIXct(c(0.5, 90.25), tz = "UTC"))
  result <- miniextendr:::test_df_sql_query(
    df,
    "SELECT
       CAST(SUM(id) AS BIGINT UNSIGNED) AS total,
       CAST(1.25 AS DECIMAL(10, 2)) AS dose,
       MAX(at) - MIN(at) AS span,
       arrow_cast('x', 'Utf8View') AS label
     FROM df"
  )
  expect_identical(
    result,
    data.frame(total = 3, dose = 1.25, span = as.difftime(89.75, units = "secs"), label = "x")
  )
})

# endregion

# region: RDataFrame operations

test_that("RDataFrame select returns subset of columns", {
  df <- make_test_df()
  result <- miniextendr:::test_df_select(df, c("x", "y"))
  expect_true(is.data.frame(result))
  expect_equal(names(result), c("x", "y"))
  expect_equal(nrow(result), 5)
})

test_that("RDataFrame sort + limit works", {
  df <- make_test_df()
  result <- miniextendr:::test_df_sort_limit(df, "y", FALSE, 3L)
  expect_equal(nrow(result), 3)
  # Descending sort: largest y first
  expect_equal(result$y, c(50.0, 40.0, 30.0))
})

test_that("RDataFrame columns returns column names", {
  df <- make_test_df()
  cols <- miniextendr:::test_df_columns(df)
  expect_equal(cols, c("x", "y", "name"))
})

test_that("RDataFrame chain (SQL WHERE + sort + limit)", {
  df <- make_test_df()
  result <- miniextendr:::test_df_chain(df)
  expect_true(is.data.frame(result))
  expect_true(all(result$x > 2))
  expect_true(nrow(result) <= 3)
  # Sorted ascending by x
  expect_equal(result$x, sort(result$x))
})

# endregion

# region: Aggregate and count

test_that("RDataFrame aggregate with group_by works", {
  df <- data.frame(
    name = c("a", "a", "b", "b"),
    y = c(10.0, 20.0, 30.0, 40.0)
  )
  result <- miniextendr:::test_df_aggregate(df)
  expect_true(is.data.frame(result))
  expect_equal(nrow(result), 2)
  # Group "a": sum=30, count=2; group "b": sum=70, count=2
  a_row <- result[result$name == "a", ]
  expect_equal(a_row$total, 30.0)
  expect_equal(a_row$cnt, 2L)
})

test_that("RDataFrame global aggregation (no group_by) works", {
  df <- make_test_df()
  result <- miniextendr:::test_df_global_agg(df)
  expect_equal(nrow(result), 1)
  expect_equal(result$avg_y, 30.0)
  expect_equal(result$max_x, 5L)
})

test_that("a one-row SQL aggregate materializes fresh buffers", {
  for (i in seq_len(20L)) {
    expect_null(miniextendr:::gc_stress_datafusion_global_aggregate())
  }
})

test_that("RDataFrame count works", {
  df <- make_test_df()
  result <- miniextendr:::test_df_count(df)
  expect_equal(result, 3L)  # x > 2: values 3, 4, 5
})

# endregion

# region: File readers that give record batches

test_that("an Arrow IPC file of several batches reads as one data frame", {
  path <- withr::local_tempfile(fileext = ".arrow")
  df <- data.frame(
    id = 1:5,
    dose = c(0.5, NA, 1.5, 2.5, NA),
    arm = factor(c("b", NA, "a", "b", "b"), levels = c("b", "a")),
    name = c("x", NA, "", "\u00e9", "x"),
    day = as.Date(c(0, NA, 1, -1, 19000)),
    time = .POSIXct(c(0.5, NA, 1, 2, 3), tz = "UTC")
  )
  expect_identical(miniextendr:::test_ipc_roundtrip(df, 2L, path), df)
  expect_identical(miniextendr:::test_ipc_roundtrip(df, 5L, path), df)
  # A file without a batch still has the schema.
  empty <- miniextendr:::test_ipc_roundtrip(df[0L, -3L], 2L, path)
  expect_identical(empty, df[0L, -3L])
})

test_that("a CSV file reads in batches, and a bad row in a later one is an error", {
  path <- withr::local_tempfile(fileext = ".csv")
  df <- data.frame(id = 1:5, name = letters[1:5], dose = c(0.5, 1.5, NA, 2.5, 3.5))
  write.csv(df, path, row.names = FALSE, na = "", quote = FALSE)
  # Arrow reads whole numbers as Int64, which is a double in R.
  expect_identical(
    miniextendr:::test_read_csv(path, 2L),
    transform(df, id = as.double(id))
  )
  writeLines(sub("^4,", "four,", readLines(path)), path)
  err <- expect_error(miniextendr:::test_read_csv(path, 2L))
  expect_match(conditionMessage(err), "'four' as type 'Int64' for column 0", fixed = TRUE)
})

# endregion

# region: Upstream example-derived fixtures

test_that("test_df_join performs SQL JOIN", {

  left <- data.frame(id = 1:3, name = c("a", "b", "c"), stringsAsFactors = FALSE)
  right <- data.frame(id = c(2L, 3L, 4L), val = c(20.0, 30.0, 40.0))
  result <- miniextendr:::test_df_join(left, right,
    "SELECT left_t.id, left_t.name, right_t.val FROM left_t INNER JOIN right_t ON left_t.id = right_t.id ORDER BY left_t.id")
  expect_equal(nrow(result), 2L)
  expect_equal(result$id, c(2L, 3L))
  expect_equal(result$val, c(20.0, 30.0))
})

test_that("test_df_sql_query runs window functions", {

  df <- data.frame(x = c(3L, 1L, 2L), y = c(30.0, 10.0, 20.0))
  result <- miniextendr:::test_df_sql_query(df,
    "SELECT x, y, ROW_NUMBER() OVER (ORDER BY x) as rn FROM df")
  expect_equal(nrow(result), 3L)
  expect_true("rn" %in% names(result))
})

test_that("test_df_sql_query runs subquery", {

  df <- data.frame(x = 1:5, y = c(10.0, 20.0, 30.0, 40.0, 50.0))
  result <- miniextendr:::test_df_sql_query(df,
    "SELECT * FROM df WHERE x IN (SELECT x FROM df WHERE y > 25) ORDER BY x")
  expect_equal(result$x, c(3L, 4L, 5L))
})

# endregion
