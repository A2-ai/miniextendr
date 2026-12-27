# ConnectionCapabilities and IteratorReader.

skip_if_missing_feature("connections")

flags <- c("can_read", "can_write", "text", "open", "binary")

test_that("the state Rust reads agrees with summary()", {
  path <- withr::local_tempfile()
  writeLines(c("one", "two"), path)
  for (mode in c("r", "rb", "a", "ab", "r+", "r+b")) {
    con <- file(path, mode)
    state <- connection_state(con)
    about <- summary(con)
    close(con)
    expect_identical(state$mode, mode)
    expect_identical(state$description, about$description)
    expect_identical(state$can_read, about[["can read"]] == "yes")
    expect_identical(state$can_write, about[["can write"]] == "yes")
    expect_identical(state$text, about$text == "text")
    expect_true(state$open)
    expect_identical(state$binary, grepl("b", mode))
  }
})

test_that("a closed connection and a non-seekable one are told apart", {
  con <- file(withr::local_tempfile(), open = "")
  expect_false(connection_state(con)$open)
  expect_true(connection_state(con)$can_seek)
  close(con)

  con <- textConnection("one line")
  state <- connection_state(con)
  close(con)
  expect_identical(
    unlist(state[flags]),
    c(can_read = TRUE, can_write = FALSE, text = TRUE, open = TRUE, binary = FALSE)
  )
  expect_false(state$can_seek)
})

test_that("the raw handle reports the same state", {
  skip_if_not(getRversion() >= "4.6.0", "R before 4.6 has no connection handle")
  for (con in list(file(withr::local_tempfile(), "w+b"), textConnection("x"), rawConnection(raw(), "wb"))) {
    expect_true(miniextendr:::connection_handle_agrees(con))
    close(con)
  }
})

test_that("R reads the lines of a Rust byte iterator", {
  skip_if_not(
    exists("iterator_connection", asNamespace("miniextendr"), inherits = FALSE),
    "custom connections need R 4.6 or the nonapi feature"
  )
  con <- miniextendr:::iterator_connection(500L)
  withr::defer(close(con))
  state <- connection_state(con)
  expect_identical(
    unlist(state[flags]),
    c(can_read = TRUE, can_write = FALSE, text = TRUE, open = TRUE, binary = FALSE)
  )
  expect_false(state$can_seek)
  expect_identical(state$description, "Rust iterator")
  expect_identical(readLines(con, 2L), c("1", "2"))
  expect_identical(readLines(con), as.character(3:500))
  expect_identical(readLines(con), character())
})
