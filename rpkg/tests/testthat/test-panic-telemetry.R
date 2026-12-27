test_that("the raising guard reports each failure exactly once", {
  telemetry_install_counter()
  on.exit(telemetry_clear_hook(), add = TRUE)

  expect_identical(transport_condition("none", TRUE), 0L)
  expect_identical(telemetry_get_count(), 0L)

  # Typed error, nonfatal signal that cannot resume, and ordinary Rust panic.
  failures <- c("error", "warning", "panic")
  for (i in seq_along(failures)) {
    expect_error(transport_condition(failures[[i]], TRUE), class = "rust_error")
    expect_identical(telemetry_get_count(), i)
  }
})
