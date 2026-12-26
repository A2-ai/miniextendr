# serde_json::Map<String, Value> as an argument and a return value.

message_of <- function(expr) {
  tryCatch(
    {
      expr
      NULL
    },
    error = conditionMessage
  )
}

test_that("a named list goes through a JSON object unchanged", {
  skip_if_missing_feature("serde_json")
  value <- list(
    a = 1L,
    b = "text",
    c = c(1.5, 2.5),
    d = list(1L, "x"),
    e = list(deep = list(k = c(TRUE, FALSE))),
    f = NULL
  )
  expect_identical(json_object_roundtrip(value), value)

  # Whole doubles stay doubles.
  expect_identical(
    json_object_roundtrip(list(n = 5, v = c(1, 2))),
    list(n = 5, v = c(1, 2))
  )

  frame <- data.frame(x = 1:2, y = c("p", "q"))
  expect_identical(
    json_object_roundtrip(frame),
    list(x = 1:2, y = c("p", "q"))
  )
})

test_that("a JSON object keeps names outside ASCII", {
  skip_if_missing_feature("serde_json")
  value <- setNames(
    list(1L, setNames(list("ok"), "\U1F600")),
    c("\u00e5rgang", "\u6570")
  )
  expect_identical(json_object_roundtrip(value), value)

  latin1 <- "\xe5rgang"
  Encoding(latin1) <- "latin1"
  expect_identical(
    json_object_roundtrip(setNames(list(1L), latin1)),
    setNames(list(1L), "\u00e5rgang")
  )
})

test_that("a JSON object keeps each element with its name", {
  skip_if_missing_feature("serde_json")
  value <- list(b = 1L, B = 2L, a = 3L)
  result <- json_object_roundtrip(value)
  # serde_json sorts the keys, unless a crate enables its `preserve_order`.
  expect_setequal(names(result), names(value))
  expect_identical(result[names(value)], value)
})

test_that("an empty list is an empty JSON object", {
  skip_if_missing_feature("serde_json")
  empty <- structure(list(), names = character())
  expect_identical(json_object_roundtrip(list()), empty)
  expect_identical(json_object_roundtrip(empty), empty)
})

test_that("optional and listed JSON objects convert both ways", {
  skip_if_missing_feature("serde_json")
  a <- list(a = 1L)
  empty <- structure(list(), names = character())

  expect_null(json_object_option_roundtrip(NULL))
  expect_identical(json_object_option_roundtrip(a), a)

  expect_identical(json_object_vec_roundtrip(list()), list())
  expect_identical(json_object_vec_roundtrip(list(a, list())), list(a, empty))

  expect_identical(
    json_object_vec_option_roundtrip(list(a, NULL)),
    list(a, NULL)
  )
})

test_that("a JSON object argument refuses everything but a named list", {
  skip_if_missing_feature("serde_json")
  refusal <- function(value) message_of(json_object_roundtrip(value))
  expect_identical(refusal(NULL), "'value' must be a named list: got NULL")
  expect_identical(
    refusal(c(a = 1)),
    "'value' must be a named list: got numeric"
  )
  expect_identical(
    refusal(list(1, 2)),
    "'value' must be a named list: got a list without names"
  )
  expect_identical(
    refusal(list(1, b = 2, 3)),
    "'value' must be a named list: the name is missing (elements 1, 3)"
  )
  expect_identical(
    refusal(setNames(list(1, 2), c("a", NA))),
    "'value' must be a named list: the name is missing (element 2)"
  )
  expect_identical(
    refusal(list(a = 1, b = 2, a = 3)),
    "'value' must be a named list: duplicate name 'a'"
  )
  expect_match(refusal(list(a = NaN)), "NaN cannot be represented in JSON")
  expect_match(refusal(list(f = mean)), "unsupported R type")
  expect_identical(
    message_of(json_object_option_roundtrip(list(1))),
    "'value' must be NULL or a named list: got a list without names"
  )
})

test_that("a list of JSON objects names every refused element", {
  skip_if_missing_feature("serde_json")
  a <- list(a = 1L)
  expect_identical(
    message_of(json_object_vec_roundtrip(list(a, NULL, list(1), NULL))),
    paste0(
      "'values' must be a list: expected a named list, got NULL ",
      "(elements 2, 4); got a list without names (element 3)"
    )
  )
  expect_identical(
    message_of(json_object_vec_option_roundtrip(list(NULL, "x", a))),
    "'values' must be a list: expected a named list, got character (element 2)"
  )
})
