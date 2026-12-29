# Code that keeps one protect-stack entry per element works on small inputs
# and stops at R's --max-ppsize (50 000 entries by default) with
# "protect(): protection stack overflow". Under protect_headroom_call(free, f),
# f() runs with only `free` entries left, so such code overflows at about
# `free` elements. Inputs are built outside f: R's evaluator takes entries too.

# f()'s value, or the overflow condition it raised.
under_headroom <- function(f, free = 1000L) {
  tryCatch(
    miniextendr:::protect_headroom_call(free, f),
    protectStackOverflowError = function(e) e
  )
}

# f()'s value; fails the test when f() overflows.
fits_headroom <- function(f, free = 1000L) {
  value <- under_headroom(f, free)
  expect_false(inherits(value, "protectStackOverflowError"))
  value
}

# region: The harness

test_that("the closure runs with the free entries asked for", {
  size <- miniextendr:::protect_headroom_stack_size()
  expect_gte(size, 10000L)
  inside <- under_headroom(function() miniextendr:::protect_headroom_stack_depth())
  # R's evaluation of f() and of the probe's own wrapper takes a few entries.
  expect_gte(inside, size - 1000L)
  expect_lt(inside, size - 1000L + 100L)
})

test_that("per-element protection overflows under the harness", {
  res <- under_headroom(function() miniextendr:::protect_headroom_faulty(2000L))
  expect_s3_class(res, "protectStackOverflowError")
  expect_s3_class(res, "stackOverflowError")
  expect_identical(conditionMessage(res), "protect(): protection stack overflow")
})

test_that("per-element protection of the same size fits R's own stack", {
  expect_identical(miniextendr:::protect_headroom_faulty(2000L), 2000L)
})

test_that("a caught overflow leaves the stack as it was", {
  before <- miniextendr:::protect_headroom_stack_depth()
  res <- under_headroom(function() miniextendr:::protect_headroom_faulty(2000L))
  expect_s3_class(res, "protectStackOverflowError")
  # Measured at the level of `before`: R code evaluating an argument of
  # expect_identical() runs deeper and takes a few entries of its own.
  after <- miniextendr:::protect_headroom_stack_depth()
  expect_identical(after, before)
  # The limit is back from R's red zone, and the next calls work.
  expect_identical(
    under_headroom(function() miniextendr:::protect_headroom_faulty(500L)),
    500L
  )
  expect_identical(miniextendr:::protect_headroom_faulty(2000L), 2000L)
  after <- miniextendr:::protect_headroom_stack_depth()
  expect_identical(after, before)
})

test_that("an R error from the closure reaches the caller unchanged", {
  before <- miniextendr:::protect_headroom_stack_depth()
  err <- tryCatch(
    miniextendr:::protect_headroom_call(
      1000L,
      function() stop(errorCondition("boom", class = "headroom_test"))
    ),
    headroom_test = function(e) e
  )
  expect_s3_class(err, "headroom_test")
  expect_identical(conditionMessage(err), "boom")
  after <- miniextendr:::protect_headroom_stack_depth()
  expect_identical(after, before)
})

# endregion

# region: Builders of one container from n inputs

# Five times what 1 000 free entries hold.
n <- 5000L

test_that("Vec<Option<Class>> builds a large list with bounded protection", {
  plan <- R6CrossPlan$new(7L)
  widths <- seq_len(n)
  widths[2L] <- NA_integer_
  boards <- fits_headroom(function() plan$build_for_widths(widths, 5L))
  expect_length(boards, n)
  expect_null(boards[[2L]])
  expect_identical(boards[[n]]$signature(), paste0(n, "x5@7"))
})

test_that("collecting BuiltList and NamedList", {
  values <- fits_headroom(function() miniextendr:::protect_headroom_list_from_values(n))
  expect_identical(values[[n]], n - 1L)
  pairs <- fits_headroom(function() miniextendr:::protect_headroom_list_from_pairs(n))
  expect_identical(pairs[[paste0("n", n - 1L)]], n - 1L)
})

test_that("List::from_raw_values over n arguments", {
  args <- as.list(seq_len(n))
  forced <- fits_headroom(function() do.call(miniextendr:::lazy_dots_force, args))
  expect_identical(forced, args)
  exprs <- fits_headroom(function() do.call(miniextendr:::lazy_dots_exprs, args))
  expect_identical(exprs, args)
})

test_that("prepared map values do not need a protect slot per input", {
  ns <- asNamespace("miniextendr")
  skip_if_not(exists("either_borrow_map", envir = ns), "either feature not compiled in")
  x <- c(2L)
  values <- rep(list(x), n)
  expect_identical(fits_headroom(function() ns$either_borrow_map(values, x)), 2L * n)
})

test_that("map, list-of-vectors and tuple-row returns", {
  map <- fits_headroom(function() miniextendr:::protect_headroom_map(n))
  expect_length(map, n)
  nested <- fits_headroom(function() miniextendr:::protect_headroom_nested_vecs(n))
  expect_identical(nested[[n]], c(n - 1L, n - 1L))
  rows <- fits_headroom(function() miniextendr:::protect_headroom_tuple_rows(n))
  expect_identical(rows[[n]], list(n - 1L, as.character(n - 1L)))
})

test_that("a lazy named list: making it, reading every child, and its pointer", {
  x <- fits_headroom(function() miniextendr:::altrep_large_list(n))
  expect_true(miniextendr:::unsafe_C_altrep_sexp_is_altrep(x))
  children <- fits_headroom(function() lapply(x, identity))
  expect_length(children, n)
  expect_identical(children[[n - 1L]], c(n - 1L, 1L - n))
  # rev() reads the names and the children of a list nobody has read.
  reversed <- fits_headroom(function() rev(miniextendr:::altrep_large_list(n)))
  expect_identical(reversed, rev(children))
})

test_that("character, match_arg and external-pointer vectors", {
  x <- as.character(seq_len(n))
  expect_identical(
    fits_headroom(function() miniextendr:::encoding_echo_vec_string(x)),
    x
  )
  modes <- rep(c("Fast", "Safe", "Debug"), length.out = n)
  expect_length(fits_headroom(function() match_arg_return_modes(modes)), n)
  expect_length(fits_headroom(function() veptr_make_bags(n)), n)
  expect_length(
    fits_headroom(function() miniextendr:::test_collect_strings_numbered(n)),
    n
  )
})

test_that("lists of borrowed objects", {
  items <- lapply(seq_len(n), function(i) miniextendr:::ListedEnv$new(1L, "x"))
  f <- function() NULL
  expect_identical(fits_headroom(function() miniextendr:::borrowed_list_sum(items, f)), n)
  expect_identical(fits_headroom(function() miniextendr:::borrowed_list_bump(items, f)), 2L * n)
  objects <- fits_headroom(function() miniextendr:::borrowed_list_objects(items))
  expect_length(objects, n)
})

test_that("list of list newtypes", {
  models <- rep(list(structure(list(a = 1), class = "mx_model")), n)
  expect_identical(
    fits_headroom(function() miniextendr:::list_newtype_round_trip(models)),
    models
  )
})

test_that("NamedListBuilder over n groups and n call arguments", {
  df <- data.frame(g = seq_len(n), v = seq_len(n))
  expect_length(fits_headroom(function() group_by_frames(df, "g")), n)
  call <- as.call(c(quote(f), as.list(seq_len(n))))
  expect_length(fits_headroom(function() miniextendr:::pairlist_args(call)), n)
})

test_that("RCall and RCallValue with n arguments", {
  args <- as.list(seq_len(n))
  expect_identical(
    fits_headroom(function() miniextendr:::quoted_call_ns("base", "list", args)),
    args
  )
  call <- as.call(c(quote(f), args))
  expect_identical(fits_headroom(function() given_call_roundtrip(call)), call)
})

test_that("select_rows gathers and repairs character row names within fixed headroom", {
  df <- data.frame(value = seq_len(n), row.names = as.character(seq_len(n)))
  df$items <- as.list(seq_len(n))
  idx <- c(seq_len(n), 1L)
  out <- fits_headroom(function() miniextendr:::dataframe_select_rows(df, idx))
  expect_identical(out$items, df$items[idx])
  expect_identical(rownames(out), make.unique(rownames(df)[idx]))
})

test_that("#[derive(DataFrameRow)] over n rows", {
  df <- data.frame(
    x = as.double(seq_len(n)),
    y = as.double(seq_len(n)),
    label = as.character(seq_len(n))
  )
  expect_identical(nrow(fits_headroom(function() unified_roundtrip(df))), n)
})

test_that("optional nested DataFrameRow fields fit fixed protection headroom", {
  df <- fits_headroom(function() miniextendr:::flat_optional_rows(n, FALSE, FALSE))
  expect_identical(fits_headroom(function() miniextendr:::flat_optional_roundtrip(df)), df)
})

test_that("#[derive(DataFrameRow)] expanding a vector into n columns", {
  values <- as.list(as.double(seq_len(n)))
  names(values) <- paste0("values_", seq_len(n))
  df <- as.data.frame(c(list(name = "a"), values))
  expect_identical(
    ncol(fits_headroom(function() reader_auto_roundtrip(df))),
    n + 1L
  )
})

test_that("#[derive(DataFrameRow)] over n rows, in parallel", {
  skip_if_missing_feature("rayon")
  expect_identical(nrow(fits_headroom(function() create_large_par_points(n))), n)
  expect_identical(nrow(fits_headroom(function() create_large_par_events(n))), n)
})

test_that("DataFrame::builder() over n rows and over n columns", {
  skip_if_missing_feature("rayon")
  expect_identical(nrow(fits_headroom(function() rayon_with_r_dataframe(n))), n)
  expect_identical(ncol(fits_headroom(function() rayon_dataframe_wide(2L, n))), n)
})

test_that("IndexMap return", {
  skip_if_missing_feature("indexmap")
  input <- as.list(seq_len(n))
  names(input) <- paste0("k", seq_len(n))
  expect_identical(
    fits_headroom(function() indexmap_roundtrip_int(input)),
    input
  )
})

test_that("serde sequences of integers and of structs", {
  skip_if_missing_feature("serde")
  x <- seq_len(n)
  expect_identical(fits_headroom(function() serde_r_serialize_vec_i32(x)), x)
  expect_length(fits_headroom(function() serde_r_as_serialize_vec(n)), n)
})

test_that("Exact maps with n keys", {
  skip_if_missing_feature("serde")
  x <- structure(
    list(
      keys = lapply(seq_len(n), function(i) list(i %/% 256L, i %% 256L)),
      values = structure(seq_len(n), serde = "seq")
    ),
    serde = "map"
  )
  expect_identical(fits_headroom(function() serde_exact_echo_counts(x)), x)
})

test_that("Arrow list, binary and dictionary columns of n rows", {
  skip_if_missing_feature("arrow")
  df <- fits_headroom(function() miniextendr:::protect_headroom_arrow_lists(n))
  expect_identical(df$lists[[n]], c(n - 1L, n - 1L))
  expect_identical(nlevels(df$levels), n)
  expect_identical(rawToChar(df$bytes[[n]]), paste0("n", n - 1L))
})

test_that("Arrow batches with n columns, and n Arrow batches", {
  skip_if_missing_feature("arrow")
  wide <- fits_headroom(function() miniextendr:::protect_headroom_arrow_batches(n, 2L))
  expect_identical(dim(wide), c(2L, n))
  expect_identical(wide[[n]], list(0L, 1L))
  expect_identical(wide[[n - 1L]], factor(c("b0", "b1")))
  long <- fits_headroom(function() miniextendr:::protect_headroom_arrow_batches(2L, n))
  levels <- paste0("b", seq_len(n) - 1L)
  expect_identical(long$c0, factor(levels, levels = levels))
  expect_identical(long$c1, as.list(seq_len(n) - 1L))
})

# endregion

test_that("independent RVector list children use pooled rather than stack roots", {
  x <- as.list(seq_len(5000L))
  expect_equal(fits_headroom(function() miniextendr:::rvector_children(x)), length(x))
})

test_that("selecting thousands of columns uses bounded protect headroom", {
  df <- structure(rep(list(c(1, 2, 3)), 5000L), names = paste0("x", 1:5000),
                  class = "data.frame", row.names = c(NA_integer_, -3L))
  idx <- c(3L, 1L, 3L)
  out <- fits_headroom(function() miniextendr:::dataframe_select_rows(df, idx))
  expect_identical(out[[5000]], c(3, 1, 3))
})


test_that("collecting an iterator does not protect one entry per value", {
  input <- as.double(seq_len(5000L))
  out <- fits_headroom(function() miniextendr:::collect_scale(input, 2))
  expect_identical(out, input * 2)
})

test_that("a large S3 field selection needs no protection entry per position", {
  x <- new_list_record(7L)
  index <- rep.int(1:4, 1250L)
  expected <- as.list(x)[index]
  expect_identical(fits_headroom(function() x[index]), expected)
})
