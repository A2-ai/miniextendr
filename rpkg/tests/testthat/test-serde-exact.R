# serde::Exact (#2848): values the general serde mapping refuses go through R
# and come back unchanged.

u128_max <- "340282366920938463463374607431768211455"

serde_error <- function(expr) {
  expect_error(expr, class = "miniextendr_serde_error")
}

test_that("a coordinate-keyed map with u128::MAX goes through R and back", {
  skip_if_missing_feature("serde")
  x <- serde_exact_counts()
  expect_identical(
    x,
    structure(
      list(
        keys = list(list(3L, 5L)),
        values = structure(u128_max, serde = "ints")
      ),
      serde = "map"
    )
  )
  expect_true(serde_exact_check_counts(x))
  expect_true(serde_exact_check_counts(unserialize(serialize(x, NULL))))
  expect_true(serde_exact_check_counts(list(kept = x)$kept))
})

test_that("an empty map stays empty", {
  skip_if_missing_feature("serde")
  x <- miniextendr:::serde_exact_empty_counts()
  expect_identical(miniextendr:::serde_exact_echo_counts(x), x)
  expect_false(serde_exact_check_counts(x))
})

test_that("the 128-bit extrema come back", {
  skip_if_missing_feature("serde")
  x <- miniextendr:::serde_exact_extrema()
  expect_identical(
    x,
    list(
      structure("-170141183460469231731687303715884105728", serde = "int"),
      structure("170141183460469231731687303715884105727", serde = "int"),
      structure(u128_max, serde = "int")
    )
  )
  expect_true(miniextendr:::serde_exact_check_extrema(x))
})

test_that("a one-element sequence stays a sequence", {
  skip_if_missing_feature("serde")
  echo <- miniextendr:::serde_exact_echo_integers
  small <- structure(1L, serde = "seq")
  expect_identical(echo(small), small)
  wide <- structure("3000000000", serde = "ints")
  expect_identical(echo(wide), wide)
  # Without its attribute the value is a scalar, not a sequence.
  serde_error(echo(1L))
  serde_error(echo(as.vector(wide)))
})

test_that("malformed encodings are serde errors on the argument", {
  skip_if_missing_feature("serde")
  echo <- miniextendr:::serde_exact_echo_integers
  for (digits in c("", "1.5", "12x")) {
    e <- serde_error(echo(structure(c("1", digits), serde = "ints")))
    expect_match(conditionMessage(e), "is not an integer", fixed = TRUE)
    expect_identical(e$kind, "conversion")
    expect_identical(e$param, "x")
  }
  # An integer, but too large for an i128.
  serde_error(echo(structure(u128_max, serde = "ints")))

  uneven <- serde_exact_counts()
  uneven$keys <- c(uneven$keys, uneven$keys)
  e <- serde_error(serde_exact_check_counts(uneven))
  expect_match(conditionMessage(e), "length mismatch", fixed = TRUE)

  untagged <- serde_exact_counts()
  attr(untagged, "serde") <- NULL
  serde_error(serde_exact_check_counts(untagged))
})

test_that("the general mapping still refuses the same values", {
  skip_if_missing_feature("serde")
  serde_error(miniextendr:::serde_exact_general_write())
  serde_error(miniextendr:::serde_exact_general_read(serde_exact_counts()))
})
