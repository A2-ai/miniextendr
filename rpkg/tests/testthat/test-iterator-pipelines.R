test_that("lazy character matrices and lists preserve aliases, NA and NULL", {
  m <- miniextendr:::rvector_lazy_labels()
  children <- miniextendr:::rvector_lazy_children()
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(m))
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(children))
  expect_identical(dim(m), c(2L, 10L))
  expect_identical(m[2, 1], NA_character_)
  expect_null(children[[2]])
  expect_identical(m[1, 10], "α18")
  expect_identical(children[[19]], 18L)
  alias <- m
  other <- children
  m[1, 1] <- "edit"
  children[[1]] <- 123L
  expect_identical(alias[1, 1], "α0")
  expect_identical(other[[1]], 0L)
  expect_identical(m[1, 1], "edit")
  expect_identical(children[[1]], 123L)
  path <- tempfile(fileext = ".rds")
  saveRDS(list(alias, other), path)
  expect_identical(readRDS(path), list(
    matrix(replace(paste0("α", 0:19), 2L, NA_character_), 2L),
    replace(as.list(0:19), 2L, list(NULL))
  ))
})

test_that("lazy item failures do not replace values or stop later reads", {
  x <- miniextendr:::rvector_lazy_errors()
  expect_identical(x[[3L]], 3)
  expect_error(x[[2L]], "invalid second")
  expect_error(miniextendr:::rvector_copy(x, 0L, 4L), "invalid second")
  expect_error(miniextendr:::rvector_copy(x, 0L, 4L), "invalid fourth")
  expect_identical(x[[1L]], 1)
})

test_that("the iterator sidecar traces text and list children through growth", {
  skip_gc_stress_if_disabled()
  expect_null(with_gc_torture(miniextendr:::gc_stress_rvector_lazy_children()))
})
