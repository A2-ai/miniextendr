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

test_that("each event variant has a data frame of its own", {
  events <- satellite_events_split()
  expect_setequal(names(events), c("Started", "Measured", "Failed"))
  expect_identical(events$Started, data.frame(at = 1700000000))
  expect_identical(events$Measured, data.frame(sensor = "temp", value = 21.5))
  expect_identical(events$Failed, data.frame(code = 7L))
})
