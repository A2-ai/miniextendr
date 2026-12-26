# A class's parent, named by an attribute (`s7(parent = "...")`, `r6(inherit =
# "...")`) or by `RSubclass`. The children's classes come before the parents' in
# the wrappers file's order of Rust source files.

# The code of `x` with the typed class's name replaced by the other form's.
as_named <- function(x) {
  gsub("TypedParent", "NamedParent", deparse(x), fixed = TRUE)
}

test_that("an S7 class extends its parent, whichever form names it", {
  skip_if_not_installed("S7")

  for (class in list(S7NamedParent, S7TypedParent)) {
    expect_identical(class@parent, Shape)
    object <- class(2)
    expect_true(S7::S7_inherits(object, Shape))
    expect_identical(parent_form_side(object), 2)
    # A returned pointer goes through the parent's constructor too.
    doubled <- doubled_side(object)
    expect_true(S7::S7_inherits(doubled, class))
    expect_true(S7::S7_inherits(doubled, Shape))
    expect_identical(parent_form_side(doubled), 4)
  }
})

test_that("both forms give an S7 class the same code", {
  skip_if_not_installed("S7")

  expect_identical(as_named(S7TypedParent@constructor), deparse(S7NamedParent@constructor))
  expect_identical(
    as_named(environment(S7TypedParent@constructor)$.mx_parent_part),
    deparse(environment(S7NamedParent@constructor)$.mx_parent_part)
  )
})

test_that("an R6 class extends its parent, whichever form names it", {
  # R6 looks the parent up when it makes an object, so `R6Animal` can be
  # defined after these two.
  for (class in list(R6NamedParent, R6TypedParent)) {
    expect_identical(class$get_inherit(), R6Animal)
    object <- class$new("collie")
    expect_s3_class(object, "R6Animal")
    expect_identical(object$breed(), "collie")
    expect_true(is.function(object$speak))
  }
  expect_identical(as.character(R6TypedParent$inherit), as.character(R6NamedParent$inherit))
  expect_identical(
    lapply(R6TypedParent$public_methods, as_named),
    lapply(R6NamedParent$public_methods, deparse)
  )
})
