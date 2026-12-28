test_that("multiline @templateVar and @eval render without swallowing the next tag", {
  page <- "producer_prose_links_probe.Rd"
  source <- test_path("..", "..", "man", page)
  rd <- if (file.exists(source)) tools::parse_Rd(source) else tools::Rd_db("producer.pkg")[[page]]
  section <- function(tag) {
    nodes <- Filter(function(x) identical(attr(x, "Rd_tag"), tag), rd)
    trimws(gsub("[[:space:]]+", " ", paste(unlist(nodes), collapse = "")))
  }
  expect_identical(section("\\details"), "The input is doubled. One is added to the result.")
  expect_match(section("\\arguments"), "An integer scalar, doubled by", fixed = TRUE)
  expect_identical(section("\\value"), "Twice the input plus one.")
  expect_identical(section("\\examples"), "producer_prose_links_probe(2L)")
})
