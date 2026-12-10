# region: rooted iterator list cache (#2054)

test_that("list iterators root their caches through copy and restoration", {
  expected <- lapply(0:7, function(i) if (i == 2L) NULL else c(i, i + 10L))
  expect_identical(miniextendr:::gc_stress_altrep_list_iterator(), expected)
})

test_that("list iterator caches survive gctorture", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  expected <- lapply(0:7, function(i) if (i == 2L) NULL else c(i, i + 10L))
  expect_identical(miniextendr:::gc_stress_altrep_list_iterator(), expected)
})

check_altrep_list_writes <- function() {
  lists <- miniextendr:::gc_stress_altrep_list_writes()
  sequence <- lapply(1:6, seq_len)
  sequence[[3L]] <- 99L
  sequence[[5L]] <- "four"
  cache <- lapply(0:7, function(i) if (i == 2L) NULL else c(i, i + 10L))
  cache[[2L]] <- "written"
  copy <- cache
  copy[[1L]] <- -1L
  expect_identical(lists, list(sequence, cache, copy))
}

test_that("derive lists keep R's writes", {
  check_altrep_list_writes()
})

test_that("derive list writes survive gctorture", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  check_altrep_list_writes()
})

# endregion

test_that("tuple container rows retain all children under gctorture", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  rows <- miniextendr:::gc_stress_tuple_containers()
  expected <- lapply(0:15, function(i) {
    if (i %% 4L == 0L) NULL else list(i, paste0("row-", i), c(i, i + 1L))
  })
  expect_identical(rows, expected)
})

test_that("rooted list borrows retain transient ALTREP elements", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  expect_null(miniextendr:::gc_stress_rooted_list_borrows())
})

test_that("RArray::new keeps its payload rooted while it sets the dims", {
  expected <- matrix(c(0, 1, 2, 3, 4, 5, 6, 7, NA, NA, NA, NA), 4L, 3L)
  expect_identical(miniextendr:::gc_stress_rarray_new(), expected)
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  for (i in seq_len(10L)) {
    expect_identical(miniextendr:::gc_stress_rarray_new(), expected)
  }
})

# The region reader delivers offsets 5 and 6, then base::stop() signals an
# error at offset 7. The single-cell reader requests offset 7 directly.
matrix_provider_recovery <- function(column) {
  x <- miniextendr:::rarray_region_matrix(FALSE, signal = TRUE)
  before <- miniextendr:::quoted_sentinel_drops()
  caught <- tryCatch(miniextendr:::rarray_guarded_read(x, column), error = identity)
  drops <- miniextendr:::quoted_sentinel_drops() - before
  retried <- miniextendr:::rarray_guarded_read(x, column)
  list(caught = caught, drops = drops, retried = retried)
}

check_matrix_provider_recovery <- function(results) {
  expected <- errorCondition("matrix provider read failed", class = "matrix_provider_error", offset = 7L)
  expect_identical(results[[1L]], list(caught = expected, drops = 1L, retried = c(5, 6, 7, 8, 9)))
  expect_identical(results[[2L]], list(caught = expected, drops = 1L, retried = 7))
}

test_that("an R provider condition unwinds matrix readers and the next read succeeds", {
  check_matrix_provider_recovery(lapply(c(TRUE, FALSE), matrix_provider_recovery))
})

test_that("matrix readers unwind R provider conditions and recover under gctorture", {
  skip_gc_stress_if_disabled()
  previous_gc_step <- gctorture2(1L)
  on.exit(gctorture2(previous_gc_step), add = TRUE)
  results <- lapply(c(TRUE, FALSE), matrix_provider_recovery)
  gctorture2(previous_gc_step)
  check_matrix_provider_recovery(results)
})
