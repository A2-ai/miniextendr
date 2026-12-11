# Index the installed manual's aliases once per documentation test. Printing an
# Rd object is expensive under gctorture2, so render only the requested page.
installed_rd_lookup <- function() {
  db <- tryCatch(tools::Rd_db("miniextendr"), error = function(e) NULL)
  skip_if(is.null(db), "tools::Rd_db('miniextendr') unavailable — package not installed")

  aliases <- lapply(db, function(page) {
    nodes <- Filter(function(node) identical(attr(node, "Rd_tag"), "\\alias"), page)
    unique(unlist(nodes, use.names = FALSE))
  })
  owners <- split(rep.int(seq_along(db), lengths(aliases)), unlist(aliases, use.names = FALSE))

  function(topic) {
    page <- owners[[topic]]
    expect_length(page, 1L)
    gsub("\\s+", " ", paste(utils::capture.output(print(db[[page]])), collapse = " "))
  }
}
