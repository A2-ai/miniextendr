# RJsonBridge: serde types to and from native R lists.

skip_if_missing_feature("serde_json")

settings <- list(
  name = "fit", rounds = 3L, rate = 0.5, verbose = TRUE, tags = c("a", "b"),
  note = "caf\u00e9", limits = list(low = -1.5, high = 2)
)

test_that("a struct becomes a named list with one native value per field", {
  out <- json_bridge_write("fit", c("a", "b"), "caf\u00e9")
  # serde_json sorts the names, in the inner list too.
  expect_setequal(names(out), names(settings))
  out$limits <- out$limits[c("low", "high")]
  expect_equal(out[names(settings)], settings)
  expect_type(out$rounds, "integer")
  expect_type(out$tags, "character")
  # JSON null is NULL, and the element stays in the list.
  without <- json_bridge_write("fit", character(), NULL)
  expect_true("note" %in% names(without))
  expect_null(without$note)
})

test_that("a named list is read back into the struct", {
  expected <- 'fit x3 at 0.5 (true) tags=["a", "b"] note=Some("caf\u00e9") limits=-1.5..2'
  expect_identical(json_bridge_read(settings), expected)
  expect_identical(
    json_bridge_read(json_bridge_write("fit", c("a", "b"), "caf\u00e9")),
    expected
  )
  # Order doesn't matter, an unknown name is ignored and a missing optional
  # field is None.
  expect_match(
    json_bridge_read(c(rev(settings[names(settings) != "note"]), extra = 1)),
    "note=None"
  )
})

test_that("JSON can't tell a vector of length one from a scalar", {
  one_tag <- json_bridge_write("fit", "a", NULL)
  expect_identical(one_tag$tags, "a")
  expect_error(
    json_bridge_read(one_tag), "invalid type: string \"a\", expected a sequence"
  )
  # A list always reads as an array.
  one_tag$tags <- list("a")
  expect_match(json_bridge_read(one_tag), 'tags=["a"]', fixed = TRUE)
})

test_that("a list that doesn't fit the struct names the field", {
  expect_error(json_bridge_read(settings[-1]), "missing field `name`")
  wrong <- settings
  wrong$rate <- "fast"
  expect_error(json_bridge_read(wrong), "invalid type: string \"fast\", expected f64")
  expect_error(json_bridge_read(1:3), "invalid type")
})
