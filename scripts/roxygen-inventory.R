# Trace authored Rust doc tags. The hand-picked markers in check-roxygen.R
# additionally test directives and transformations whose text is not copied.
read_doc <- function(path) readLines(path, warn = FALSE, encoding = "UTF-8")
words <- function(x) {
  # Markdown, escapes and Rd formatting differ, but keep the words in order.
  x <- gsub("\\\\[a-zA-Z]+\\{", "", x)
  trimws(gsub("[^[:alnum:]]+", " ", x))
}

source_tags <- function(path) {
  lines <- read_doc(path)
  lines <- sub('^[[:space:]]*#\\[doc *= *"(.*)"\\] *$', "/// \\1", lines)
  doc <- grepl("^\\s*///(?!/)", lines, perl = TRUE)
  text <- sub("^\\s*/// ?", "", lines)
  at <- which(doc & grepl("^\\s*@[a-zA-Z]", text))
  if (!length(at)) return(NULL)
  tag <- sub("^\\s*@([a-zA-Z0-9]+).*", "\\1", text[at])
  decl <- which(grepl('^\\s*(pub(\\([^)]*\\))? +)?(unsafe +)?(extern +"[^"]+" +)?(fn |impl|struct |trait |enum )', lines))
  declaration <- decl[findInterval(at, decl) + 1L]
  end <- sort(c(which(!doc), at, length(lines) + 1L))
  body <- vapply(at, function(i) {
    last <- end[findInterval(i, end) + 1L] - 1L
    # Do not absorb a separate paragraph of Rust-only documentation.
    blank <- match("", trimws(text[i:last]))
    if (!is.na(blank)) last <- i + blank - 2L
    trimws(sub("^\\s*@[a-zA-Z0-9]+", "", paste(text[i:last], collapse = " ")))
  }, character(1))
  prose <- tag %in% c("param", "field", "describeIn", "title", "description", "details",
                      "return", "returns", "examples", "concept", "section")
  marker <- body
  named <- tag %in% c("param", "field", "describeIn")
  marker[named] <- sub("^\\S+\\s*", "", marker[named])
  data.frame(file = sub("^.*/src/rust/", "", path), line = at, declaration, tag, body,
             marker = ifelse(prose, words(marker), ""))
}

wrapper_index <- function(path) {
  lines <- read_doc(path)
  header <- grepl("^# Generated from Rust ", lines)
  block <- cumsum(header)
  origin <- grep("^\\s*# .*\\([^()]+\\.rs:[0-9]+:[0-9]+\\)$", lines)
  loc <- sub("^.*\\(([^()]+\\.rs):([0-9]+):[0-9]+\\)$", "\\1:\\2", lines[origin])
  loc <- basename(loc)
  by_line <- split(block[origin], loc)
  groups <- split(lines, block)
  fragments <- lapply(groups, function(group) {
    comments <- sub("^\\s*#' *", "", grep("^\\s*#'", group, value = TRUE))
    page <- grep("^@(rdname|name|describeIn) +", comments, value = TRUE)
    binding <- grep("^[^ #]+ <- ", group, value = TRUE)
    list(text = words(paste(comments, collapse = " ")),
         targets = unique(c(sub("^@\\w+ +([^ ]+).*", "\\1", page),
                            gsub("`", "", sub(" <- .*", "", binding)))),
         shared = any(startsWith(page, "@rdname ")),
         suppressed = any(comments == "@noRd"))
  })
  function(file, line) {
    # Do not fall back to another function in the same source file. In
    # particular, many functions use the same short parameter description.
    keys <- by_line[[paste(basename(file), line, sep = ":")]]
    fragments[as.character(unique(keys))]
  }
}

page_index <- function(package) {
  paths <- list.files(file.path(package, "man"), pattern = "\\.Rd$", full.names = TRUE)
  pages <- lapply(paths, read_doc)
  aliases <- lapply(pages, function(lines) {
    keys <- grep("^\\\\(name|alias)\\{", lines, value = TRUE)
    sub("^\\\\[a-z]+\\{(.*)\\}.*", "\\1", keys)
  })
  names_for <- split(rep(seq_along(paths), lengths(aliases)), unlist(aliases))
  text <- vapply(pages, function(lines) words(paste(lines, collapse = " ")), character(1))
  function(targets) text[unique(unlist(names_for[targets], use.names = FALSE))]
}

inventory <- function(package, wrapper) {
  # Only package sources. In particular never traverse Cargo's vendor tree.
  root <- file.path(package, "src/rust")
  modules <- list.dirs(root, full.names = TRUE, recursive = FALSE)
  modules <- modules[!basename(modules) %in% c("vendor", "target")]
  paths <- Sys.glob(c(file.path(root, "*.rs"), file.path(modules, "*.rs"),
                      file.path(modules, "*/*.rs")))
  paths <- paths[basename(paths) != "wasm_registry.rs"]
  tags <- do.call(rbind, lapply(paths, source_tags))
  if (is.null(tags)) return(NULL)
  blocks <- wrapper_index(file.path(package, "R", wrapper))
  pages <- page_index(package)
  classify <- function(file, declaration, marker, tag) {
    if (!nzchar(marker)) return("directive")
    candidates <- blocks(file, declaration)
    if (!length(candidates)) return("no origin")
    if (all(vapply(candidates, `[[`, logical(1), "suppressed"))) return("noRd")
    matched <- Filter(function(block) grepl(marker, block$text, fixed = TRUE), candidates)
    if (!length(matched)) return("review wrapper")
    targets <- unique(unlist(lapply(matched, `[[`, "targets")))
    text <- pages(targets)
    if (any(grepl(marker, text, fixed = TRUE))) return("rendered")
    if (all(vapply(matched, `[[`, logical(1), "suppressed"))) return("noRd")
    if (!length(text)) return("no topic")
    if (tag == "title" && any(vapply(matched, `[[`, logical(1), "shared"))) return("shared title")
    "review Rd"
  }
  tags$status <- mapply(classify, tags$file, tags$declaration, tags$marker, tags$tag,
                        USE.NAMES = FALSE)
  tags$package <- package
  tags
}

# This is a review report, not a byte-for-byte contract: cfgs can omit a
# declaration, several tags can merge, and markdown and templates can rewrite
# text. check-roxygen.R is the blocking check for specific known destinations.
if (sys.nframe() == 0L) {
  args <- commandArgs(trailingOnly = TRUE)
  if (length(args) > 1L) stop("usage: Rscript scripts/roxygen-inventory.R [report.txt]")
  rows <- rbind(inventory("rpkg", "miniextendr-wrappers.R"),
                inventory("tests/cross-package/producer.pkg", "producer.pkg-wrappers.R"),
                inventory("tests/cross-package/consumer.pkg", "consumer.pkg-wrappers.R"))
  if (is.null(rows) || !nrow(rows)) stop("No authored tags found")
  print(addmargins(table(rows$tag, rows$status)))
  cat("Review candidates (including transformed text):\n")
  details <- sprintf("%s/src/rust/%s:%d [%s] @%s %s", rows$package, rows$file,
                     rows$line, rows$status, rows$tag, rows$body)
  writeLines(details[startsWith(rows$status, "review") | rows$status == "no topic"])
  if (length(args)) writeLines(details, args[[1L]], useBytes = TRUE)
}
