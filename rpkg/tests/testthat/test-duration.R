# std::time::Duration and time::Duration as difftime.

secs <- function(x) as.difftime(x, units = "secs")

test_that("a Duration reads a difftime in its units and returns in seconds", {
  one <- miniextendr:::duration_scalar
  in_seconds <- c(secs = 1, mins = 60, hours = 3600, days = 86400, weeks = 604800)
  for (unit in names(in_seconds)) {
    s <- in_seconds[[unit]]
    expect_identical(one(as.difftime(1.5, units = unit)), secs(1.5 * s))
    # as.difftime() always makes a double, .difftime() keeps integers.
    expect_identical(one(.difftime(5L, units = unit)), secs(5 * s))
  }
  expect_identical(one(as.difftime("0:05:00")), secs(300))
  # R picks the unit of a difference between two times.
  noon <- as.POSIXct("2024-02-29 12:00:00", tz = "UTC")
  expect_identical(one(noon - (noon - 7200)), secs(7200))
  expect_identical(one(as.Date("2024-03-01") - as.Date("2024-02-28")), secs(172800))
  # A plain number counts seconds.
  expect_identical(one(2.5), secs(2.5))
  expect_identical(one(2L), secs(2))
})

test_that("a Duration is read to the nearest nanosecond", {
  nanos <- miniextendr:::duration_nanos
  expect_identical(nanos(secs(1.9)), 1.9e9)
  expect_identical(nanos(secs(1e-9)), 1)
  expect_identical(nanos(secs(4e-10)), 0)
  expect_identical(nanos(as.difftime(0.29, units = "mins")), 17.4e9)
})

test_that("a missing Duration is None or an error", {
  opt <- miniextendr:::duration_option
  vec <- miniextendr:::duration_vec
  opt_vec <- miniextendr:::duration_option_vec
  missing <- list(
    as.difftime(NA_real_, units = "mins"), .difftime(NA_integer_, units = "mins"),
    as.difftime(NaN, units = "mins"), NA_real_, NA_integer_
  )
  for (x in missing) {
    expect_identical(opt(x), secs(NA_real_))
    expect_identical(opt_vec(x), secs(NA_real_))
    expect_error(
      miniextendr:::duration_scalar(x),
      "'x' must be a single difftime or number: NA is not allowed", fixed = TRUE
    )
  }
  expect_identical(opt(NULL), secs(NA_real_))
  expect_identical(opt(NA), secs(NA_real_))
  expect_identical(opt(as.difftime(2, units = "mins")), secs(120))
  expect_identical(opt_vec(as.difftime(c(2, NA, 1), units = "mins")), secs(c(120, NA, 60)))
  expect_identical(opt_vec(.difftime(c(2L, NA, 1L), units = "mins")), secs(c(120, NA, 60)))
  expect_error(
    vec(as.difftime(c(2, NA, 1, NA), units = "mins")),
    "'x' must be a difftime or numeric: NA is not allowed (elements 2, 4)", fixed = TRUE
  )
})

test_that("an empty difftime stays empty", {
  expect_identical(miniextendr:::duration_vec(as.difftime(double(), units = "mins")), secs(double()))
  expect_identical(miniextendr:::duration_vec(.difftime(integer(), units = "mins")), secs(double()))
  expect_identical(miniextendr:::duration_option_vec(secs(double())), secs(double()))
  expect_error(miniextendr:::duration_scalar(secs(double())), "got length 0")
})

test_that("a Duration refuses negative, infinite and too large values", {
  one <- miniextendr:::duration_scalar
  expect_error(
    one(as.difftime(-5, units = "mins")),
    "'x' must be a single difftime or number: difftime must not be negative, got -300 seconds",
    fixed = TRUE
  )
  expect_error(one(secs(Inf)), "outside the range of std::time::Duration: inf seconds")
  expect_error(one(secs(-Inf)), "must not be negative")
  expect_error(one(as.difftime(1e15, units = "weeks")), "outside the range")
  expect_error(
    miniextendr:::duration_vec(as.difftime(c(-1, 2, NA, -1), units = "mins")),
    paste(
      "difftime must not be negative, got -60 seconds (elements 1, 4);",
      "NA is not allowed (element 3)"
    ),
    fixed = TRUE
  )
})

test_that("a Duration refuses another class, storage or unit", {
  one <- miniextendr:::duration_scalar
  for (f in list(one, miniextendr:::duration_option, miniextendr:::duration_vec,
                 miniextendr:::duration_option_vec)) {
    expect_error(f(as.Date("2024-02-29")), 'got an object of class "Date", not a difftime')
    expect_error(f(Sys.time()), 'got an object of class "POSIXct", not a difftime')
    expect_error(
      f(structure(5, class = "difftime", units = "fortnights")),
      'difftime has units "fortnights", expected "secs", "mins", "hours", "days" or "weeks"',
      fixed = TRUE
    )
    expect_error(f("5 mins"), "got character")
    expect_error(f(TRUE), "got logical")
  }
})

test_that("Duration fields are difftime columns", {
  df <- miniextendr:::duration_laps()
  expect_identical(names(df), c("id", "took", "pause", "splits"))
  expect_identical(df$took, secs(c(90.5, 120)))
  expect_identical(df$pause, secs(c(5, NA)))
  expect_identical(df$splits, list(secs(c(60, 30.5)), secs(double())))
  expect_identical(miniextendr:::duration_laps_roundtrip(df), df)

  other <- df
  units(other$took) <- "hours"
  other$pause <- .difftime(c(5L, NA), units = "secs")
  units(other$splits[[1]]) <- "mins"
  expect_identical(miniextendr:::duration_laps_roundtrip(other), df)

  df$took <- as.Date(c("2024-02-28", "2024-02-29"))
  expect_error(
    miniextendr:::duration_laps_roundtrip(df),
    "column `took`.*not a difftime"
  )
})

test_that("time::Duration converts like std::time::Duration, signed", {
  skip_if_missing_feature("time")
  one <- miniextendr:::time_duration_scalar
  vec <- miniextendr:::time_duration_option_vec
  expect_identical(one(as.difftime(-1.5, units = "mins")), secs(-90))
  expect_identical(one(.difftime(5L, units = "mins")), secs(300))
  expect_identical(vec(as.difftime(c(-2, NA, 0.25), units = "hours")), secs(c(-7200, NA, 900)))
  expect_identical(vec(secs(double())), secs(double()))
  expect_error(one(secs(NA_real_)), "NA is not allowed")
  expect_error(one(secs(Inf)), "outside the range of time::Duration: inf seconds")
  expect_error(one(as.Date("2024-02-29")), 'got an object of class "Date", not a difftime')
})
