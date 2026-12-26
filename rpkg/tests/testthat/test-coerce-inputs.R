# #1112: the coerce flag must preserve the default converter's input domain.
coerce_input_fixture <- function(kind, type) {
  get(paste0("coerce_input_", kind, "_", type), asNamespace("miniextendr"))
}

test_that("coerced numeric scalars accept all existing numeric source types", {
  sources <- list(integer = 1L, double = 1, logical = TRUE, raw = as.raw(1))
  for (type in c("i8", "i16", "u16", "u32", "i64", "u64", "isize", "usize", "f32")) {
    fun <- coerce_input_fixture("scalar", type)
    for (source in sources) {
      expect_equal(as.numeric(fun(source)), 1, info = type)
    }
  }
  for (type in c("i64", "u64")) {
    # A valid R double outside INTSXP range must not be routed through i32.
    expect_equal(as.numeric(coerce_input_fixture("scalar", type)(2^40)), 2^40)
  }
})

test_that("coerced numeric vectors accept all existing source types and empties", {
  sources <- list(integer = c(1L, 0L, 1L), double = c(1, 0, 1),
                  logical = c(TRUE, FALSE, TRUE), raw = as.raw(c(1, 0, 1)))
  for (type in c("i8", "i16", "u16", "u32", "i64", "u64", "isize", "usize", "f32")) {
    fun <- coerce_input_fixture("vector", type)
    for (source in sources) {
      expect_equal(as.numeric(fun(source)), c(1, 0, 1), info = type)
      expect_length(fun(source[FALSE]), 0L)
    }
  }
})

test_that("coerced native i32 and f64 widen from the other numeric sources", {
  # The bare conversion is one SEXPTYPE (#1112): 3 reaches `x: i32` only with coerce.
  expect_error(miniextendr:::coerce_input_native_default(3))
  expect_identical(miniextendr:::coerce_input_native_default(3L), 3L)

  int_scalar <- coerce_input_fixture("scalar", "i32")
  for (x in list(3L, 3, as.raw(3))) expect_identical(int_scalar(x), 3L, info = typeof(x))
  expect_identical(int_scalar(TRUE), 1L)
  expect_identical(int_scalar(-2), -2L)
  # The R gate names the widened domain and rejects what Rust would reject.
  err <- expect_error(int_scalar(3.5))
  expect_match(conditionMessage(err), "must be integer or whole-number numeric", fixed = TRUE)
  # A scalar i32 cannot carry NA, so every NA stays an error, as without coerce.
  for (x in list(NA_integer_, NA_real_, NA, 2^31, Inf, "3", c(1, 2))) expect_error(int_scalar(x))

  int_vector <- coerce_input_fixture("vector", "i32")
  for (x in list(c(1L, 0L, 2L), c(1, 0, 2), as.raw(c(1, 0, 2)))) {
    expect_identical(int_vector(x), c(1L, 0L, 2L), info = typeof(x))
    expect_identical(int_vector(x[FALSE]), integer())
  }
  expect_identical(int_vector(c(TRUE, FALSE)), c(1L, 0L))
  # The vector can carry NA: as.integer() semantics for NA_real_ and logical NA.
  expect_identical(int_vector(c(1, NA)), c(1L, NA))
  expect_identical(int_vector(c(TRUE, NA)), c(1L, NA))
  err <- expect_error(int_vector(c(1, 2.5)))
  expect_identical(
    conditionMessage(err),
    "'x' must be integer or whole-number numeric: precision loss (element 2)"
  )

  real_scalar <- coerce_input_fixture("scalar", "f64")
  for (x in list(2L, 2, as.raw(2))) expect_identical(real_scalar(x), 2, info = typeof(x))
  expect_identical(real_scalar(TRUE), 1)
  # as.numeric() semantics: every NA arrives as NA_real_; REALSXP keeps the bare path.
  for (x in list(NA_real_, NA_integer_, NA)) expect_identical(real_scalar(x), NA_real_)
  for (x in list("2", c(1, 2), integer())) expect_error(real_scalar(x))

  real_vector <- coerce_input_fixture("vector", "f64")
  for (x in list(c(1L, 0L, 2L), c(1, 0, 2), as.raw(c(1, 0, 2)))) {
    expect_identical(real_vector(x), c(1, 0, 2), info = typeof(x))
    expect_identical(real_vector(x[FALSE]), numeric())
  }
  expect_identical(real_vector(c(TRUE, FALSE, NA)), c(1, 0, NA))
  expect_identical(real_vector(c(1L, NA_integer_)), c(1, NA))

  # A fraction must not hide other conversion failures. The fifth element
  # is a valid NA_integer_. Compare the wrapper and the native entry point.
  x <- c(1, 2.5, NaN, 2^31, NA)
  err <- tryCatch(int_vector(x), error = identity)
  direct <- .Call(miniextendr:::C_miniextendr_coerce_input_vector_i32, NULL, x)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "conversion")
  expect_identical(err$param, "x")
  expect_identical(conditionCall(err), quote(int_vector(x)))
  expect_identical(direct$error, conditionMessage(err))
  expect_identical(direct$kind, err$kind)
  unchecked <- expect_error(miniextendr:::coerce_input_no_preconditions_i32(x))
  expect_identical(conditionMessage(unchecked), conditionMessage(err))
  expect_identical(
    conditionMessage(err),
    paste0(
      "'x' must be integer or whole-number numeric: precision loss (element 2); ",
      "NaN cannot be converted (element 3); value out of range (element 4)"
    )
  )
  expect_identical(err$rust_type, "Vec<i32>")
})

test_that("coerced bools retain logical inputs while accepting integer zero and one", {
  scalar <- coerce_input_fixture("scalar", "bool")
  vector <- coerce_input_fixture("vector", "bool")
  for (x in list(TRUE, 1L)) expect_true(scalar(x))
  for (x in list(FALSE, 0L)) expect_false(scalar(x))
  for (x in list(c(TRUE, FALSE), c(1L, 0L))) {
    expect_identical(vector(x), c(TRUE, FALSE))
    expect_identical(vector(x[FALSE]), logical())
  }
  for (x in list(NA, NA_integer_, 2L, -1L, 1, as.raw(1))) {
    expect_error(scalar(x))
    expect_error(vector(x))
  }
  for (x in list(integer(), logical(), c(TRUE, FALSE))) expect_error(scalar(x))
})

test_that("per-argument bool coercion agrees with its R gate", {
  fun <- miniextendr:::coerce_input_per_arg
  expect_identical(fun(TRUE, FALSE), c(TRUE, FALSE))
  expect_identical(fun(1L, TRUE), c(TRUE, TRUE))
  expect_error(fun(1L, 1L))
})

# #2274: `coerce` widens the NA-carrying forms too. NULL and NA read None
# (returned as NA), other values convert as the plain coerced type does.
test_that("coerced Option<i32> widens and reads NULL and every NA as None", {
  fun <- coerce_input_fixture("optional", "i32")
  for (x in list(3L, 3, as.raw(3))) expect_identical(fun(x), 3L, info = typeof(x))
  expect_identical(fun(TRUE), 1L)
  for (x in list(NULL, NA_integer_, NA_real_, NA)) expect_identical(fun(x), NA_integer_)
  # The R gate is the scalar's widened check behind is.null().
  err <- expect_error(fun(3.5))
  expect_identical(
    conditionMessage(err),
    "'x' must be NULL or integer or whole-number numeric"
  )
  for (x in list("3", c(1L, 2L), integer(), 2^31, Inf, NaN)) expect_error(fun(x))
  # Without the gate, the Rust conversion refuses the same values.
  raw_fun <- miniextendr:::coerce_input_no_preconditions_optional_scalar_i32
  expect_identical(raw_fun(NA_real_), NA_integer_)
  expect_identical(raw_fun(NULL), NA_integer_)
  expect_identical(raw_fun(-2), -2L)
  err <- expect_error(raw_fun(3.5))
  expect_match(conditionMessage(err), "precision loss", fixed = TRUE)
  expect_identical(err$rust_type, "Option<i32>")
  expect_error(raw_fun(NaN))
})

test_that("coerced optional integers round-trip a present minimum separately from NA", {
  minimum <- -2^31
  scalar <- coerce_input_fixture("optional", "i32")
  vector <- coerce_input_fixture("optional_vector", "i32")
  expect_identical(scalar(minimum), minimum)
  expect_identical(miniextendr:::coerce_input_no_preconditions_optional_scalar_i32(minimum), minimum)
  expect_error(coerce_input_fixture("scalar", "i32")(minimum))
  expect_error(coerce_input_fixture("vector", "i32")(minimum))
  x <- c(minimum, NA_real_, 0, 2^31 - 1)
  expect_identical(vector(x), x)
  expect_identical(vector(miniextendr:::rvector_nullable_id(x)), x)
  expect_identical(vector(unserialize(serialize(x, NULL))), x)
  expect_error(vector(factor("1")))
  bad <- rep(minimum, 600L)
  bad[c(256, 257, 514)] <- c(minimum - 1, NaN, 2^31)
  err <- expect_error(vector(bad))
  expect_match(conditionMessage(err), "value out of range (elements 256, 514); NaN cannot be converted (element 257)", fixed = TRUE)
})

test_that("coerced Option<f64> widens and reads NULL and every NA as None", {
  fun <- coerce_input_fixture("optional", "f64")
  for (x in list(2L, 2, as.raw(2))) expect_identical(fun(x), 2, info = typeof(x))
  expect_identical(fun(TRUE), 1)
  is_none <- miniextendr:::coerce_input_optional_f64_is_none
  for (x in list(NULL, NA_real_, NA_integer_, NA)) expect_true(is_none(x))
  # NaN stays a value, as for the bare Option<f64>.
  expect_false(is_none(NaN))
  expect_identical(fun(NaN), NaN)
  err <- expect_error(fun("2"))
  expect_identical(conditionMessage(err), "'x' must be NULL or numeric, logical, or raw")
  for (x in list(c(1, 2), numeric())) expect_error(fun(x))
})

test_that("coerced Option<bool> widens to integer zero and one", {
  fun <- coerce_input_fixture("optional", "bool")
  for (x in list(TRUE, 1L)) expect_true(fun(x))
  for (x in list(FALSE, 0L)) expect_false(fun(x))
  for (x in list(NULL, NA, NA_integer_)) expect_identical(fun(x), NA)
  err <- expect_error(fun(1))
  expect_identical(conditionMessage(err), "'x' must be NULL or logical or integer")
  for (x in list(2L, -1L, as.raw(1), c(TRUE, FALSE))) expect_error(fun(x))
})

test_that("coerced Vec<Option<T>> widens element-wise and reads NA as None", {
  int_vector <- coerce_input_fixture("optional_vector", "i32")
  for (x in list(c(1L, NA, 2L), c(1, NA, 2))) {
    expect_identical(int_vector(x), c(1L, NA, 2L), info = typeof(x))
  }
  expect_identical(int_vector(c(TRUE, NA, FALSE)), c(1L, NA, 0L))
  expect_identical(int_vector(as.raw(c(1, 2))), c(1L, 2L))
  expect_identical(int_vector(numeric()), integer())
  err <- expect_error(int_vector(c(1, 2.5)))
  expect_identical(
    conditionMessage(err),
    "'x' must be integer or whole-number numeric: precision loss (element 2)"
  )
  # A vector reads NULL no more than Vec<T> does.
  expect_error(int_vector(NULL))

  real_vector <- coerce_input_fixture("optional_vector", "f64")
  for (x in list(c(1L, NA, 2L), c(1, NA, 2), c(TRUE, NA, TRUE))) {
    expect_identical(real_vector(x), c(as.numeric(x[1]), NA, as.numeric(x[3])), info = typeof(x))
  }
  expect_identical(real_vector(as.raw(c(1, 2))), c(1, 2))
  expect_identical(real_vector(c(NaN, 1)), c(NaN, 1))
  expect_error(real_vector(c("1", NA)))
  expect_error(real_vector(NULL))

  bool_vector <- coerce_input_fixture("optional_vector", "bool")
  for (x in list(c(TRUE, NA, FALSE), c(1L, NA, 0L))) {
    expect_identical(bool_vector(x), c(TRUE, NA, FALSE), info = typeof(x))
  }
  expect_identical(bool_vector(integer()), logical())
  err <- expect_error(bool_vector(c(1, 0)))
  expect_identical(conditionMessage(err), "'x' must be logical or integer")
  expect_error(bool_vector(NULL))
})

test_that("coerced Vec<Option<T>> batches every failing element", {
  err <- expect_error(
    miniextendr:::coerce_input_no_preconditions_optional_i32(c(1, 2.5, NA, NaN, 2^31, 3.5))
  )
  expect_identical(
    conditionMessage(err),
    paste0(
      "'x' must be integer or whole-number numeric: precision loss (elements 2, 6); ",
      "NaN cannot be converted (element 4); value out of range (element 5)"
    )
  )
  expect_identical(err$rust_type, "Vec<Option<i32>>")
  expect_identical(
    miniextendr:::coerce_input_no_preconditions_optional_i32(c(1, NA, 2)),
    c(1L, NA, 2L)
  )

  bool_fun <- miniextendr:::coerce_input_no_preconditions_optional_bool
  expect_identical(bool_fun(c(1L, NA, 0L)), c(TRUE, NA, FALSE))
  err <- expect_error(bool_fun(c(1L, 2L, NA, -1L)))
  expect_identical(
    conditionMessage(err),
    paste0(
      "'x' must be logical or integer: 2 is neither 0 nor 1 (element 2); ",
      "-1 is neither 0 nor 1 (element 4)"
    )
  )
  expect_identical(err$rust_type, "Vec<Option<bool>>")
})

test_that("per-argument coercion widens an optional double, not its neighbor", {
  fun <- miniextendr:::coerce_input_optional_per_arg
  expect_identical(fun(1L, 2), c(1, 2))
  expect_identical(fun(NULL, NULL), c(NA_real_, NA_real_))
  expect_identical(fun(NA, NA_real_), c(NA_real_, NA_real_))
  err <- expect_error(fun(1, 2L))
  expect_identical(conditionMessage(err), "'y' must be NULL or double")
})

# `no_na` on a coerced parameter: the R guard refuses an NA, and so does the C
# wrapper when a .Call() skips the guard, before the coerce helper could read
# the NA as None.
test_that("no_na refuses NA on a coerced parameter in the R guard and the C wrapper", {
  cases <- list(
    list(
      name = "coerce_input_no_na_i32", ok = 2, expected = 2L,
      na = list(NA_real_, NA_integer_, NA, NaN), message = "'x' must not be NA"
    ),
    list(
      name = "coerce_input_no_na_optional_f64", ok = 2L, expected = 2,
      na = list(NA_real_, NA_integer_, NA, NaN), message = "'x' must not be NA"
    ),
    list(
      name = "coerce_input_no_na_optional_vector_i32", ok = c(1, 2), expected = c(1L, 2L),
      na = list(c(1, NA), c(NA_integer_, 2L), c(TRUE, NA)), message = "'x' must not contain NA"
    )
  )
  for (case in cases) {
    fun <- getFromNamespace(case$name, "miniextendr")
    native <- getFromNamespace(paste0("C_miniextendr_", case$name), "miniextendr")
    expect_identical(fun(case$ok), case$expected, info = case$name)
    expect_identical(.Call(native, NULL, case$ok), case$expected, info = case$name)
    for (na in case$na) {
      err <- expect_error(fun(na))
      expect_identical(conditionMessage(err), case$message, info = case$name)
      expect_identical(err$param, "x", info = case$name)
      direct <- .Call(native, NULL, na)
      expect_identical(direct$kind, "conversion", info = case$name)
      expect_identical(direct$error, case$message, info = case$name)
    }
  }
  # NULL holds no NA: the optional double still reads it as None.
  expect_identical(miniextendr:::coerce_input_no_na_optional_f64(NULL), NA_real_)
})

test_that("coerced Missing<T> reads an absent argument and coerces a supplied one", {
  fun <- miniextendr:::coerce_input_missing_i32
  expect_identical(fun(), NA_integer_)
  for (x in list(3L, 3, as.raw(3))) expect_identical(fun(x), 3L, info = typeof(x))
  expect_identical(fun(TRUE), 1L)
  err <- expect_error(fun(3.5))
  expect_match(conditionMessage(err), "precision loss", fixed = TRUE)
  expect_identical(err$rust_type, "Missing<i32>")
  for (x in list("3", NA_real_, c(1L, 2L))) expect_error(fun(x))

  optional <- miniextendr:::coerce_input_missing_optional_f64
  expect_identical(optional(), "absent")
  for (x in list(NULL, NA, NA_integer_, NA_real_)) expect_identical(optional(x), "none")
  expect_identical(optional(2L), "2")
  expect_identical(optional(TRUE), "1")
  expect_error(optional("2"))

  flags <- miniextendr:::coerce_input_missing_vector_bool
  expect_identical(flags(), logical())
  expect_identical(flags(c(1L, 0L)), c(TRUE, FALSE))
  expect_identical(flags(c(TRUE, FALSE)), c(TRUE, FALSE))
  err <- expect_error(flags(c(1L, 2L)))
  expect_match(conditionMessage(err), "2 is neither 0 nor 1 (element 2)", fixed = TRUE)
})

test_that("an unsigned vector refuses a negative element in R, as its scalar does (#2290)", {
  for (ty in c("u16", "u32", "u64", "usize")) {
    scalar_fn <- getFromNamespace(paste0("coerce_input_scalar_", ty), "miniextendr")
    vec_fn <- getFromNamespace(paste0("coerce_input_vector_", ty), "miniextendr")
    expect_identical(conditionMessage(expect_error(scalar_fn(-1))), "'x' must be non-negative")
    err <- expect_error(vec_fn(c(1, -1)))
    expect_identical(conditionMessage(err), "'x' must be non-negative", label = ty)
    expect_identical(err$param, "x", label = ty)
    # Raw has no sign to check; zero is non-negative.
    expect_equal(as.numeric(vec_fn(as.raw(c(0, 255)))), c(0, 255), label = ty)
    expect_equal(as.numeric(vec_fn(c(0L, 2L))), c(0, 2), label = ty)
    # An NA element is the conversion's to refuse, not the sign check's.
    expect_match(
      conditionMessage(expect_error(vec_fn(c(1, NA)))),
      "'x' must be non-negative integer or whole-number numeric: NA is not allowed (element 2)",
      fixed = TRUE,
      label = ty
    )
  }
})

test_that("newly accepted vectors retain batched conversion diagnostics", {
  err <- expect_error(miniextendr:::coerce_input_no_preconditions(c(-1, 5, 70000, 1.5, NaN)))
  msg <- conditionMessage(err)
  expect_s3_class(err, "rust_error")
  # Each reason once, with the 1-based positions that failed with it; the Rust
  # type is e$rust_type, not part of the message.
  expect_identical(
    msg,
    paste0(
      "'x' must be non-negative integer or whole-number numeric: value out of range (elements 1, 3); ",
      "precision loss (element 4); NaN cannot be converted (element 5)"
    )
  )
  expect_identical(err$rust_type, "Vec<u16>")
  # A non-optional numeric vector rejects NA at its position instead of letting the
  # NA_integer_ sentinel coerce to -2147483648.
  na_error <- expect_error(coerce_input_fixture("vector", "i64")(c(1L, NA, 3L, NA)))
  expect_match(conditionMessage(na_error), ": NA is not allowed (elements 2, 4)", fixed = TRUE)
  expect_error(coerce_input_fixture("vector", "f32")(c(TRUE, NA)))
  expect_error(coerce_input_fixture("vector", "u16")(c(1L, NA_integer_)))
  logical_error <- expect_error(coerce_input_fixture("vector", "bool")(c(NA, TRUE, NA)))
  expect_match(conditionMessage(logical_error), ": NA is not allowed (elements 1, 3)", fixed = TRUE)
})

test_that("strict retains precedence over coerce", {
  for (fun in list(miniextendr:::coerce_input_strict,
                   miniextendr:::coerce_input_strict_vector)) {
    expect_equal(as.numeric(fun(1L)), 1)
    expect_equal(as.numeric(fun(1)), 1)
    expect_error(fun(TRUE))
    expect_error(fun(as.raw(1)))
  }
})

test_that("a fractional first argument refuses before forcing another expression", {
  f <- miniextendr:::test_per_arg_coerce_vec
  ran <- FALSE
  err <- tryCatch(f(c(1, 2.5), {
    ran <- TRUE
    stop("later")
  }), error = identity)
  expect_false(ran)
  expect_identical(err$param, "x")
  expect_identical(conditionMessage(err), "'x' must be integer or whole-number numeric")
  # Integrality still precedes the unsigned sign check and the scalar length check.
  expect_identical(conditionMessage(expect_error(f(c(2.5, -1), 1L))), conditionMessage(err))
  scalar <- coerce_input_fixture("scalar", "i32")
  expect_identical(conditionMessage(expect_error(scalar(c(1.5, 2)))), conditionMessage(err))
})

test_that("wide integer vectors keep R methods for classed input", {
  f <- coerce_input_fixture("vector", "i32")
  expect_error(f(as.Date("1970-01-02")), "whole-number numeric", fixed = TRUE)
  expect_identical(f(structure(1L, class = "Date")), 1L)
  methods <- new.env(parent = environment(f))
  methods$trunc.mx_fraction <- function(x, ...) stop("class trunc")
  methods$Ops.mx_unequal <- function(e1, e2) FALSE
  environment(f) <- methods
  expect_error(f(structure(1, class = "mx_fraction")), "class trunc", fixed = TRUE)
  expect_error(f(structure(1, class = "mx_unequal")), "whole-number numeric", fixed = TRUE)
  # Plain inputs skip the allocating R scan. Rust reports both bad positions.
  methods$trunc <- function(x) stop("unexpected scan")
  expect_identical(f(c(1, 2)), 1:2)
  err <- expect_error(f(c(1.5, 2, 3.5)))
  expect_identical(err$index, c(1L, 3L))
})

test_that("coerced mapped values report source positions across regions", {
  convert <- coerce_input_fixture("vector", "i16")
  x <- as.double(seq_len(600L))
  expect_equal(convert(miniextendr:::rvector_map(x, 1)), x)
  x[c(256, 514)] <- NA_real_
  x[257] <- 1.5
  reason <- function(v) tryCatch(convert(v), error = conditionMessage)
  message <- reason(miniextendr:::rvector_map(x, 1))
  expect_identical(message, reason(x))
  expect_match(message, "elements 256, 514")
  expect_match(message, "element 257")
})
