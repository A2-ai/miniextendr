test_that("match_arg default (NULL) picks first choice", {
  expect_equal(match_arg_set_mode(), "Fast")
  expect_equal(match_arg_set_status(), "InProgress")
  expect_equal(match_arg_set_priority(), "Low")
})

test_that("match_arg exact match", {
  expect_equal(match_arg_set_mode("Fast"), "Fast")
  expect_equal(match_arg_set_mode("Safe"), "Safe")
  expect_equal(match_arg_set_mode("Debug"), "Debug")
})

test_that("match_arg partial match", {
  expect_equal(match_arg_set_mode("F"), "Fast")
  expect_equal(match_arg_set_mode("Sa"), "Safe")
  expect_equal(match_arg_set_mode("D"), "Debug")
})

test_that("match_arg rename_all snake_case", {
  expect_equal(match_arg_set_status("in_progress"), "InProgress")
  expect_equal(match_arg_set_status("completed"), "Completed")
  expect_equal(match_arg_set_status("not_started"), "NotStarted")
})

test_that("match_arg variant rename", {
  expect_equal(match_arg_set_priority("lo"), "Low")
  expect_equal(match_arg_set_priority("med"), "Medium")
  expect_equal(match_arg_set_priority("hi"), "High")
})

test_that("match_arg factor input", {
  expect_equal(match_arg_set_mode(factor("Fast")), "Fast")
  expect_equal(match_arg_set_mode(factor("Debug")), "Debug")
})

test_that("match_arg ambiguous partial errors", {
  # "S" matches both "Safe" and... no, only "Safe" starts with "S"

  # For Mode: "Fast", "Safe", "Debug" — no ambiguity possible with single-char prefixes
  # For Status: "in_progress", "completed", "not_started" — "n" matches "not_started" only
  # This is a valid partial
  expect_equal(match_arg_set_status("n"), "NotStarted")
})

test_that("match_arg invalid string errors", {
  expect_error(match_arg_set_mode("Invalid"), "should be one of")
  expect_error(match_arg_set_mode("X"), "should be one of")
})

test_that("match_arg non-character input errors", {
  expect_error(match_arg_set_mode(123), "must be NULL or a character vector")
  expect_error(match_arg_set_mode(TRUE), "must be NULL or a character vector")
})

test_that("match_arg mixed params", {
  expect_equal(match_arg_mixed(42L, "Safe"), "x=42, mode=Safe")
  # mode defaults to NULL (→ first choice)
  expect_equal(match_arg_mixed(42L), "x=42, mode=Fast")
})

test_that("match_arg with explicit default", {
  # Default is "Safe" (not NULL → first choice)
  expect_equal(match_arg_with_default(), "Safe")
  expect_equal(match_arg_with_default("Fast"), "Fast")
  expect_equal(match_arg_with_default("Debug"), "Debug")
})

test_that("generated argument help lists the default choice first", {
  topic <- "match_arg_with_default.Rd"
  path <- file.path(getNamespaceInfo("miniextendr", "path"), "man", topic)
  page <- if (file.exists(path)) tools::parse_Rd(path) else tools::Rd_db("miniextendr")[[topic]]
  args <- Filter(function(node) identical(attr(node, "Rd_tag"), "\\arguments"), page)[[1L]]
  mode <- Filter(function(node) identical(attr(node, "Rd_tag"), "\\item") &&
                   identical(as.character(node[[1L]]), "mode"), args)[[1L]]
  choices <- eval(formals(match_arg_with_default)$mode, baseenv())
  expect_identical(paste(unlist(mode[[2L]]), collapse = ""),
                   paste0("One of ", paste(encodeString(choices, quote = '"'), collapse = ", "), "."))
})

test_that("match_arg choices accessors", {
  expect_equal(match_arg_mode_choices(), c("Fast", "Safe", "Debug"))
  expect_equal(match_arg_status_choices(), c("in_progress", "completed", "not_started"))
  expect_equal(match_arg_priority_choices(), c("lo", "med", "hi"))
})

test_that("match_arg return value is character", {
  result <- match_arg_return_mode("Debug")
  expect_equal(result, "Debug")
  expect_type(result, "character")
})

# ============================================================================
# choices() tests — idiomatic match.arg for string parameters
# ============================================================================

test_that("choices: default picks first choice", {
  # First choice is "pearson"
  expect_equal(choices_correlation(1.0, 2.0), "method=pearson, x=1, y=2")
  # First choice is "red"
  expect_equal(choices_color(), "color=red")
})

test_that("choices: exact match", {
  expect_equal(choices_correlation(1.0, 2.0, "pearson"), "method=pearson, x=1, y=2")
  expect_equal(choices_correlation(1.0, 2.0, "kendall"), "method=kendall, x=1, y=2")
  expect_equal(choices_correlation(1.0, 2.0, "spearman"), "method=spearman, x=1, y=2")
})

test_that("choices: partial match", {
  expect_equal(choices_correlation(1.0, 2.0, "p"), "method=pearson, x=1, y=2")
  expect_equal(choices_correlation(1.0, 2.0, "k"), "method=kendall, x=1, y=2")
  expect_equal(choices_correlation(1.0, 2.0, "sp"), "method=spearman, x=1, y=2")
})

test_that("choices: invalid value errors", {
  expect_error(choices_correlation(1.0, 2.0, "invalid"), "should be one of")
  expect_error(choices_color("purple"), "should be one of")
})

test_that("choices: mixed with regular params", {
  expect_equal(choices_mixed(42L, "fast", TRUE), "n=42, mode=fast, verbose=true")
  # mode defaults to first choice
  expect_equal(choices_mixed(42L, verbose = TRUE), "n=42, mode=fast, verbose=true")
})

# ============================================================================
# several_ok tests — multi-value match.arg
# ============================================================================

test_that("several_ok: default returns all choices", {
  expect_equal(choices_multi_color(), "red, green, blue")
})

test_that("several_ok: subset selection", {
  expect_equal(choices_multi_color(c("red", "blue")), "red, blue")
})

test_that("several_ok: single value still works", {
  expect_equal(choices_multi_color("green"), "green")
})

test_that("several_ok: invalid value errors", {
  expect_error(choices_multi_color("purple"), "should be one of")
})

test_that("several_ok: mixed with regular params", {
  expect_equal(choices_multi_metrics(1L, c("mean", "sd")), "n=1, metrics=mean+sd")
  # metrics defaults to all choices
  expect_equal(choices_multi_metrics(1L), "n=1, metrics=mean+median+sd+var")
})

# ============================================================================
# match_arg + several_ok tests — enum-based multi-value
# ============================================================================

test_that("match_arg several_ok: default returns all variants", {
  expect_equal(match_arg_multi_mode(), "Fast, Safe, Debug")
})

test_that("match_arg several_ok: subset selection", {
  expect_equal(match_arg_multi_mode(c("Fast", "Debug")), "Fast, Debug")
})

test_that("match_arg several_ok: single value", {
  expect_equal(match_arg_multi_mode("Safe"), "Safe")
})

test_that("match_arg several_ok: invalid value errors", {
  expect_error(match_arg_multi_mode("Invalid"), "should be one of")
})

test_that("match_arg several_ok: mixed with regular params", {
  expect_equal(match_arg_multi_priority(1L, c("lo", "hi")), "n=1, priorities=lo+hi")
  # priorities defaults to all choices
  expect_equal(match_arg_multi_priority(1L), "n=1, priorities=lo+med+hi")
})

# ============================================================================
# Container variant tests — Box<[T]>, &[T], [T; N]
# ============================================================================

test_that("match_arg several_ok Box<[T]>: default returns all variants", {
  expect_equal(match_arg_multi_mode_boxed(), "Fast, Safe, Debug")
})

test_that("match_arg several_ok Box<[T]>: subset selection", {
  expect_equal(match_arg_multi_mode_boxed(c("Fast", "Debug")), "Fast, Debug")
})

test_that("match_arg several_ok Box<[T]>: single value", {
  expect_equal(match_arg_multi_mode_boxed("Safe"), "Safe")
})

test_that("match_arg several_ok Box<[T]>: invalid value errors", {
  expect_error(match_arg_multi_mode_boxed("Invalid"), "should be one of")
})

test_that("match_arg several_ok &[T]: default returns all variants", {
  expect_equal(match_arg_multi_mode_slice(), "Fast, Safe, Debug")
})

test_that("match_arg several_ok &[T]: subset selection", {
  expect_equal(match_arg_multi_mode_slice(c("Safe", "Debug")), "Safe, Debug")
})

test_that("match_arg several_ok &[T]: single value", {
  expect_equal(match_arg_multi_mode_slice("Fast"), "Fast")
})

test_that("match_arg several_ok &[T]: invalid value errors", {
  expect_error(match_arg_multi_mode_slice("Bad"), "should be one of")
})

test_that("match_arg several_ok [T; N]: exact length works", {
  expect_equal(match_arg_multi_mode_array(c("Fast", "Debug")), "Fast, Debug")
  expect_equal(match_arg_multi_mode_array(c("Safe", "Fast")), "Safe, Fast")
})

test_that("match_arg several_ok [T; N]: wrong length is an argument error (#1591)", {
  # Too few values
  expect_error(
    match_arg_multi_mode_array("Fast"),
    "'modes' must be of length 2: got length 1",
    fixed = TRUE,
    class = "rust_error"
  )
  # Too many values
  expect_error(
    match_arg_multi_mode_array(c("Fast", "Safe", "Debug")),
    "'modes' must be of length 2: got length 3",
    fixed = TRUE
  )
})

test_that("match_arg several_ok [T; N]: any invalid value errors in the prelude (#1472)", {
  expect_error(match_arg_multi_mode_array(c("Foo", "Bar")), "should be one of")
  # One bad element used to be dropped by match.arg(several.ok = TRUE) and only
  # surfaced as the array length mismatch; the strict prelude names it instead.
  expect_error(
    match_arg_multi_mode_array(c("Fast", "Invalid")),
    "'modes' element 2 \\(\"Invalid\"\\) should be one of"
  )
})

# ============================================================================
# several_ok is strict (#1472): every element must match; NULL selects all
# ============================================================================

test_that("several_ok: an unmatched element errors even when another matches", {
  expect_error(
    choices_multi_color(c("red", "purple")),
    "'colors' element 2 \\(\"purple\"\\) should be one of \"red\", \"green\", \"blue\""
  )
  expect_error(match_arg_multi_mode(c("Fast", "zzz")), "'modes' element 2 \\(\"zzz\"\\) should be one of")
  expect_error(match_arg_multi_mode_boxed(c("zzz", "Fast")), "'modes' element 1")
  expect_error(match_arg_multi_mode_slice(c("Fast", NA)), "'modes' must not be NA", fixed = TRUE)
  expect_error(match_arg_multi_priority(1L, c("lo", "middle")), "'priorities' element 2")
})

test_that("several_ok: the error is attributed to the wrapper's call, not the helper", {
  e <- tryCatch(match_arg_multi_mode(c("Fast", "zzz")), error = identity)
  expect_identical(conditionCall(e)[[1L]], as.name("match_arg_multi_mode"))
})

test_that("several_ok: NULL selects every choice, like an omitted argument", {
  expect_equal(choices_multi_color(NULL), "red, green, blue")
  expect_equal(match_arg_multi_mode(NULL), "Fast, Safe, Debug")
  expect_equal(match_arg_return_modes(NULL), c("Fast", "Safe", "Debug"))
})

test_that("several_ok: non-character and empty input error", {
  expect_error(match_arg_multi_mode(1L), "'modes' must be NULL or a character vector")
  expect_error(match_arg_multi_mode(character()), "'modes' must be of length >= 1")
})

test_that("several_ok: partial matching still applies per element", {
  expect_equal(match_arg_multi_mode(c("F", "D")), "Fast, Debug")
  expect_equal(choices_multi_metrics(2L, c("mea", "s")), "n=2, metrics=mean+sd")
  # An ambiguous prefix matches nothing uniquely, so it is an error, not a drop.
  expect_error(
    choices_multi_metrics(2L, c("me", "s")),
    "'metrics' element 1 \\(\"me\"\\) should be one of"
  )
})

# ============================================================================
# Option<T>: the optional scalar form (#1473)
# ============================================================================

test_that("Option<T> match_arg: omitted and NULL both mean no choice", {
  expect_equal(match_arg_optional_mode(), "none")
  expect_equal(match_arg_optional_mode(NULL), "none")
  # The formal defaults to NULL, not to the choice vector.
  expect_null(formals(match_arg_optional_mode)$mode)
})

test_that("Option<T> match_arg: a value is matched like the plain form", {
  expect_equal(match_arg_optional_mode("Safe"), "Safe")
  expect_equal(match_arg_optional_mode("D"), "Debug")
  expect_equal(match_arg_optional_mode(factor("Fast")), "Fast")
  expect_error(match_arg_optional_mode("nope"), "should be one of")
  expect_error(match_arg_optional_mode(c("Fast", "Safe")), "must be of length 1")
})

test_that("Option<String> choices: NULL formal, matched when given", {
  expect_equal(choices_optional_color(), "none")
  expect_equal(choices_optional_color(NULL), "none")
  expect_equal(choices_optional_color("gr"), "green")
  expect_error(choices_optional_color("purple"), "should be one of")
  expect_null(formals(choices_optional_color)$color)
})

test_that("Option<T> match_arg: mixed with a regular parameter", {
  expect_equal(match_arg_optional_mixed(3L), "n=3, mode=none")
  expect_equal(match_arg_optional_mixed(3L, "Fast"), "n=3, mode=Fast")
})

# ============================================================================
# IntoR for Vec<MatchArgEnum> — round-trip return test (#148)
# ============================================================================

test_that("Vec<Mode> round-trips to R character vector", {
  # Default (NULL → all variants)
  result <- match_arg_return_modes()
  expect_type(result, "character")
  expect_equal(result, c("Fast", "Safe", "Debug"))
})

test_that("Vec<Mode> subset round-trips to R character vector", {
  result <- match_arg_return_modes(c("Safe", "Debug"))
  expect_type(result, "character")
  expect_equal(result, c("Safe", "Debug"))
})

test_that("Vec<Mode> single value round-trips to R character vector", {
  result <- match_arg_return_modes("Fast")
  expect_type(result, "character")
  expect_equal(result, "Fast")
})

# ============================================================================
# Foreign-type MatchArg — log::LevelFilter (feature = "log")
# ============================================================================

test_that("foreign-type MatchArg: log::LevelFilter choices are baked into wrapper", {
  skip_if_not(exists("match_arg_log_level"), "match_arg_log_level not available (log feature off)")
  expect_equal(match_arg_log_level("info"), "info")
  expect_equal(match_arg_log_level("debug"), "debug")
  expect_equal(match_arg_log_level("off"), "off")
  # partial match: "err" → "error" (match.arg semantics)
  expect_equal(match_arg_log_level("err"), "error")
  expect_error(match_arg_log_level("loud"), "should be one of")  # match.arg's own error
})

# ============================================================================
# Auto-doc fixtures — @param auto-injected from enum choices
# ============================================================================

test_that("match_arg_auto_doc_mode behaves like a plain match_arg param", {
  expect_equal(match_arg_auto_doc_mode(), "Fast") # NULL default → first choice
  expect_equal(match_arg_auto_doc_mode("Sa"), "Safe") # partial match
  expect_error(match_arg_auto_doc_mode("nope"), "should be one of")
})

test_that("match_arg_auto_doc_modes several_ok accepts subsets", {
  expect_equal(match_arg_auto_doc_modes("Fast"), "Fast")
  expect_equal(match_arg_auto_doc_modes(c("Safe", "Debug")), "Safe, Debug")
  # several.ok = TRUE + missing arg: match.arg returns the FULL choices vector
  expect_equal(match_arg_auto_doc_modes(), "Fast, Safe, Debug")
  expect_error(match_arg_auto_doc_modes("nope"), "should be one of")
})

test_that("match_arg enum with variants named like associated items round-trips (#1730)", {
  expect_equal(match_arg_on_failure_choices(), c("error", "value", "output"))
  expect_equal(match_arg_on_failure("error"), "error")
  expect_equal(match_arg_on_failure("value"), "value")
  expect_equal(match_arg_on_failure("output"), "output")
  expect_equal(match_arg_on_failure(), "error") # NULL default -> first choice
  expect_equal(match_arg_on_failure("err"), "error") # partial match
  expect_equal(match_arg_on_failures(c("output", "error")), c("output", "error"))
  expect_error(match_arg_on_failure("warn"), "should be one of")
})

test_that("match_arg_param() in a body agrees with a match_arg parameter (#1741)", {
  # `match_arg_fill()` matches `fill` in its R wrapper (`.miniextendr_match_arg`);
  # `match_arg_param_fill()` takes it as a raw SEXP and matches it in Rust with
  # `match_arg_param()`; `match_arg_converted_fill()` has no `match_arg`
  # attribute, so its Rust conversion matches it (#1767). All are called as
  # `f(x)`, so even the condition call must be the same. Only the conversion
  # adds `e$rust_type`, so the field list is compared between the first two.
  outcome <- function(f, x) {
    r <- tryCatch(f(x), error = function(e) e)
    if (!inherits(r, "error")) {
      return(r)
    }
    list(
      class = class(r),
      message = conditionMessage(r),
      param = r$param,
      kind = r$kind,
      fields = names(unclass(r)),
      call = conditionCall(r)
    )
  }
  wrapped <- miniextendr:::match_arg_fill
  in_body <- miniextendr:::match_arg_param_fill
  converted <- miniextendr:::match_arg_converted_fill
  layers <- c("rust_error", "simpleError", "error", "condition")
  one_of <- "'fill' should be one of \"drop\", \"draw\", \"error\""
  not_scalar <- "'fill' must be of length 1"
  not_character <- "'fill' must be NULL or a character vector"
  is_na <- "'fill' must not be NA"
  # input, then the choice or the error message both must give.
  rows <- list(
    list(NULL, "drop"),
    list(c("drop", "draw", "error"), "drop"),
    list(factor("draw"), "draw"),
    list(factor(c("drop", "draw", "error")), "drop"),
    list("draw", "draw"),
    list("dro", "drop"),
    list("e", "error"),
    list("dr", one_of),
    list("zzz", one_of),
    list("", one_of),
    list(NA_character_, is_na),
    list(factor(NA_character_), is_na),
    list(c("drop", "draw"), not_scalar),
    list(c("drop", NA), is_na),
    list(factor(c("drop", NA)), is_na),
    list(c(NA_character_, NA_character_), is_na),
    list(c("draw", "drop", "error"), not_scalar),
    list(c(a = "drop", b = "draw", c = "error"), not_scalar),
    list(character(0), not_scalar),
    list(1L, not_character),
    list(2.5, not_character),
    list(NA, is_na),
    list(NA_real_, is_na),
    list(c(1, NA), is_na),
    list(list("drop"), not_character)
  )
  for (row in rows) {
    x <- row[[1]]
    label <- paste(deparse(x), collapse = "")
    want <- outcome(wrapped, x)
    got <- outcome(in_body, x)
    expect_identical(got, want, info = label)
    by_conversion <- outcome(converted, x)
    if (is.list(want)) {
      expect_identical(by_conversion$fields, c(want$fields, "rust_type"), info = label)
      by_conversion$fields <- want$fields
    }
    expect_identical(by_conversion, want, info = label)
    if (is.list(want)) {
      expect_identical(want$message, row[[2]], info = label)
      expect_identical(want$class, layers, info = label)
      expect_identical(want$kind, "conversion", info = label)
      expect_identical(want$param, "fill", info = label)
      expect_equal(want$call, quote(f(x)), info = label)
    } else {
      expect_identical(want, row[[2]], info = label)
    }
  }
  # An omitted argument is the formal default, the full choice vector.
  expect_identical(wrapped(), "drop")
})

test_that("match_arg_param_with_default() follows a default = parameter's rotated formal (#1767)", {
  # `match_arg_with_default()` has `#[miniextendr(match_arg, default = "\"Safe\"")]`,
  # so its formal and its check's choices are `c("Safe", "Fast", "Debug")`;
  # `match_arg_param_with_default_mode()` matches a raw SEXP in the body with
  # `match_arg_param_with_default::<Mode>(.., "mode", Mode::Safe)`.
  outcome <- function(f, x) {
    r <- tryCatch(f(x), error = function(e) e)
    if (!inherits(r, "error")) {
      return(r)
    }
    list(
      class = class(r),
      message = conditionMessage(r),
      param = r$param,
      kind = r$kind,
      fields = names(unclass(r)),
      call = conditionCall(r)
    )
  }
  wrapped <- match_arg_with_default
  in_body <- miniextendr:::match_arg_param_with_default_mode
  one_of <- "'mode' should be one of \"Safe\", \"Fast\", \"Debug\""
  not_scalar <- "'mode' must be of length 1"
  rows <- list(
    # The issue's table: the default is the first choice of the rotated
    # formal, and only that vector counts as the formal itself.
    list(NULL, "Safe"),
    list(c("Safe", "Fast", "Debug"), "Safe"),
    list(c("Fast", "Safe", "Debug"), not_scalar),
    list("zzz", one_of),
    # A factor is read as its labels.
    list(factor(c("Safe", "Fast", "Debug")), "Safe"),
    list(factor(c("Fast", "Safe", "Debug")), not_scalar),
    # Matching itself does not depend on the order.
    list("Fast", "Fast"),
    list("Fa", "Fast"),
    list("D", "Debug"),
    list(NA_character_, "'mode' must not be NA"),
    list(1L, "'mode' must be NULL or a character vector")
  )
  for (row in rows) {
    x <- row[[1]]
    label <- paste(deparse(x), collapse = "")
    want <- outcome(wrapped, x)
    expect_identical(outcome(in_body, x), want, info = label)
    if (is.list(want)) {
      expect_identical(want$message, row[[2]], info = label)
      expect_identical(want$param, "mode", info = label)
      expect_equal(want$call, quote(f(x)), info = label)
    } else {
      expect_identical(want, row[[2]], info = label)
    }
  }
  expect_identical(wrapped(), "Safe")
})

test_that("an NA in a choice argument is refused as NA, unless it matches a choice", {
  na <- function(param) sprintf("'%s' must not be NA", param)
  # Whatever the length: a longer value is refused for its NA, not its length.
  for (x in list(NA, NA_character_, NA_real_, factor(NA), c("Fast", NA), factor(c("Fast", NA)))) {
    label <- paste(deparse(x), collapse = "")
    expect_error(match_arg_set_mode(x), na("mode"), fixed = TRUE, info = label)
    expect_error(miniextendr:::match_arg_converted_fill(x), na("fill"), fixed = TRUE, info = label)
    expect_error(match_arg_multi_mode(x), na("modes"), fixed = TRUE, info = label)
  }
  expect_error(match_arg_multi_mode(c("Fast", NA_character_)), na("modes"), fixed = TRUE)
  # pmatch() matches NA_character_ to a choice spelled "NA", so it selects it,
  # in the wrapper's check and in the conversion alike.
  expect_identical(miniextendr:::match_arg_na_choice(NA_character_), "NA")
  expect_identical(miniextendr:::match_arg_na_choice_converted(NA_character_), "NA")
  expect_identical(miniextendr:::match_arg_na_choices(c("Drop", NA_character_)), "Drop,NA")
  # A value that is not character is not matched: an NA in it is refused.
  expect_error(miniextendr:::match_arg_na_choice(NA), na("keep"), fixed = TRUE)
  # A longer value holding an NA that selects "NA" is refused for its length.
  expect_error(
    miniextendr:::match_arg_na_choice(c("Drop", NA)),
    "'keep' must be of length 1",
    fixed = TRUE
  )
  expect_error(
    miniextendr:::match_arg_na_choice_converted(c("Drop", NA)),
    "'keep' must be of length 1",
    fixed = TRUE
  )
  expect_error(miniextendr:::match_arg_na_choice_converted(NA), na("keep"), fixed = TRUE)
  expect_error(miniextendr:::match_arg_na_choices(NA), na("keep"), fixed = TRUE)
  # NULL keeps its meaning (the first choice, or every choice), and a value
  # without NA keeps its message.
  expect_identical(miniextendr:::match_arg_na_choice(NULL), "Drop")
  expect_identical(miniextendr:::match_arg_na_choices(NULL), "Drop,NA")
  expect_error(match_arg_set_mode("zzz"), "'mode' should be one of", fixed = TRUE)
  expect_error(match_arg_set_mode(1), "'mode' must be NULL or a character vector", fixed = TRUE)
})

test_that("literal choice labels survive generation of the R wrapper", {
  labels <- c('12"', "C:\\temp", "line\nbreak", "caf\u00e9", "100%", "brace}")
  expect_identical(eval(formals(choices_label)$label), labels)
  expect_identical(choices_label(), labels[[1L]])
  expect_identical(vapply(labels, choices_label, character(1), USE.NAMES = FALSE), labels)
})
