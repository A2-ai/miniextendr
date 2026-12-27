#' @keywords internal
"_PACKAGE"

## usethis namespace: start
#' @useDynLib consumer.pkg, .registration = TRUE
#' @export increment_twice
#' @export add_and_get
#' @export peek_value
#' @export is_counter
#' @export consumer_greet
#' @export consumer_magic_number
#' @export debug_consumer_tag_counter
## usethis namespace: end
NULL

# These package functions must not intercept framework calls. A user hook
# deliberately calls the package's match() instead of base::match().
match <- function(x) x + 1L
environment <- function() "consumer"
