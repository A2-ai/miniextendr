# cross-document installs the package before it regenerates the source Rd.
producer_rd <- function(page) {
  source <- test_path("..", "..", "man", page)
  if (file.exists(source)) tools::parse_Rd(source) else tools::Rd_db("producer.pkg")[[page]]
}

test_that("multiline @templateVar and @eval render without swallowing the next tag", {
  page <- "producer_prose_links_probe.Rd"
  rd <- producer_rd(page)
  section <- function(tag) {
    nodes <- Filter(function(x) identical(attr(x, "Rd_tag"), tag), rd)
    trimws(gsub("[[:space:]]+", " ", paste(unlist(nodes), collapse = "")))
  }
  expect_identical(section("\\details"), "The input is doubled. One is added to the result.")
  expect_match(section("\\arguments"), "An integer scalar, doubled by", fixed = TRUE)
  expect_identical(section("\\value"), "Twice the input plus one.")
  expect_identical(section("\\examples"), "producer_prose_links_probe(2L)")
})

test_that("S3Point documents both roles of x on its shared page", {
  rd <- producer_rd("S3Point.Rd")
  args <- Filter(function(node) identical(attr(node, "Rd_tag"), "\\arguments"), rd)[[1L]]
  x <- Filter(function(node) {
    identical(attr(node, "Rd_tag"), "\\item") && identical(as.character(node[[1L]]), "x")
  }, args)
  expect_length(x, 1L)
  expect_identical(paste(unlist(x[[1L]][[2L]]), collapse = ""),
                   "X coordinate for new_s3point(); an S3Point object for the methods.")
})
