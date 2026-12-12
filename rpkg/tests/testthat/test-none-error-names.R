test_that("standalone None errors use r_name and postfix", {
  expect_error(miniextendr:::none_named_main(), "`none_named_main()` returned no value", fixed = TRUE)
  expect_error(miniextendr:::none_postfix_main_entry(), "`none_postfix_main_entry()` returned no value", fixed = TRUE)
  # Renaming changes diagnostics only; scalar Option returns still use NA.
  expect_identical(miniextendr:::none_named_scalar(), NA_integer_)
})

test_that("inherent None errors use the R member name", {
  lookup <- miniextendr:::NoneNameLookup$new()
  expect_error(lookup$find_value(), "`find_value()` returned no value", fixed = TRUE)
  expect_error(lookup$find_entry(), "`find_entry()` returned no value", fixed = TRUE)
})

test_that("None errors name the public S4 generic and renamed class static", {
  x <- miniextendr:::MissingLookup()
  for (call in alist(s4_find_missing_value(x), MissingLookup_unavailable(),
                     MissingLookup_MissingMethod_no_result())) {
    err <- expect_error(eval(call), class = "rust_error")
    expect_identical(err$kind, "none_err")
    expect_equal(conditionCall(err), call)
    expect_identical(conditionMessage(err),
                     paste0("`", as.character(call[[1L]]), "()` returned no value"))
  }
})

test_that("a generic and its shortcut name the entry that was called", {
  x <- miniextendr:::NoneNameS7()
  for (call in alist(absent_entry(x), NoneNameS7_absent_entry(x))) {
    err <- expect_error(eval(call), class = "rust_error")
    expect_identical(err$kind, "none_err")
    expect_equal(conditionCall(err), call)
    expect_identical(conditionMessage(err),
                     paste0("`", as.character(call[[1L]]), "()` returned no value"))
  }
})

test_that("S3 dispatch, R6 methods and vctrs statics use their public names", {
  # A lookup inside the namespace can also find an unregistered method.
  expect_true(is.function(getS3method("as.integer", "NoneNameS3",
                                      optional = TRUE, envir = globalenv())))
  x <- miniextendr:::NoneNameS3$new()
  # A lookup inside the package can find the method even if it is unregistered.
  expect_false(is.null(getS3method("as.integer", "NoneNameS3", optional = TRUE, envir = globalenv())))
  expect_error(as.integer(x), "`as.integer()` returned no value", fixed = TRUE)
  r6 <- miniextendr:::NoneNameR6$new()
  expect_error(r6$unavailable(), "`unavailable()` returned no value", fixed = TRUE)
  expect_error(miniextendr:::nonenamevctrs_unavailable(),
               "`nonenamevctrs_unavailable()` returned no value", fixed = TRUE)
})

test_that("a replacement names its setter and a direct native call keeps its fallback", {
  native <- miniextendr:::C_miniextendr_NoneNameS4__unavailable
  for (call in alist(names(x) <- value, .Call(native, NULL), (function() NULL)())) {
    tagged <- .Call(native, call)
    err <- expect_error(miniextendr:::.miniextendr_raise_condition(tagged, NULL), class = "rust_error")
    name <- if (identical(call[[1L]], quote(`<-`))) "names<-" else "unavailable"
    expect_identical(conditionMessage(err), paste0("`", name, "()` returned no value"))
    expect_identical(conditionCall(err), call)
  }
})
