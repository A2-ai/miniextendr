# Count actual native entries without replacing any package binding. The S3
# method and its field helpers run in a private environment that forwards
# every .Call to the registered routine.
count_field_calls <- function(op, x, field = "items", value = NULL) {
  method <- getS3method(op, class(x))
  ns <- environment(method)
  probe <- new.env(parent = ns)
  calls <- 0L
  probe$.Call <- function(...) {
    calls <<- calls + 1L
    base::.Call(...)
  }
  for (name in grep("^\\.rdata_", ls(ns, all.names = TRUE), value = TRUE)) {
    helper <- get(name, ns)
    if (is.function(helper)) {
      environment(helper) <- probe
      probe[[name]] <- helper
    }
  }
  environment(method) <- probe
  if (op == "as.list") {
    method(x)
  } else if (op == "[<-") {
    method(x, field, value = value)
  } else {
    method(x, field)
  }
  calls
}

test_that("bulk, named, positional and fallback reads each take one native entry", {
  x <- new_sidecarbatch(1:3)
  expect_identical(count_field_calls("as.list", x), 1L)
  mixed <- new_list_record(5L)
  expect_identical(count_field_calls("as.list", mixed), 1L)
  expect_identical(count_field_calls("[", mixed, c("double", "level")), 1L)
  expect_identical(count_field_calls("[<-", mixed, c("child", "level"), list(x, 6L)), 1L)
  expect_identical(mixed$child, x)
  expect_identical(mixed$level, 6L)
  expect_identical(count_field_calls("$", x), 1L)
  expect_identical(count_field_calls("[[", x), 1L)
  expect_identical(count_field_calls("[[", x, 1L), 1L)
  expect_identical(count_field_calls("[[", x, paste0("it", "ems")), 1L)
  rec <- new_fallback_rec(7L)
  expect_identical(count_field_calls("$", rec, "alpha"), 1L)
  expect_identical(count_field_calls("[[", rec, "alpha"), 1L)
  expect_identical(x$items, 1:3)
  expect_identical(x[["items"]], 1:3)
})

test_that("as.list keeps public slot order, NULL, identity and pending replacements", {
  items <- new.env()
  x <- new_sidecarbatch(items)
  old <- as.list(x)
  expect_identical(names(old), names(x))
  expect_identical(old, list(items = items, extra = NULL, version = 1L))
  sidecar_batch_replace(x, list("changed"))
  expect_identical(as.list(x), list(items = list("changed"), extra = NULL, version = 2L))
  expect_identical(old$items, items)
  expect_identical(x$items, list("changed"))
  SidecarBatch_set_extra(x, 42L)
  expect_identical(as.list(x)$extra, 42L)
})

test_that("a stored transport condition keeps the generic's call", {
  value <- structure(list(error = "stored", kind = "error"), class = "rust_condition_value")
  x <- new_sidecarbatch(value)
  expect_identical(as.list(x)$items, value)
  attr(value, "__rust_condition__") <- TRUE
  sidecar_batch_replace(x, value)
  err <- tryCatch(as.list(x), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(conditionMessage(err), "stored")
  expect_equal(conditionCall(err), quote(as.list(x)))
})

test_that("a saved receiver wins over unused dots, an unknown name or an index expression", {
  saved <- unserialize(serialize(new_sidecarbatch(42L), NULL))
  expect_error(as.list(saved), class = "batch_saved")
  expect_error(as.list(saved, bad = stop("forced")), class = "batch_saved")
  expect_error(saved$items, class = "batch_saved")
  expect_error(saved$unknown, class = "batch_saved")
  expect_error(saved[["items"]], class = "batch_saved")
  expect_error(saved[["items", bad = TRUE]], class = "batch_saved")
  subset <- getS3method("[[", "SidecarBatch")
  expect_error(subset(saved, stop("forced")), class = "batch_saved")
  expect_error(subset(saved, "unknown"), class = "batch_saved")
  expect_identical(SidecarBatch_get_items(saved), 42L)
})

test_that("list and environment receivers keep their own as.list behavior", {
  ptr <- new_sidecarbatch(7L)
  wrapped <- structure(list(.ptr = ptr, own = "present"), class = "SidecarBatch")
  expect_identical(as.list(wrapped), wrapped)
  env <- new.env(parent = emptyenv())
  env$.ptr <- ptr
  env$own <- "present"
  class(env) <- "SidecarBatch"
  expect_identical(as.list(env), list(own = "present"))
  expect_identical(as.list(env, all.names = TRUE, sorted = TRUE), list(.ptr = ptr, own = "present"))
})

test_that("a bulk list survives allocation-triggered collection", {
  skip_gc_stress_if_disabled()
  with_gc_torture(miniextendr:::gc_stress_sidecar_list())
  succeed()
})

test_that("a native computed-field read survives allocation-triggered collection", {
  skip_gc_stress_if_disabled()
  with_gc_torture(miniextendr:::gc_stress_sidecar_read())
  succeed()
})

test_that("a stored condition only interrupts projections that select its field", {
  x <- new_list_record(2L)
  value <- structure(list(error = "stored", kind = "error"), class = "rust_condition_value")
  x$child <- value
  expect_identical(as.list(x)$child, value)
  attr(value, "__rust_condition__") <- TRUE
  x$child <- value
  expect_identical(x["level"], list(level = 2L))
  err <- tryCatch(as.list(x), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(conditionMessage(err), "stored")
  expect_equal(conditionCall(err), quote(as.list(x)))
})
