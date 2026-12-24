# A list of objects taken by reference (#2104): the wrapper borrows every
# element for the call, as it borrows a single `&T` / `&mut T` argument.
# Fixtures: `src/rust/borrowed_list_tests.rs`.

item <- function(value, name = "x") miniextendr:::ListedEnv$new(value, name)
nothing <- function() NULL
sum_of <- function(items, f = nothing) miniextendr:::borrowed_list_sum(items, f)
bump <- function(items, f = nothing) miniextendr:::borrowed_list_bump(items, f)

test_that("env, R6 and S3 objects and hand-built handles are read", {
  a <- item(1L)
  b <- item(2L)
  expect_identical(sum_of(list(a, b)), 3L)
  expect_identical(sum_of(list(a, list(.ptr = b))), 3L)
  expect_identical(bump(list(a, b)), 5L)
  expect_identical(c(a$value(), b$value()), c(2L, 3L))

  r6 <- list(miniextendr:::ListedR6$new(1:2), miniextendr:::ListedR6$new(3L))
  expect_identical(miniextendr:::borrowed_list_bump_r6(r6), 9L)

  s3 <- list(miniextendr:::new_listeds3(4L), miniextendr:::new_listeds3(5L))
  expect_identical(miniextendr:::borrowed_list_sum_s3(s3), 9L)
})

test_that("views reach the objects", {
  a <- item(1L)
  b <- item(2L)
  objects <- miniextendr:::borrowed_list_objects(list(a, b))
  expect_identical(vapply(objects, typeof, ""), rep("externalptr", 2L))
  miniextendr:::borrowed_list_double(list(a, b))
  expect_identical(sum_of(objects), 6L)
})

test_that("references may reach into the result", {
  expect_identical(
    miniextendr:::borrowed_list_names(list(item(1L, "a"), item(2L, "b"))),
    c("a", "b")
  )
})

test_that("an empty list is an empty Vec, and NULL is None", {
  expect_identical(sum_of(list()), 0L)
  expect_identical(bump(list()), 0L)
  a <- item(1L)
  expect_identical(miniextendr:::borrowed_list_optional(list(a)), 1L)
  expect_identical(a$value(), 2L)
  expect_identical(miniextendr:::borrowed_list_optional(list()), 0L)
  expect_identical(miniextendr:::borrowed_list_optional(NULL), -1L)
  expect_error(sum_of(NULL), class = "rust_error")
})

test_that("one object twice is fine shared and a conflict exclusively", {
  a <- item(1L)
  b <- item(2L)
  expect_identical(sum_of(list(a, b, a)), 4L)
  e <- expect_error(bump(list(a, b, a)), class = "miniextendr_borrow_conflict")
  expect_match(conditionMessage(e), "(element 3)", fixed = TRUE)
  expect_error(
    miniextendr:::borrowed_list_double(list(a, a)),
    class = "miniextendr_borrow_conflict"
  )
  # Nothing ran, and nothing stays borrowed.
  expect_identical(bump(list(a, b)), 5L)
})

test_that("an object in the list and in another argument follows the single-argument rules", {
  a <- item(1L)
  b <- item(2L)
  expect_identical(miniextendr:::borrowed_list_into(a, list(b, b)), 5L)
  e <- expect_error(
    miniextendr:::borrowed_list_into(a, list(b, a)),
    class = "miniextendr_borrow_conflict"
  )
  expect_match(conditionMessage(e), "(element 2)", fixed = TRUE)
  expect_identical(a$absorb(list(b)), 7L)
  expect_error(a$absorb(list(b, a)), class = "miniextendr_borrow_conflict")
  expect_identical(a$value(), 7L)
})

test_that("the elements stay borrowed while the body runs", {
  a <- item(1L)
  b <- item(2L)
  expect_identical(sum_of(list(a, b), function() b$value()), 3L)
  expect_error(
    sum_of(list(a, b), function() bump(list(b))),
    class = "miniextendr_borrow_conflict"
  )
  expect_error(
    bump(list(a, b), function() b$value()),
    class = "miniextendr_borrow_conflict"
  )
  expect_identical(bump(list(a, b)), 5L)
})

test_that("every element of the wrong class is reported in one error", {
  a <- item(1L)
  wrong <- miniextendr:::new_listeds3(1L)
  e <- expect_error(sum_of(list(a, wrong, 1L, a, wrong)), class = "rust_error")
  expect_identical(e$param, "items")
  expect_match(conditionMessage(e), "(elements 2, 5)", fixed = TRUE)
  expect_match(conditionMessage(e), "(element 3)", fixed = TRUE)
  expect_error(sum_of(1L), class = "rust_error")
})

test_that("a released object is an error at its position", {
  a <- item(1L)
  gone <- item(2L)
  expect_identical(miniextendr:::borrowed_list_release(gone), 2L)
  e <- expect_error(sum_of(list(a, gone)), class = "rust_error")
  expect_match(conditionMessage(e), "external pointer is null", fixed = TRUE)
  expect_match(conditionMessage(e), "(element 2)", fixed = TRUE)
  expect_identical(sum_of(list(a)), 1L)
})

test_that("an exclusive list borrow detaches lazy snapshots", {
  r6 <- miniextendr:::ListedR6$new(1:3)
  before <- r6$snapshot()
  expect_identical(miniextendr:::borrowed_list_bump_r6(list(r6)), 9L)
  expect_identical(before[], 1:3)
  expect_identical(r6$snapshot()[], 2:4)
})

test_that("class-wrapped elements stay rooted for the call", {
  expect_null(miniextendr:::gc_stress_borrowed_object_list())
})

test_that("class-wrapped elements survive gctorture", {
  skip_gc_stress_if_disabled()
  a <- item(1L)
  b <- item(2L)
  for (i in seq_len(3)) {
    result <- with_gc_torture({
      total <- bump(list(a, b))
      miniextendr:::gc_stress_borrowed_object_list()
    })
    expect_null(result)
  }
  expect_identical(total, 9L)
})
