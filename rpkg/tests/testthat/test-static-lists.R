test_that("a generated list survives cold and warm cache use under gctorture", {
  skip_gc_stress_if_disabled()
  expected <- structure(
    list(c(3L, 5L), structure(list(id = 7L, label = "kept"), class = c("mx_child", "record")), c(11L, 13L)),
    names = c("\u03b1", "", "\u03b1")
  )
  expect_identical(with_gc_torture(miniextendr:::gc_stress_static_lists()), expected)
  expect_identical(with_gc_torture(miniextendr:::gc_stress_static_lists()), expected)
})

test_that("editing a generated list leaves later calls unchanged", {
  original <- miniextendr:::gc_stress_static_lists()
  edited <- miniextendr:::gc_stress_static_lists()
  names(edited)[1] <- "other"
  class(edited[[2]]) <- "updated"
  expect_identical(names(original), c("\u03b1", "", "\u03b1"))
  expect_identical(class(original[[2]]), c("mx_child", "record"))
  expect_identical(miniextendr:::gc_stress_static_lists(), original)
})
