source("scripts/roxygen-inventory.R")

pkg <- tempfile("mx-docs-")
dir.create(file.path(pkg, "src/rust"), recursive = TRUE)
dir.create(file.path(pkg, "src/rust/vendor/dep"), recursive = TRUE)
writeLines("/// @param x Not ours.\nfn dep() {}", file.path(pkg, "src/rust/vendor/dep/lib.rs"))
writeLines(c(
  "/// @param x Shared text.", 'pub extern "C-unwind" fn first() {}',
  "/// @param x Shared text.", "fn lost() {}",
  '#[doc = "@details Internal only."]', "fn hidden() {}",
  "/// @examples off()", "fn disabled() {}",
  "/// @param rest See [these notes](crate::notes()), on", "///   two lines.", "fn dots() {}",
  "/// @title Split class", "impl Split {}",
  "/// @param n A count.", "impl Split {}",
  "/// @field f Default text.", "/// @field f Impl text.", "impl Side {}"
), file.path(pkg, "src/rust/lib.rs"))
wrapper <- file.path(pkg, "wrappers.R")
lines <- c(
  "# Generated from Rust fn `first` (lib.rs:2:1)", "#' @param x Shared text.",
  "page <- function(x) {}",
  "# Generated from Rust fn `lost` (lib.rs:4:1)", "#' @rdname page", "lost <- function(x) {}",
  "# Generated from Rust fn `hidden` (lib.rs:6:1)", "#' @noRd", "hidden <- function() {}",
  "# Generated from Rust fn `dots` (lib.rs:11:1)", "#' @param ... See these notes, on two", "#' lines.",
  "#' @rdname page", "dots <- function(...) {}",
  "# Generated from Rust impl `Split` (lib.rs:13:6)", "#' @title Split class", "#' @param n A count.",
  "#' @name Split", "Split <- list()",
  "# Generated from Rust impl `Split` (lib.rs:15:6)", "#' @rdname Split", "more <- function() {}",
  "# Generated from Rust impl `Side` (lib.rs:18:6)", "#' @field f Impl text.", "Side <- list()")
writeLines(lines, wrapper)
# The second function's copy of the same text can't stand in for the lost one.
stopifnot(identical(trace_tags(pkg, wrapper)$status,
                    c("present", "missing", "no help page", "no wrapper", "present",
                      "present", "present", "present", "present")))

# A placeholder on the same page competes with the text written in Rust. Two
# generated texts, an equal copy and an R6 method's own argument don't.
authored <- words("Shared text.")
stopifnot(!length(competing_params(wrapper, authored)))
writeLines(c(lines, "", "#' @name again", "#' @rdname page", "#' @param x (undocumented)", "#' @param y One.", "again <- function(x, y) {}",
             "", "#' @rdname page", "#' @param x Shared text.", "#' @param y Two.", "more <- function(x, y) {}",
             "  #' @rdname page", "  #' @param x Of the method."), wrapper)
stopifnot(identical(competing_params(wrapper, authored), "page, x: Shared text | undocumented"))
