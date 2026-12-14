# Registered standard, hand-written and impl_typed_external! pointers (#2243).
# Each pair of generic types shares an outer name.
snapshot_values <- function() {
  list(
    registered_floats = registered_floats(),
    registered_ints = registered_ints(),
    registered_text = registered_text(),
    registered_packet = registered_packet(),
    registered_packet_text = registered_packet_text(),
    registered_manual = registered_manual()
  )
}

snapshot_expected <- list(c(2.5, 3.5), 1:2, "hello", 42L, "world", 7L)

test_that("registered types keep distinct values across saves, even before first access", {
  path <- tempfile(fileext = ".rds")
  on.exit(unlink(path), add = TRUE)
  saveRDS(snapshot_values(), path)
  back <- unserialize(serialize(readRDS(path), NULL))
  # Both display as Vec. Asking for the wrong type must leave the save intact.
  expect_error(registered_floats_get(back$registered_ints), class = "miniextendr_restored")
  for (i in seq_along(back)) {
    read <- get(paste0(names(back)[i], "_get"))
    expect_identical(read(back[[i]]), snapshot_expected[[i]])
  }
})

test_that("a missing registration, missing serde or a version 2 save still refuses reload", {
  reload <- function(x) unserialize(serialize(x, NULL))
  expect_identical(registered_plain_get(registered_plain()), 8L)
  expect_identical(unregistered_bytes_get(unregistered_bytes()), as.raw(3L))
  expect_error(
    registered_plain_get(reload(registered_plain())),
    class = "miniextendr_restored_no_value"
  )
  expect_error(
    unregistered_bytes_get(reload(unregistered_bytes())),
    class = "miniextendr_restored_no_value"
  )
  version2 <- unserialize(serialize(registered_floats(), NULL, version = 2))
  expect_error(registered_floats_get(version2), class = "miniextendr_restored_no_value")
})

test_that("readRDS() can load all six carriers before any pointer has been made", {
  skip_on_os("windows")
  skip_if_not_installed("callr")
  path <- tempfile(fileext = ".rds")
  on.exit(unlink(path), add = TRUE)
  saveRDS(snapshot_values(), path)
  out <- callr::r(
    function(path) {
      before <- "miniextendr" %in% loadedNamespaces()
      back <- readRDS(path)
      after <- "miniextendr" %in% loadedNamespaces()
      values <- lapply(names(back), function(key) {
        read <- get(paste0(key, "_get"), envir = asNamespace("miniextendr"))
        read(back[[key]])
      })
      list(before = before, after = after, values = values)
    },
    args = list(path = path)
  )
  expect_false(out$before)
  expect_true(out$after)
  expect_identical(out$values, snapshot_expected)
})
