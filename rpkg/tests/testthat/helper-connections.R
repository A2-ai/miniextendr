# Skip the calling test when this build cannot create custom connections.
# `RCustomConnection::build` (and the `RConnectionIo` builders on top of it)
# needs `R_new_custom_connection`, which R lists as API only from R 4.6. Built
# against an older R without the `nonapi` feature, a call to them doesn't
# compile, so the fixtures that build one are gated on
# `any(r_4_6, feature = "nonapi")` and absent
# (docs/CONNECTIONS.md, "R versions before 4.6"; #2461).
skip_if_no_custom_connections <- function() {
  if (getRversion() < "4.6.0" && !miniextendr_has_feature("nonapi")) {
    skip("custom connections need R >= 4.6 or the nonapi feature")
  }
}
