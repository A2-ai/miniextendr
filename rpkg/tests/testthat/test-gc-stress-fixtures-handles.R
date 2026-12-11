# region: trait View argument rooting -----------------------------------------

# The View behind a `#[miniextendr]` trait converts each argument to a SEXP
# before the vtable call; every converted argument has to stay rooted while
# the later ones allocate and while the shim converts them back. The View is
# also its receiver's only root: the fixture runs a full collection before
# the call and errors if that finalized the receiver.
trait_view_args_expected <- 'host|first|second|[1.5, 2.5]|["x", "y"]|last'

test_that("gc_stress_trait_view_args passes every argument through the View", {
  expect_identical(miniextendr:::gc_stress_trait_view_args(), trait_view_args_expected)
})

test_that("gc_stress_trait_view_args keeps View arguments rooted under gctorture", {
  skip_gc_stress_if_disabled()
  ok <- 0L
  fail <- character(0L)
  for (i in seq_len(20L)) {
    res <- tryCatch(
      {
        out <- with_gc_torture(miniextendr:::gc_stress_trait_view_args())
        if (identical(out, trait_view_args_expected)) "ok" else paste("got", out)
      },
      error = function(e) conditionMessage(e)
    )
    if (identical(res, "ok")) {
      ok <- ok + 1L
    } else {
      fail <- c(fail, sprintf("iteration %d: %s", i, res))
    }
  }

  expect_equal(ok, 20L, info = paste("failures:", paste(fail, collapse = "; ")))
})

test_that("gc_stress_trait_r_condition keeps R's object through a trait View", {
  cond <- miniextendr:::gc_stress_trait_r_condition()
  expect_s3_class(cond, "mx_gc_trait")
  expect_identical(cond$row, 3L)
})

# endregion

# region: Preserved (#1999) and REnv bindings (#1997) -------------------------

check_preserved <- function(result) {
  expect_named(result, c("frame", "sums", "kept"))
  expect_identical(result$frame, data.frame(id = 1:5, label = letters[1:5]))
  expect_identical(result$sums, c(40L, 32L, 24L, 16L, 8L, 0L))
  expect_type(result$kept, "externalptr")
}

check_env_bindings <- function(env) {
  for (i in 0:7) {
    expect_identical(get(paste0("v", i), envir = env, inherits = FALSE), rep(i, 16L))
  }
  expect_false(exists("shared", envir = env, inherits = FALSE))
  expect_identical(get("shared", envir = env), "parent")
}

test_that("Preserved handles in an ExternalPtr struct keep their objects", {
  result <- miniextendr:::gc_stress_preserved()
  check_preserved(result)
  # The pointer's finalizer drops the struct and releases its handles.
  rm(result)
  gc()
  check_env_bindings(miniextendr:::gc_stress_env_bindings())
})

test_that("Preserved handles and REnv::define hold values under gctorture", {
  skip_gc_stress_if_disabled()
  with_gc_torture({
    preserved <- miniextendr:::gc_stress_preserved()
    env <- miniextendr:::gc_stress_env_bindings()
  })
  check_preserved(preserved)
  check_env_bindings(env)
  rm(preserved)
  gc()
})

# endregion
