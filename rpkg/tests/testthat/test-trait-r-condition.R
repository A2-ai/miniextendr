test_that("a View signals the original R condition after deferred warnings", {
  original <- errorCondition("refused by R", class = "mx_refused", row = 3L,
                             context = new.env(), call = quote(fit(x)))
  refuse <- function() stop(original)
  for (forward in c(FALSE, TRUE)) {
    events <- character()
    caught <- tryCatch(withCallingHandlers(
      miniextendr:::trait_view_calls_r(refuse, forward),
      warning = function(w) {
        events <<- c(events, conditionMessage(w))
        invokeRestart("muffleWarning")
      }), error = function(e) {
        events <<- c(events, "error")
        e
      })
    expect_identical(caught, original)
    expect_identical(conditionCall(caught), quote(fit(x)))
    expect_identical(events, c(if (forward) "before the trait call", "error"))
  }
})

test_that("an exiting warning handler leaves the shim and the View remains usable", {
  caught <- tryCatch(miniextendr:::trait_view_calls_r(function() 41L, TRUE),
                     warning = identity)
  expect_s3_class(caught, "warning")
  expect_identical(conditionMessage(caught), "before the trait call")
  expect_identical(miniextendr:::trait_view_calls_r(function() 42L), 42L)
})

test_that("a View preserves an environment-backed R error", {
  original <- list2env(list(message = "refused by R", call = quote(fit(x))))
  class(original) <- c("mx_refused", "error", "condition")
  caught <- tryCatch(miniextendr:::trait_view_calls_r(function() stop(original)),
                     error = identity)
  expect_identical(caught, original)
})

test_that("a View reads the value back when the conversion succeeds", {
  expect_identical(miniextendr:::trait_view_calls_r(function() 42L), 42L)
})

test_that("a failed tuple field retains the condition R originally raised", {
  original <- list2env(list(message = "refused by R", call = quote(fit(x))))
  class(original) <- c("mx_refused", "error", "condition")
  batch <- tryCatch(miniextendr:::tuple_calls_r(function() stop(original)), error = identity)
  expect_length(batch$errors, 1L)
  expect_identical(batch$errors[[1L]]$index, 2L)
  expect_identical(batch$errors[[1L]]$condition, original)
})
