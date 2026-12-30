# Did the help written in Rust reach the generated R code? A report to read,
# never a gate. It stops at the wrappers: rendering them is roxygen2's job, and
# CI already fails when man/ is not what roxygen2 makes of them.
#
# 1. The text of each `///` tag stands in a wrapper block of its Rust item.
# 2. No argument description written in Rust competes with another one on the
#    same help page. roxygen2 would keep one of them without a word.
read_doc <- function(path) readLines(path, warn = FALSE, encoding = "UTF-8")
words <- function(x) {
  # A link to a Rust path keeps its label only.
  x <- gsub("\\[([^][]+)\\](\\[(crate|self|Self|super)::[^]]+\\]|\\((crate|self|Self|super)::[^ ]*\\))", "\\1", x)
  trimws(gsub("[^[:alnum:]]+", " ", x))
}
prose <- c("param", "field", "describeIn", "title", "description", "details",
           "return", "returns", "examples", "concept", "section")

# Tags in comment lines without their prefix: line, tag, text up to the next
# tag or blank line.
doc_tags <- function(text) {
  at <- grep("^\\s*@[a-zA-Z]", text)
  end <- sort(c(at, which(!nzchar(trimws(text))), length(text) + 1L))
  last <- end[findInterval(at, end) + 1L] - 1L
  body <- vapply(seq_along(at), function(i) paste(text[at[i]:last[i]], collapse = " "), "")
  data.frame(line = at, tag = sub("^\\s*@([a-zA-Z0-9]+).*", "\\1", text[at]),
             text = trimws(sub("^\\s*@[a-zA-Z0-9]+", "", body)))
}

source_tags <- function(path) {
  lines <- sub('^\\s*#\\[doc *= *"(.*)"\\] *$', "/// \\1", read_doc(path))
  doc <- grepl("^\\s*///(?!/)", lines, perl = TRUE)
  tags <- doc_tags(ifelse(doc, sub("^\\s*/// ?", "", lines), ""))
  tags <- tags[tags$tag %in% prose, ]
  if (!nrow(tags)) return(NULL)
  # An argument can have another name in R (`...`), so compare what follows it.
  named <- tags$tag %in% c("param", "field", "describeIn")
  tags$name <- ifelse(named, sub("\\s.*", "", tags$text), "")
  tags$words <- words(ifelse(tags$tag == "param", sub("^\\S+\\s*", "", tags$text), tags$text))
  item <- grep('^\\s*(pub(\\([^)]*\\))? +)?(unsafe +)?(extern +"[^"]+" +)?(fn |impl|struct |trait |enum )', lines)
  cbind(file = basename(path), tags, item = item[findInterval(tags$line, item) + 1L])
}

# The comment text of the wrapper blocks by the Rust location in their header.
# All impl blocks of a type share the documentation of its class.
wrapper_text <- function(lines) {
  origin <- grepl("^\\s*# .*\\([^()]+\\.rs:[0-9]+:[0-9]+\\)$", lines)
  start <- grepl("^# (Generated from Rust |<[^>]+ as [^>]+>::)", lines)
  block <- cumsum(start)
  comments <- ifelse(grepl("^\\s*#'", lines), sub("^\\s*#' ?", "", lines), "")
  text <- vapply(split(comments, block), function(x) words(paste(x, collapse = " ")), "")
  # A class with a page can have hidden methods; their tags count as missing.
  hidden <- vapply(split(comments == "@noRd" | grepl("^# <.* \\[noRd\\] \\(", lines), block), any, NA) &
    !vapply(split(startsWith(comments, "@name "), block), any, NA)
  type <- ifelse(grepl("^# Generated from Rust impl `[^`]+` \\(", lines), lines, "")
  type <- vapply(split(sub("^.* impl `([^`]+)` .*", "\\1", type), block), function(x) x[1L], "")
  key <- sub("^.*?([^/(]+\\.rs:[0-9]+):[0-9]+\\)$", "\\1", lines[origin])
  owners <- split(as.character(block[origin]), key)
  function(file, line) {
    ids <- unique(owners[[paste(file, line, sep = ":")]])
    if (length(ids)) ids <- union(ids, names(type)[nzchar(type) & type %in% type[ids]])
    list(text = text[ids], hidden = length(ids) > 0L && all(hidden[ids]))
  }
}

trace_tags <- function(package, wrapper) {
  root <- file.path(package, "src/rust")
  dirs <- setdiff(list.dirs(root, recursive = FALSE), file.path(root, c("vendor", "target")))
  paths <- c(Sys.glob(file.path(c(root, dirs), "*.rs")), Sys.glob(file.path(dirs, "*", "*.rs")))
  tags <- do.call(rbind, lapply(paths[basename(paths) != "wasm_registry.rs"], source_tags))
  if (is.null(tags)) stop("No help tags found in ", root)
  find <- wrapper_text(read_doc(wrapper))
  tags$status <- vapply(seq_len(nrow(tags)), function(i) {
    found <- find(tags$file[i], tags$item[i])
    # A disabled feature, a macro body or an item that is not exported.
    if (!length(found$text)) return("no wrapper")
    if (any(grepl(tags$words[i], found$text, fixed = TRUE))) return("present")
    if (found$hidden) "no help page" else "missing"
  }, "")
  # The impl's `@field` replaces the comment on the struct field itself.
  key <- paste(tags$file, tags$item, tags$name)
  replaced <- tags$tag == "field" & key %in% key[tags$tag == "field" & tags$status == "present"]
  tags$status[replaced] <- "present"
  tags
}

# Pages where an argument has several descriptions, one of them `authored`.
# An R6 method has arguments of its own: skip the indented blocks and those
# above a `Class$set()`, which name no page.
competing_params <- function(wrapper, authored) {
  lines <- read_doc(wrapper)
  doc <- startsWith(lines, "#'")
  run <- cumsum(!doc)
  blocks <- split(sub("^#' ?", "", lines[doc]), run[doc])
  # Without a tag that names the page, it is that of the object below.
  after <- which(!doc)[unique(run[doc]) + 1L]
  object <- gsub("`", "", sub("^(\\S+) <- .*|.*", "\\1", lines[after]))
  params <- do.call(rbind, lapply(seq_along(blocks), function(i) {
    tags <- doc_tags(blocks[[i]])
    if ("noRd" %in% tags$tag) return(NULL)
    # `@rdname` wins over `@name`, whichever comes first.
    page <- unlist(lapply(c("rdname", "describeIn", "name"), function(x) tags$text[tags$tag == x]))
    tags <- tags[tags$tag == "param", ]
    if (!nrow(tags)) return(NULL)
    args <- strsplit(sub("\\s.*", "", tags$text), ",", fixed = TRUE)
    if (!nzchar(c(page, object[i])[1L])) return(NULL)
    data.frame(page = sub("\\s.*", "", c(page, object[i])[1L]), arg = unlist(args),
               text = rep(words(sub("^\\S+\\s*", "", tags$text)), lengths(args)))
  }))
  if (is.null(params)) return(character())
  texts <- lapply(split(params$text, paste0(params$page, ", ", params$arg)), unique)
  texts <- Filter(function(x) length(x) > 1L && any(x %in% authored), texts)
  if (!length(texts)) return(character())
  paste0(names(texts), ": ", vapply(texts, paste, "", collapse = " | "))
}

if (sys.nframe() == 0L) {
  packages <- c(rpkg = "miniextendr", "tests/cross-package/producer.pkg" = "producer.pkg",
                "tests/cross-package/consumer.pkg" = "consumer.pkg")
  args <- commandArgs(trailingOnly = TRUE)
  if ("--rpkg-only" %in% args) packages <- packages[1L]
  report <- unlist(lapply(names(packages), function(package) {
    wrapper <- file.path(package, "R", paste0(packages[[package]], "-wrappers.R"))
    tags <- trace_tags(package, wrapper)
    lost <- tags[tags$status == "missing", ]
    competing <- competing_params(wrapper, tags$words[tags$tag == "param"])
    c(paste0(package, ": ", paste(table(tags$status), names(table(tags$status)), collapse = ", ")),
      sprintf("  missing from the wrapper: %s:%d @%s %s", lost$file, lost$line, lost$tag, lost$text),
      sprintf("  several descriptions on one page: %s", competing))
  }))
  writeLines(report)
  file <- setdiff(args, "--rpkg-only")
  if (length(file)) writeLines(report, file[1L], useBytes = TRUE)
}
