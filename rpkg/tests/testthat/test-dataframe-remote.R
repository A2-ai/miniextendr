test_that("a remote row frame retains its columns after its source is consumed", {
  frame <- miniextendr:::gc_stress_dataframe_remote()
  expect_identical(frame, data.frame(first.label = "a", end = "z"))
})

test_that("the owned and borrowed remote fills survive gctorture", {
  skip_gc_stress_if_disabled()
  frame <- with_gc_torture(miniextendr:::gc_stress_dataframe_remote())
  expect_identical(frame, data.frame(first.label = "a", end = "z"))
})
