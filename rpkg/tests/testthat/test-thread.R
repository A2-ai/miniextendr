skip_if(grepl("emscripten", R.version$platform, fixed = TRUE), "webR lacks native worker threads")

test_that("a named Rust thread returns its result to R", {
  expect_identical(miniextendr:::unsafe_C_test_r_thread_builder(), 123L)
})

test_that("spawn_join returns the Rust result to R", {
  expect_identical(miniextendr:::unsafe_C_test_r_thread_builder_spawn_join(), 456L)
})
