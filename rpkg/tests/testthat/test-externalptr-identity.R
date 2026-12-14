test_that("ExternalPtr round-trip preserves identity", {
  a <- PtrIdentityTest$new(10L)
  b <- ptr_identity(a)
  # Both should be the exact same R object (same SEXP)
  expect_identical(a, b)
})

test_that("ExternalPtr accepts a pointer or a class handle and reports the actual R type", {
  e <- tryCatch(ptr_identity(1), error = identity)
  expect_identical(class(e), c("rust_error", "simpleError", "error", "condition"))
  expect_identical(e$kind, "conversion")
  expect_identical(e$param, "x")
  expect_identical(e$rust_type, "ExternalPtr<PtrIdentityTest>")
  expect_identical(conditionCall(e), quote(ptr_identity(1)))
  expect_identical(
    conditionMessage(e),
    "'x' must be an external pointer or a miniextendr class object wrapping one: got numeric"
  )
})

test_that("a restored pointer keeps its own message and condition classes", {
  restored <- unserialize(serialize(PtrIdentityTest$new(1L), NULL))
  e <- tryCatch(ptr_identity(restored), error = identity)
  expect_identical(
    class(e),
    c(
      "miniextendr_restored_no_value", "miniextendr_restored",
      "rust_error", "simpleError", "error", "condition"
    )
  )
  expect_match(conditionMessage(e), "^this `PtrIdentityTest` object was restored")
  expect_identical(e$kind, "conversion")
  expect_identical(e$param, "x")
  expect_identical(e$rust_type, "ExternalPtr<PtrIdentityTest>")
  expect_identical(conditionCall(e), quote(ptr_identity(restored)))
})

test_that("ptr_pick_larger returns the correct ExternalPtr with identity", {
  a <- PtrIdentityTest$new(10L)
  b <- PtrIdentityTest$new(20L)

  # b has larger value, so result should be identical to b

  result <- ptr_pick_larger(a, b)
  expect_identical(result, b)

  # Reversed args: b still has larger value
  result2 <- ptr_pick_larger(b, a)
  expect_identical(result2, b)
})

test_that("ptr_pick_larger with equal values returns first arg", {
  a <- PtrIdentityTest$new(5L)
  b <- PtrIdentityTest$new(5L)

  # When equal, a (first arg) is returned (>= check)
  result <- ptr_pick_larger(a, b)
  expect_identical(result, a)
})

test_that("ExternalPtr identity preserved through multiple round-trips", {
  a <- PtrIdentityTest$new(42L)
  b <- ptr_identity(ptr_identity(ptr_identity(a)))
  expect_identical(a, b)
})
