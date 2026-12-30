# load_all() registers the source directory as the namespace path; it has
# generated man pages but no installed help database. Read the database once
# for all expectations in this file, including under gctorture2.
shared_pages_rd_db <- local({
  pkg_path <- getNamespaceInfo("miniextendr", "path")
  if (dir.exists(file.path(pkg_path, "man"))) {
    tools::Rd_db(dir = pkg_path)
  } else {
    tools::Rd_db("miniextendr")
  }
})

# The `\arguments` items of a parsed Rd page as a named character vector
# (item name -> description text), in page order.
rd_argument_items <- function(rd) {
  is_tag <- function(x, tag) identical(attr(x, "Rd_tag"), tag)
  arguments <- Filter(function(x) is_tag(x, "\\arguments"), rd)
  if (length(arguments) == 0L) {
    return(character())
  }
  items <- Filter(function(x) is_tag(x, "\\item"), arguments[[1L]])
  text <- function(x) trimws(gsub("[[:space:]]+", " ", paste(unlist(x), collapse = "")))
  stats::setNames(
    vapply(items, function(item) text(item[[2L]]), character(1)),
    vapply(items, function(item) text(item[[1L]]), character(1))
  )
}

test_that("@noRd with @export registers a standalone S3 method without a page", {
  ns <- readLines(system.file("NAMESPACE", package = "miniextendr"))
  expect_true("S3method(print,mx_hidden)" %in% ns)
  expect_null(shared_pages_rd_db[["print.mx_hidden.Rd"]])
  result <- withVisible(print(structure(2, class = "mx_hidden")))
  expect_identical(result, list(value = 2, visible = FALSE))
})

test_that("describeIn functions share the named help page in source order", {
  db <- shared_pages_rd_db
  aliases <- unlist(lapply(db, function(page) {
    nodes <- page[vapply(page, function(x) identical(attr(x, "Rd_tag"), "\\alias"), logical(1))]
    unique(unlist(nodes))
  }), use.names = FALSE)
  expect_length(unique(aliases[duplicated(aliases)]), 0L)
  expect_true("doc_shared_topic.Rd" %in% names(db))
  rd <- db[["doc_shared_topic.Rd"]]
  section <- function(tag) {
    nodes <- rd[vapply(rd, function(x) identical(attr(x, "Rd_tag"), tag), logical(1))]
    gsub("[[:space:]]+", " ", paste(unlist(nodes), collapse = ""))
  }
  expect_identical(trimws(section("\\title")), "Shared documentation in source order")
  expect_match(section("\\section"), "Doubles each input value while retaining the input order.", fixed = TRUE)
  expect_match(section("\\section"), "Formats each input value with the shared documentation fixture.", fixed = TRUE)
  expect_match(section("\\keyword"), "utilities", fixed = TRUE)
  expect_match(section("\\keyword"), "methods", fixed = TRUE)
  expect_match(section("\\concept"), "shared documentation fixture", fixed = TRUE)
  usage <- section("\\usage")
  positions <- vapply(c("doc_shared_topic", "doc_shared_double", "doc_shared_vector"),
                     function(name) as.integer(regexpr(name, usage, fixed = TRUE)), integer(1))
  expect_true(all(positions > 0L))
  expect_true(all(diff(positions) > 0L))
  # The routed functions are on no other page, and the file's functions
  # without a page tag document their own pages, not a file-stem page (#1289).
  other_pages <- db[setdiff(names(db), "doc_shared_topic.Rd")]
  other_aliases <- unlist(lapply(other_pages, function(page) {
    unlist(page[vapply(page, function(x) identical(attr(x, "Rd_tag"), "\\alias"), logical(1))])
  }), use.names = FALSE)
  expect_false(any(startsWith(other_aliases, "doc_shared_")))
  expect_null(db[["doc_attr_tests.Rd"]])
  expect_true(all(c("doc_attr_basic.Rd", "doc_attr_no_params.Rd") %in% names(db)))
})

test_that("shared-page functions and the S3 method remain callable", {
  expect_identical(doc_shared_topic(c(1L, 3L)), c(1L, 3L))
  expect_identical(doc_shared_double(c(1L, 3L)), c(2L, 6L))
  expect_identical(format(structure(c(1L, 3L), class = "doc_shared_vector")), c("1", "3"))
})

# The text of every `tag` node of a parsed Rd page, whitespace collapsed.
rd_section_text <- function(rd, tag) {
  nodes <- Filter(function(x) identical(attr(x, "Rd_tag"), tag), rd)
  trimws(gsub("[[:space:]]+", " ", paste(unlist(nodes), collapse = "")))
}

# The `\alias` values of a parsed Rd page.
rd_aliases <- function(rd) {
  unlist(Filter(function(x) identical(attr(x, "Rd_tag"), "\\alias"), rd), use.names = FALSE)
}

shared_argument <- function(page, name) {
  args <- rd_argument_items(shared_pages_rd_db[[paste0(page, ".Rd")]])
  expect_equal(sum(names(args) == name), 1L, info = paste(page, name))
  args[[name]]
}

test_that("shared ALTREP arguments distinguish each constructor's inputs", {
  x <- shared_argument("altrep_constructors", "x")
  inputs <- c(doubles = "double vector", strings = "character vector",
              logicals = "logical vector", raw = "raw vector",
              integers = "integer vector", list = "R list (VECSXP)")
  for (suffix in names(inputs)) {
    expect_match(x, paste0(inputs[[suffix]], " for altrep_from_", suffix, "()"), fixed = TRUE)
  }
  expect_match(x, "preserve NA values", fixed = TRUE)
  expect_match(shared_argument("altrep_constructors", "from"),
               "lazy_int_seq() or altrep_compact_int()", fixed = TRUE)
  expect_match(shared_argument("sparse_altrep", "from"),
               "Inclusive start of sparse_iter_int() or first value of sparse_iter_real()", fixed = TRUE)
  expect_match(shared_argument("sparse_altrep", "to"), "exclusive")
  expect_match(shared_argument("lazy_string_altrep", "n"),
               "strings for lazy_string() or total number of bytes for repeating_raw()", fixed = TRUE)
  n <- shared_argument("altrep_special", "n")
  expect_match(n, "points on the unit circle for unit_circle()", fixed = TRUE)
  expect_match(n, "boxed_ints() and leaked_ints(), the integers run from 1 through n", fixed = TRUE)
})

test_that("S7 and R6 constructors keep their argument descriptions", {
  expect_identical(shared_argument("ErrorInRS7Gauge", "level"), "Numeric gauge level.")
  methods <- rd_section_text(shared_pages_rd_db[["ImplDotsR6.Rd"]], "\\section")
  expect_match(methods, "Integer base value.", fixed = TRUE)
  expect_match(methods, "Additional constructor arguments counted by Rust.", fixed = TRUE)
})

test_that("class arguments retain the behavior specific to each method", {
  self <- shared_argument("FormalsS7", "self")
  expect_match(self, "Amount to add in FormalsS7_formals_add_self()", fixed = TRUE)
  expect_match(self, "FormalsS7_formals_echo_self() and FormalsS7_shortcut_self()", fixed = TRUE)
  expect_match(shared_argument("ConsumingBuilder", "amount"),
               "try_amount() and checked_bump() require a non-negative amount", fixed = TRUE)
  dots <- shared_argument("ImplDotsS3", "...")
  expect_match(dots, "new_impldotss3() stores their count", fixed = TRUE)
  expect_match(dots, "impl_dots_s3_add_with_dots() adds the count", fixed = TRUE)
  expect_match(shared_argument("MxTally", "i"),
               "At zero, peek() warns and returns NA, while [[ reports an error", fixed = TRUE)
})

test_that("S3 entries distinguish dots handling and the three roles of x", {
  expect_match(shared_argument("DotsPosS3", "..."),
               "counted by dots_pos_s3_collect(). Supply flag by name", fixed = TRUE)
  dots <- shared_argument("LazyDotsS3", "...")
  expect_match(dots, "lazy_s3_report() inspects arguments without evaluating", fixed = TRUE)
  expect_match(dots, "lazy_s3_sum() adds the numbers, skipping empty arguments", fixed = TRUE)
  expect_match(dots, "format() forwards the arguments to the next method", fixed = TRUE)
  x <- shared_argument("BaseGenericsS3", "x")
  expect_match(x, "object for is_closed_s3()", fixed = TRUE)
  expect_match(x, "transform(), a numeric vector", fixed = TRUE)
  expect_match(x, "predict(), a single number", fixed = TRUE)
})

test_that("R6 methods inherit the class argument descriptions", {
  expect_match(rd_section_text(shared_pages_rd_db[["Calculator.Rd"]], "\\section"),
               "Numeric starting value (defaults to 0.0)", fixed = TRUE)
  for (page in c("R6Animal.Rd", "R6Dog.Rd")) {
    expect_match(rd_section_text(shared_pages_rd_db[[page]], "\\section"),
                 "Number of times the animal speaks", fixed = TRUE)
  }
})

test_that("vctrs constructor inputs are distinct from method inputs", {
  skip_if_not("vctrs" %in% miniextendr_enabled_features())
  values <- shared_argument("VctrsRaiser", "values")
  expect_match(values, "Numeric values stored by new_vctrsraiser()", fixed = TRUE)
  expect_match(values, "accept but ignore them", fixed = TRUE)
  expect_match(shared_argument("VctrsRaiser", "msg"),
               "error, warning, message or custom condition", fixed = TRUE)
  amounts <- shared_argument("DerivedCurrency", "amounts")
  expect_match(amounts, "store in new_derivedcurrency()", fixed = TRUE)
  expect_match(amounts, "format with derivedcurrency_format_amounts()", fixed = TRUE)
  symbol <- shared_argument("DerivedCurrency", "symbol")
  expect_match(symbol, "new_derivedcurrency() does not store it", fixed = TRUE)
  expect_match(symbol, "derivedcurrency_format_amounts() prefixes each amount", fixed = TRUE)
})

test_that("S7 operators without shortcuts document arguments with their calls", {
  rd <- shared_pages_rd_db[["MxS7Bag.Rd"]]
  details <- rd_section_text(rd, "\\details")
  expect_match(details, "`[[`(x, i", fixed = TRUE)
  expect_match(details, "A single integer position.", fixed = TRUE)
  expect_match(details, "`%mx_scale%`(x, k", fixed = TRUE)
  expect_match(details, "Numeric multiplier.", fixed = TRUE)
  # The subset shortcut owns the plural argument in Usage and Arguments.
  expect_identical(rd_argument_items(rd)[["i"]], "Integer positions to keep.")
  expect_false("k" %in% names(rd_argument_items(rd)))
  expect_false(grepl("Integer positions to keep.", details, fixed = TRUE))
})

test_that("S4 method arguments stay with the call even on a separate topic", {
  rd <- shared_pages_rd_db[["ScalarOptionS4.Rd"]]
  details <- rd_section_text(rd, "\\details")
  expect_match(details, "s4_optional_integer(x, present, ...)", fixed = TRUE)
  expect_match(details, "Return 42 when true, otherwise NULL.", fixed = TRUE)
  expect_match(details, "s4_optional_real(x, present, ...)", fixed = TRUE)
  expect_match(details, "Return 2.5 when true, otherwise NULL.", fixed = TRUE)
  # Only the static optional_self() documents present in Arguments.
  expect_identical(
    rd_argument_items(rd)[["present"]], "Return a new instance when true, otherwise NULL."
  )
  expect_false("s4_optional_logical,ScalarOptionS4-method" %in% rd_aliases(rd))
  separate <- shared_pages_rd_db[["optional_logical_s4.Rd"]]
  expect_true("s4_optional_logical,ScalarOptionS4-method" %in% rd_aliases(separate))
  expect_match(rd_section_text(separate, "\\details"), "Return TRUE when requested", fixed = TRUE)
  expect_length(rd_argument_items(separate), 0L)
})

test_that("a shared R topic keeps its argument docs when Rust functions join it (#1590)", {
  db <- shared_pages_rd_db
  expect_true("range_summaries.Rd" %in% names(db))
  rd <- db[["range_summaries.Rd"]]
  args <- rd_argument_items(rd)
  # Every argument appears exactly once: the R block's entries (with the
  # grouped `lower, upper`, and `x` / `...` for the RangeBox S3 methods) plus
  # the one a Rust doc comment documents itself.
  expect_setequal(names(args), c("values", "lower, upper", "outside", "x", "...", "inclusive"))
  expect_false(anyDuplicated(names(args)) > 0L)
  expect_identical(args[["values"]], "A numeric vector.")
  expect_identical(args[["lower, upper"]], "Lower and upper bound of the range.")
  expect_match(args[["outside"]], "moves them onto the nearer bound", fixed = TRUE)
  expect_identical(args[["inclusive"]], "Whether a value equal to a bound counts as inside.")
  # The S3 methods' structural `@param x An object.` / `@param ...` lines
  # would win over the family's entries; the joining blocks leave them out.
  expect_identical(args[["x"]], "A RangeBox object.")
  expect_identical(args[["..."]], "Unused; accepted for S3 method compatibility.")
  expect_false(any(grepl("no documentation available|undocumented|One of|An object|Additional arguments", args)))

  # The page is named and titled by the R block although R/range_summaries.R
  # sorts after R/miniextendr-wrappers.R: the generated blocks that join the
  # page carry `@order NaN` and so are read after it.
  expect_identical(rd_section_text(rd, "\\name"), "range_summaries")
  expect_identical(rd_section_text(rd, "\\title"), "Range summaries")
  expect_match(rd_section_text(rd, "\\section"), "Midpoint between the smallest and the largest", fixed = TRUE)

  # `@inheritParams` fills the arguments of a function on its own page.
  inherited <- rd_argument_items(db[["range_share_within.Rd"]])
  expect_identical(inherited[["values"]], args[["values"]])
  expect_identical(inherited[["lower, upper"]], args[["lower, upper"]])
  expect_length(inherited, 2L)
})

test_that("method-level @describeIn lists S3 methods on the destination page (#1590)", {
  db <- shared_pages_rd_db
  rd <- db[["range_summaries.Rd"]]
  functions <- rd_section_text(rd, "\\section")
  # roxygen2 names an S3 method entry `generic(Class)` and a function `name()`.
  expect_match(functions, "box_width(RangeBox): Width of a range box.", fixed = TRUE)
  expect_match(functions, "rangebox_from_values(): The smallest range box holding every value.", fixed = TRUE)
  usage <- rd_section_text(rd, "\\usage")
  for (call in c("box_width", "box_covers", "rangebox_from_values(values)")) {
    expect_match(usage, call, fixed = TRUE)
  }
  # The methods (and the S3 generic blocks named after them) moved off the
  # class page; `@rdname` and `@describeIn` members share the family page.
  expect_true(all(c("box_width.RangeBox", "box_covers.RangeBox", "rangebox_from_values") %in% rd_aliases(rd)))
  class_page <- db[["RangeBox.Rd"]]
  expect_false(any(grepl("box_width|box_covers|rangebox_from_values", rd_aliases(class_page))))
})

test_that("R6 trait help documents the implementation and its explicit receiver", {
  rd <- shared_pages_rd_db[["ScalerR6.Rd"]]
  expect_true("ScalerR6$Scaler$scale" %in% rd_aliases(rd))
  details <- rd_section_text(rd, "\\details")
  expect_match(details, "ScalerR6$Scaler$scale(.mx_self, x_factor)", fixed = TRUE)
  expect_match(details, "Multiply the stored value in place.", fixed = TRUE)
  expect_match(details, "A non-missing multiplier.", fixed = TRUE)
  expect_false(grepl("substring-corruption", details, fixed = TRUE))
  expect_length(rd_argument_items(rd), 0L)
  expect_match(
    rd_section_text(rd, "\\value"),
    "ScalerR6$Scaler$scale(): The updated numeric value.", fixed = TRUE
  )
  code <- utils::capture.output(tools::Rd2ex(rd))
  expect_true("ScalerR6$Scaler$scale(ScalerR6$new(3), 2)" %in% trimws(code))
  expect_identical(eval(parse(text = code)), 6)
})

test_that("trait-impl methods take the same page tags as inherent methods (#1590)", {
  db <- shared_pages_rd_db
  rd <- db[["range_summaries.Rd"]]
  # `@describeIn` lists the trait method's S3 method; its (wrapped)
  # description is the entry.
  expect_match(
    rd_section_text(rd, "\\section"),
    "box_midpoint(RangeBox): Midpoint of a range box, halfway between its bounds.",
    fixed = TRUE
  )
  usage <- rd_section_text(rd, "\\usage")
  for (call in c("box_midpoint", "box_clamp")) {
    expect_match(usage, call, fixed = TRUE)
  }
  # The S3 generic blocks named after the methods follow them (the alias
  # stays on one page), and their structural `x` / `...` lines stay off the
  # family page: the family's own entries are kept.
  expect_true(all(c("box_midpoint.RangeBox", "box_clamp.RangeBox") %in% rd_aliases(rd)))
  args <- rd_argument_items(rd)
  expect_identical(args[["x"]], "A RangeBox object.")
  expect_identical(args[["..."]], "Unused; accepted for S3 method compatibility.")
  expect_identical(args[["values"]], "A numeric vector.")
  expect_false(grepl("S3 generic for", rd_section_text(rd, "\\description"), fixed = TRUE))

  # `@inheritParams` keeps `box_share()` on the class page and fills `values`
  # from the family page (no generated line blocks the inheritance).
  class_page <- db[["RangeBox.Rd"]]
  expect_true("box_share.RangeBox" %in% rd_aliases(class_page))
  expect_false(any(grepl("box_midpoint|box_clamp", rd_aliases(class_page))))
  class_args <- rd_argument_items(class_page)
  expect_setequal(names(class_args), c("lower", "upper", "x", "values", "..."))
  expect_identical(class_args[["values"]], args[["values"]])
})

test_that("a method split onto its own page documents the S3 method arguments itself (#1590)", {
  args <- rd_argument_items(shared_pages_rd_db[["greeting_build.Rd"]])
  expect_identical(args[["x"]], "A GreetingBuilder.")
  expect_identical(args[["..."]], "Unused; accepted for S3 method compatibility.")
  expect_length(args, 2L)
})

test_that("an opt-in file-stem page keeps generated @param lines only where no function documents the argument (#1590)", {
  db <- shared_pages_rd_db
  expect_true("stem_page_docs.Rd" %in% names(db))
  rd <- db[["stem_page_docs.Rd"]]
  expect_identical(rd_section_text(rd, "\\name"), "stem_page_docs")
  expect_identical(rd_section_text(rd, "\\title"), "Values transformed in place")
  expect_true(all(c("stem_scale", "stem_shift", "stem_floor") %in% rd_aliases(rd)))
  args <- rd_argument_items(rd)
  expect_false(anyDuplicated(names(args)) > 0L)
  expect_setequal(names(args), c("values", "factor", "offset", "direction", "floor"))
  # `values` is documented by the first function only; the generated lines of
  # the other two (written later, so they would win) are dropped.
  expect_identical(args[["values"]], "Numbers to transform.")
  # No function documents `direction`: its generated choice list stays.
  expect_identical(args[["direction"]], "One of \"up\", \"down\".")
  expect_false(any(grepl("no documentation available", args, fixed = TRUE)))
})

test_that("the range-summary functions behave as documented", {
  x <- c(2, 5, 9)
  expect_identical(range_width(x), 7)
  expect_identical(range_within(x, 2, 9, inclusive = TRUE), c(TRUE, TRUE, TRUE))
  expect_identical(range_within(x, 2, 9, inclusive = FALSE), c(FALSE, TRUE, FALSE))
  expect_identical(range_clamp(x, 3, 8), c(3, 5, 8))
  expect_identical(range_clamp(x, 3, 8, outside = "drop"), 5)
  expect_identical(range_midpoint(x), 5.5)
  expect_equal(range_share_within(x, 3, 9), 2 / 3)
  box <- rangebox_from_values(x)
  expect_s3_class(box, "RangeBox")
  expect_identical(box_width(box), 7)
  expect_identical(box_covers(box, c(1, 2, 9, 10)), c(FALSE, TRUE, TRUE, FALSE))
  expect_identical(box_width(new_rangebox(1, 4)), 3)
  expect_identical(box_midpoint(box), 5.5)
  expect_identical(box_clamp(new_rangebox(3, 8), x), c(3, 5, 8))
  expect_equal(box_share(new_rangebox(3, 8), x), 1 / 3)
})

test_that("midpoints of finite range bounds stay finite", {
  limit <- .Machine$double.xmax
  for (v in c(limit, -limit)) {
    expect_identical(range_midpoint(v), v)
    expect_identical(box_midpoint(new_rangebox(v, v)), v)
    expect_identical(S7Range(v, v)@midpoint, v)
  }
  expect_identical(range_midpoint(c(-limit, limit)), 0)
  r <- S7Range(-limit, limit)
  r@midpoint <- 0
  expect_identical(s7_start(r), -limit)
  expect_identical(s7_end(r), limit)
})

test_that("the file-stem page functions behave as documented", {
  x <- c(1, 5)
  expect_identical(stem_scale(x, 2), c(2, 10))
  expect_identical(stem_shift(x, 1), c(2, 6))
  expect_identical(stem_shift(x, 1, direction = "down"), c(0, 4))
  expect_identical(stem_floor(x, 3), c(3, 5))
})

test_that("free functions of one file document a page each, so @inheritSection names another page (#1289)", {
  db <- shared_pages_rd_db
  expect_null(db[["own_page_docs.Rd"]])
  expect_true(all(c("own_page_round.Rd", "own_page_truncate.Rd") %in% names(db)))
  round_rd <- db[["own_page_round.Rd"]]
  truncate_rd <- db[["own_page_truncate.Rd"]]
  # Each page keeps its own title and documents only its own function.
  expect_identical(rd_section_text(round_rd, "\\title"), "Round values to a step")
  expect_identical(rd_section_text(truncate_rd, "\\title"), "Truncate values to a step")
  expect_identical(rd_aliases(round_rd), "own_page_round")
  expect_identical(rd_aliases(truncate_rd), "own_page_truncate")
  # The section is inherited once from the other page, not copied over and
  # over from a merged page that inherits from itself.
  for (rd in list(round_rd, truncate_rd)) {
    sections <- Filter(function(x) identical(attr(x, "Rd_tag"), "\\section"), rd)
    expect_length(sections, 1L)
    expect_match(rd_section_text(rd, "\\section"), "Step rules", fixed = TRUE)
    expect_match(rd_section_text(rd, "\\section"), "step must be positive", fixed = TRUE)
  }
})

test_that("the own-page functions behave as documented", {
  expect_identical(own_page_round(c(1.2, 2.6), 0.5), c(1, 2.5))
  expect_identical(own_page_truncate(c(1.2, -2.6), 0.5), c(1, -2.5))
})
