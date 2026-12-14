test_that("a consumer restores a producer's saved trait owners in a new R session", {
  skip_if_not_installed("producer.pkg")
  skip_if_not_installed("callr")
  obj <- producer.pkg::new_stateful_counter(7L)
  expect_identical(add_and_get(obj, 4L), 11L)
  labels <- producer.pkg::new_labelled("first")
  expect_identical(tagged_add_and_read(labels, "second"), c("first", "second"))

  path <- tempfile(fileext = ".rds")
  saveRDS(list(obj, obj, labels, producer.pkg::new_counter(9L)), path)
  actual <- callr::r(function(path) {
    # R loads the producer for its registered carrier class. The first
    # lookup and all subsequent method calls come from the consumer DLL.
    stopifnot(!"producer.pkg" %in% loadedNamespaces())
    saved <- readRDS(path)
    stopifnot("producer.pkg" %in% loadedNamespaces())
    gc()
    # Saving before attachment must keep the original snapshot.
    back <- unserialize(serialize(saved, NULL))
    before <- consumer.pkg::peek_value(back[[1L]])
    consumer.pkg::add_and_get(back[[2L]], 4L)
    labels <- consumer.pkg::tagged_add_and_read(back[[3L]], "third")
    again <- unserialize(serialize(back, NULL))
    gc()
    list(
      before = before,
      alias = consumer.pkg::peek_value(back[[1L]]),
      after = consumer.pkg::peek_value(again[[1L]]),
      labels = labels,
      more = consumer.pkg::tagged_add_and_read(again[[3L]], "fourth"),
      reset = consumer.pkg::reset_and_check(again[[1L]]),
      zero = consumer.pkg::peek_value(again[[2L]]),
      plain = consumer.pkg::is_counter(again[[4L]])
    )
  }, args = list(path), libpath = .libPaths())

  expect_identical(actual, list(
    before = 11L, alias = 15L, after = 15L,
    labels = c("first", "second", "third"),
    more = c("first", "second", "third", "fourth"),
    reset = TRUE, zero = 0L, plain = FALSE
  ))
})
