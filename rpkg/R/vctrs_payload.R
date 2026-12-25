#' The element prototype of `typed_dates`
#'
#' Named by `ptype = "typed_dates_ptype()"` in
#' `src/rust/vctrs_payload_tests.rs`. Only this package's namespace has it.
#'
#' @return A `Date` vector of length 0.
#' @noRd
typed_dates_ptype <- function() vctrs::new_date()
