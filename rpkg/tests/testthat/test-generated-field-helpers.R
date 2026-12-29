test_that("field helpers are emitted only for classes with field syntax", {
  namespace <- asNamespace("miniextendr")
  types <- c(
    "SidecarEnv", "SidecarS3", "SidecarS3Get", "SidecarComputed",
    "SidecarBatch", "SidecarHandmade", "SidecarStrict", "SidecarS4",
    "FallbackS3", "FallbackList", "FallbackS4", "FallbackEnv",
    "ComputedResult",
    "ReadOnlyS3", "FrozenS3", "FrozenS4", "FrozenEnv",
    "NullS3",
    "ListRecord", "ListPoint"
  )
  getters <- c("SidecarS3Get", "SidecarBatch", "SidecarHandmade", "SidecarStrict",
               "FallbackList", "ListPoint")
  frozen <- c("FrozenS3", "FrozenS4", "FrozenEnv")
  s3 <- setdiff(types, c("SidecarEnv", "SidecarS4", "FallbackS4", "FallbackEnv", "FrozenS4", "FrozenEnv"))
  expected <- list(
    fields = types, get = types, error_class = types,
    set = setdiff(types, c(getters, frozen)),
    no_field = setdiff(types, getters),
    read_only = c(frozen, "SidecarComputed", "FallbackS3", "ReadOnlyS3", "ComputedResult", "ListRecord", "NullS3"),
    live = c("SidecarBatch", "SidecarHandmade", "SidecarStrict", "FallbackS3", "ListPoint"),
    list = s3, positions = s3
  )
  bindings <- ls(namespace, all.names = TRUE)
  for (kind in names(expected)) {
    prefix <- paste0(".rdata_", kind, "_")
    expect_setequal(bindings[startsWith(bindings, prefix)], paste0(prefix, expected[[kind]]))
  }
  expect_false(any(startsWith(bindings, ".rdata_every_read_")))
  native <- names(getDLLRegisteredRoutines("miniextendr")$.Call)
  # One reader per S3 type, including a split impl with a fallback. No
  # separate fallback routine for S3, or pointer reader for S4 and env.
  single <- grep("__mx_rdata_read_", native, value = TRUE)
  expect_setequal(sub(".*__mx_rdata_read_", "", single), s3)
  expect_length(single, length(s3))
  fallbacks <- grep("__mx_rdata_fallback_", native, value = TRUE)
  expect_setequal(sub(".*__mx_rdata_fallback_", "", fallbacks), c("FallbackS4", "FallbackEnv"))
  readers <- grep("__mx_rdata_list_", native, value = TRUE)
  expect_setequal(sub(".*__mx_rdata_list_", "", readers), expected$list)
  # Only a writable class with `list_methods` sets several fields at once.
  assigners <- grep("__mx_rdata_assign_", native, value = TRUE)
  expect_identical(sub(".*__mx_rdata_assign_", "", assigners), "ListRecord")
})
