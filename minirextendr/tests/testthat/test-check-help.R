# No Rust compiler, R package load or example execution is needed. The
# wrapper deliberately contains a top-level stop and the example a function.
help_fixture <- function(rust, wrapper, rd, env = parent.frame()) {
  root <- withr::local_tempdir(.local_envir = env)
  fs::dir_create(file.path(root, c("src/rust", "R", "man")))
  writeLines(rust, file.path(root, "src/rust/lib.rs"))
  writeLines(c("stop('not evaluated')", wrapper), file.path(root, "R/test-wrappers.R"))
  writeLines(rd, file.path(root, "man/not-the-alias.Rd"))
  root
}

test_that("the generated binding owns the example, not a local assignment in it", {
  root <- help_fixture(
    c("/// @examples", "/// f <- function(x) x", "/// show.box(f(1))",
      "#[miniextendr(", "    s3(generic = \"show\"),", ")]", "pub fn show_box() {}"),
    c("# Generated from Rust fn `show_box` (lib.rs:7:8)", "#' @examples",
      "#' f <- function(x) x", "#' show.box(f(1))", "show.box <- function(x) x"),
    c("\\name{shared}", "\\alias{show.box}", "\\examples{", "f <- function(x) x", "show.box(f(1))", "}")
  )
  report <- miniextendr_check_help(root)
  expect_identical(report$topic, "show.box")
  expect_identical(report$line, 1L)
  expect_true(report$wrapper && report$rd)
})

test_that("a duplicate call needs its own occurrence in both outputs", {
  root <- help_fixture(
    c("/// @examples f()", "/// @examples f()", "#[miniextendr]", "pub fn f() {}"),
    c("# Generated from Rust fn `f` (lib.rs:4:8)", "#' @examples f()", "f <- function() 1"),
    c("\\name{f}", "\\alias{f}", "\\examples{", "f()", "# f()", "f() + 1", "}")
  )
  report <- miniextendr_check_help(root, error_on_loss = FALSE)
  expect_identical(report$wrapper, c(TRUE, FALSE))
  expect_identical(report$rd, c(TRUE, FALSE))
  expect_error(miniextendr_check_help(root), "lib.rs:2 @examples.*wrapper and Rd")
})

test_that("shared pages do not excuse the wrong wrapper or a missing argument", {
  root <- help_fixture(
    c("/// @rdname both", "/// @param x First coordinate.", "/// @returns `x` unchanged.",
      "/// @details An extra", "///   line.", "/// @examples a(1)", "#[miniextendr]",
      "pub fn a() {}", "/// @describeIn both Second.", "/// @examples b()",
      "#[miniextendr]", "pub fn b() {}"),
    c("# Generated from Rust fn `a` (lib.rs:8:8)", "#' @param x (no documentation available)",
      "#' @return `x` unchanged.", "#' @details An extra line.", "#' @examples b()",
      "a <- function(x) x", "# Generated from Rust fn `b` (lib.rs:12:8)",
      "#' @examples a(1)", "b <- function() 2"),
    c("\\name{both}", "\\alias{a}", "\\alias{b}",
      "\\arguments{\\item{y}{First coordinate.}}", "\\value{\\code{x} unchanged.}",
      "\\examples{", "a(1)", "b()", "}")
  )
  tags <- c("examples", "param", "return", "details")
  report <- miniextendr_check_help(root, tags, FALSE)
  expect_identical(report$wrapper, c(FALSE, TRUE, TRUE, FALSE, FALSE))
  expect_identical(report$rd, c(FALSE, TRUE, FALSE, TRUE, TRUE))
  expect_true(all(report$topic == "both"))
  expect_error(miniextendr_check_help(root, tags), "lib.rs:4 @details.*Rd")
})

test_that("an inline constructor and a non-public trait method share class help", {
  root <- help_fixture(
    c("#[miniextendr(s7)]", "impl Boxed {", "    /// @return New object.",
      "    /// @examples Boxed(1)", "    pub fn new() -> Self { todo!() }", "}",
      "#[miniextendr]", "impl Add for Boxed {", "    /// @param by Amount.",
      "    /// @examples add(2)", "    fn add() {}", "}"),
    c("# Generated from Rust impl `Boxed` (lib.rs:2:6)", "#' @rdname Boxed",
      "Boxed <- S7::new_class('Boxed')", "# Generated from Rust impl `Add` for `Boxed` (lib.rs:8:14)",
      "#' @details \\describe{\\item{\\code{by}}{Amount.}}", "#' @examples add(2)"),
    c("\\name{Boxed}", "\\alias{Boxed}", "\\details{\\describe{\\item{\\code{by}}{Amount.}}}",
      "\\examples{", "add(2)", "}")
  )
  report <- miniextendr_check_help(root, c("param", "return", "examples"), FALSE)
  expect_identical(report$line, c(3L, 4L, 9L, 10L))
  expect_identical(report$wrapper, c(FALSE, FALSE, TRUE, TRUE))
  expect_identical(report$rd, report$wrapper)
})

test_that("a stale wrapper and an empty inventory do not pass", {
  root <- help_fixture(c("/// @noRd", "/// @examples f()", "pub fn f() {}"),
                       "# Generated from Rust fn `f` (lib.rs:3:8)", "\\name{f}")
  expect_error(miniextendr_check_help(root), "No selected")
  writeLines("pub fn g() {}", file.path(root, "src/rust/lib.rs"))
  expect_error(miniextendr_check_help(root), "Stale source location")
  expect_error(miniextendr_check_help(withr::local_tempdir()), "Build the wrappers")
})

test_that("the showcase preserves class, grouped and multiline arguments", {
  skip_if_no_local_repo()
  root <- file.path(find_miniextendr_repo(), "examples", "pigworld")
  report <- miniextendr_check_help(root, c("param", "return", "examples"))
  expect_true(all(c("World", "distance") %in% report$topic))
  expect_true(all(c("param", "return", "examples") %in% report$tag))
})

test_that("a private helper may opt out, but a public wrapper cannot silently hide an example", {
  root <- help_fixture(
    c("/// @examples hidden()", "#[miniextendr(noexport)]", "pub fn hidden() {}",
      "/// @examples visible()", "#[miniextendr]", "pub fn visible() {}"),
    c("# Generated from Rust fn `hidden` (lib.rs:3:8)", "#' @examples hidden()",
      "#' @noRd", "hidden <- function() 1",
      "# Generated from Rust fn `visible` (lib.rs:6:8)", "#' @examples visible()",
      "#' @noRd", "visible <- function() 2"),
    "\\name{unrelated}"
  )
  report <- miniextendr_check_help(root, error_on_loss = FALSE)
  expect_identical(report$topic, "visible")
  expect_true(report$wrapper && !report$rd)
})

test_that("a Markdown link may become a label, but code and list contents still matter", {
  root <- help_fixture(
    c("/// @param x,y Call [first()][pkg::first] on `x[1]`.",
      "/// @details Choose *one*:", "/// - Red", "/// - Green", "/// @return [first()] with `x[1]`.",
      "#[miniextendr]", "pub fn pick() {}"),
    c("# Generated from Rust fn `pick` (lib.rs:7:8)",
      "#' @param x,y Call [first()][pkg::first] on `x[1]`.",
      "#' @details Choose *one*:", "#' - Red", "#' - Green", "#' @returns [first()] with `x[1]`.",
      "pick <- function(x, y) x[1]"),
    c("\\name{pick}", "\\arguments{\\item{x, y}{Call \\code{\\link[first]{first()}} on \\code{x[1]}.}}",
      "\\details{Choose \\emph{one}: \\itemize{\\item Red \\item Green}}",
      "\\value{\\code{first()} with \\code{x1}.}")
  )
  report <- miniextendr_check_help(root, c("param", "details", "return"), FALSE)
  expect_true(all(report$wrapper))
  expect_identical(report$rd, c(TRUE, TRUE, FALSE))
})

test_that("the Rd stage preserves example execution guards and percent operators", {
  root <- help_fixture(
    c("/// @examples", "/// \\dontrun{f()}", "/// \\donttest{5 %/% 2}", "pub fn f() {}"),
    c("# Generated from Rust fn `f` (lib.rs:4:8)", "#' @examples",
      "#' \\dontrun{f()}", "#' \\donttest{5 %/% 2}", "f <- function() 1"),
    c("\\name{f}", "\\examples{", "\\dontrun{f()}", "\\donttest{5 \\%/\\% 2}", "}")
  )
  expect_true(miniextendr_check_help(root)$rd)
  writeLines(c("\\name{f}", "\\examples{", "f()", "\\donttest{5 \\%/\\% 2}", "}"),
             file.path(root, "man/not-the-alias.Rd"))
  expect_error(miniextendr_check_help(root), "lib.rs:1 @examples.*: Rd")
})

test_that("a missing binding cannot shrink a passing inventory", {
  root <- help_fixture(
    c("/// @examples kept()", "#[miniextendr]", "pub fn kept() {}",
      "/// @param x A number.", "/// @examples lost(1)", "/// @examples lost(2)",
      "#[miniextendr(", "    invisible,", ")]", "pub fn lost(x: i32) {}"),
    c("# Generated from Rust fn `kept` (lib.rs:3:8)", "#' @examples kept()",
      "kept <- function() 1"),
    c("\\name{kept}", "\\examples{", "kept()", "}")
  )
  expect_error(miniextendr_check_help(root), "lib.rs:5 @examples.*missing wrapper origin")
  report <- miniextendr_check_help(root, c("examples", "param"), FALSE)
  expect_identical(report$line, c(1L, 4L, 5L, 6L))
  expect_identical(report$wrapper, c(TRUE, FALSE, FALSE, FALSE))
  expect_identical(report$rd, c(TRUE, NA, NA, NA))
  expect_true(all(is.na(report$topic[!report$wrapper])))
})

test_that("an entire nested module can lose its only wrapper", {
  root <- help_fixture(
    c("#![cfg_attr(not(test), warn(unused))]", "pub(crate) mod outer;",
      "#[cfg(test)]", "mod tests;"),
    "# No generated bindings", "\\name{stale}"
  )
  dir <- file.path(root, "src/rust")
  dir.create(file.path(dir, "outer"))
  writeLines("pub mod nested;", file.path(dir, "outer/mod.rs"))
  rust <- c("#[miniextendr(r6)]", "impl Boxed {", "    /// @examples Boxed$new()",
            "    pub fn new() -> Self { todo!() }", "}")
  writeLines(rust, file.path(dir, "outer/nested.rs"))
  writeLines(rust, file.path(dir, "unused.rs"))
  writeLines(rust, file.path(dir, "tests.rs"))
  report <- miniextendr_check_help(root, error_on_loss = FALSE)
  expect_identical(report$file, "outer/nested.rs")
  expect_identical(report$line, 3L)
  expect_false(report$wrapper)
  expect_true(is.na(report$rd))
})

test_that("unavailable features and intentionally undocumented helpers are not missing", {
  root <- help_fixture(
    c("/// @examples kept()", "#[miniextendr]", "pub fn kept() {}",
      "/// @examples helper()", "pub fn helper() {}",
      "/// @examples private()", "#[miniextendr(noexport)]", "pub fn private() {}",
      "/// @examples hidden()", "/// @noRd", "#[miniextendr]", "pub fn hidden() {}",
      "#[cfg(feature = \"extra\")]", "/// @examples extra()", "#[miniextendr]", "pub fn extra() {}"),
    c("# Generated from Rust fn `kept` (lib.rs:3:8)", "#' @examples kept()",
      "kept <- function() 1"),
    c("\\name{kept}", "\\examples{", "kept()", "}")
  )
  expect_identical(miniextendr_check_help(root)$topic, "kept")
})

test_that("a matching name and line in another module cannot hide an absent origin", {
  root <- help_fixture(
    c("mod left;", "mod right;", "#[path = \"elsewhere.rs\"]", "mod alternate;"),
    c("# Generated from Rust fn `call` (left/api.rs:3:8)", "#' @examples call()",
      "call <- function() 1"),
    c("\\name{call}", "\\examples{", "call()", "}")
  )
  dir <- file.path(root, "src/rust")
  rust <- c("/// @examples call()", "#[miniextendr_api::miniextendr]", "pub fn call() {}")
  for (side in c("left", "right")) {
    writeLines("mod api;", file.path(dir, paste0(side, ".rs")))
    dir.create(file.path(dir, side))
    writeLines(rust, file.path(dir, side, "api.rs"))
  }
  writeLines(rust, file.path(dir, "alternate.rs"))
  report <- miniextendr_check_help(root, error_on_loss = FALSE)
  expect_identical(report$file, c("left/api.rs", "right/api.rs"))
  expect_identical(report$wrapper, c(TRUE, FALSE))
  expect_identical(report$rd, c(TRUE, NA))
})

test_that("pipe tables keep their cell contents, order and empty cells", {
  docs <- c("@param x Modes:", "| Key | Action | Note |", "|:---|---:|:---:|",
            "| `a` | **Read** | |", "| b | Write | [help()] |", "Choose one.")
  rd <- c("\\name{pick}", "\\arguments{\\item{x}{Modes:\\tabular{lrc}{",
          " Key \\tab Action \\tab Note \\cr",
          " \\code{a} \\tab \\strong{Read} \\tab \\cr",
          " b \\tab Write \\tab \\code{\\link[=help]{help()}} \\cr",
          "}", "Choose one.}}")
  root <- help_fixture(
    c(paste("///", docs), "#[miniextendr]", "pub fn pick() {}"),
    c("# Generated from Rust fn `pick` (lib.rs:8:8)", paste("#'", docs), "pick <- function(x) x"), rd
  )
  expect_true(miniextendr_check_help(root, "param")$rd)
  for (bad in list(sub("Write", "Read", rd), rd[-4], rd[c(1:3, 5, 4, 6:7)],
                   sub("\\strong{Read} \\tab", "\\tab \\strong{Read}", rd, fixed = TRUE))) {
    writeLines(bad, file.path(root, "man/not-the-alias.Rd"))
    expect_error(miniextendr_check_help(root, "param"), "@param.*: Rd")
  }
})

test_that("only the fence and HTML wrapper disappear, not literal code", {
  docs <- c("@details Try:", "```r", "x <- a[[1]] * b[2] * 3", "stop('not run')", "```",
            "Then:", "```", "[label](url)", "```", "Done.")
  rd <- c("\\name{pick}", "\\details{Try:",
          '\\if{html}{\\out{<div class="sourceCode r">}}\\preformatted{x <- a[[1]] * b[2] * 3',
          "stop('not run')", "}\\if{html}{\\out{</div>}}", "Then:",
          "\\preformatted{[label](url)}", "Done.}")
  root <- help_fixture(
    c(paste("///", docs), "#[miniextendr]", "pub fn pick() {}"),
    c("# Generated from Rust fn `pick` (lib.rs:12:8)", paste("#'", docs), "pick <- function() 1"), rd
  )
  expect_true(miniextendr_check_help(root, "details")$rd)
  for (bad in list(rd[-4], sub("b[2]", "b2", rd, fixed = TRUE),
                   sub("[label](url)", "label", rd, fixed = TRUE))) {
    writeLines(bad, file.path(root, "man/not-the-alias.Rd"))
    expect_error(miniextendr_check_help(root, "details"), "@details.*: Rd")
  }
})

test_that("padded code spans protect nested backticks and subscripts", {
  docs <- c("@return Call `` `fun`(x[[1]]) ``. Also (``", "`key` = 1", "``).")
  rd <- c("\\name{pick}", "\\value{Call \\code{`fun`(x[[1]])}. Also (\\verb{`key` = 1}).}")
  root <- help_fixture(
    c(paste("///", docs), "#[miniextendr]", "pub fn pick() {}"),
    c("# Generated from Rust fn `pick` (lib.rs:5:8)", paste("#'", docs), "pick <- function() 1"), rd
  )
  expect_true(miniextendr_check_help(root, "return")$rd)
  for (bad in list(sub("[[1]]", "[1]", rd, fixed = TRUE), sub("`key`", "key", rd))) {
    writeLines(bad, file.path(root, "man/not-the-alias.Rd"))
    expect_error(miniextendr_check_help(root, "return"), "@return.*: Rd")
  }
})
