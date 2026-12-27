# `s3(generic = "format", print)`. Fixtures: src/rust/s3_print_tests.rs.

test_that("a format method with `print` is the print method too", {
  x <- structure(list(1, 2), class = "mx_receipt")
  expect_identical(format(x), c("A receipt", "2 entries"))
  expect_identical(capture.output(value <- withVisible(print(x))), format(x))
  expect_identical(value, list(value = x, visible = FALSE))
})

test_that("a class's print method shows its format method", {
  counter <- new_printedcounter(3L)
  shown <- capture.output(value <- withVisible(print(counter)))
  expect_identical(shown, "<counter at 3>")
  expect_false(value$visible)
})

test_that("print uses the format method of a subclass", {
  registerS3method("format", "mx_receipt_child", function(x, ...) "a child")
  x <- structure(list(), class = c("mx_receipt_child", "mx_receipt"))
  expect_output(print(x), "^a child$")
})

test_that("noexport registers neither method", {
  registered <- baseenv()[[".__S3MethodsTable__."]]
  expect_true(exists("print.mx_receipt", envir = registered, inherits = FALSE))
  expect_false(exists("print.mx_receipt_hidden", envir = registered, inherits = FALSE))
  hidden <- miniextendr:::print.mx_receipt_hidden
  expect_true(is.function(hidden))
})
