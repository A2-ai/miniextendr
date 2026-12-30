#' Check that Rust documentation reached R help
#'
#' After rebuilding the wrappers and running `devtools::document()`, compare
#' literal `///` tags with the generated roxygen comments and the corresponding
#' help pages. `R CMD check` can only run examples that survived both steps.
#' This check does not build, load or execute the target package.
#'
#' @details
#' Use current wrappers with source locations relative to `src/rust` and
#' conventional rustfmt layout with line comments before the attributes
#' and definition. The checker reads the source locations of emitted
#' functions and impls from `R/*-wrappers.R`. To catch missing bindings,
#' it also checks top-level `#[miniextendr]` functions and impls starting
#' at `src/rust/lib.rs` and following ordinary `mod name;` declarations.
#' This extra scan does not evaluate Cargo features. It skips items marked
#' `#[cfg]`, `#[cfg_attr]` or `noexport`, inline modules and `#[path]`
#' modules. Emitted bindings are still checked through their headers.
#'
#' Class methods share their impl's topic unless redirected by `@@rdname`
#' or `@@describeIn`. Explicit `@@noRd` blocks and `noexport` functions
#' marked `@@noRd` by the generator do not contribute expectations.
#'
#' Examples are compared as consecutive nonblank lines, ignoring outer
#' indentation. Prose checks are for literal text, not general Markdown,
#' templates, inherited tags or evaluated expressions. They ignore wrapping
#' and common inline markup such as links and emphasis. For pipe tables
#' with outer pipes, the checker compares cells in order, not alignment.
#' For triple-backtick fences it checks the code, not the language label.
#' Renamed trait parameters and repeated arguments on shared pages may
#' differ from their literal source. Check the rendered page before changing it.
#'
#' @param path R package directory.
#' @param tags Names without the at sign. Choose from `"examples"`, `"param"`,
#'   `"return"` (also checks `@@returns`) and `"details"`.
#' @param error_on_loss Stop after collecting all losses. Set to `FALSE` to
#'   inspect the report even if some text was not found.
#' @return Invisibly, a data frame with one row per selected tag: Rust `file`
#'   and `line`, `topic`, `tag`, and logical matches `wrapper` and `rd`.
#'   Without a wrapper origin, `wrapper` is `FALSE` and `topic` and `rd` are
#'   `NA`: no R binding was available to identify the intended help page.
#'   Missing inputs or no selected tags are errors, never a successful check.
#' @examplesIf file.exists("src/rust/lib.rs") && length(Sys.glob("R/*-wrappers.R")) > 0L
#' miniextendr_check_help()
#' @export
miniextendr_check_help <- function(path = ".", tags = "examples", error_on_loss = TRUE) {
  tags <- match.arg(tags, c("examples", "param", "return", "details"), several.ok = TRUE)
  root <- normalizePath(path, mustWork = TRUE)
  wrappers <- list.files(file.path(root, "R"), "-wrappers[.]R$", full.names = TRUE)
  files <- list.files(file.path(root, "man"), "[.]Rd$", full.names = TRUE)
  if (!length(wrappers) || !length(files)) {
    cli::cli_abort("Build the wrappers and generate the help pages before checking {.path {root}}.")
  }
  pages <- lapply(files, help_page, prose = any(tags != "examples"))
  aliases <- lapply(pages, `[[`, "aliases")
  dir <- file.path(root, "src", "rust")
  sources <- new.env(parent = emptyenv())
  origins <- list()
  results <- list()
  for (wrapper in wrappers) {
    r <- readLines(wrapper, encoding = "UTF-8")
    start <- grep("^# Generated from Rust ", r)
    end <- c(start[-1L], length(r) + 1L) - 1L
    for (i in seq_along(start)) {
      block <- r[start[i]:end[i]]
      header <- "^# Generated from Rust (fn|impl) (.+) \\((.+):([0-9]+):[0-9]+\\)$"
      m <- regmatches(block[1L], regexec(header, block[1L]))[[1L]]
      if (!length(m)) next
      file <- as.character(fs::path_norm(m[4L]))
      line <- as.integer(m[5L])
      origins[[file]] <- c(origins[[file]], line)
      rust <- help_read_source(dir, file, sources)
      docs <- help_source(rust, file, line, m[2L], m[3L], block)
      comments <- sub("^\\s*#' ?", "", grep("^\\s*#'", block, value = TRUE))
      actual <- help_tags(comments)
      if (m[2L] == "fn" && "noRd" %in% actual$tag && isTRUE(attr(docs, "noexport"))) next
      examples <- help_code(actual$text[actual$tag == "examples"])
      for (j in which(docs$tag %in% tags)) {
        row <- docs[j, ]
        topic <- row$topic
        page <- which(vapply(aliases, function(x) topic %in% x, TRUE))
        rd <- FALSE
        if (row$tag == "examples") {
          code <- help_code(row$text)
          found <- nzchar(trimws(code)) && grepl(code, examples, fixed = TRUE)
          if (found) examples <- sub(code, "\n\n", examples, fixed = TRUE)
          if (length(page) == 1L) {
            text <- pages[[page]]$examples
            rd <- nzchar(trimws(code)) && grepl(code, text, fixed = TRUE)
            if (rd) pages[[page]]$examples <- sub(code, "\n\n", text, fixed = TRUE)
          }
        } else {
          found <- help_prose(row, actual)
          if (length(page) == 1L) rd <- help_prose(row, pages[[page]]$fields)
        }
        results[[length(results) + 1L]] <- data.frame(
          file, line = row$line, topic, tag = row$tag, wrapper = found, rd = rd
        )
      }
    }
  }
  results <- c(results, help_missing_origins(dir, sources, origins, tags))
  if (!length(results)) cli::cli_abort("No selected Rust help tags found. Check the tags and rebuild the wrappers.")
  result <- do.call(rbind, results)
  bad <- result[!result$wrapper | !result$rd, ]
  if (error_on_loss && nrow(bad)) {
    stage <- ifelse(bad$wrapper, "Rd", ifelse(bad$rd, "wrapper", "wrapper and Rd"))
    msg <- sprintf("%s:%d @%s (%s): %s", bad$file, bad$line, bad$tag, bad$topic, stage)
    missing <- is.na(bad$rd)
    msg[missing] <- sprintf("%s:%d @%s: missing wrapper origin; rebuild the wrappers.",
                            bad$file[missing], bad$line[missing], bad$tag[missing])
    stop(paste(c("Rust help missing or changed in:", msg), collapse = "\n"), call. = FALSE)
  }
  invisible(result)
}

#' Read literal documentation tags from Rust and generated R
#'
#' @param lines Comment lines without the prefix.
#' @param rust Rust source lines.
#' @param dir Path to the package's Rust source directory.
#' @param sources Cache of Rust files already read.
#' @param origins Definition lines with wrapper headers, by source file.
#' @param tags Selected documentation tags.
#' @param file,line Relative Rust source path and definition line.
#' @param kind,name Rust item kind and identifier as printed in the header.
#' @param block Generated R for the item, including its header.
#' @param text Character vector to compare.
#' @param row One source tag.
#' @param fields Generated tag names and text.
#' @param prose Collect argument, return and details fields as well as examples.
#' @return Source lines, missing origin records, a table of tags and text,
#'   a parsed page, normalized text or a logical match, depending on the
#'   operation.
#' @keywords internal
#' @name help_text_internals
NULL

#' @rdname help_text_internals
help_read_source <- function(dir, file, sources) {
  if (is.null(sources[[file]])) {
    src <- normalizePath(file.path(dir, file), mustWork = TRUE)
    if (!fs::path_has_parent(src, dir) || !endsWith(src, ".rs")) {
      cli::cli_abort("Invalid Rust source location: {.path {file}}.")
    }
    sources[[file]] <- readLines(src, encoding = "UTF-8")
  }
  sources[[file]]
}

#' @rdname help_text_internals
help_missing_origins <- function(dir, sources, origins, tags) {
  # Follow mod declarations instead of walking uncompiled files, tests and
  # vendored crates. Never use a matching alias as evidence of a wrapper.
  missing <- list()
  visit <- function(file, parent) {
    rust <- help_read_source(dir, file, sources)
    # A crate-level cfg_attr can just set lints, not gate the module.
    if (any(grepl("^#!\\[cfg\\b", rust))) return(NULL)
    # Top-level declarations and closing braces bound the outer attributes.
    boundaries <- c(0L, grep("^[[:alnum:]_}]", rust))
    decl <- "^(pub(\\([^)]+\\))? +)?(mod |(unsafe +)?fn |impl[ <])"
    for (line in setdiff(grep(decl, rust), origins[[file]])) {
      previous <- boundaries[findInterval(line - 1L, boundaries)]
      attrs <- rust[seq.int(previous, line - 1L)[-1L]]
      if (any(grepl("^#\\[(cfg|cfg_attr|path)\\b", attrs))) next
      item <- sub("^pub(\\([^)]+\\))? +", "", rust[line])
      if (startsWith(item, "mod ")) {
        if (!grepl("^mod [[:alnum:]_]+;", item)) next
        child <- paste0(parent, sub("^mod ([[:alnum:]_]+);.*", "\\1", item))
        paths <- paste0(child, c(".rs", "/mod.rs"))
        found <- paths[file.exists(file.path(dir, paths))]
        if (length(found) == 1L) visit(found, paste0(child, "/"))
        next
      }
      if (!any(grepl("^#\\[([[:alnum:]_]+::)*miniextendr\\b", attrs))) next
      attrs <- attrs[!grepl("^\\s*//", attrs)]
      if (any(grepl("\\bnoexport\\b", attrs))) next
      kind <- if (startsWith(item, "impl")) "impl" else "fn"
      docs <- help_source(rust, file, line, kind)
      selected <- which(docs$tag %in% tags)
      if (!length(selected)) next
      missing[[length(missing) + 1L]] <<- data.frame(
        file, line = docs$line[selected], topic = NA_character_, tag = docs$tag[selected],
        wrapper = FALSE, rd = NA
      )
    }
  }
  if (file.exists(file.path(dir, "lib.rs"))) visit("lib.rs", "")
  missing
}

#' @rdname help_text_internals
help_tags <- function(lines) {
  lines <- trimws(lines)
  at <- grep("^@[[:alpha:]]", lines)
  end <- c(at[-1L], length(lines) + 1L) - 1L
  text <- vapply(seq_along(at), function(i) {
    sub("^@[[:alnum:]]+[[:space:]]*", "", paste(lines[at[i]:end[i]], collapse = "\n"))
  }, "")
  tag <- sub("^@([[:alnum:]]+).*", "\\1", lines[at])
  tag[tag == "returns"] <- "return"
  data.frame(line = at, tag, text)
}

#' @rdname help_text_internals
help_source <- function(rust, file, line, kind, name = NULL, block = NULL) {
  type <- if (is.null(name)) NA_character_ else sub("^.*`([^`]+)`$", "\\1", name)
  if (line < 1L || line > length(rust) ||
      (!is.null(name) && !grepl(type, rust[line], fixed = TRUE))) {
    cli::cli_abort("Stale source location {file}:{line} for {name}. Rebuild the wrappers.")
  }
  # Only consider boundaries at the item's indentation. Continuation lines
  # inside a multi-line attribute between the comment and item are indented.
  indent <- sub("^(\\s*).*", "\\1", rust[line])
  before <- seq_len(line - 1L)
  boundary <- grep(paste0("^", indent, "([[:alnum:]_}]|$)"), rust[before])
  first <- max(c(0L, boundary)) + 1L
  last <- line
  if (kind == "impl") {
    closes <- which(startsWith(rust, paste0(indent, "}")))
    if (!grepl("}[[:space:]]*$", rust[line])) last <- closes[closes > line][1L]
    if (is.na(last)) cli::cli_abort("Cannot locate the end of impl at {file}:{line}.")
  }
  source <- first:last
  comments <- source[grepl("^\\s*///([^/]|$)", rust[source])]
  if (!length(comments)) return(NULL)
  groups <- split(comments, cumsum(c(TRUE, diff(comments) != 1L)))
  topic <- type
  if (kind == "fn" && !is.null(block)) {
    binding <- grep("^[^#]+ <- function\\(", block, value = TRUE)[1L]
    topic <- sub("^`?([^` ]+)`? <- function.*", "\\1", binding)
  }
  out <- list()
  for (idx in groups) {
    fields <- help_tags(sub("^\\s*/// ?", "", rust[idx]))
    if (!nrow(fields) || "noRd" %in% fields$tag) next
    route <- fields$text[fields$tag %in% c("rdname", "describeIn")]
    target <- if (length(route)) sub("[[:space:]].*", "", route[1L]) else topic
    if (idx[1L] < line) topic <- target
    fields$line <- idx[fields$line]
    fields$topic <- target
    out[[length(out) + 1L]] <- fields
  }
  docs <- do.call(rbind, out)
  if (kind == "fn" && length(out) > 0L) {
    attrs <- rust[seq.int(max(comments) + 1L, line)]
    attr(docs, "noexport") <- any(grepl("\\bnoexport\\b", attrs))
  }
  docs
}

#' @rdname help_text_internals
help_code <- function(text) {
  lines <- trimws(unlist(strsplit(text, "\n", fixed = TRUE)))
  paste(c("", lines[nzchar(lines)], ""), collapse = "\n")
}

#' @rdname help_text_internals
help_markdown <- function(text) {
  # Never ask roxygen2 to render untrusted input: inline R can execute.
  # Protect code before treating brackets as links or stars as emphasis.
  code <- paste0("(?ms)^```[^`\n]*\n.*?^```$|",
                 "(?<!`)(`{1,2})(?!`).+?(?<!`)\\1(?!`)")
  spans <- gregexpr(code, text, perl = TRUE)
  literal <- regmatches(text, spans)[[1L]]
  if (length(literal)) {
    fenced <- startsWith(literal, "```")
    literal[fenced] <- sub("^```[^\n]*\n", "``` ", literal[fenced])
    literal[!fenced] <- trimws(gsub("^`{1,2}|`{1,2}$", "", literal[!fenced]))
    # Number the slots: a link destination may itself contain a span
    # that is dropped with the destination, unlike the visible label.
    regmatches(text, spans) <- list(paste0("\001", seq_along(literal), "\001"))
  }
  # Keep cell boundaries, including empty cells. Only the alignment row
  # disappears when a pipe table becomes an Rd tabular block.
  lines <- strsplit(text, "\n", fixed = TRUE)[[1L]]
  rule <- "^\\|([ \t]*:?-+:?[ \t]*\\|)+$"
  for (i in grep(rule, lines)) {
    if (i == 1L || !grepl("^\\|.*\\|$", lines[i - 1L])) next
    end <- i
    while (end < length(lines) && grepl("^\\|.*\\|$", lines[end + 1L])) end <- end + 1L
    rows <- (i - 1L):end
    lines[rows] <- gsub("|", " | ", lines[rows], fixed = TRUE)
    lines[i] <- ""
  }
  text <- paste(lines, collapse = "\n")
  text <- gsub("\\[([^][\n]+)\\](?:\\[[^][\n]*\\]|\\([^)\n]*\\))?", "\\1", text, perl = TRUE)
  text <- gsub("(?m)^[-*] +", "", text, perl = TRUE)
  text <- gsub("\\*{1,2}([^*\n]+)\\*{1,2}", "\\1", text, perl = TRUE)
  if (length(literal)) {
    slots <- gregexpr("\001[0-9]+\001", text)
    id <- as.integer(gsub("\001", "", regmatches(text, slots)[[1L]], fixed = TRUE))
    regmatches(text, slots) <- list(literal[id])
  }
  text
}

#' @rdname help_text_internals
help_prose <- function(row, fields) {
  wrapper <- "line" %in% names(fields)
  normalize <- function(x) {
    if (wrapper) x <- gsub("`", "", x, fixed = TRUE)
    trimws(gsub("[[:space:]]+", " ", x))
  }
  expected <- if (wrapper) row$text else help_markdown(row$text)
  expected <- normalize(expected)
  actual <- normalize(fields$text[fields$tag == row$tag])
  if (row$tag != "param") return(nzchar(expected) && any(grepl(expected, actual, fixed = TRUE)))
  if (!nzchar(expected) || !grepl(" ", expected, fixed = TRUE)) return(FALSE)
  args <- strsplit(sub(" .*", "", expected), ",", fixed = TRUE)[[1L]]
  description <- sub("^[^ ]+ ", "", expected)
  # A method with no Rd usage can put arguments in a describe list.
  extra <- normalize(fields$text[fields$tag %in% c("details", "description")])
  keys <- strsplit(sub(" .*", "", actual), ",", fixed = TRUE)
  all(vapply(args, function(arg) {
    named <- vapply(keys, function(x) arg %in% x, TRUE)
    any(grepl(description, actual[named], fixed = TRUE)) ||
      any(grepl(paste0("\\item{\\code{", arg, "}}{", description), extra, fixed = TRUE))
  }, TRUE))
}

#' @rdname help_text_internals
help_page <- function(file, prose) {
  page <- tools::parse_Rd(file, encoding = "UTF-8")
  text <- function(x) paste(unlist(x), collapse = "")
  field <- function(tag) {
    nodes <- Filter(function(x) identical(attr(x, "Rd_tag"), tag), page)
    vapply(nodes, text, "")
  }
  # Flattening Rd drops execution guards. A lost guard makes previously
  # skipped code run, even though its literal R expressions are unchanged.
  example_text <- function(node) {
    if (!is.list(node)) return(as.character(node))
    body <- paste(vapply(node, example_text, ""), collapse = "")
    tag <- attr(node, "Rd_tag")
    if (tag %in% c("\\dontrun", "\\donttest", "\\dontshow", "\\testonly")) {
      paste0(tag, "{", body, "}")
    } else {
      body
    }
  }
  examples <- Filter(function(x) identical(attr(x, "Rd_tag"), "\\examples"), page)
  # Read visible text without including table alignment or the conditional
  # HTML divs roxygen2 emits around preformatted code.
  prose_text <- function(node) {
    if (!is.list(node)) return(as.character(node))
    tag <- attr(node, "Rd_tag")
    if (identical(tag, "\\if") && text(node[[1L]]) == "html" &&
        length(node[[2L]]) == 1L && identical(attr(node[[2L]][[1L]], "Rd_tag"), "\\out") &&
        grepl('^(<div class="sourceCode[^"]*">|</div>)$', text(node[[2L]]))) return("")
    if (identical(tag, "\\preformatted")) return(paste0("``` ", text(node), " ```"))
    if (identical(tag, "\\tabular")) {
      # The first argument is alignment. Split only on parsed row breaks,
      # not on the newlines introduced by wrapping a long cell.
      parts <- vapply(node[[2L]], function(child) {
        switch(attr(child, "Rd_tag"), "\\tab" = " | ", "\\cr" = "\r", prose_text(child))
      }, "")
      rows <- trimws(strsplit(paste(parts, collapse = ""), "\r", fixed = TRUE)[[1L]])
      return(paste0(" | ", rows[nzchar(rows)], " | ", collapse = ""))
    }
    paste(vapply(node, prose_text, ""), collapse = "")
  }
  # R6 method parameters and return values live inside nested subsections.
  fields <- list()
  walk <- function(node) {
    if (!is.list(node)) return(NULL)
    tag <- attr(node, "Rd_tag")
    if (identical(tag, "\\item") && length(node) == 2L) {
      args <- gsub(",\\s*", ",", text(node[[1L]]))
      fields[[length(fields) + 1L]] <<- data.frame(tag = "param", text = paste(args, prose_text(node[[2L]])))
    } else if (identical(tag, "\\value") || identical(tag, "\\details")) {
      key <- if (tag == "\\value") "return" else "details"
      fields[[length(fields) + 1L]] <<- data.frame(tag = key, text = prose_text(node))
    } else if (identical(tag, "\\subsection") && text(node[[1L]]) == "Returns") {
      fields[[length(fields) + 1L]] <<- data.frame(tag = "return", text = prose_text(node[[2L]]))
    }
    for (child in node) walk(child)
  }
  if (prose) walk(page)
  list(aliases = c(field("\\alias"), field("\\name")), examples = help_code(vapply(examples, example_text, "")),
       fields = do.call(rbind, fields))
}
