test_that("a live handle follows replacement, but old ALTREP values stay fixed", {
  book <- miniextendr:::projection_book()
  chapter <- miniextendr:::projection_chapter(book)
  scores <- miniextendr:::projection_scores(book)
  words <- miniextendr:::projection_words(book)
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(scores))
  expect_identical(miniextendr:::projection_name(chapter), "old")
  expect_identical(words[1], "a")
  miniextendr:::projection_replace(book)
  expect_identical(miniextendr:::projection_name(chapter), "new")
  expect_identical(scores, 1:3)
  expect_identical(words, letters[1:3])
  expect_identical(miniextendr:::projection_scores(book), c(10L, 20L, 30L, 40L))
  expect_identical(miniextendr:::projection_words(book), character())
})

test_that("writes, overlapping assignments and serialization use per-vector values", {
  book <- miniextendr:::projection_book()
  x <- miniextendr:::projection_scores(book)
  y <- x
  y[3:1] <- x
  expect_identical(y, 3:1)
  expect_identical(x, 1:3)
  w <- miniextendr:::projection_words(book)
  w[2] <- NA_character_
  expect_identical(miniextendr:::projection_words(book), letters[1:3])
  miniextendr:::projection_replace(book)
  expect_identical(w, c("a", NA_character_, "c"))
  restored <- unserialize(serialize(y, NULL))
  expect_false(miniextendr:::unsafe_C_altrep_sexp_is_altrep(restored))
  expect_identical(restored, 3:1)
  expect_identical(unserialize(serialize(w, NULL)), w)
})

test_that("borrow errors do not poison a projection and consumption invalidates only live handles", {
  book <- miniextendr:::projection_book()
  chapter <- miniextendr:::projection_chapter(book)
  expect_error(miniextendr:::projection_conflict(book, chapter), class = "miniextendr_borrow_conflict")
  expect_identical(miniextendr:::projection_name(chapter), "old")
  restored <- unserialize(serialize(chapter, NULL))
  expect_error(miniextendr:::projection_name(restored))
  scores <- miniextendr:::projection_scores(book)
  expect_identical(miniextendr:::projection_consume(book), "old")
  expect_error(miniextendr:::projection_name(chapter), "null or cleared")
  expect_identical(scores, 1:3)
})

test_that("either kind of projection keeps its producer alive across collection", {
  skip_gc_stress_if_disabled()
  with_gc_torture({
    chapter <- miniextendr:::projection_chapter(miniextendr:::projection_book())
    scores <- miniextendr:::projection_scores(miniextendr:::projection_book())
    gc()
    name <- miniextendr:::projection_name(chapter)
    last <- scores[3L]
    result <- miniextendr:::gc_stress_owner_projection()
  })
  expect_identical(name, "old")
  expect_identical(last, 3L)
  expect_identical(result, 1:3)
})
