skip_if_missing_feature("rayon")

test_that("borrowed struct rows preserve order in the parallel fill", {
  df <- create_large_par_points(5000L)
  expect_s3_class(df, "data.frame")
  expect_equal(nrow(df), 5000)
  expect_equal(df$x[1], 0)
  expect_equal(df$x[5000], 4999)
  expect_equal(df$label[1], "pt_0")
  expect_equal(df$label[5000], "pt_4999")
})

test_that("borrowed enum rows keep alternating character tags at 100,000 rows", {
  df <- create_large_par_events(100000L)
  expect_equal(nrow(df), 100000L)
  expect_identical(df$`_kind`, rep(c("A", "B"), 50000L))
  expect_equal(df$value[1], 0)
  expect_true(is.na(df$value[2]))
  expect_true(is.na(df$name[1]))
  expect_equal(df$name[2], "evt_1")
})

test_that("owned enum rows keep alternating character tags at 100,000 rows", {
  borrowed <- create_large_par_events(100000L)
  for (parallel in c(FALSE, TRUE)) {
    df <- miniextendr:::create_large_owned_events(100000L, parallel)
    expect_equal(nrow(df), 100000L)
    expect_identical(df$`_kind`, rep(c("A", "B"), 50000L))
    expect_equal(df$value[1], 0)
    expect_true(is.na(df$value[2]))
    expect_true(is.na(df$name[1]))
    expect_equal(df$name[2], "evt_1")
    expect_identical(df, borrowed, info = paste("parallel:", parallel))
  }
})

test_that("small borrowed frames and empty slices preserve their schema", {
  df <- create_large_par_points(100L)
  expect_equal(nrow(df), 100)
  expect_equal(df$x, as.numeric(0:99))
  expect_identical(create_large_par_points(0L), df[0, ])
})

test_that("parallel and fallback borrowed rows agree with the sequential fill", {
  for (case in c("full", "na", "empty")) {
    store <- BorrowedRowsStore$new(case)
    expect_identical(miniextendr:::df_borrowed_par(case, FALSE), store$obs_vec())
    expect_identical(miniextendr:::df_borrowed_par(case, TRUE), store$events_slice())
  }
})

test_that("parallel borrowed columns survive GC during assembly", {
  skip_gc_stress_if_disabled()
  df <- with_gc_torture(miniextendr:::df_borrowed_par("full", TRUE))
  expect_identical(df, df_borrowed_events_owned("full"))
})

test_that("parallel from-R reader agrees with sequential and round-trips", {
  df <- data.frame(
    x = c(1.5, 2.5, 3.5),
    y = c(10, 20, 30),
    label = c("a", "bb", "ccc"),
    stringsAsFactors = FALSE
  )
  expected <- sum(df$x + df$y + nchar(df$label))
  expect_equal(par_read_points_checksum(df), expected)
  expect_equal(seq_read_points_checksum(df), expected)
})

test_that("parallel from-R reader round-trips a generated data.frame", {
  df <- create_large_par_points(5000L)
  expected <- sum(df$x + df$y + nchar(df$label))
  expect_equal(par_read_points_checksum(df), expected)
  # Parallel and sequential readers must agree on every row.
  expect_equal(par_read_points_checksum(df), seq_read_points_checksum(df))
})

test_that("parallel from-R reader handles a zero-row data.frame", {
  df <- create_large_par_points(0L)
  expect_equal(nrow(df), 0)
  expect_equal(par_read_points_checksum(df), 0)
  expect_equal(seq_read_points_checksum(df), 0)
})
