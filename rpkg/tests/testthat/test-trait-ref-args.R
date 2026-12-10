# Trait methods that take a borrowed external value or the dots (#2134).

test_that("trait method wrappers borrow an external argument and take dots", {
  host <- miniextendr:::RefArgHost$new(10L)
  other <- miniextendr:::RefArgOther$new(5L)
  expect_identical(host$RefArgs$peek(other), 15L)
  host$RefArgs$bump(other, 2L)
  expect_identical(other$value(), 7L)
  expect_identical(host$RefArgs$maybe_peek(other), 17L)
  expect_identical(host$RefArgs$maybe_peek(NULL), -1L)
  expect_identical(host$RefArgs$count(1, b = 2, 3), 3L)
  expect_identical(host$RefArgs$count(), 0L)
  expect_identical(host$GenericRefArgs$generic_peek(other, 1L), 18L)
  expect_identical(host$GenericRefArgs$generic_count("a", "b"), 2L)
})

test_that("inherited defaults borrow an external argument, take dots and convert", {
  host <- miniextendr:::RefArgDefaultHost$new(10L)
  other <- miniextendr:::RefArgOther$new(5L)
  expect_identical(host$DefaultRefArgs$default_peek(other), 15L)
  expect_identical(host$DefaultRefArgs$default_nullable(other, 1:3), 21L)
  expect_identical(host$DefaultRefArgs$default_nullable(NULL, NULL), 10L)
  expect_identical(host$DefaultRefArgs$default_count(1, 2), 2L)
  expect_identical(host$DefaultRefArgs$default_total(c(1L, 2L, 3L)), 16L)
  expect_identical(host$GenericDefaultRefArgs$generic_default_peek(other), 5L)
  expect_identical(host$GenericDefaultRefArgs$generic_default_total(c(4L, 5L)), 9L)
})

test_that("a wrong object is the argument's conversion error", {
  host <- miniextendr:::RefArgHost$new(10L)
  e <- tryCatch(host$RefArgs$peek(host), error = identity)
  expect_s3_class(e, "rust_error")
  expect_identical(e$param, "other")
  e <- tryCatch(miniextendr:::trait_ref_args_view_wrong_object(), error = identity)
  expect_s3_class(e, "rust_error")
  expect_identical(e$param, "other")
})

test_that("a &mut argument another borrow holds is a borrow conflict", {
  other <- miniextendr:::RefArgOther$new(5L)
  expect_error(
    other$RefArgAbsorb$absorb(other),
    class = "miniextendr_borrow_conflict"
  )
  expect_identical(other$value(), 5L)
  expect_error(
    miniextendr:::trait_ref_args_view_conflict(),
    class = "miniextendr_borrow_conflict"
  )
  absorbed <- miniextendr:::RefArgOther$new(3L)
  other$RefArgAbsorb$absorb(absorbed)
  expect_identical(other$value(), 8L)
  expect_identical(absorbed$value(), 0L)
})

test_that("trait Views pass the external value as its object and the dots as their list", {
  expect_identical(
    miniextendr:::trait_ref_args_through_view(),
    c(15L, 17L, 17L, -1L, 3L, 0L)
  )
  expect_identical(miniextendr:::trait_ref_args_defaults_through_view(), c(15L, 3L, 16L, 21L))
})

test_that("trait Views with external arguments survive GC torture", {
  skip_gc_stress_if_disabled()
  host <- miniextendr:::RefArgHost$new(10L)
  other <- miniextendr:::RefArgOther$new(5L)
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  for (i in 1:3) {
    view <- miniextendr:::trait_ref_args_through_view()
    defaults <- miniextendr:::trait_ref_args_defaults_through_view()
    peeked <- host$RefArgs$peek(other)
    counted <- host$RefArgs$count(1, 2)
  }
  gctorture2(previous_gc_step)
  expect_identical(view, c(15L, 17L, 17L, -1L, 3L, 0L))
  expect_identical(defaults, c(15L, 3L, 16L, 21L))
  expect_identical(peeked, 15L)
  expect_identical(counted, 2L)
})
