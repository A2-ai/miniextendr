# Tests for Apache Arrow integration (zero-copy R <-> Arrow)

# region: Float64Array (zero-copy)

test_that("Float64Array roundtrip preserves values", {
  v <- c(1.5, 2.5, 3.5)
  expect_equal(arrow_f64_roundtrip(v), v)
})

test_that("Float64Array sum computes correctly", {
  expect_equal(arrow_f64_sum(c(1, 2, 3, 4)), 10)
})

test_that("Float64Array preserves length", {
  expect_equal(arrow_f64_len(c(1, 2, 3)), 3L)
})

test_that("Float64Array handles NA -> null", {
  v <- c(1.0, NA, 3.0)
  expect_equal(arrow_f64_null_count(v), 1L)
  result <- arrow_f64_roundtrip(v)
  expect_equal(result[1], 1.0)
  expect_true(is.na(result[2]))
  expect_equal(result[3], 3.0)
})

test_that("Float64Array empty roundtrip", {
  expect_equal(arrow_f64_empty_roundtrip(numeric(0)), numeric(0))
})

# endregion

# region: Int32Array (zero-copy)

test_that("Int32Array roundtrip preserves values", {
  v <- 1:5
  expect_equal(arrow_i32_roundtrip(v), v)
})

test_that("Int32Array sum computes correctly", {
  expect_equal(arrow_i32_sum(1:10), 55L)
})

test_that("Int32Array handles NA -> null", {
  v <- c(1L, NA, 3L)
  expect_equal(arrow_i32_null_count(v), 1L)
  result <- arrow_i32_roundtrip(v)
  expect_equal(result[1], 1L)
  expect_true(is.na(result[2]))
  expect_equal(result[3], 3L)
})

test_that("Int32Array empty roundtrip", {
  expect_equal(arrow_i32_empty_roundtrip(integer(0)), integer(0))
})

# endregion

# region: UInt8Array (zero-copy)

test_that("UInt8Array roundtrip preserves values", {
  v <- as.raw(c(0x01, 0x02, 0xFF))
  expect_equal(arrow_u8_roundtrip(v), v)
})

test_that("UInt8Array length correct", {
  expect_equal(arrow_u8_len(as.raw(1:5)), 5L)
})

# endregion

# region: BooleanArray (copy)

test_that("BooleanArray roundtrip preserves values", {
  v <- c(TRUE, FALSE, TRUE)
  expect_equal(arrow_bool_roundtrip(v), v)
})

test_that("BooleanArray handles NA -> null", {
  v <- c(TRUE, NA, FALSE)
  expect_equal(arrow_bool_null_count(v), 1L)
  result <- arrow_bool_roundtrip(v)
  expect_true(result[1])
  expect_true(is.na(result[2]))
  expect_false(result[3])
})

# endregion

# region: StringArray (copy)

test_that("StringArray roundtrip preserves values", {
  v <- c("hello", "world")
  expect_equal(arrow_string_roundtrip(v), v)
})

test_that("StringArray handles NA -> null", {
  v <- c("hello", NA, "world")
  expect_equal(arrow_string_null_count(v), 1L)
  result <- arrow_string_roundtrip(v)
  expect_equal(result[1], "hello")
  expect_true(is.na(result[2]))
  expect_equal(result[3], "world")
})

test_that("StringArray handles UTF-8", {
  v <- c("\u00e9", "\u00fc", "\U0001f600")
  expect_equal(arrow_string_roundtrip(v), v)
})

# endregion

# region: RecordBatch (data.frame)

test_that("RecordBatch roundtrip preserves data.frame", {
  df <- data.frame(x = c(1.0, 2.0, 3.0), y = c(10L, 20L, 30L))
  result <- arrow_recordbatch_roundtrip(df)
  expect_equal(result$x, df$x)
  expect_equal(result$y, df$y)
  expect_s3_class(result, "data.frame")
})

test_that("RecordBatch nrow/ncol correct", {
  df <- data.frame(a = 1:3, b = c(1.0, 2.0, 3.0), c = c("x", "y", "z"))
  expect_equal(arrow_recordbatch_nrow(df), 3L)
  expect_equal(arrow_recordbatch_ncol(df), 3L)
})

test_that("RecordBatch column names preserved", {
  df <- data.frame(alpha = 1.0, beta = 2L, gamma = "c")
  expect_equal(arrow_recordbatch_column_names(df), c("alpha", "beta", "gamma"))
})

test_that("RecordBatch handles mixed types", {
  df <- data.frame(
    dbl = c(1.0, NA),
    int = c(1L, NA),
    lgl = c(TRUE, NA),
    chr = c("a", NA)
  )
  result <- arrow_recordbatch_roundtrip(df)
  expect_equal(result$dbl[1], 1.0)
  expect_true(is.na(result$dbl[2]))
  expect_equal(result$int[1], 1L)
  expect_true(is.na(result$int[2]))
  expect_true(result$lgl[1])
  expect_true(is.na(result$lgl[2]))
  expect_equal(result$chr[1], "a")
  expect_true(is.na(result$chr[2]))
})

test_that("RecordBatch rejects ragged columns with offending name in error", {
  # Pass a named list (VECSXP) with columns of unequal lengths.
  # The pre-validation in TryFromSexp for RecordBatch should catch this and
  # name the offending column before RecordBatch::try_new sees it.
  ragged <- list(x = c(1.0, 2.0, 3.0), y = c(10L, 20L))
  expect_error(
    arrow_recordbatch_roundtrip(ragged),
    regexp = "'y'",
    fixed = FALSE
  )
})

# endregion

# region: ArrayRef (dynamic dispatch)

test_that("ArrayRef roundtrip works for numeric", {
  v <- c(1.0, 2.0, 3.0)
  expect_equal(arrow_arrayref_roundtrip(v), v)
})

test_that("ArrayRef roundtrip works for integer", {
  v <- 1:5
  expect_equal(arrow_arrayref_roundtrip(v), v)
})

test_that("ArrayRef roundtrip works for logical", {
  v <- c(TRUE, FALSE, TRUE)
  expect_equal(arrow_arrayref_roundtrip(v), v)
})

test_that("ArrayRef roundtrip works for character", {
  v <- c("hello", "world")
  expect_equal(arrow_arrayref_roundtrip(v), v)
})

# 5, NA, -1 and 2^53 + 1 as bit64 stores them: the bits of an int64 in a double.
integer64_bits <- structure(
  readBin(
    as.raw(c(5, rep(0, 7), rep(0, 7), 128, rep(255, 8), 1, 0, 0, 0, 0, 0, 32, 0)),
    "double",
    n = 4L,
    endian = "little"
  ),
  class = "integer64"
)

test_that("ArrayRef reads the class of a factor, date, time, difftime and integer64", {
  f <- factor(c("b", NA, "a"), levels = c("b", "a", "c"))
  expect_identical(arrow_arrayref_type_name(f), "Dictionary(Int32, Utf8)")
  expect_identical(arrow_arrayref_roundtrip(f), f)
  day <- as.Date(c("2024-01-01", NA))
  expect_identical(arrow_arrayref_type_name(day), "Date32")
  expect_identical(arrow_arrayref_roundtrip(day), day)
  time <- .POSIXct(c(1.75, NA), tz = "UTC")
  expect_identical(arrow_arrayref_type_name(time), "Timestamp(\u00b5s, \"UTC\")")
  expect_identical(arrow_arrayref_roundtrip(time), time)
  span <- as.difftime(c(5, NA), units = "mins")
  expect_identical(arrow_arrayref_type_name(span), "Duration(\u00b5s)")
  expect_identical(arrow_arrayref_roundtrip(span), as.difftime(c(300, NA), units = "secs"))
  expect_identical(arrow_arrayref_type_name(integer64_bits), "Int64")
  # Base R has no 64-bit integer, so an Int64 returns as a double.
  expect_identical(arrow_arrayref_roundtrip(integer64_bits), c(5, NA, -1, 2^53))
})

test_that("ArrayRef ignores a class without an Arrow type of its own", {
  x <- noquote(c(5, NA))
  expect_identical(arrow_arrayref_type_name(x), "Float64")
  expect_identical(arrow_arrayref_roundtrip(x), x)
})

test_that("A difftime column keeps its length of time in any units", {
  days <- as.POSIXct("2024-01-03", tz = "UTC") - as.POSIXct("2024-01-01", tz = "UTC")
  expect_identical(units(days), "days")
  df <- data.frame(id = 1:2, days = rep(days, 2), mins = as.difftime(c(90, NA), units = "mins"))
  back <- arrow_recordbatch_roundtrip(df)
  expect_identical(units(back$days), "secs")
  expect_identical(as.numeric(back$days, units = "days"), c(2, 2))
  expect_identical(units(back$mins), "secs")
  expect_identical(as.numeric(back$mins, units = "mins"), c(90, NA))

  df$mins[2] <- Inf
  attr(df$days, "units") <- "years"
  expect_error(
    arrow_recordbatch_roundtrip(df),
    "column 'days': difftime has units \"years\".*column 'mins': infinite duration"
  )
})

test_that("ArrayRef length correct", {
  expect_equal(arrow_arrayref_len(c(1, 2, 3)), 3L)
  expect_equal(arrow_arrayref_len(1:5), 5L)
})

# endregion

# region: Factor (DictionaryArray)

test_that("Factor roundtrip preserves levels and values", {
  f <- factor(c("a", "b", "a", "c"))
  result <- arrow_factor_roundtrip(f)
  expect_s3_class(result, "factor")
  expect_equal(levels(result), levels(f))
  expect_equal(as.character(result), as.character(f))
})

test_that("Factor handles NA", {
  f <- factor(c("x", NA, "y"))
  result <- arrow_factor_roundtrip(f)
  expect_equal(as.character(result[1]), "x")
  expect_true(is.na(result[2]))
  expect_equal(as.character(result[3]), "y")
})

test_that("Factor length correct", {
  expect_equal(arrow_factor_len(factor(c("a", "b", "c"))), 3L)
})

# endregion

# region: Date (Date32Array)

test_that("Date roundtrip preserves values", {
  d <- as.Date(c("2024-01-01", "2024-06-15", "2024-12-31"))
  result <- arrow_date_roundtrip(d)
  expect_s3_class(result, "Date")
  expect_equal(result, d)
})

test_that("Date handles NA", {
  d <- as.Date(c("2024-01-01", NA, "2024-12-31"))
  result <- arrow_date_roundtrip(d)
  expect_equal(result[1], d[1])
  expect_true(is.na(result[2]))
  expect_equal(result[3], d[3])
})

test_that("a fractional Date is the day R prints", {
  d <- as.Date(c(1.75, -0.5, -1.25, 0))
  result <- arrow_date_roundtrip(d)
  expect_identical(format(result), format(d))
  expect_identical(as.numeric(result), c(1, -1, -2, 0))
})

test_that("an integer-backed Date converts like a double one", {
  d <- structure(c(18000L, NA, -1L), class = "Date")
  expect_identical(arrow_date_roundtrip(d), structure(c(18000, NA, -1), class = "Date"))
  expect_identical(
    arrow_date_roundtrip(structure(integer(), class = c("IDate", "Date"))),
    structure(numeric(), class = "Date")
  )
})

test_that("infinite and out-of-range Dates are refused with their positions", {
  err <- expect_error(arrow_date_roundtrip(as.Date(c(0, Inf, 1e10, -Inf))))
  expect_match(conditionMessage(err), "infinite date (elements 2, 4)", fixed = TRUE)
  expect_match(
    conditionMessage(err),
    "date outside the range of Arrow's Date32 (element 3)",
    fixed = TRUE
  )
  expect_identical(err$index, 2:4)
})

test_that("Date length correct", {
  expect_equal(arrow_date_len(Sys.Date() + 0:4), 5L)
})

# endregion

# region: POSIXct (TimestampMicrosecondArray)

test_that("POSIXct roundtrip preserves values", {
  t <- as.POSIXct(c("2024-01-01 12:00:00", "2024-06-15 18:30:00"), tz = "UTC")
  expect_identical(arrow_posixct_roundtrip(t), t)
})

test_that("POSIXct keeps its microseconds", {
  t <- .POSIXct(c(1766650000.123457, 0.000001, -0.25, NA), tz = "UTC")
  expect_identical(arrow_posixct_roundtrip(t), t)
  now <- Sys.time()
  # Finer than a microsecond is rounded to the nearest one.
  expect_lte(abs(as.numeric(arrow_posixct_roundtrip(now)) - as.numeric(now)), 6e-7)
})

test_that("an integer-backed POSIXct converts like a double one", {
  t <- structure(c(5L, NA), class = c("POSIXct", "POSIXt"), tzone = "UTC")
  expect_identical(arrow_posixct_roundtrip(t), .POSIXct(c(5, NA), tz = "UTC"))
})

test_that("POSIXct handles NA", {
  t <- as.POSIXct(c("2024-01-01 00:00:00", NA), tz = "UTC")
  result <- arrow_posixct_roundtrip(t)
  expect_false(is.na(result[1]))
  expect_true(is.na(result[2]))
})

test_that("POSIXct length correct", {
  t <- as.POSIXct(c("2024-01-01", "2024-01-02", "2024-01-03"), tz = "UTC")
  expect_equal(arrow_posixct_len(t), 3L)
})

test_that("POSIXct preserves timezone", {
  t <- as.POSIXct("2024-01-01 12:00:00", tz = "America/New_York")
  result <- arrow_posixct_roundtrip(t)
  expect_equal(attr(result, "tzone"), "America/New_York")
})

# endregion

# region: RecordBatch with typed columns

test_that("RecordBatch handles factor columns", {
  df <- data.frame(name = factor(c("a", "b", "c")), value = c(1.0, 2.0, 3.0))
  result <- arrow_recordbatch_typed_roundtrip(df)
  expect_s3_class(result$name, "factor")
  expect_equal(as.character(result$name), c("a", "b", "c"))
  expect_equal(result$value, c(1.0, 2.0, 3.0))
})

test_that("RecordBatch handles Date columns", {
  df <- data.frame(
    date = as.Date(c("2024-01-01", "2024-06-15")),
    value = c(10L, 20L)
  )
  result <- arrow_recordbatch_typed_roundtrip(df)
  expect_s3_class(result$date, "Date")
  expect_equal(result$date, df$date)
  expect_equal(result$value, df$value)
})

test_that("RecordBatch keeps fractional times and both kinds of dates", {
  # Whole microseconds, which survive unchanged. round(x, 6) leaves a time of
  # today as it is: 16 digits are more than it rounds to.
  now <- floor(as.numeric(Sys.time()) * 1e6) / 1e6
  df <- data.frame(
    time = .POSIXct(c(now, now + 0.5, NA), tz = "UTC"),
    whole = structure(c(5L, NA, 7L), class = c("POSIXct", "POSIXt"), tzone = "UTC"),
    day = as.Date(c(19000.5, -0.5, NA)),
    counted = structure(c(18000L, NA, 0L), class = "Date")
  )
  expect_identical(
    miniextendr:::arrow_recordbatch_types(df),
    list(
      counted = "Date32",
      day = "Date32",
      time = "Timestamp(\u00b5s, \"UTC\")",
      whole = "Timestamp(\u00b5s, \"UTC\")"
    )
  )
  result <- arrow_recordbatch_typed_roundtrip(df)
  expect_identical(result$time, df$time)
  expect_identical(result$whole, .POSIXct(c(5, NA, 7), tz = "UTC"))
  expect_identical(result$day, as.Date(c(19000, -1, NA)))
  expect_identical(format(result$day), format(df$day))
  expect_identical(result$counted, as.Date(c(18000, NA, 0)))
})

test_that("RecordBatch reads an integer64 column by its values", {
  df <- list(id = integer64_bits, n = 1:4)
  expect_identical(
    miniextendr:::arrow_recordbatch_types(df),
    list(id = "Int64", n = "Int32")
  )
  result <- arrow_recordbatch_typed_roundtrip(df)
  expect_identical(result$id, c(5, NA, -1, 2^53))
})

test_that("RecordBatch names every column it refuses, with the rows", {
  df <- data.frame(
    id = 1:3,
    day = as.Date(c(0, Inf, 0)),
    time = .POSIXct(c(1e300, 0, 0))
  )
  err <- expect_error(arrow_recordbatch_typed_roundtrip(df))
  expect_match(
    conditionMessage(err),
    "column 'day': infinite date (element 2); column 'time': time outside",
    fixed = TRUE
  )
  expect_identical(err$index, 1:2)
})

test_that("integers, strings, lists and structs of other layouts return as R values", {
  result <- miniextendr:::arrow_converted_types()
  expect_identical(
    result,
    structure(
      list(
        count = c(2^40, NA, 3),
        label = c("a", NA, ""),
        doses = list(c(1L, NA), NULL, integer()),
        subject = data.frame(id = c(7L, NA, 9L))
      ),
      class = "data.frame",
      row.names = 1:3
    )
  )
  expect_identical(result[2, "count"], NA_real_)
})

test_that("a type without an R equivalent is an error naming its column", {
  err <- expect_error(miniextendr:::arrow_unsupported_types())
  expect_identical(
    conditionMessage(err),
    paste0(
      "no R conversion for column 'gap' of Arrow type Interval(MonthDayNano), ",
      "column 'gaps' of Arrow type List(Interval(MonthDayNano))"
    )
  )
})

test_that("nested columns convert under GC pressure", {
  expect_null(miniextendr:::gc_stress_arrow_nested_columns())
})

# endregion

# region: RecordBatches (many batches, one data frame)

test_that("batches of a data frame come back as that data frame", {
  df <- data.frame(
    id = 1:5,
    dose = c(0.5, NA, NaN, 1.5, Inf),
    arm = factor(c("b", NA, "a", "b", "b"), levels = c("b", "a", "unused")),
    name = c("x", NA, "", "\u00e9", "x"),
    ok = c(TRUE, NA, FALSE, TRUE, NA),
    byte = as.raw(1:5),
    day = as.Date(c(0, NA, 1, -1, 19000)),
    time = .POSIXct(c(0.5, NA, 1, 2, 3), tz = "UTC")
  )
  batches <- miniextendr:::arrow_batches_roundtrip
  expect_identical(batches(df, c(2L, 0L, 1L, 2L)), df)
  expect_identical(batches(df, rep(1L, 5L)), df)
  expect_identical(batches(df, 5L), df)
})

test_that("no batches and batches without rows keep the columns and their types", {
  df <- data.frame(
    id = 1L,
    arm = factor("a"),
    day = as.Date(0),
    time = .POSIXct(0, tz = "UTC")
  )
  batches <- miniextendr:::arrow_batches_roundtrip
  expect_identical(batches(df, c(0L, 0L)), df[0L, ])
  # Without a batch there is no dictionary, so the factor has no levels.
  none <- batches(df, integer())
  expect_identical(none$arm, factor(character()))
  expect_identical(none[-2L], df[0L, -2L])
})

test_that("factors with other levels in each batch give one factor", {
  # The schema comes from the first batch, whose columns hold no NA. The NA of
  # the second one converts all the same.
  first <- data.frame(id = 1:2, arm = factor(c("b", "a"), levels = c("b", "a")))
  second <- data.frame(id = c(3L, NA), arm = factor(c("c", "a")))
  expect_identical(
    miniextendr:::arrow_batches_bind(first, second),
    data.frame(id = c(1:3, NA), arm = factor(c("b", "a", "c", "a"), levels = c("b", "a", "c")))
  )
})

test_that("a batch with other columns is an error naming the batch and the columns", {
  first <- data.frame(id = 1:2, name = c("a", "b"), day = as.Date(0:1))
  bind_error <- function(second) {
    conditionMessage(expect_error(miniextendr:::arrow_batches_bind(first, second)))
  }
  expect_identical(
    bind_error(data.frame(id = c(1.5, 2), name = c("a", "b"), day = 1:2)),
    paste(
      "Schema error: batch 2 does not match the schema:",
      "column 'id' has type Float64, not Int32; column 'day' has type Int32, not Date32"
    )
  )
  expect_match(bind_error(first[c(2L, 1L, 3L)]), "column 1 is 'name', not 'id'", fixed = TRUE)
  expect_match(bind_error(first[-3L]), "column 'day' is missing", fixed = TRUE)
  expect_match(
    bind_error(cbind(first, more = 1)),
    "column 'more' is not in the schema",
    fixed = TRUE
  )
})

test_that("the error of a reader that fails midway reaches R", {
  err <- expect_error(miniextendr:::arrow_batches_failing_reader(data.frame(x = 1:3)))
  expect_identical(conditionMessage(err), "Parser error: line 7 is not a number")
})

test_that("batches convert under GC pressure", {
  expect_null(miniextendr:::gc_stress_arrow_batches())
})

# endregion

# region: Upstream example-derived fixtures

test_that("arrow_f64_filter_non_null removes nulls", {

  v <- c(1.0, NA, 3.0, NA, 5.0)
  result <- arrow_f64_filter_non_null(v)
  expect_equal(result, c(1.0, 3.0, 5.0))
})

test_that("arrow_f64_mean computes mean ignoring nulls", {

  v <- c(2.0, NA, 4.0, NA, 6.0)
  result <- arrow_f64_mean(v)
  expect_equal(result, 4.0)
})

test_that("arrow_f64_mean returns NA for empty input", {

  result <- arrow_f64_mean(numeric(0))
  expect_true(is.na(result))
})

test_that("arrow_arrayref_type_name returns type string", {

  result <- arrow_arrayref_type_name(c(1.0, 2.0))
  expect_type(result, "character")
  expect_true(nchar(result) > 0)
})

# endregion

# region: Arrow -> R recovers only registered R-backed buffers

# Arrow -> R hands back the source R vector only for a buffer made over one
# (a registry lookup). A one-row DataFusion aggregate column is a Vec-backed
# buffer that the old header-reading guess could take for R memory, which
# crashed "RDataFrame global aggregation" now and then.

test_that("a from_value(v, 1) column converts to a fresh R vector", {
  expect_null(miniextendr:::gc_stress_arrow_from_value_recordbatch())
})

test_that("a Rust buffer behind a copied R header is not taken for R memory", {
  expect_null(miniextendr:::gc_stress_arrow_header_shaped_rust_buffer())
})

test_that("registered vectors round-trip, ALTREP views over one buffer copy", {
  expect_null(miniextendr:::gc_stress_arrow_registry_roundtrip())
})

test_that("an R-backed buffer under a new null mask keeps its nulls", {
  expect_null(miniextendr:::gc_stress_arrow_changed_nulls())
})

# endregion
