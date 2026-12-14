test_that("generated frames survive first and repeated name lookups under gctorture", {
  skip_gc_stress_if_disabled()
  expected <- list(
    fixed = data.frame(id = 7L, label = "kept"),
    expanded = data.frame(id = 8L, values_1 = 11L, values_2 = 13L, values_3 = 17L, weight = 0.5)
  )
  expect_identical(with_gc_torture(miniextendr:::gc_stress_static_dataframe()), expected)
  expect_identical(with_gc_torture(miniextendr:::gc_stress_static_dataframe()), expected)
})

test_that("editing frame names leaves earlier and later results unchanged", {
  original <- miniextendr:::gc_stress_static_dataframe()
  edited <- miniextendr:::gc_stress_static_dataframe()
  names(edited$fixed)[1] <- "other"
  names(edited$expanded)[5] <- "changed"
  expect_identical(names(original$fixed), c("id", "label"))
  expect_identical(names(original$expanded), c("id", "values_1", "values_2", "values_3", "weight"))
  expect_identical(miniextendr:::gc_stress_static_dataframe(), original)
})
