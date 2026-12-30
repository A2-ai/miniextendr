# The satellite crate depends only on serde. Its R bridge lives in rpkg.
skip_if_not(exists("satellite_readings_df"), "rpkg built without the satellite feature")

test_that("satellite readings preserve their columns and optional notes", {
  expect_identical(satellite_readings_df(), data.frame(
    sensor = c("temp", "humidity", "pressure"),
    value = c(21.5, 48, 1013.2),
    ok = c(TRUE, TRUE, FALSE),
    note = c("nominal", NA_character_, "drift")
  ))
})

test_that("station coordinates flatten and large reading counts stay exact", {
  expect_identical(satellite_stations_df(), data.frame(
    id = 1:2,
    site_lat = c(51.5, 40.7),
    site_lon = c(-0.12, -74),
    readings_taken = c(8000000000, 12)
  ))
})

test_that("row lists round-trip present and absent notes through the bridge", {
  rows <- list(
    list(sensor = "temp", value = 21.5, ok = TRUE, note = "nominal"),
    list(sensor = "humidity", value = 48, ok = TRUE, note = NULL),
    list(sensor = "pressure", value = 1013.2, ok = FALSE, note = "drift")
  )
  expect_identical(satellite_readings_list(), rows)
  for (row in rows) expect_identical(satellite_echo_reading(row), row)
  missing_note <- rows[[2L]]
  missing_note$note <- NA_character_
  expect_identical(satellite_echo_reading(missing_note), rows[[2L]])
})

test_that("the station bridge preserves nested lists and both integer widths", {
  rows <- list(
    list(id = 1L, site = list(lat = 51.5, lon = -0.12), readings_taken = 8000000000),
    list(id = 2L, site = list(lat = 40.7, lon = -74), readings_taken = 12L)
  )
  expect_identical(satellite_stations_list(), rows)
  for (row in rows) expect_identical(satellite_echo_station(row), row)
})

test_that("bridge deserialization failures keep the Result error and missing field", {
  e <- tryCatch(satellite_echo_reading(list(sensor = "temp", ok = TRUE)), error = identity)
  expect_identical(class(e)[1:2], c("miniextendr_error", "rust_error"))
  expect_identical(e$kind, "result_err")
  expect_match(conditionMessage(e), "missing field `value`", fixed = TRUE)
})

test_that("each event variant has a data frame of its own", {
  events <- satellite_events_split()
  expect_setequal(names(events), c("Started", "Measured", "Failed"))
  expect_identical(events$Started, data.frame(at = 1700000000))
  expect_identical(events$Measured, data.frame(sensor = "temp", value = 21.5))
  expect_identical(events$Failed, data.frame(code = 7L))
})

test_that("a frame deserializes into readings in the supplied order", {
  df <- satellite_readings_df()
  rows <- satellite_readings_list()
  expect_identical(satellite_reading_rows(df[3:1, ]), rev(rows))
  df$value <- NULL
  expect_error(satellite_reading_rows(df), class = "miniextendr_serde_error")
})

test_that("serde readers reject only repeated columns they consume", {
  df <- satellite_readings_df()[1L, ]
  extra <- data.frame(df, spare = 1, spare = 2, check.names = FALSE)
  expect_identical(satellite_reading_rows(extra), satellite_reading_rows(df))
  expect_identical(satellite_reading_results(extra, "auto"), df)

  ambiguous <- data.frame(df, value = 99, check.names = FALSE)
  msg <- 'duplicate column name "value"'
  expect_error(satellite_reading_rows(ambiguous), msg, class = "miniextendr_serde_error")
  expect_error(satellite_reading_results(ambiguous, "auto"), msg)
})

test_that("result shapes keep failed readings available for inspection", {
  df <- satellite_readings_df()
  good <- df[1:2, ]
  bad <- df[3L, ]
  rownames(bad) <- NULL
  mixed <- rbind(good[1L, ], bad, good[2L, ])
  rownames(mixed) <- NULL

  expect_identical(satellite_reading_results(good, "auto"), good)
  expect_identical(satellite_reading_results(mixed, "auto"), list(results = good, error = bad))
  split <- satellite_reading_results(good, "split")
  expect_identical(split$results, good)
  expect_s3_class(split$error, "data.frame")
  expect_identical(nrow(split$error), 0L)
  expect_identical(satellite_reading_results(bad, "split"), list(results = NULL, error = bad))
  expect_identical(
    satellite_reading_results(mixed, "collated"),
    data.frame(is_error = c(FALSE, TRUE, FALSE), mixed)
  )
})

test_that("parallel serialization preserves order, column types and missing notes", {
  skip_if_missing_feature("rayon")
  expect_identical(satellite_readings_parallel(), satellite_readings_df())
})

test_that("ordered and hash maps produce the same station key column and site data", {
  sites <- data.frame(id = 1:2, lat = c(51.5, 40.7), lon = c(-0.12, -74))
  expect_identical(satellite_sites_btree(), sites)
  expect_identical(satellite_sites_hashmap(), sites)
})

test_that("event tags survive both the partitioned and collated layouts", {
  tagged <- satellite_events_tagged()
  expect_setequal(names(tagged), c("Started", "Measured", "Failed"))
  expect_identical(tagged$Started, data.frame(event = "Started", at = 1700000000))
  expect_identical(tagged$Measured, data.frame(event = "Measured", sensor = "temp", value = 21.5))
  expect_identical(tagged$Failed, data.frame(event = "Failed", code = 7L))
  expect_identical(satellite_events_collated(), data.frame(
    event = c("Started", "Measured", "Failed"),
    at = c(1700000000, NA, NA),
    sensor = c(NA, "temp", NA),
    value = c(NA, 21.5, NA),
    code = c(NA, NA, 7L)
  ))
})

test_that("JSON readings round-trip as native rows and reject malformed input", {
  skip_if_missing_feature("serde_json")
  json <- satellite_readings_json()
  expect_length(json, 1L)
  expect_match(json, '"note":null', fixed = TRUE)
  expect_identical(satellite_readings_from_json(json), satellite_readings_list())
  expect_identical(
    satellite_readings_from_json('[{"sensor":"new","value":2.5,"ok":false}]'),
    list(list(sensor = "new", value = 2.5, ok = FALSE, note = NULL))
  )
  expect_error(satellite_readings_from_json("["), "JSON parse error")
  expect_error(satellite_readings_from_json("[{}]"), "missing field")
})

test_that("aliases share updates while snapshots and restored readings are independent", {
  row <- satellite_readings_list()[[2L]]
  handle <- satellite_reading_new(row)
  alias <- handle
  before <- satellite_reading_snapshot(handle)
  satellite_reading_set_value(alias, 52.5)
  after <- satellite_reading_snapshot(handle)
  expect_identical(before, row)
  row$value <- 52.5
  expect_identical(after, row)

  restored <- satellite_reading_new(after)
  satellite_reading_set_value(handle, 54)
  expect_identical(satellite_reading_snapshot(restored), after)
  expect_identical(satellite_reading_snapshot(alias)$value, 54)
})
