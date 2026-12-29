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
rows <- inventory(pkg, "wrapper.R")
stopifnot(identical(rows$status, c("rendered", "review wrapper", "review Rd",
                                   "noRd", "no origin", "no topic")))
