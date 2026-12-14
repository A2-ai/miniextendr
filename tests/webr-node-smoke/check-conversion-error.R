# Run after library(mxsmoke) in both native R and webR. A valid string gets
# past the wrapper checks so only the Rust guard can raise this error.
local({
  e <- tryCatch(guarded_mode("slow"), error = identity)
  stopifnot(
    identical(class(e), c("mxsmoke_error_argument", "mxsmoke_error",
                          "rust_error", "simpleError", "error", "condition")),
    identical(e$kind, "conversion"),
    identical(e$param, "mode"),
    identical(conditionMessage(e), "unsupported mode"),
    identical(guarded_mode("fast"), "fast")
  )
})
