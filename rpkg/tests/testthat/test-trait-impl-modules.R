# Trait impls written in another module than their type's derive (#2440).

test_that("a View finds trait impls in a child and a sibling module", {
  expect_identical(miniextendr:::trait_impl_modules_through_view(), c(42L, -1L))
})

test_that("the impls' R wrappers work from either module", {
  host <- miniextendr:::ModuleHost$new(42L)
  expect_identical(host$ModuleProbe$probe(), 42L)
  expect_identical(host$ModuleDefaults$inherited(), -1L)
})
