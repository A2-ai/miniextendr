# vctrs classes whose `base`, `kind` and `ptype` come from the Rust type.

skip_if_no_vctrs <- function() {
  skip_if_not("vctrs" %in% miniextendr::miniextendr_enabled_features(), "vctrs feature not enabled")
  skip_if_not_installed("vctrs")
}

# With `base` left out, the R code used to assume doubles. The object itself was
# fine, and the first combine raised an internal vctrs error:
# "`proxy` of type `double` incompatible with `value` proxy of type `integer`".
integer_classes <- list(
  derive = list(make = function(x) new_typed_count(x), class = "typed_count"),
  "impl block" = list(make = function(x) new_typedtally(x), class = "TypedTally")
)
for (form in names(integer_classes)) {
  local({
    make <- integer_classes[[form]]$make
    class <- integer_classes[[form]]$class

    test_that(paste("c() combines an integer class without `base`:", form), {
      skip_if_no_vctrs()
      x <- make(1:3)
      combined <- c(x, x)
      expect_s3_class(combined, class)
      expect_identical(vctrs::vec_data(combined), c(1:3, 1:3))
    })

    test_that(paste("vec_rbind() combines an integer class without `base`:", form), {
      skip_if_no_vctrs()
      x <- make(1:3)
      rows <- vctrs::vec_rbind(vctrs::data_frame(n = x), vctrs::data_frame(n = x))
      expect_s3_class(rows$n, class)
      expect_identical(vctrs::vec_data(rows$n), c(1:3, 1:3))
    })

    test_that(paste("the common type of an integer class is an integer:", form), {
      skip_if_no_vctrs()
      x <- make(1:3)
      expect_identical(typeof(vctrs::vec_ptype_common(x, x)), "integer")
    })
  })
}

test_that("a second impl block takes the base from the one with the constructor", {
  skip_if_no_vctrs()
  expect_identical(vctrs::vec_ptype_abbr(new_typedtally(1L)), "tly")
  expect_identical(typedtally_total(c(1L, 5L)), 6L)
})

# region: list_of

# What `vctrs::list_of()` itself builds, with the class of ours.
list_of_as <- function(x, class, ptype) {
  vctrs::new_list_of(x, ptype = ptype, class = class)
}

test_that("a list of vectors is a list_of with their prototype", {
  skip_if_no_vctrs()
  elements <- list(1:3, 4L, integer())
  x <- new_typed_lists(elements)
  expect_identical(x, list_of_as(elements, "typed_lists", integer()))
  x[[2]] <- 1:3
  expect_identical(x[[2]], 1:3)
  expect_error(x[[1]] <- "a", class = "vctrs_error_incompatible_type")

  combined <- c(x, x)
  expect_s3_class(combined, class(x), exact = TRUE)
  expect_identical(lengths(unclass(combined)), c(3L, 3L, 0L, 3L, 3L, 0L))
  expect_identical(attr(x[1:2], "ptype"), integer())
})

test_that("an empty list_of keeps its prototype", {
  skip_if_no_vctrs()
  x <- new_typed_lists(list())
  expect_identical(x, list_of_as(list(), "typed_lists", integer()))
  expect_identical(attr(c(x, new_typed_lists(list(1:2))), "ptype"), integer())
})

test_that("an impl block's list_of has the prototype of its elements", {
  skip_if_no_vctrs()
  x <- new_typedrows(list(1:3, 4L))
  expect_identical(x, list_of_as(list(1:3, 4L), "TypedRows", integer()))
  expect_identical(attr(c(x, x), "ptype"), integer())
  x[[2]] <- 1:3
  expect_identical(x[[2]], 1:3)
})

test_that("a written prototype is evaluated in the package namespace", {
  skip_if_no_vctrs()
  days <- as.Date(c("2026-01-01", "2026-01-02"))
  x <- new_typed_dates(list(days, days[1]))
  expect_identical(attr(x, "ptype"), vctrs::new_date())
  expect_identical(attr(new_typed_dates(list()), "ptype"), vctrs::new_date())
  x[[2]] <- days
  expect_identical(x[[2]], days)
  expect_identical(attr(x[1], "ptype"), vctrs::new_date())
})
# endregion

# region: records

test_that("several fields are a record without `base = \"record\"`", {
  skip_if_no_vctrs()
  x <- new_typed_span(c(1L, 5L), c("a", NA))
  expect_s3_class(x, c("typed_span", "vctrs_rcrd", "vctrs_vctr"), exact = TRUE)
  # The skipped field stays in Rust.
  expect_identical(vctrs::fields(x), c("from", "label"))
  expect_identical(format(x), c("1/a", "5/NA"))
  combined <- c(x, x[2])
  expect_identical(vctrs::field(combined, "from"), c(1L, 5L, 5L))
  expect_identical(vctrs::vec_equal(combined[2], combined[3], na_equal = TRUE), TRUE)
})

test_that("a constructor that returns a struct of fields makes a record", {
  skip_if_no_vctrs()
  x <- new_typedfraction(1:2, 3:4)
  expect_identical(x, vctrs::new_rcrd(list(n = 1:2, d = 3:4), class = "TypedFraction"))
})
# endregion

# region: complex

test_that("a complex class combines, subsets and casts", {
  skip_if_no_vctrs()
  z <- c(1+2i, NA, -0.5i)
  for (make in list(new_typed_wave, new_wrote_wave, new_typedsignal)) {
    x <- make(z)
    expect_identical(vctrs::vec_data(x), z)
    combined <- c(x, x)
    expect_s3_class(combined, class(x), exact = TRUE)
    expect_identical(vctrs::vec_data(combined), c(z, z))
    expect_identical(vctrs::vec_data(x[c(3, 1)]), z[c(3, 1)])
    expect_s3_class(x[1], class(x), exact = TRUE)
    expect_identical(vctrs::vec_cast(x, x), x)
    expect_identical(typeof(vctrs::vec_ptype(c(x, make(complex())))), "complex")
  }
})

test_that("a complex class casts to and from complex and has arithmetic", {
  skip_if_no_vctrs()
  z <- c(1+2i, 3i)
  for (make in list(new_typed_wave, new_wrote_wave)) {
    x <- make(z)
    expect_identical(vctrs::vec_cast(x, complex()), z)
    expect_identical(vctrs::vec_cast(z, x), x)
    expect_identical(c(x, 5+0i), make(c(z, 5+0i)))
    expect_identical(x + x, make(2 * z))
  }
})
# endregion
