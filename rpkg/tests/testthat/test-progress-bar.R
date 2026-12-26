# RTxtProgressBarBuilder options, compared with R's own txtProgressBar().

skip_if_missing_feature("connections")

# The last state a progress bar drew: bars redraw their line after "\r".
last_line <- function(output) {
  tail(strsplit(paste(output, collapse = "\n"), "\r", fixed = TRUE)[[1]], 1)
}

r_bar <- function(..., value) {
  capture.output({
    bar <- utils::txtProgressBar(...)
    utils::setTxtProgressBar(bar, value)
    close(bar)
  })
}

test_that("every option reaches txtProgressBar()", {
  for (style in 1:3) {
    ours <- capture.output(state <- progress_bar_draw(style, "#", 1, 20L))
    theirs <- r_bar(
      min = 0, max = 4, initial = 1, char = "#", width = 20L, style = style, value = 4
    )
    expect_identical(ours, theirs)
    expect_match(last_line(ours), "#{20}")
    expect_identical(state, c(1, 4))
  }
})

test_that("a bar without a width uses R's default", {
  withr::local_options(width = 60)
  ours <- capture.output(state <- progress_bar_draw(3L, "=", 0, NULL))
  expect_identical(ours, r_bar(min = 0, max = 4, style = 3, value = 4))
})

test_that("width_auto() fills the console line and no more", {
  withr::local_options(width = 60)
  for (style in 1:3) {
    ours <- capture.output(progress_bar_console_width(style))
    expect_identical(ours, r_bar(min = 0, max = 1, style = style, value = 1))
    expect_lte(nchar(last_line(ours)), 60)
  }
})

test_that("options R doesn't accept are refused", {
  expect_error(progress_bar_draw(4L, "=", 0, NULL), "must be 1, 2, or 3, got 4")
  # R itself refuses an empty fill character; its error arrives as a Rust one.
  err <- tryCatch(progress_bar_draw(3L, "", 0, NULL), error = identity)
  expect_s3_class(err, "rust_error")
})
