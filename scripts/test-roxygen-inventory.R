source("scripts/roxygen-inventory.R")

pkg <- tempfile("mx-docs-")
dir.create(file.path(pkg, "src/rust"), recursive = TRUE)
dir.create(file.path(pkg, "R"))
dir.create(file.path(pkg, "man"))
writeLines(c("/// @param x Shared text.", 'pub extern "C-unwind" fn first() {}',
             "/// @param x Shared text.", "fn second() {}",
             "/// @return Lost in rendering.", "fn third() {}",
             '#[doc = "@details Internal only."]', "fn fourth() {}",
             "/// @details Disabled.", "fn fifth() {}",
             "/// @examples first()", "fn sixth() {}"), file.path(pkg, "src/rust/lib.rs"))
writeLines(c("# Generated from Rust source (lib.rs:2:1)", "#' @param x Shared text.",
             "first <- function() {}", "# Generated from Rust source (lib.rs:4:1)",
             "second <- function() {}", "# Generated from Rust source (lib.rs:6:1)",
             "#' @rdname combined", "#' @return Lost in rendering.",
             "# Generated from Rust source (lib.rs:8:1)", "#' @noRd",
             "# Generated from Rust source (lib.rs:12:1)", "#' @examples first()"),
           file.path(pkg, "R/wrapper.R"))
writeLines(c("\\name{first}", "\\arguments{\\item{x}{Shared text.}}"), file.path(pkg, "man/first.Rd"))
writeLines(c("\\name{combined}", "\\value{Different text.}"), file.path(pkg, "man/group.Rd"))

# Trace the same declarations as trait members. A sibling's copy of the
# same text on the same topic cannot cover for the second member.
writeLines(c("# Generated from Rust impl `Access` for `Object` (lib.rs:1:17)",
             "# <Object as Access>::first (lib.rs:2:1)", "#' @rdname first",
             "#' @param x Shared text.", "first <- function(x) {}",
             "# <Object as Access>::second (lib.rs:4:1)", "#' @rdname first",
             "second <- function(x) {}",
             "# Generated from Rust impl `Hidden` for `Object` (lib.rs:7:12)",
             "# <Object as Hidden>::fourth [noRd] (lib.rs:8:1)", "fourth <- function() {}"),
           file.path(pkg, "R/traits.R"))
trait_status <- inventory(pkg, "traits.R")$status
stopifnot(identical(trait_status[c(1L, 2L, 4L)], c("rendered", "review wrapper", "noRd")))

rows <- inventory(pkg, "wrapper.R")
stopifnot(identical(rows$status, c("rendered", "review wrapper", "review Rd",
                                   "noRd", "no origin", "no topic")))

# A tag on a second impl moves to the class header. A method on that impl
# must not borrow a match from the constructor or from a different topic.
writeLines(c(
  "impl Split {",
  "/// @param x Same words.", "fn new() {}", "}",
  "/// @title Shared heading", "/// @param value First value.", "impl Split {",
  "/// @param x Same words.", "fn missing() {}", "}",
  "/// @title Shared heading", "impl Other {}",
  "/// @details See [helper()] and [these notes](crate::notes()) and [`a`][self::a].",
  "fn links() {}",
  "/// @details See [helper()] and [wrong label](crate::notes()).", "fn lost() {}",
  "pub struct Sidecar {", "/// @field item Default text.", "pub item: String,", "}",
  "/// @field item Actual text.", "impl Sidecar {}"
), file.path(pkg, "src/rust/classes.rs"))
writeLines(c(
  "# Generated from Rust impl `Split` (classes.rs:1:6)", "# Split::new (classes.rs:3:8)",
  "#' @title Shared heading", "#' @name Split", "#' @rdname Split",
  "#' @param value First value.", "Split <- list()",
  "#' @param x Same words.",
  "# Generated from Rust impl `Split` (classes.rs:7:6)",
  "# Split::missing (classes.rs:9:8)", "#' @rdname Split",
  "# Generated from Rust impl `Other` (classes.rs:12:6)", "#' @name Other",
  "# Generated from Rust source (classes.rs:14:1)",
  "#' @details See [helper()] and these notes and `a`.", "links <- function() {}",
  "# Generated from Rust source (classes.rs:16:1)",
  "#' @details See [helper()] and wrong label.", "lost <- function() {}",
  "# Generated from Rust impl `Sidecar` (classes.rs:22:6)",
  "#' @name Sidecar", "#' @field item Actual text."
), file.path(pkg, "R/classes.R"))
writeLines(c("\\name{Split}", "\\title{Shared heading}",
             "\\arguments{\\item{value}{First value.}\\item{x}{Same words.}}"),
           file.path(pkg, "man/split.Rd"))
writeLines(c("\\name{links}", "\\details{See \\code{\\link[=helper]{helper()}} and these notes and \\code{a}.}"),
           file.path(pkg, "man/links.Rd"))
writeLines(c("\\name{lost}", "\\details{See \\code{\\link[=helper]{helper()}} and another label.}"),
           file.path(pkg, "man/lost.Rd"))
sidecar <- file.path(pkg, "man/sidecar.Rd")
writeLines(c("\\name{Sidecar}", "\\section{Active bindings}{\\describe{\\item{\\code{item}}{Actual text.}}}"), sidecar)
class_rows <- function() {
  rows <- inventory(pkg, "classes.R")
  rows[rows$file == "classes.rs", ]
}
classes <- class_rows()
stopifnot(identical(classes$status, c("rendered", "rendered", "rendered", "review wrapper",
                                     "review wrapper", "rendered", "review Rd",
                                     "overridden field", "rendered")))
# An unrelated impl immediately below a struct cannot override that struct's field.
path <- file.path(pkg, "src/rust/classes.rs")
original <- readLines(path)
writeLines(sub("struct Sidecar", "struct Unrelated", original), path)
stopifnot(identical(tail(class_rows()$status, 2), c("review wrapper", "rendered")))
writeLines(original, path)
# An override must reach the right field, not just some prose on the page.
writeLines(c("\\name{Sidecar}", "\\section{Active bindings}{\\describe{\\item{\\code{other}}{Actual text.}}}"), sidecar)
stopifnot(identical(tail(class_rows()$status, 2), c("review wrapper", "review Rd")))

# A competing title has to come from a wrapper on this page. In particular,
# a shared page must not hide a missing title just because it has @rdname.
writeLines(c("/// @title First heading", "fn first() {}",
             "/// @title Second heading", "fn second() {}"), file.path(pkg, "src/rust/titles.rs"))
writeLines(c("# Generated from Rust fn `first` (titles.rs:2:1)",
             "#' @title First heading", "#' @rdname together",
             "# Generated from Rust fn `second` (titles.rs:4:1)",
             "#' @title Second heading", "#' @rdname together"), file.path(pkg, "R/titles.R"))
heading_status <- function(title) {
  writeLines(c("\\name{together}", title), file.path(pkg, "man/headings.Rd"))
  rows <- inventory(pkg, "titles.R")
  rows$status[rows$file == "titles.rs"]
}
stopifnot(identical(heading_status("\\title{First heading}"), c("rendered", "shared title")),
          identical(heading_status("\\title{Unrelated heading}"), rep("review Rd", 2)),
          identical(words("\\title{as.\\if{html}{\\out{<class>}}() Test}"), "as class Test"))

# The fixture has one missing wrapper comment, one missing Rd description and
# one absent topic. They are listed, and none of them is an error.
report <- tempfile()
output <- capture.output(report_inventory(rows, report))
stopifnot(startsWith(output[1L], "3 "), length(output) == 4L,
          all(output[-1L] %in% readLines(report)), length(readLines(report)) == nrow(rows))

# Feature metadata describes the actual wrappers, not the current shell or
# installed package. A disabled module is different from a lost active binding.
writeLines(c('#[cfg(feature = "bar-probe")]', 'mod progress;',
             '#[cfg(not(feature = "bar-probe"))]', 'mod alternative;'),
           file.path(pkg, 'src/rust/lib.rs'))
for (module in c("progress", "alternative")) {
  writeLines(c("/// @param n Number of steps.", "fn tick(n: i32) {}"),
             file.path(pkg, "src/rust", paste0(module, ".rs")))
}
writeLines("# no matching wrappers", file.path(pkg, "R/features.R"))
feature_rows <- function() {
  rows <- inventory(pkg, "features.R")
  rows[match(c("progress.rs", "alternative.rs"), rows$file), ]
}
stopifnot(all(feature_rows()$status == "no origin"))
dir.create(file.path(pkg, "tools"))
record <- file.path(pkg, "tools/cargo-features")
writeLines(c("# bar-probe", "bar-probe-extra,other"), record)
inactive <- feature_rows()
stopifnot(identical(inactive$status, c("feature disabled", "no origin")),
          inactive$feature[1] == "bar-probe")
invisible(capture.output(report_inventory(inactive, report)))
stopifnot(grepl("[feature disabled: bar-probe]", readLines(report)[1], fixed = TRUE))
writeLines("other,bar-probe", record)
stopifnot(all(feature_rows()$status == "no origin"))
writeLines(c("# Generated from Rust fn `tick` (progress.rs:2:4)",
             "#' @param n Number of steps.", "tick <- function(n) {}"),
           file.path(pkg, "R/features.R"))
writeLines(c("\\name{tick}", "\\arguments{\\item{n}{Number of steps.}}"),
           file.path(pkg, "man/tick.Rd"))
stopifnot(feature_rows()$status[1] == "rendered")
# A real wrapper wins even when the record is stale or a bundle enabled it.
writeLines("", record)
stopifnot(feature_rows()$status[1] == "rendered")
# Direct selections can also enable modules transitively through bundles.
writeLines(c("[features]", 'default = ["via-default"]', 'via-default = ["bar-probe"]',
             'all-probes = [', '  "via-default",', ']'), file.path(pkg, "src/rust/Cargo.toml"))
writeLines("# no matching wrappers", file.path(pkg, "R/features.R"))
stopifnot(feature_rows()$status[1] == "no origin")
writeLines(c("[features]", 'default = []', 'via-default = ["bar-probe"]',
             'all-probes = [', '  "via-default",', ']'), file.path(pkg, "src/rust/Cargo.toml"))
stopifnot(feature_rows()$status[1] == "feature disabled")
writeLines("all-probes", record)
stopifnot(feature_rows()$status[1] == "no origin")
# A two-feature module still needs the second feature.
writeLines(c('#[cfg(all(feature = "bar-probe", feature = "second"))]', 'mod progress;'),
           file.path(pkg, "src/rust/lib.rs"))
stopifnot(feature_rows()$feature[1] == "second")
writeLines("second all-probes", record)
stopifnot(feature_rows()$status[1] == "no origin")

# Count the class actually emitted, including a split impl and a trait that
# dispatches differently from the concrete type. Never infer it from prose,
# the Rust type's name or a class constructed in a method body.
writeLines(c(
  "# Generated from Rust impl `ThingS7` (mix.rs:1:6)",
  "#' @description Calls R6::R6Class() in an example.",
  "ThingS7 <- new.env(parent = emptyenv())",
  "# ThingS7::make (mix.rs:2:6)", "ThingS7$make <- function() {",
  '  structure(.val, class = "Another")', "}",
  "# Generated from Rust impl `ThingS7` (mix.rs:3:6)",
  "# ThingS7::value (mix.rs:4:6)", "ThingS7$value <- function() 1",
  "# Generated from Rust impl `Show` for `ThingS7` (mix.rs:5:6)",
  "# Generated by #[miniextendr(s3)] impl Show for ThingS7",
  "# <ThingS7 as Show>::show (mix.rs:6:8)",
  "# Generated from Rust impl `A` (mix.rs:7:6)", 'A <- R6::R6Class("A",',
  "# Generated from Rust impl `B` (mix.rs:8:6)", 'B <- S7::new_class("B",',
  "# Generated from Rust impl `C` (mix.rs:9:6)", 'methods::setClass("C", slots = c())',
  "# Generated from Rust impl `D` (mix.rs:10:6)", 'new_d <- function() {',
  '  vctrs::new_vctr(.val, class = "D")', '}',
  "# Generated from Rust fn `f` (mix.rs:11:8)", 'f <- function() R6::R6Class("F")',
  "# Generated from Rust impl `E` (mix.rs:12:6)", 'new_e <- function() {',
  '  structure(.val, class = "E")', '}', 'E <- new.env(parent = emptyenv())',
  "# E::shared (mix.rs:14:6)",
  "# Generated from Rust impl `A` (mix.rs:15:6)", "# A::shared (mix.rs:14:6)"
), file.path(pkg, "R/systems.R"))
index <- wrapper_index(file.path(pkg, "R/systems.R"))
stopifnot(identical(index$system("mix.rs", 1:15),
                    c(rep("Env", 4), "S3", "S3", "R6", "S7", "S4", "vctrs",
                      "standalone", "S3", "unattributed", "R6+S3", "R6")))
# The same bare impl changes system between the default feature legs.
for (entry in list(c("Env", "new.env()"), c("R6", "R6::R6Class()"), c("S7", "S7::new_class()"))) {
  writeLines(c("# Generated from Rust impl `Probe` (lib.rs:2:6)",
               paste("Probe <-", entry[2L])), file.path(pkg, "R/default.R"))
  stopifnot(identical(wrapper_index(file.path(pkg, "R/default.R"))$system("lib.rs", 2L), entry[1L]))
}

# One authored parameter can expand to several classes. A valid sibling
# cannot cover up a missing wrapper comment, topic or rendered description.
writeLines(c("/// @param n Number of steps.", "fn new(n: i32) {}"),
           file.path(pkg, "src/rust/shared.rs"))
shared <- function(type, doc = "#' @param n Number of steps.") {
  c(sprintf("# Generated from Rust impl `%s` (shared.rs:10:6)", type),
    sprintf("# %s::new (shared.rs:2:4)", type), paste("#' @name", type), doc,
    paste(type, "<- new.env(parent = emptyenv())"))
}
shared_rows <- function(...) {
  writeLines(c(shared("tick"), ...), file.path(pkg, "R/shared.R"))
  x <- inventory(pkg, "shared.R")
  x[x$file == "shared.rs", ]
}
writeLines(c("\\name{lost}", "\\arguments{\\item{n}{Other text.}}"), file.path(pkg, "man/lost.Rd"))
partial <- shared_rows(shared("lost"), shared("absent"), shared("silent", "#' @noRd"),
                       shared("blank", character()))
stopifnot(nrow(partial) == 1L, partial$status == "review expansion")
output <- capture.output(report_inventory(partial, report))
stopifnot(startsWith(output[1L], "1 "), identical(output[-1L], readLines(report)),
          grepl("lost.*review Rd", output[2L]), grepl("absent.*no topic", output[2L]),
          grepl("blank.*review wrapper", output[2L]), !grepl("silent|tick", output[2L]))
stopifnot(shared_rows(shared("silent", "#' @noRd"))$status == "rendered")

# A surviving phrase is not enough: it must still describe the right argument.
params <- c("x Left value.", "y Right value.", "a,b Both entries.", "... Other options.",
            "n Steps.", "size Width.", "na.rm Remove missing values.")
writeLines(c(paste("/// @param", params), "fn lookup() {}"), file.path(pkg, "src/rust/params.rs"))
writeLines(c("# Generated from Rust fn `lookup` (params.rs:8:4)", "#' @name lookup",
             paste("#' @param", params)), file.path(pkg, "R/params.R"))
check_params <- function(left, right, group) {
  writeLines(c("\\name{lookup}", "\\arguments{", left, right, group,
               "\\item{...}{Other options.}", "\\item{na_rm}{Remove missing values.}", "}",
               "\\description{Left value. Right value. \\describe{\\item{\\code{n}}{Steps.}}}",
               "\\section{Methods}{\\subsection{Arguments}{\\describe{\\item{\\code{size}}{Width.}}}}"),
             file.path(pkg, "man/lookup.Rd"))
  x <- inventory(pkg, "params.R")
  x$status[x$file == "params.rs"]
}
stopifnot(identical(check_params("\\item{x}{Right value.}", "\\item{y}{Left value.}",
                                 "\\item{a}{Both entries.}"),
                    c(rep("review Rd", 3L), rep("rendered", 3L), "review Rd")))
stopifnot(identical(check_params("\\item{x}{Left value.}", "\\item{y}{Right value.}",
                                 "\\item{a, b}{Both entries.}"),
                    c(rep("rendered", 6L), "review Rd")))

# Names can change between Rust and R. The Rust dots binding becomes `...`,
# and a trait declaration can give the impl's parameter a different name.
writeLines(c("/// @param rest Extra `Option`s.", "fn extras(rest: ...) {}",
             "/// @param amount Added value.", "fn add(&mut self, amount: i32) {}"),
           file.path(pkg, "src/rust/rename.rs"))
writeLines(c("# Generated from Rust fn `extras` (rename.rs:2:4)",
             "#' @param ... Extra `Option`s.", "extras <- function(...) {}",
             "# Generated from Rust impl `Count` for `Adder` (rename.rs:3:6)",
             "# <Adder as Count>::add (rename.rs:4:4)", "#' @rdname Adder",
             "#' \\describe{\\item{\\code{n}}{Added value.}}",
             "Adder$Count$add <- function(.mx_self, n) {}"), file.path(pkg, "R/rename.R"))
renamed <- function(dots, amount) {
  writeLines(c("\\name{extras}", paste0("\\arguments{\\item{", dots, "}{Extra \\code{Option}s.}}")),
             file.path(pkg, "man/extras.Rd"))
  writeLines(c("\\name{Adder}", paste0("\\description{\\describe{\\item{\\code{", amount,
                                      "}}{Added value.}}}")), file.path(pkg, "man/Adder.Rd"))
  x <- inventory(pkg, "rename.R")
  x$status[x$file == "rename.rs"]
}
stopifnot(all(renamed("...", "n") == "rendered"), all(renamed("rest", "amount") == "review Rd"))

# Section moves preserve every word on the page but lose the intended help.
prose <- c("@description Overview.", "@details More information.", "@return A result.",
           "@returns Another result.", "@examples show_it(2)")
writeLines(c(paste("///", prose), "fn show_it() {}"), file.path(pkg, "src/rust/prose.rs"))
writeLines(c("# Generated from Rust fn `show_it` (prose.rs:6:4)", "#' @name show_it",
             paste("#'", prose)), file.path(pkg, "R/prose.R"))
prose_status <- function(...) {
  writeLines(c("\\name{show_it}", ...), file.path(pkg, "man/show_it.Rd"))
  x <- inventory(pkg, "prose.R")
  x$status[x$file == "prose.rs"]
}
stopifnot(identical(prose_status("\\details{Overview.}", "\\description{More information.}",
                                "\\examples{A result. Another result.}", "\\usage{show_it(2)}"),
                    rep("review Rd", 5L)))
stopifnot(identical(prose_status("\\description{Overview.}", "\\details{More information.}",
                                "\\value{A \\code{result}. Another result.}",
                                "\\examples{\\dontrun{show_it(2)}}"), rep("rendered", 5L)))

# roxygen2's method description is the introduction, not its subsections.
method_status <- function(intro, details, returns, examples) {
  prose_status("\\section{Methods}{\\subsection{\\code{Probe$show_it()}}{", intro,
               "\\subsection{Usage}{\\preformatted{show_it(2)}}",
               paste0("\\subsection{Details}{", details, "}"),
               paste0("\\subsection{Returns}{", returns, "}"),
               paste0("\\subsection{Examples}{\\preformatted{", examples, "}}"), "}}")
}
stopifnot(identical(method_status("Overview.", "More information.", "A result. Another result.",
                                 "show_it(2)"), rep("rendered", 5L)),
          identical(method_status("More information.", "Overview.", "show_it(2)",
                                 "A result. Another result."), rep("review Rd", 5L)))

# Keep the words but move them away from the destination that owns the tag.
writeLines(c("/// @concept sample family", "fn sample() {}",
             "/// @describeIn sample Double each value.", "fn twice() {}",
             "/// @describeIn sample Print each value.", "fn display() {}",
             "/// @field count Total entries.", "impl Tally {}"),
           file.path(pkg, "src/rust/named.rs"))
writeLines(c("# Generated from Rust fn `sample` (named.rs:2:4)", "#' @concept sample family",
             "sample <- function(x) {}", "# Generated from Rust fn `twice` (named.rs:4:4)",
             "#' @describeIn sample Double each", "#' value.", "twice <- function(x) {}",
             "# Generated from Rust fn `display` (named.rs:6:4)",
             "#' @method print Sample", "#' @describeIn sample Print each value.",
             "print.Sample <- function(x) {}", "# Generated from Rust impl `Tally` (named.rs:8:6)",
             "#' @name Tally", "#' @field count Total entries.", "Tally <- R6::R6Class('Tally')"),
           file.path(pkg, "R/named.R"))
named_status <- function(concept, twice, display, fields, heading = "Functions") {
  writeLines(c("\\name{sample}", "\\description{A sample family.}", concept,
               paste0("\\section{", heading, "}{\\itemize{"),
               paste0("\\item \\code{twice()}: ", twice),
               paste0("\\item \\code{print(Sample)}: ", display), "}}"),
             file.path(pkg, "man/sample.Rd"))
  writeLines(c("\\name{Tally}", fields), file.path(pkg, "man/Tally.Rd"))
  x <- inventory(pkg, "named.R")
  x$status[x$file == "named.rs"]
}
wrong <- named_status("\\concept{sample family extension}", "Print each value.", "Double each value.",
                      "\\arguments{\\item{count}{Total entries.}}")
stopifnot(identical(wrong, rep("review Rd", 4L)))
valid <- named_status("\\concept{sample family}", "Double each\nvalue.", "Print each value.",
                      "\\section{Public fields}{\\describe{\\item{\\code{count}}{Total entries.}}}")
stopifnot(identical(valid, rep("rendered", 4L)))

# A punctuation change creates another index key. A similarly shaped list
# outside the generated Functions/Methods section isn't a mini-description.
other <- named_status("\\concept{sample-family}", "Double each value.", "Print each value.",
                      "\\section{Active bindings}{\\describe{\\item{\\code{count}}{Total entries.}}}",
                      heading = "See also")
stopifnot(identical(other, c(rep("review Rd", 3L), "rendered")))
# The right label and text on a different topic must not satisfy @describeIn.
writeLines(c("\\name{elsewhere}", "\\alias{twice}",
             "\\section{Functions}{\\itemize{\\item \\code{twice()}: Double each value.}}"),
           file.path(pkg, "man/elsewhere.Rd"))
misplaced <- named_status("\\concept{sample family}", "Different text.", "Print each value.",
                          "\\section{Active bindings}{\\describe{\\item{\\code{count}}{Total entries.}}}")
stopifnot(identical(misplaced, c("rendered", "review Rd", "rendered", "rendered")))
