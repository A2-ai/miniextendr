# Every `as.<class>()` target, in the attribute form (`CoerceTargets`) and in the
# trait form (`CoerceTargetsByTrait`). R's own generics dispatch on the class of
# the pointer.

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
  expect_identical(as.data.frame(x), data.frame(days = 2L, hours = 48L))
  expect_identical(as.list(x), list(2L, 48L))
  expect_identical(as.integer(x), 2L)
  expect_identical(as.array(x), array(c(2L, 48L), c(1L, 1L, 2L)))
  expect_identical(stats::as.ts(x), stats::ts(c(2, 48)))
})

# as_tibble() and as.data.table() are generics of packages that this one only
# suggests, so R registers the methods when those packages load.
test_that("generics of suggested packages reach their methods", {
  skip_if_not_installed("tibble")
  expect_identical(tibble::as_tibble(x), tibble::tibble(days = 2L, hours = 48L))
  skip_if_not_installed("data.table")
  as_data_table <- getExportedValue("data.table", "as.data.table")
  expect_s3_class(as_data_table(x), "data.table")
  expect_identical(as.list(as_data_table(x)), list(days = 2L, hours = 48L))
  expect_identical(as_data_table(CoerceTargetsByTrait$new(2L)), as_data_table(x))
})

test_that("every trait writes the method of its target", {
  y <- CoerceTargetsByTrait$new(2L)
  for (generic in c(
    "as.data.frame", "as.list", "as.character", "as.double", "as.numeric", "as.integer",
    "as.logical", "as.matrix", "as.array", "as.vector", "as.Date", "as.POSIXct",
    "as.complex", "as.raw"
  )) {
    convert <- getExportedValue("base", generic)
    expect_identical(convert(y), convert(x), info = generic)
  }
  expect_identical(as.environment(y)$days, 2L)
  expect_identical(as.function(y)(40L), 42L)
  expect_identical(stats::as.ts(y), stats::as.ts(x))
  skip_if_not_installed("tibble")
  expect_identical(tibble::as_tibble(y), tibble::as_tibble(x))
})

test_that("the package loads without the packages of its lazy generics", {
  skip_on_cran()
  skip_if_not_installed("callr")
  lib <- dirname(getNamespaceInfo("miniextendr", "path"))
  skip_if_not(file.exists(file.path(lib, "miniextendr", "Meta", "package.rds")))
  loaded <- callr::r(function(lib) {
    loadNamespace("miniextendr", lib.loc = c(lib, .libPaths()))
    c("tibble", "data.table") %in% loadedNamespaces()
  }, list(lib), env = c(callr::rcmd_safe_env(), R_DEFAULT_PACKAGES = "NULL"))
  expect_identical(loaded, c(FALSE, FALSE))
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
