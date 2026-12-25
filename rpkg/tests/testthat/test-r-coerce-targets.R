# Every `as.<class>()` target that test-r-coerce.R leaves out. R's own generics
# dispatch on the class of the pointer.

x <- CoerceTargets$new(2L)

test_that("each as.<class>() generic reaches its method", {
  expect_identical(as.logical(x), TRUE)
  expect_identical(as.logical(CoerceTargets$new(0L)), FALSE)
  expect_identical(as.double(x), c(2, 48))
  # as.numeric() dispatches as as.double().
  expect_identical(as.numeric(x), c(2, 48))
  expect_identical(as.character(x), "2 days")
  expect_identical(as.matrix(x), matrix(c(2L, 48L), nrow = 1))
  expect_identical(as.vector(x), c(2L, 48L))
  expect_identical(as.Date(x), as.Date("1970-01-03"))
  expect_equal(as.POSIXct(x), as.POSIXct("1970-01-03", tz = "UTC"), ignore_attr = "tzone")
  expect_identical(as.complex(x), complex(real = 2, imaginary = 48))
  expect_identical(as.raw(x), as.raw(2))
  expect_identical(as.environment(x)$days, 2L)
  expect_identical(as.function(x)(40L), 42L)
})

test_that("base R's as.factor() never looks for a method", {
  # It is not a generic, so nothing dispatches to the generated method.
  expect_error(as.factor(x))
  expect_identical(as.character(miniextendr:::as.factor.CoerceTargets(x)), "Sat")
})

test_that("a method's error reaches the caller of the generic", {
  err <- tryCatch(as.raw(CoerceTargets$new(300L)), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(conditionMessage(err), "precision loss: 300 doesn't fit in a byte")
})

test_that("each target implements its RCoerce* trait", {
  expect_identical(coerce_target_through_trait(x, "logical"), TRUE)
  expect_identical(coerce_target_through_trait(x, "double"), c(2, 48))
  expect_identical(coerce_target_through_trait(x, "matrix"), as.matrix(x))
  expect_identical(coerce_target_through_trait(x, "vector"), c(2L, 48L))
  expect_identical(
    coerce_target_through_trait(x, "factor"),
    factor("Sat", levels = c("Thu", "Fri", "Sat", "Sun", "Mon", "Tue", "Wed"))
  )
  expect_identical(coerce_target_through_trait(x, "Date"), as.Date("1970-01-03"))
  expect_identical(coerce_target_through_trait(x, "POSIXct"), as.POSIXct(x))
  expect_identical(coerce_target_through_trait(x, "complex"), as.complex(x))
  expect_identical(coerce_target_through_trait(x, "raw"), as.raw(2))
  expect_identical(coerce_target_through_trait(x, "environment")$days, 2L)
  expect_identical(coerce_target_through_trait(x, "function")(40L), 42L)
  expect_error(
    coerce_target_through_trait(x, "ts"),
    "cannot coerce CoerceTargets to that class"
  )
})
