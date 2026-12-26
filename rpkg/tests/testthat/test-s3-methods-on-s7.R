# S3 methods of S7 classes (#3031). The class attribute of an S7 object is
# `miniextendr::S3OnS7`, so the wrappers register each S3 method under that name
# too. Fixtures in src/rust/s3_methods_on_s7_tests.rs.

ns <- asNamespace("miniextendr")
x <- S3OnS7(3)

test_that("an s3 trait impl on an S7 class dispatches", {
  expect_identical(class(x), c("miniextendr::S3OnS7", "S7_object"))
  expect_identical(s3_on_s7_describe(x), "3 metres")
  expect_identical(base::format(x), "3 m")
})

test_that("a trait method for a suggested package's generic dispatches", {
  skip_if_not_installed("generics")
  expect_identical(generics::tidy(x), 3)
})

test_that("a trait method on an S7 generic takes the class", {
  expect_s3_class(s3_on_s7_measure, "S7_generic")
  expect_identical(s3_on_s7_measure(x), 3)
  expect_identical(s3_on_s7_measure(MeasuresInS7(3)), 6)
})

test_that("functions with s3(generic, class) dispatch for an S7 class", {
  expect_identical(summary(x), 3)
  expect_output(print(x), "<3 metres>", fixed = TRUE)
  expect_identical(x$metres, 3)
  expect_identical(x$feet, NA_real_)
  expect_identical(toString(x), "3")
  # `noexport`: a function of the package only.
  expect_identical(length.S3OnS7(x), 42L)
  expect_false(identical(length(x), 42L))
})

test_that("an S7 subclass inherits the S3 methods, and its own win", {
  child_class <- S7::new_class("S3OnS7Child", parent = S3OnS7, package = "miniextendr")
  child <- child_class(.ptr = x@.ptr)
  expect_identical(s3_on_s7_describe(child), "3 metres")
  expect_identical(base::format(child), "3 m")
  expect_identical(summary(child), 3)
  registerS3method(
    "format", "miniextendr::S3OnS7Child", function(x, ...) "child",
    envir = asNamespace("base")
  )
  expect_identical(base::format(child), "child")
  expect_identical(base::format(x), "3 m")

  equal_child <- S7::new_class("AllEqS7Child", parent = AllEqS7, package = "miniextendr")
  a <- equal_child(.ptr = AllEqS7(1)@.ptr)
  expect_true(all.equal(a, equal_child(.ptr = AllEqS7(1)@.ptr)))
  expect_match(all.equal(a, equal_child(.ptr = AllEqS7(2)@.ptr)), "values")
})

test_that("the class's R name and noexport hold", {
  expect_identical(s3_on_s7_say(S3OnS7Renamed(3)), "renamed, 3 metres")
  hidden <- S3OnHidden(3)
  expect_error(s3_on_s7_say(hidden), "no applicable method")
  expect_identical(s3_on_s7_say.S3OnHidden(hidden), "hidden, 3 metres")
})

test_that("each method is registered once under the full name", {
  methods <- getNamespaceInfo(ns, "S3methods")
  methods <- data.frame(generic = unlist(methods[, 1]), class = unlist(methods[, 2]))
  registered <- methods$generic[methods$class == "miniextendr::S3OnS7"]
  for (generic in c("$", "format", "print", "s3_on_s7_describe", "summary", "toString")) {
    expect_identical(sum(registered == generic), 1L, info = generic)
  }
  expect_false("length" %in% registered)
})

test_that("S3 methods of S7 classes don't need S7::methods_register()", {
  skip_on_cran()
  skip_if_not_installed("callr")
  # The installed package's library; load_all() has none.
  path <- getNamespaceInfo("miniextendr", "path")
  skip_if_not(file.exists(file.path(path, "Meta", "package.rds")))
  result <- callr::r(function(lib) {
    # What a package without that call in its .onLoad() gets.
    utils::assignInNamespace("methods_register", function(...) invisible(), "S7")
    ns <- loadNamespace("miniextendr", lib.loc = c(lib, .libPaths()))
    a <- ns$AllEqS7(1)
    list(
      all.equal(a, ns$AllEqS7(1)), is.character(all.equal(a, ns$AllEqS7(2))),
      base::format(ns$S3OnS7(3)), as.character(ns$CoerceTraitS7("Ada", 36L))
    )
  }, list(dirname(path)))
  expect_identical(result, list(TRUE, TRUE, "3 m", "Ada (36)"))
})
