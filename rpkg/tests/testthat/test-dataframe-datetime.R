# Datetime fields in `#[derive(DataFrameRow)]` rows: jiff and time types
# spelled by crate path are datetime columns, `Option<T>` NA-able ones
# (features = "jiff", "time").

test_that("DataFrameRow datetime columns get R datetime classes", {
  df <- miniextendr:::df_datetime_rows()
  expect_s3_class(df, "data.frame")
  expect_equal(
    names(df),
    c("id", "at", "seen", "zoned", "day", "lag", "stamp", "due", "wait")
  )

  for (col in c("at", "seen", "zoned", "stamp")) {
    expect_s3_class(df[[col]], "POSIXct")
  }
  expect_identical(attr(df$at, "tzone"), "UTC")
  expect_identical(attr(df$stamp, "tzone"), "UTC")
  expect_identical(attr(df$zoned, "tzone"), "Europe/Oslo")
  expect_equal(as.numeric(df$at), c(0, 60))
  expect_equal(as.numeric(df$seen), c(86400, NA))
  expect_equal(as.numeric(df$zoned), c(0, NA))
  expect_equal(as.numeric(df$stamp), c(3600, NA))

  expect_s3_class(df$day, "Date")
  expect_s3_class(df$due, "Date")
  expect_equal(df$day, as.Date(c("2024-02-29", NA)))
  expect_equal(df$due, as.Date(c("2024-03-01", NA)))

  expect_s3_class(df$lag, "difftime")
  expect_identical(units(df$lag), "secs")
  expect_equal(as.numeric(df$lag), c(90, NA))
  expect_identical(df$wait, as.difftime(c(-1.5, NA), units = "secs"))
})

test_that("DataFrameRow datetime columns read back", {
  df <- miniextendr:::df_datetime_rows()
  expect_equal(miniextendr:::df_datetime_roundtrip(df), df)
})

test_that("DataFrameRow difftime columns are read in their units", {
  df <- miniextendr:::df_datetime_rows()
  mins <- df
  units(mins$lag) <- "mins"
  expect_equal(as.numeric(mins$lag), c(1.5, NA))
  units(mins$wait) <- "mins"
  expect_identical(miniextendr:::df_datetime_roundtrip(mins), df)

  df <- miniextendr:::df_datetime_collections(FALSE)
  hours <- df
  units(hours$offsets_2) <- "hours"
  expect_identical(miniextendr:::df_datetime_collections_roundtrip(hours), df)
})

test_that("enum variants spelling one datetime type two ways share a column", {
  df <- miniextendr:::df_datetime_enum_rows()
  expect_equal(names(df), c("kind", "at", "day"))
  expect_s3_class(df$at, "POSIXct")
  expect_identical(attr(df$at, "tzone"), "UTC")
  expect_equal(as.numeric(df$at), c(0, 7200))
  expect_s3_class(df$day, "Date")
  expect_equal(df$day, as.Date(c(NA, "1970-01-02")))
  expect_equal(miniextendr:::df_datetime_enum_roundtrip(df), df)
})

test_that("datetime collections preserve classes, row positions and empty cells", {
  df <- miniextendr:::df_datetime_collections(FALSE)
  expect_identical(miniextendr:::df_datetime_collections(TRUE), df)
  expect_identical(miniextendr:::df_datetime_collections_roundtrip(df), df)
  expect_s3_class(df$times[[3]], "POSIXct")
  expect_equal(as.numeric(df$times[[3]]), c(0, 120))
  expect_null(df$windows[[1]])
  expect_identical(df$windows[[2]], as.Date(character()))
  expect_identical(df$windows[[3]], as.Date("2024-02-29"))
  expect_identical(df$days_1, rep(as.Date("2024-02-29"), 3))
  expect_identical(df$days_2, rep(as.Date("2024-03-01"), 3))
  expect_s3_class(df$offsets_2, "difftime")
  expect_identical(units(df$offsets_2), "secs")
  expect_identical(is.na(df$offsets_2), c(TRUE, TRUE, FALSE))
  expect_equal(as.numeric(df$offsets_2[3]), 30)
  expect_s3_class(df$due_1, "POSIXct")
  expect_identical(is.na(df$due_2), c(TRUE, TRUE, FALSE))
  expect_identical(df$dates[[2]]$leap, as.Date("2024-02-29"))
  expect_identical(df$by_id_keys[[3]], 1L)
  expect_s3_class(df$by_id_values[[3]], "POSIXct")
  expect_equal(as.numeric(df$by_id_values[[3]]), 120)
  expect_identical(attr(df$zone, "tzone"), "Europe/Oslo")
  expect_true(is.na(df$zone[1]))
  expect_equal(as.numeric(df$zone[2:3]), c(60, 120))
  expect_null(df$regional[[1]])
  expect_identical(attr(df$regional[[2]], "tzone"), "Europe/Oslo")
  expect_identical(attr(df$regional[[3]], "tzone"), "America/New_York")
  expect_equal(as.numeric(df$regional[[3]]), 120)
  expect_identical(attr(df$imported, "tzone"), "UTC")
  expect_equal(as.numeric(df$imported[2:3]), c(60, 120))

  df$windows[c(1, 3)] <- list("invalid", TRUE)
  expect_error(
    miniextendr:::df_datetime_collections_roundtrip(df),
    "windows.*row 1.*row 3"
  )
})

test_that("absent enum fields remain distinct from empty datetime vectors", {
  df <- miniextendr:::df_datetime_batches()
  expect_identical(df$kind, c("Empty", "Dates", "Dates"))
  expect_null(df$days[[1]])
  expect_identical(df$days[[2]], as.Date(character()))
  expect_identical(df$days[[3]], as.Date("2024-02-29"))
})

test_that("datetime collection readers bound their use of the protect stack", {
  sample <- miniextendr:::df_datetime_collections(FALSE)
  df <- sample[rep_len(1:3, 5000L), ]
  restored <- miniextendr:::protect_headroom_call(1000L, function() {
    miniextendr:::df_datetime_collections_roundtrip(df)
  })
  expect_equal(nrow(restored), 5000L)
  expect_null(restored$windows[[4999]])
  expect_identical(restored$windows[[5000]], as.Date(character()))
})
