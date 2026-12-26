# jiff adapter traits called through the trait, from
# src/rust/jiff_trait_tests.rs.

skip_if_missing_feature("jiff")

test_that("RSpan reads every component of a span", {
  parts <- jiff_trait_span_parts("P1Y2M3W4DT5H6M7.008009010S")
  expect_identical(parts, c(
    years = 1, months = 2, weeks = 3, days = 4, hours = 5, minutes = 6, seconds = 7,
    milliseconds = 8, microseconds = 9, nanoseconds = 10, zero = 0, negative = 0
  ))
  expect_identical(jiff_trait_span_parts("-P1D")[c("days", "negative")], c(days = -1, negative = 1))
  expect_identical(jiff_trait_span_parts("PT0S")[["zero"]], 1)
  expect_error(jiff_trait_span_parts("one day"), "not a span")
})

test_that("RSpan negates a span and takes its absolute value", {
  expect_identical(jiff_trait_span_signs("P1M2DT3H"), c("-P1M2DT3H", "P1M2DT3H"))
  expect_identical(jiff_trait_span_signs("-PT90S"), c("PT90S", "PT90S"))
})

test_that("RSignedDuration truncates toward zero on both sides of it", {
  dur <- as.difftime(90061.25, units = "secs") # 1 day, 1 hour, 1 minute, 1.25 s
  expect_identical(jiff_trait_duration_parts(dur), c(
    seconds = 90061.25, milliseconds = 90061250, whole_seconds = 90061,
    whole_minutes = 1501, whole_hours = 25, whole_days = 1,
    subsec_nanoseconds = 250000000, negative = 0, zero = 0, abs = 90061.25
  ))
  expect_identical(jiff_trait_duration_parts(-dur), c(
    seconds = -90061.25, milliseconds = -90061250, whole_seconds = -90061,
    whole_minutes = -1501, whole_hours = -25, whole_days = -1,
    subsec_nanoseconds = -250000000, negative = 1, zero = 0, abs = 90061.25
  ))
  expect_identical(
    jiff_trait_duration_parts(as.difftime(0, units = "secs"))[["zero"]], 1
  )
})

test_that("RDateTime and RTime split a datetime and place it in a time zone", {
  out <- jiff_trait_datetime("2024-02-29T23:45:06.000000789", "America/New_York")
  expect_identical(out$parts, c(2024L, 2L, 29L, 23L, 45L, 6L, 789L))
  expect_equal(out$date, as.Date("2024-02-29"))
  expect_identical(out$time, c(23L, 45L, 6L, 789L))
  expect_identical(attr(out$zoned, "tzone"), "America/New_York")
  expect_equal(
    as.numeric(out$zoned),
    as.numeric(as.POSIXct("2024-02-29 23:45:06", tz = "America/New_York")),
    tolerance = 1e-12
  )
  expect_error(jiff_trait_datetime("2024-02-30T00:00", "UTC"), "not a datetime")
  expect_error(jiff_trait_datetime("2024-02-29T00:00", "Mars/Olympus"), "Mars/Olympus")
})

test_that("RTime combines a time with a date", {
  expect_identical(
    jiff_trait_time_on("12:30:00.5", as.Date("1969-12-31")), "1969-12-31T12:30:00.5"
  )
  expect_error(jiff_trait_time_on("25:00", as.Date("1969-12-31")), "not a time")
})

test_that("RTimestamp and RZoned change the time zone, not the instant", {
  utc <- as.POSIXct("2024-07-01 00:30:00", tz = "UTC")
  tokyo <- jiff_trait_timestamp_in(utc, "Asia/Tokyo")
  expect_identical(attr(tokyo, "tzone"), "Asia/Tokyo")
  expect_equal(as.numeric(tokyo), as.numeric(utc))
  expect_identical(jiff_trait_zoned_parts(tokyo), c(2024L, 7L, 1L, 9L, 30L, 0L))

  new_york <- jiff_trait_zoned_in(tokyo, "America/New_York")
  expect_identical(attr(new_york, "tzone"), "America/New_York")
  expect_equal(as.numeric(new_york), as.numeric(utc))
  expect_identical(jiff_trait_zoned_parts(new_york), c(2024L, 6L, 30L, 20L, 30L, 0L))

  expect_error(jiff_trait_timestamp_in(utc, "Nowhere"), "Nowhere")
  expect_error(jiff_trait_zoned_in(tokyo, "Nowhere"), "Nowhere")
})
