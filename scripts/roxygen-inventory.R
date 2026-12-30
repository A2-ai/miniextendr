# Trace authored Rust doc tags. The hand-picked markers in check-roxygen.R
# additionally test directives and transformations whose text is not copied.
read_doc <- function(path) readLines(path, warn = FALSE, encoding = "UTF-8")
words <- function(x) {
  # Markdown, escapes and Rd formatting differ, but keep the words in order.
  # Strip the wrapper around inline HTML and the destination of an Rd link.
  x <- gsub("\\if{html}{\\out{", "", x, fixed = TRUE)
  x <- gsub("\\\\link\\[[^]]+\\]\\{", "", x)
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
  # Rust-only reference and inline links keep their labels, not their paths.
  marker <- gsub("\\[([^][]+)\\]\\[(crate|self|Self|super)::[^]]+\\]", "\\1", body)
  marker <- gsub("\\[([^][]+)\\]\\((crate|self|Self|super)::[^()]*(\\(\\))?\\)", "\\1", marker)
  # Include field names: both @field and the rendered item lead with the name.
  named <- tag %in% c("param", "describeIn")
  marker[named] <- sub("^\\S+\\s*", "", marker[named])
  # A struct field and the impl following it can both document the same
  # binding. Distinguish the fallback on the actual field from the impl tag.
  field_default <- logical(length(at))
  for (i in which(tag == "field" & !is.na(declaration))) {
    previous <- findInterval(at[i], decl)
    if (previous == 0L) next
    owner <- sub("^.*\\bstruct +(\\w+).*", "\\1", lines[decl[previous]])
    if (!startsWith(trimws(lines[declaration[i]]), paste("impl", owner, "{"))) next
    name <- sub("\\s.*", "", body[i])
    between <- trimws(lines[seq.int(at[i] + 1L, declaration[i])])
    field_default[i] <- any(startsWith(between, paste0("pub ", name, ":")))
  }
  data.frame(file = sub("^.*/src/rust/", "", path), line = at, declaration, tag, body, field_default,
             marker = ifelse(prose, words(marker), ""))
}

wrapper_index <- function(path) {
  lines <- read_doc(path)
  header <- grepl("^# Generated from Rust ", lines)
  # A trait impl has one generated header but a separate source location
  # and documentation block per method or constant.
  member <- grepl("^# <[^>]+ as [^>]+>::", lines)
  block <- cumsum(header | member)
  origin <- grep("^\\s*# .*\\([^()]+\\.rs:[0-9]+:[0-9]+\\)$", lines)
  loc <- sub("^.*\\(([^()]+\\.rs):([0-9]+):[0-9]+\\)$", "\\1:\\2", lines[origin])
  loc <- basename(loc)
  by_line <- split(block[origin], loc)
  groups <- split(lines, block)
  fragment <- function(group) {
    comments <- sub("^\\s*#' *", "", grep("^\\s*#'", group, value = TRUE))
    # Non-S3 trait impls strip even the @noRd tag. Read the equivalent
    # visibility flag from the member header, not from its documentation.
    if (startsWith(group[1L], "# <") && grepl(" [noRd] (", group[1L], fixed = TRUE)) {
      comments <- c(comments, "@noRd")
    }
    page <- grep("^@(rdname|name|describeIn) +", comments, value = TRUE)
    binding <- grep("^[^ #]+ <- ", group, value = TRUE)
    list(text = words(paste(comments, collapse = " ")),
         targets = unique(c(sub("^@\\w+ +([^ ]+).*", "\\1", page),
                            gsub("`", "", sub(" <- .*", "", binding)))),
         titles = words(sub("^@title +", "", grep("^@title +", comments, value = TRUE))),
         suppressed = any(comments == "@noRd"))
  }
  fragments <- lapply(groups, fragment)
  # A shared page can render only one of several wrapper titles. Require
  # the winning title on this topic, not just the presence of @rdname.
  titles <- list()
  for (part in fragments) {
    if (!length(part$titles)) next
    for (topic in part$targets) titles[[topic]] <- c(titles[[topic]], part$titles)
  }

  # Multiple impl headers refer to a single class documentation block.
  # Index only that header (not its methods) by each impl's own location.
  impl <- grep("^# Generated from Rust impl `[^`]+` \\(", lines[origin])
  classes <- sub("^# Generated from Rust impl `([^`]+)` .*", "\\1", lines[origin[impl]])
  class_docs <- list()
  for (indices in split(impl, classes)) {
    if (length(indices) < 2L) next
    for (index in indices) {
      group <- groups[[as.character(block[origin[index]])]][-1L]
      # A constructor origin can precede the class comment.
      if (length(group) && startsWith(group[1L], "# ")) group <- group[-1L]
      end <- match(FALSE, startsWith(group, "#'"), nomatch = length(group) + 1L)
      comments <- group[seq_len(end - 1L)]
      if (!any(startsWith(comments, "#' @name "))) next
      docs <- fragment(comments)
      for (key in loc[indices]) class_docs[[key]] <- docs
      break
    }
  }
  lookup <- function(file, line) {
    # Do not fall back to another function in the same source file. In
    # particular, many functions use the same short parameter description.
    key <- paste(basename(file), line, sep = ":")
    hits <- fragments[as.character(unique(by_line[[key]]))]
    if (!is.null(class_docs[[key]])) hits <- c(hits, list(class_docs[[key]]))
    hits
  }
  list(lookup = lookup, titles = titles)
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
  titles <- vapply(pages, function(lines) {
    words(paste(lines[startsWith(lines, "\\title{")], collapse = " "))
  }, character(1))
  function(targets) {
    ids <- unique(unlist(names_for[targets], use.names = FALSE))
    list(text = text[ids], titles = titles[ids])
  }
}

# tools/cargo-features records the requested features. Follow local feature
# lists (including default) in the fixture manifest, not dependency features
# such as "miniextendr-api/serde". Cargo need not be installed to read a report.
expand_features <- function(manifest, selected) {
  if (!file.exists(manifest)) return(selected)
  lines <- trimws(sub("#.*", "", read_doc(manifest)))
  section <- startsWith(lines, "[")
  features <- c("", lines[section])[1L + cumsum(section)] == "[features]"
  text <- paste(lines[features], collapse = " ")
  entries <- regmatches(text, gregexpr("[[:alnum:]_-]+\\s*=\\s*\\[[^]]*\\]", text))[[1L]]
  names(entries) <- sub("\\s*=.*", "", entries)
  enabled <- c("default", selected)
  repeat {
    values <- entries[names(entries) %in% enabled]
    local <- unlist(regmatches(values, gregexpr('"[[:alnum:]_-]+"', values)), use.names = FALSE)
    added <- setdiff(gsub('"', '', local), enabled)
    if (!length(added)) return(enabled)
    enabled <- c(enabled, added)
  }
}

# Only infer absence from a recorded build and a positive module gate in
# lib.rs. Unknown predicates, missing metadata and active modules retain
# "no origin". Never use the caller's CARGO_FEATURES or installed package.
disabled_modules <- function(package) {
  record <- file.path(package, "tools/cargo-features")
  lib <- file.path(package, "src/rust/lib.rs")
  if (!file.exists(record) || !file.exists(lib)) return(character())
  selected <- grep("^#", read_doc(record), invert = TRUE, value = TRUE)
  if (!length(selected)) return(character())
  enabled <- expand_features(file.path(dirname(lib), "Cargo.toml"),
                             unlist(strsplit(selected, "[,[:space:]]+"), use.names = FALSE))
  lines <- read_doc(lib)
  mods <- grep("^mod [[:alnum:]_]+;$", lines)
  modules <- character()
  for (i in mods[mods > 1L]) {
    guard <- sub('^#\\[cfg\\((.*)\\)\\]$', "\\1", lines[i - 1L])
    terms <- strsplit(sub('^all\\((.*)\\)$', "\\1", guard), ", *")[[1L]]
    if (!all(grepl('^feature = "[^"]+"$', terms))) next
    missing <- setdiff(sub('^feature = "([^"]+)"$', "\\1", terms), enabled)
    if (!length(missing)) next
    name <- sub("^mod (.*);$", "\\1.rs", lines[i])
    modules[name] <- paste(missing, collapse = ", ")
  }
  modules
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
    candidates <- blocks$lookup(file, declaration)
    if (!length(candidates)) return("no origin")
    if (all(vapply(candidates, `[[`, logical(1), "suppressed"))) return("noRd")
    matched <- Filter(function(block) grepl(marker, block$text, fixed = TRUE), candidates)
    if (!length(matched)) return("review wrapper")
    targets <- unique(unlist(lapply(matched, `[[`, "targets")))
    page <- pages(targets)
    if (tag == "title") {
      if (marker %in% page$titles) return("rendered")
      if (any(page$titles %in% unlist(blocks$titles[targets]))) return("shared title")
    } else if (any(grepl(marker, page$text, fixed = TRUE))) return("rendered")
    if (all(vapply(matched, `[[`, logical(1), "suppressed"))) return("noRd")
    if (!length(page$text)) return("no topic")
    "review Rd"
  }
  tags$status <- mapply(classify, tags$file, tags$declaration, tags$marker, tags$tag,
                        USE.NAMES = FALSE)
  tags$feature <- unname(disabled_modules(package)[tags$file])
  tags$status[tags$status == "no origin" & !is.na(tags$feature)] <- "feature disabled"
  # An explicit impl tag wins only if its replacement actually rendered.
  fields <- tags$tag == "field"
  keys <- paste(tags$file, tags$declaration, sub("\\s.*", "", tags$body))
  explicit <- fields & !tags$field_default & tags$status == "rendered"
  tags$status[tags$field_default & keys %in% keys[explicit]] <- "overridden field"
  tags$package <- package
  tags
}

# A report to read, not a gate: reworded markdown or a template can change the
# text without losing it. check-roxygen.R fails on specific known destinations.
# Only compare prose with an active wrapper origin; a cfg can omit the declaration.
report_inventory <- function(rows, report = NULL) {
  if (is.null(rows) || !nrow(rows)) stop("No authored tags found")
  status <- ifelse(rows$status == "feature disabled", paste0(rows$status, ": ", rows$feature), rows$status)
  details <- sprintf("%s/src/rust/%s:%d [%s] @%s %s", rows$package, rows$file,
                     rows$line, status, rows$tag, rows$body)
  if (!is.null(report)) writeLines(details, report, useBytes = TRUE)
  missing <- rows$status %in% c("review wrapper", "review Rd", "no topic")
  cat(sum(missing), "authored roxygen tag(s) not found in the wrappers or help\n")
  writeLines(details[missing])
}

if (sys.nframe() == 0L) {
  args <- commandArgs(trailingOnly = TRUE)
  rpkg_only <- "--rpkg-only" %in% args
  args <- args[args != "--rpkg-only"]
  if (length(args) > 1L) stop("usage: Rscript scripts/roxygen-inventory.R [--rpkg-only] [report.txt]")
  rows <- inventory("rpkg", "miniextendr-wrappers.R")
  if (!rpkg_only) {
    rows <- rbind(rows,
                  inventory("tests/cross-package/producer.pkg", "producer.pkg-wrappers.R"),
                  inventory("tests/cross-package/consumer.pkg", "consumer.pkg-wrappers.R"))
  }
  if (!is.null(rows)) print(addmargins(table(rows$tag, rows$status)))
  report_inventory(rows, if (length(args)) args[[1L]])
}
