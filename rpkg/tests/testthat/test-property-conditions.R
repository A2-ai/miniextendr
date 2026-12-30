# Class lambdas raise what the Rust side refuses (#1675).

test_that("an S7 integer property takes an integer and refuses everything else", {
  ns <- asNamespace("miniextendr")
  g <- ns$S7Gauge(10L)
  g@level <- 3L
  expect_identical(g@level, 3L)
  # S7 calls the setter without checking the class, so the refusal is the
  # setter's: before #1675 each of these left the level at 3 without a word.
  for (value in list(4, 3.5, "4", NA, NA_integer_, 1:2)) {
    err <- tryCatch(g@level <- value, error = identity)
    expect_s3_class(err, "rust_error")
    expect_match(conditionMessage(err), "^'value' must be a single integer: ")
    expect_identical(err$param, "value")
    expect_identical(g@level, 3L)
  }
})

test_that("an S7 property getter raises its Err instead of returning it", {
  ns <- asNamespace("miniextendr")
  g <- ns$S7Gauge(2L)
  expect_identical(g@checked, 2L)
  g@level <- -1L
  expect_error(g@checked, "level -1 is negative", class = "rust_error")
})

test_that("an R6 deep_clone handler's Err is raised, not stored in the clone", {
  ns <- asNamespace("miniextendr")
  ok <- ns$R6CloneRefusal$new(4L)
  expect_identical(ok$clone(deep = TRUE)$value(), 4L)
  refused <- ns$R6CloneRefusal$new(-4L)
  expect_error(refused$clone(deep = TRUE), "value -4 is not cloned", class = "rust_error")
})

test_that("an S7 setter's return type decides which copies change", {
  a <- S7Steps(c("x", "y"))
  b <- a
  b@steps <- "shared"
  expect_identical(a@steps, "shared")

  b@own_steps <- c("p", "q")
  expect_identical(b@own_steps, c("p", "q"))
  expect_identical(b@steps, c("p", "q"))
  expect_identical(a@steps, "shared")
  expect_false(identical(a@.ptr, b@.ptr))
  expect_s3_class(b, class(a), exact = TRUE)

  expect_error(b@own_steps <- letters, "at most three steps")
  expect_identical(b@steps, c("p", "q"))
})

test_that("an S7 validator refuses a value in the constructor and before the setter", {
  expect_error(S7Steps(character()), "steps must not be empty")
  x <- S7Steps("x")
  expect_error(x@steps <- character(), "steps must not be empty")
  expect_identical(x@steps, "x")
  x@steps <- "y"
  expect_identical(x@steps, "y")
})

test_that("s7(field_syntax) reads and writes the properties like list fields", {
  x <- S7Fields("a", 2L)
  expect_identical(class(x), c("miniextendr::S7Fields", "S7_object"))
  expect_identical(names(x), c("label", "size"))
  expect_identical(x$label, "a")
  expect_identical(x[["size"]], 2L)
  expect_identical(x[[1]], "a")
  expect_identical(as.list(x), list(label = "a", size = 2L))
  expect_identical(utils::.DollarNames(x, "^s"), "size")
  expect_identical(utils::.AtNames(x, ""), c("label", "size"))

  y <- x
  y$label <- "b"
  y[["label"]] <- paste0(y$label, "c")
  expect_identical(c(x$label, y$label), c("a", "bc"))
  expect_error(y$size <- 3L, "read-only")

  err <- expect_error(x$lab, class = "miniextendr_no_field")
  expect_identical(
    conditionMessage(err),
    "`lab` is not a field of `S7Fields`; its fields are `label`, `size`"
  )
  expect_identical(conditionCall(err), quote(x$lab))
  for (i in list(".ptr", 3, 0, 1.5, NA, NULL, c("label", "size"))) {
    expect_error(x[[i]], class = "miniextendr_no_field")
    expect_error(x[[i]] <- 1, class = "miniextendr_no_field")
  }
  expect_error(x[["label", "size"]])
  expect_no_warning(try(x[[c]], silent = TRUE))
})

test_that("s7(field_syntax) covers unexported classes, r_data fields and subclasses", {
  # In declaration order.
  steps <- S7Steps("x")
  expect_identical(names(steps), c("steps", "own_steps"))
  expect_identical(steps[[1]], "x")
  expect_error(steps$steps <- character(), "steps must not be empty")

  slots <- S7Slots(2L)
  expect_identical(names(slots), c("double_width", "width"))
  slots$width <- 5L
  expect_identical(slots$double_width, 10L)

  Tagged <- S7::new_class("Tagged",
    parent = S7Fields, properties = list(tag = S7::class_character),
    constructor = function(tag) S7::new_object(S7Fields("a", 2L), tag = tag)
  )
  x <- Tagged("t")
  expect_identical(names(x), c("label", "size", "tag"))
  x$tag <- "u"
  expect_identical(as.list(x), list(label = "a", size = 2L, tag = "u"))
  expect_error(x$nope, "`nope` is not a field of `Tagged`")
})

test_that("s7(unqualified_class) gives the class attribute its short name", {
  p <- S7Unqualified(1)
  expect_identical(class(p), c("S7Unqualified", "S7_object"))
  expect_true(inherits(p, "S7Unqualified"))
  expect_identical(p$x, 1)
  describe <- function(x) UseMethod("describe")
  describe.S7Unqualified <- function(x) "a point"
  expect_identical(describe(p), "a point")
})
