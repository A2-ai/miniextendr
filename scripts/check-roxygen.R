# Run immediately after wrapper generation and roxygen2. Keep the expectations
# independent of the generated files: an approved Rd diff can still lose a tag.
read_text <- function(path) readLines(path, warn = FALSE, encoding = "UTF-8")
compact <- function(x) trimws(gsub("[[:space:]]+", " ", paste(x, collapse = " ")))
contains <- function(text, key) grepl(key, text, fixed = TRUE)

pipeline <- function(package, wrapper) {
  lines <- read_text(file.path(package, "R", wrapper))
  comments <- compact(sub("^[[:space:]]*#' *", "", grep("^[[:space:]]*#'", lines, value = TRUE)))
  namespace <- parse(file.path(package, "NAMESPACE"), keep.source = FALSE)
  function(file, tag, marker, page, section, rendered = marker, wrapped = marker) {
    src <- read_text(file.path(package, "src/rust", paste0(file, ".rs")))
    rust <- compact(sub("^\\s*/// *", "", grep("^\\s*///", src, value = TRUE)))
    path <- file.path(package, "man", paste0(page, ".Rd"))
    found <- switch(section,
      NAMESPACE = any(vapply(as.list(namespace), identical, logical(1), y = str2lang(rendered))),
      noRd = !file.exists(path),
      if (!file.exists(path)) FALSE else {
        rd <- tools::parse_Rd(path)
        blocks <- Filter(function(x) identical(attr(x, "Rd_tag"), paste0("\\", section)), rd)
        contains(compact(unlist(blocks)), rendered)
      }
    )
    stages <- c(Rust = contains(rust, marker), wrapper = contains(comments, wrapped),
                destination = found)
    if (!all(stages)) {
      sprintf("%s %s [%s] -> %s/%s: Rust %s, wrapper %s, destination %s",
              file, tag, marker, page, section,
              if (stages[1]) "present" else "missing", if (stages[2]) "present" else "missing",
              if (found) "present" else "missing")
    }
  }
}

check <- pipeline("rpkg", "miniextendr-wrappers.R")
producer <- pipeline("tests/cross-package/producer.pkg", "producer.pkg-wrappers.R")
carry <- "roxygen_carry_tests"
shared <- "doc_shared_topic"
gauge <- "S7NonGenericCollision"
probe <- "producer_prose_links_probe"
failures <- c(
  check(carry, "@title", "@title Roxygen carry demo", "roxygen_carry_demo", "title", "Roxygen carry demo"),
  check(carry, "@details", "The second paragraph of the details.", "roxygen_carry_demo", "details"),
  check(carry, "@return", "The second paragraph of the return value, indented.", "roxygen_carry_demo", "value"),
  check(carry, "@examples", "stopifnot(x == roxygen_carry_demo())", "roxygen_carry_demo", "examples"),
  check(carry, "@importFrom", "@importFrom stats median sd", "stats", "NAMESPACE", "importFrom(stats,median,sd)"),
  check(carry, "@importClassesFrom", "@importClassesFrom methods classRepresentation MethodDefinition", "methods", "NAMESPACE", "importClassesFrom(methods,MethodDefinition)"),
  check(carry, "@importMethodsFrom", "@importMethodsFrom methods show initialize", "methods", "NAMESPACE", "importMethodsFrom(methods,initialize)"),
  check("doc_attr_tests", "@name", "@name doc_shared_topic", shared, "name", shared),
  check("doc_attr_tests", "@description", "Shared-page fixtures for standalone and S3 functions.", shared, "description"),
  check("doc_attr_tests", "@concept", "shared documentation fixture", shared, "concept"),
  check("doc_attr_tests", "@keywords", "@keywords utilities methods", shared, "keyword", "utilities"),
  check("doc_attr_tests", "@describeIn", "Formats each input value", shared, "section"),
  check("own_page_docs", "@section", "@section Step rules:", "own_page_round", "section", "Step rules"),
  check("own_page_docs", "@inheritSection", "@inheritSection own_page_round Step rules", "own_page_truncate", "section", "must be positive"),
  check("shared_param_docs", "@inheritParams", "@inheritParams range_summaries", "range_share_within", "arguments", "Lower and upper bound of the range."),
  check("shared_param_docs", "@returns", "A number between 0 and 1", "range_share_within", "value"),
  check("r_wrapper_attrs", "@exportS3Method", "@exportS3Method tibble::as_tibble", "mx_delayed_rows", "NAMESPACE", "S3method(tibble::as_tibble,mx_delayed_rows)"),
  check("s3_methods_on_s7_tests", "@rawNamespace", 'S3method(toString, "miniextendr::S3OnS7", toString.S3OnS7)', "S3OnS7", "NAMESPACE"),
  check("export_control_tests", "@noRd", "@noRd @export", "print.mx_hidden", "noRd", wrapped = "@noRd @export @method print mx_hidden"),
  check("export_control_tests", "@export", "@noRd @export", "print.mx_hidden", "NAMESPACE", "S3method(print,mx_hidden)", "@noRd @export @method print mx_hidden"),
  check("r6_tests", "@aliases", "@aliases r6_standalone_add", "rpkg_r6_standalone", "alias", "r6_standalone_add"),
  # roxygen2 supplies this alias from setMethod(), not a literal @aliases tag.
  check("class_system_matrix", "S4 method alias", "s4_trait_MatrixCounter_custom_add,CounterTraitS4-method",
        "CounterTraitS4", "alias", wrapped = "@name s4_trait_MatrixCounter_custom_add @rdname CounterTraitS4"),
  check("scalar_option_return_tests", "@rdname", "@rdname optional_logical_s4", "optional_logical_s4", "alias", "s4_optional_logical,ScalarOptionS4-method"),
  check("scalar_option_return_tests", "S4 @param", "Return TRUE when requested, otherwise NULL.", "optional_logical_s4", "details"),
  check("rdata_read_only_tests", "R6 @field", "The id (read-only active binding).", "ReadOnlyR6", "section"),
  check("class_system_matrix", "R6 trait @param", "A non-missing multiplier.", "ScalerR6", "details"),
  check("class_system_matrix", "R6 trait @return", "The updated numeric value.", "ScalerR6", "value"),
  check("class_system_matrix", "R6 trait @examples", "ScalerR6$Scaler$scale(ScalerR6$new(3), 2)", "ScalerR6", "examples"),
  check("s7_tests", "constructor @param", "Numeric vector held by the gauge.", gauge, "arguments"),
  check("s7_tests", "constructor @return", "A gauge that stores the supplied values.", gauge, "value"),
  check("s7_tests", "constructor @examples", "S7NonGenericCollision(c(2, 3))", gauge, "examples"),
  check("rdata_sidecar_tests", "Env prose", "Env class registration for SidecarRaw (u8 scalar sidecar testing).", "SidecarRaw", "description"),
  check("trait_class_env_tests", "Vctrs @param", "Numeric amounts.", "TraitEnvVctrs", "arguments"),
  producer("lib", "@eval", "Twice the input plus one.", probe, "value"),
  producer("lib", "@template", "@template calculation", probe, "details", "The input is doubled."),
  producer("lib", "@templateVar", "One is added to the result.", probe, "details")
)
if (length(failures)) {
  writeLines(failures, stderr())
  stop(length(failures), " documentation markers failed", call. = FALSE)
}
