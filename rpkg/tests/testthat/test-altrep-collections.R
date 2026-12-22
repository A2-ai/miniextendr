# Standard collections as ALTREP: the same R value as the eager conversion,
# read on demand.

is_altrep <- function(x) miniextendr:::unsafe_C_altrep_sexp_is_altrep(x)

# region: Vectors

test_that("each collection keeps its own order", {
  values <- c(5L, 99L, -12L, 7L, 9L, 3L)
  heap <- miniextendr:::altrep_heap(values)
  expect_true(is_altrep(heap))
  # The heap's backing order: the largest first, the rest not sorted.
  expect_identical(heap, miniextendr:::eager_heap(values))
  expect_identical(heap[1], 99L)

  words <- c("b", NA, "a", "b")
  expect_identical(miniextendr:::altrep_linked_list(words), words)

  levels <- c("Clubs", "Hearts", "Spades")
  input <- factor(c("Spades", "Clubs", "Spades"), levels = levels)
  suits <- miniextendr:::altrep_tree_set(input)
  expected <- factor(c("Clubs", "Spades"), levels = levels)
  expect_identical(suits, expected)
  expect_identical(miniextendr:::altrep_suits(input[1:2]), expected)

  expect_setequal(miniextendr:::altrep_hash_set(c("x", "y", "x")), c("x", "y"))
})

test_that("empty collections make empty vectors", {
  expect_identical(miniextendr:::altrep_heap(integer()), integer())
  expect_identical(miniextendr:::altrep_linked_list(character()), character())
  expect_identical(miniextendr:::altrep_hash_set(character()), character())
  expect_identical(
    miniextendr:::altrep_tree_list(character()),
    miniextendr:::eager_tree_list(character())
  )
  expect_identical(
    miniextendr:::altrep_named_counts(0L),
    miniextendr:::eager_named_counts(0L)
  )
})

# endregion

# region: Names

test_that("a map's names are their own lazy vector, in step with the values", {
  x <- miniextendr:::altrep_named_counts(100L)
  expect_true(is_altrep(names(x)))
  expect_identical(x, miniextendr:::eager_named_counts(100L))
  expect_identical(x[["name-000000042"]], 42L)

  y <- x
  names(y)[2] <- "new"
  y[1] <- NA
  expect_identical(x, miniextendr:::eager_named_counts(100L))
  expect_identical(y[1:2], c("name-000000001" = NA, new = 2L))
  expect_identical(unserialize(serialize(y, NULL)), y)
})

test_that("a derived map field is a named vector over its struct", {
  x <- miniextendr:::altrep_prices(c("pear", "fig"), c(1.5, 2.5))
  expect_true(is_altrep(x))
  expect_true(is_altrep(names(x)))
  expect_identical(x, c(fig = 2.5, pear = 1.5))
  y <- x
  y["fig"] <- 100
  y[2:1] <- y
  expect_identical(y, c(fig = 1.5, pear = 100))
  expect_identical(x, c(fig = 2.5, pear = 1.5))
  expect_identical(miniextendr:::altrep_prices_source(x), "4 EUR")
})

# endregion

# region: Named lists

test_that("a lazy named list is the eager list", {
  names <- c("gamma", "alpha", "beta")
  x <- miniextendr:::altrep_tree_list(names)
  expect_true(is_altrep(x))
  expect_true(is_altrep(names(x)))
  expect_identical(x$beta, 1:3)
  expect_identical(x, miniextendr:::eager_tree_list(names))
  expect_identical(unserialize(serialize(x, NULL)), x)

  hashed <- miniextendr:::altrep_hash_list(names)
  expect_identical(hashed[names], list(gamma = 1L, alpha = 1:2, beta = 1:3))
})

test_that("edits, aliases and overlapping replacement act on R's values", {
  names <- sprintf("k%03d", 1:80) # past 64, R may wrap a vector it copies
  eager <- miniextendr:::eager_tree_list(names)
  x <- miniextendr:::altrep_tree_list(names)
  x[[2]] <- "edited"
  x["k003"] <- list(NULL)
  expected <- eager
  expected[[2]] <- "edited"
  expected["k003"] <- list(NULL)
  expect_identical(x, expected)

  y <- x
  y[rev(seq_along(y))] <- y
  names(y)[1] <- "first"
  expect_identical(x, expected)
  expect_identical(unname(unclass(y)), rev(unname(expected)))
  expect_identical(names(y)[1:2], c("first", "k002"))

  x$k001 <- NULL
  expected$k001 <- NULL
  expect_identical(x, expected)
})

test_that("NULL children and lapply over a large list", {
  x <- miniextendr:::altrep_large_list(5000L)
  expect_null(x[[10]])
  expect_null(x[[10]])
  expect_identical(x[[5000 - 1]], c(4999L, -4999L))
  expect_identical(sum(vapply(x, is.null, logical(1))), 500L)
})

test_that("a value that fails to convert raises its condition on every read", {
  x <- miniextendr:::altrep_checked_list(c(3L, -1L))
  first <- expect_error(x[[2]], class = "miniextendr_error_negative")
  gc()
  second <- expect_error(x[[2]], class = "miniextendr_error_negative")
  expect_identical(conditionMessage(second), conditionMessage(first))
  expect_match(conditionMessage(first), "the value is negative", fixed = TRUE)
  expect_identical(x[["v1"]], 3L)

  # A subset that never requests the failed child can still be saved.
  expect_identical(unserialize(serialize(x[1L], NULL)), list(v1 = 3L))
})

test_that("a map of R objects converts during the call", {
  x <- miniextendr:::altrep_borrowed_list(as.list(1:3))
  gc()
  expect_false(is_altrep(x))
  expect_true(is_altrep(names(x)))
  expect_identical(x, list(copy = as.list(1:3), x = as.list(1:3)))
})

# endregion

# region: Garbage collection

expect_stressed_collections <- function(result) {
  list <- miniextendr:::altrep_large_list(12L)
  list[[2]] <- c("pear", "fig")
  expect_identical(result[[1]], list)
  expect_identical(result[[2]], list)
  expect_identical(result[[3]], c(3L, -3L))
  expect_identical(result[[4]], miniextendr:::eager_named_counts(3L))
  expect_identical(result[[5]], c(fig = 2.5, pear = 1.5))
  expect_identical(as.character(result[[6]]), c("Clubs", "Spades"))
}

test_that("gc_stress_altrep_collections returns the values it made", {
  expect_stressed_collections(miniextendr:::gc_stress_altrep_collections())
})

test_that("lazy collections survive gctorture", {
  skip_gc_stress_if_disabled()
  expect_stressed_collections(with_gc_torture(miniextendr:::gc_stress_altrep_collections()))
  names <- c("gamma", "alpha", "beta")
  x <- with_gc_torture({
    x <- miniextendr:::altrep_tree_list(names)
    x[[2]] <- x[[3]]
    names(x)[1] <- "first"
    x
  })
  expect_identical(x, list(first = 1:2, beta = 1L, gamma = 1L))
  values <- list(1:3, "b")
  borrowed <- with_gc_torture(miniextendr:::altrep_borrowed_list(values))
  expect_identical(borrowed, list(copy = list(1:3, "b"), x = values))
  failed <- with_gc_torture({
    x <- miniextendr:::altrep_checked_list(c(3L, -1L))
    tryCatch(x[[2]], error = identity)
    tryCatch(x[[2]], error = identity)
  })
  expect_s3_class(failed, "miniextendr_error_negative")
})

# endregion

test_that("a regular frame can mix lazy row fields with ordinary columns", {
  x <- miniextendr:::altrep_row_frame(FALSE)
  expect_identical(class(x), "data.frame")
  expect_true(all(vapply(x[1:4], is_altrep, logical(1))))
  ref <- data.frame(id = 1:3, score = c(-2147483648, NA_real_, 5),
                    label = c("first", NA, "last"),
                    suit = factor(c("Hearts", NA, "Clubs"), levels = c("Clubs", "Hearts", "Spades")),
                    known = rep(TRUE, 3))
  other <- x
  other$id[3:1] <- other$id
  other$label[2] <- "middle"
  other$suit[1] <- "Spades"
  expect_identical(x, ref)
  ref$id <- 3:1
  ref$label[2] <- "middle"
  ref$suit[1] <- "Spades"
  expect_identical(other, ref)
  expect_identical(unserialize(serialize(other, NULL)), ref)
  labels <- x$label
  rm(x, other)
  gc()
  expect_identical(labels, c("first", NA, "last"))
  empty <- miniextendr:::altrep_row_frame(TRUE)
  expect_identical(dim(empty), c(0L, 5L))
  expect_identical(levels(empty$suit), levels(ref$suit))
  expect_type(empty$score, "integer")
})

test_that("a projected field survives collection without its frame", {
  skip_gc_stress_if_disabled()
  expect_identical(with_gc_torture(miniextendr:::gc_stress_altrep_row_frame()),
                   c("first", NA, "last"))
})
