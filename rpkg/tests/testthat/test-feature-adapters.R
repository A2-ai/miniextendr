# Tests for feature-specific type conversions
#
# These tests verify TryFromSexp/IntoR implementations for optional feature types.
# Each feature is skipped if not enabled using skip_if_missing_feature().

# =============================================================================
# UUID feature tests
# =============================================================================

test_that("uuid_roundtrip preserves UUID", {
  skip_if_missing_feature("uuid")
  original <- "550e8400-e29b-41d4-a716-446655440000"
  result <- uuid_roundtrip(original)
  expect_equal(result, original)
})

test_that("uuid_roundtrip_vec preserves vector of UUIDs", {
  skip_if_missing_feature("uuid")
  uuids <- c(
    "550e8400-e29b-41d4-a716-446655440000",
    "6ba7b810-9dad-11d1-80b4-00c04fd430c8"
  )
  result <- uuid_roundtrip_vec(uuids)
  expect_equal(result, uuids)
})

test_that("uuid_new_v4 generates valid v4 UUID", {
  skip_if_missing_feature("uuid")
  uuid <- uuid_new_v4()
  expect_type(uuid, "character")
  expect_equal(nchar(uuid), 36L)
  expect_equal(uuid_version(uuid), 4L)
})

test_that("uuid_nil returns nil UUID", {
  skip_if_missing_feature("uuid")
  nil <- uuid_nil()
  expect_equal(nil, "00000000-0000-0000-0000-000000000000")
  expect_true(uuid_is_nil(nil))
})

test_that("uuid_max returns max UUID", {
  skip_if_missing_feature("uuid")
  max <- uuid_max()
  expect_equal(max, "ffffffff-ffff-ffff-ffff-ffffffffffff")
  expect_false(uuid_is_nil(max))
})

test_that("newtype derive forwards scalar round-trip to inner Uuid", {
  skip_if_missing_feature("uuid")
  original <- "550e8400-e29b-41d4-a716-446655440000"
  # DocId(Uuid) derives TryFromSexp + IntoR; the value goes
  # R-string -> DocId -> back to R-string unchanged.
  expect_equal(docid_roundtrip(original), original)
})

test_that("newtype derive inherits the inner type's parse error", {
  skip_if_missing_feature("uuid")
  # The derived TryFromSexp forwards to Uuid::try_from_sexp, so an invalid
  # UUID string surfaces Uuid's own "invalid UUID" diagnostic, not a generic one.
  expect_error(docid_roundtrip("not-a-uuid"), "invalid UUID")
})

test_that("newtype Vec<DocId> container blanket round-trips", {
  skip_if_missing_feature("uuid")
  # Vec<DocId> reads via the derived TryFromSexp container blanket and writes
  # back via the IntoRVecElement-backed IntoR for Vec<T> — both forwarding to
  # the inner Vec<Uuid> conversions (issue #844).
  ids <- c(
    "550e8400-e29b-41d4-a716-446655440000",
    "6ba7b810-9dad-11d1-80b4-00c04fd430c8"
  )
  expect_equal(docid_roundtrip_vec(ids), ids)
  expect_equal(docid_roundtrip_vec(character(0)), character(0))
})

test_that("newtype Vec<Option<DocId>> container blanket preserves NA", {
  skip_if_missing_feature("uuid")
  ids <- c("550e8400-e29b-41d4-a716-446655440000", NA, "6ba7b810-9dad-11d1-80b4-00c04fd430c8")
  expect_equal(docid_roundtrip_opt_vec(ids), ids)
})

test_that("newtype Option<DocId> argument blanket reads NA as absent", {
  skip_if_missing_feature("uuid")
  # Option<DocId> reads via the derived TryFromSexp container blanket: a valid
  # UUID string is present, NA_character_ is absent.
  expect_true(docid_is_present("550e8400-e29b-41d4-a716-446655440000"))
  expect_false(docid_is_present(NA_character_))
})

# =============================================================================
# Regex feature tests
# =============================================================================

test_that("regex_is_match works", {
  skip_if_missing_feature("regex")
  expect_true(regex_is_match("\\d+", "test123"))
  expect_false(regex_is_match("\\d+", "no digits"))
})

test_that("regex_find returns first match", {
  skip_if_missing_feature("regex")
  expect_equal(regex_find("\\d+", "test123abc456"), "123")
  # None becomes NA (not NULL) in R
  expect_true(is.na(regex_find("\\d+", "no digits")))
})

test_that("regex_find_all returns all matches", {
  skip_if_missing_feature("regex")
  expect_equal(regex_find_all("\\d+", "a1b2c3"), c("1", "2", "3"))
  expect_equal(regex_find_all("[a-z]+", "Hello World"), c("ello", "orld"))
})

test_that("regex_replace_first replaces first match", {
  skip_if_missing_feature("regex")
  expect_equal(regex_replace_first("\\d+", "abc123def456", "X"), "abcXdef456")
})

test_that("regex_replace_all replaces all matches", {
  skip_if_missing_feature("regex")
  expect_equal(regex_replace_all("\\d+", "abc123def456", "X"), "abcXdefX")
})

test_that("regex_split splits by pattern", {
  skip_if_missing_feature("regex")
  expect_equal(regex_split("\\s+", "hello world  test"), c("hello", "world", "test"))
})

test_that("regex_captures extracts capture groups", {
  skip_if_missing_feature("regex")
  # Pattern with two capture groups
  result <- regex_captures("(\\d{4})-(\\d{2})", "date: 2024-06-15")
  expect_equal(length(result), 3L)  # full match + 2 groups
  expect_equal(result[1], "2024-06")
  expect_equal(result[2], "2024")
  expect_equal(result[3], "06")
})

test_that("regex_count counts matches", {
  skip_if_missing_feature("regex")
  expect_equal(regex_count("\\d+", "a1b2c3d4"), 4L)
  expect_equal(regex_count("\\d+", "no digits"), 0L)
})

# =============================================================================
# Time feature tests
# =============================================================================

test_that("time_roundtrip_posixct preserves POSIXct", {
  skip_if_missing_feature("time")
  # Use a fixed timestamp to avoid platform-specific precision issues
  # 2024-06-15 12:30:45.123 UTC
  fixed_time <- as.POSIXct("2024-06-15 12:30:45", tz = "UTC")
  result <- time_roundtrip_posixct(fixed_time)
  # Allow for second-level precision (platform differences in sub-second handling)
  expect_true(abs(as.numeric(result) - as.numeric(fixed_time)) < 1)
})

test_that("time_roundtrip_date preserves Date", {
  skip_if_missing_feature("time")
  today <- Sys.Date()
  result <- time_roundtrip_date(today)
  expect_equal(result, today)
})

test_that("time_get_year extracts year", {
  skip_if_missing_feature("time")
  date <- as.Date("2024-06-15")
  expect_equal(time_get_year(date), 2024L)
})

test_that("time_get_month extracts month", {
  skip_if_missing_feature("time")
  date <- as.Date("2024-06-15")
  expect_equal(time_get_month(date), 6L)
})

test_that("time_get_day extracts day", {
  skip_if_missing_feature("time")
  date <- as.Date("2024-06-15")
  expect_equal(time_get_day(date), 15L)
})

test_that("time_epoch_date returns 1970-01-01", {
  skip_if_missing_feature("time")
  result <- time_epoch_date()
  expect_equal(result, as.Date("1970-01-01"))
})

test_that("time_epoch_posixct returns epoch datetime", {
  skip_if_missing_feature("time")
  result <- time_epoch_posixct()
  expect_equal(as.numeric(result), 0, tolerance = 1)
})

test_that("time_distant_past handles 1900-01-01", {
  skip_if_missing_feature("time")
  result <- time_distant_past()
  expect_equal(time_get_year(result), 1900L)
})

test_that("time_format_date formats with custom pattern", {
  skip_if_missing_feature("time")
  date <- as.Date("2024-12-25")
  result <- time_format_date(date)
  expect_equal(result, "2024-12-25")
})

# =============================================================================
# OrderedFloat feature tests
# =============================================================================

test_that("ordered_float_roundtrip preserves value", {
  skip_if_missing_feature("ordered-float")
  expect_equal(ordered_float_roundtrip(3.14), 3.14)
})

test_that("ordered_float_roundtrip_vec preserves vector", {
  skip_if_missing_feature("ordered-float")
  x <- c(1.0, 2.0, 3.0)
  expect_equal(ordered_float_roundtrip_vec(x), x)
})

test_that("optional NotNan preserves NA and rejects every NaN", {
  skip_if_missing_feature("ordered-float")
  x <- c(NA_real_, -Inf, 0.1, Inf)
  expect_identical(miniextendr:::not_nan_roundtrip(x), x)
  expect_identical(miniextendr:::not_nan_roundtrip(numeric()), numeric())
  expect_error(
    miniextendr:::not_nan_roundtrip(c(NA_real_, NaN, 0, NaN)),
    "NaN cannot be converted (elements 2, 4)", fixed = TRUE
  )
})

test_that("NotNan f32 reports missing values and inexact inputs together", {
  skip_if_missing_feature("ordered-float")
  x <- c(-Inf, -1.25, 0, Inf)
  expect_identical(miniextendr:::not_nan_f32_roundtrip(x), x)
  expect_error(
    miniextendr:::not_nan_f32_roundtrip(c(NA_real_, 0.1, 0.5, 1e-300)),
    "NA is not allowed (element 1); precision loss (elements 2, 4)", fixed = TRUE
  )
})

test_that("ordered_float_sort handles NaN correctly", {
  skip_if_missing_feature("ordered-float")
  # In OrderedFloat's total ordering, NaN is greater than all values
  result <- ordered_float_sort(c(NaN, 3.0, 1.0, 5.0, NaN))
  # First 3 should be sorted normally
  expect_equal(result[1:3], c(1.0, 3.0, 5.0))
  # NaN should come last
  expect_true(is.nan(result[4]))
  expect_true(is.nan(result[5]))
})

test_that("ordered_float_is_nan detects NaN", {
  skip_if_missing_feature("ordered-float")
  expect_true(ordered_float_is_nan(NaN))
  expect_false(ordered_float_is_nan(3.14))
})

test_that("ordered_float_is_finite works", {
  skip_if_missing_feature("ordered-float")
  expect_true(ordered_float_is_finite(3.14))
  expect_false(ordered_float_is_finite(Inf))
  expect_false(ordered_float_is_finite(NaN))
})

test_that("ordered_float_inf returns Inf", {
  skip_if_missing_feature("ordered-float")
  expect_equal(ordered_float_inf(), Inf)
})

test_that("ordered_float_neg_inf returns -Inf", {
  skip_if_missing_feature("ordered-float")
  expect_equal(ordered_float_neg_inf(), -Inf)
})

test_that("ordered_float_neg_zero equals positive zero", {
  skip_if_missing_feature("ordered-float")
  expect_equal(ordered_float_neg_zero(), 0)
})

test_that("ordered_float_sort_special orders -Inf < normal < Inf < NaN", {
  skip_if_missing_feature("ordered-float")
  result <- ordered_float_sort_special(c(3.0, -Inf, NaN, 1.0, Inf))
  expect_equal(result[1], -Inf)
  expect_equal(result[2], 1.0)
  expect_equal(result[3], 3.0)
  expect_equal(result[4], Inf)
  expect_true(is.nan(result[5]))
})

# =============================================================================
# num-bigint feature tests
# =============================================================================

test_that("bigint_roundtrip preserves value", {
  skip_if_missing_feature("num-bigint")
  result <- bigint_roundtrip("12345678901234567890")
  expect_equal(result, "12345678901234567890")
})

test_that("bigint_add adds large integers", {
  skip_if_missing_feature("num-bigint")
  result <- bigint_add("1000000000000000000", "1")
  expect_equal(result, "1000000000000000001")
})

test_that("bigint_choose preserves exact and signed binomial coefficients", {
  skip_if_missing_feature("num-bigint")
  expect_identical(bigint_choose("100", "50"), "100891344545564193334812497256")
  expect_identical(bigint_choose("-5", "3"), "-35")
  expect_identical(bigint_choose("3", "100000000000000000000"), "0")
  expect_error(bigint_choose("5", "-1"))
})

test_that("biguint_root floors exact character input without rounding through double", {
  skip_if_missing_feature("num-bigint")
  # 2^128 - 1 rounds up to 2^128 in double precision.
  n <- "340282366920938463463374607431768211455"
  expect_identical(biguint_root(n, 2L), "18446744073709551615")
  expect_error(biguint_root(n, 0L), "degree must be positive")
  expect_error(biguint_root("-1", 3L))
})

test_that("bigint_mul multiplies large integers", {
  skip_if_missing_feature("num-bigint")
  result <- bigint_mul("1000000000", "1000000000")
  expect_equal(result, "1000000000000000000")
})

test_that("bigint_factorial computes large factorials", {
  skip_if_missing_feature("num-bigint")
  expect_equal(bigint_factorial(20L), "2432902008176640000")
  # 100! is huge
  fact100 <- bigint_factorial(100L)
  expect_true(nchar(fact100) > 100)  # 100! has 158 digits
})

test_that("bigint_is_positive works", {
  skip_if_missing_feature("num-bigint")
  expect_true(bigint_is_positive("123"))
  expect_false(bigint_is_positive("-456"))
  expect_false(bigint_is_positive("0"))
})

# =============================================================================
# rust_decimal feature tests
# =============================================================================

test_that("decimal_roundtrip preserves value", {
  skip_if_missing_feature("rust_decimal")
  result <- decimal_roundtrip("123.456")
  expect_equal(result, "123.456")
})

test_that("decimal_add adds decimals precisely", {
  skip_if_missing_feature("rust_decimal")
  # This would have floating point errors with double
  result <- decimal_add("0.1", "0.2")
  expect_equal(result, "0.3")
})

test_that("decimal_mul multiplies decimals", {
  skip_if_missing_feature("rust_decimal")
  result <- decimal_mul("100.5", "2")
  expect_equal(result, "201.0")
})

test_that("decimal_round rounds to decimal places", {
  skip_if_missing_feature("rust_decimal")
  expect_equal(decimal_round("123.456", 2L), "123.46")
  expect_equal(decimal_round("123.456", 0L), "123")
})

test_that("decimal_scale returns decimal places", {
  skip_if_missing_feature("rust_decimal")
  expect_equal(decimal_scale("123.456"), 3L)
  expect_equal(decimal_scale("100"), 0L)
})

test_that("decimal_is_zero works", {
  skip_if_missing_feature("rust_decimal")
  expect_true(decimal_is_zero("0"))
  expect_true(decimal_is_zero("0.00"))
  expect_false(decimal_is_zero("0.001"))
})

# =============================================================================
# indexmap feature tests
# =============================================================================

test_that("indexmap_roundtrip_int preserves order", {
  skip_if_missing_feature("indexmap")
  input <- list(z = 1L, a = 2L, m = 3L)
  result <- indexmap_roundtrip_int(input)
  expect_equal(names(result), c("z", "a", "m"))
  expect_equal(result$z, 1L)
  expect_equal(result$a, 2L)
  expect_equal(result$m, 3L)
})

test_that("indexmap_roundtrip_str preserves strings", {
  skip_if_missing_feature("indexmap")
  input <- list(foo = "bar", baz = "qux")
  result <- indexmap_roundtrip_str(input)
  expect_equal(result$foo, "bar")
  expect_equal(result$baz, "qux")
})

test_that("indexmap_roundtrip_dbl preserves doubles", {
  skip_if_missing_feature("indexmap")
  input <- list(pi = 3.14, e = 2.71)
  result <- indexmap_roundtrip_dbl(input)
  expect_equal(result$pi, 3.14)
  expect_equal(result$e, 2.71)
})

test_that("indexmap_keys returns keys in insertion order", {
  skip_if_missing_feature("indexmap")
  input <- list(third = 3L, first = 1L, second = 2L)
  keys <- indexmap_keys(input)
  expect_equal(keys, c("third", "first", "second"))
})

test_that("indexmap_len returns correct length", {
  skip_if_missing_feature("indexmap")
  expect_equal(indexmap_len(list(a = 1L, b = 2L, c = 3L)), 3L)
  expect_equal(indexmap_len(list()), 0L)
})

test_that("indexmap_empty returns empty named list", {
  skip_if_missing_feature("indexmap")
  result <- indexmap_empty()
  expect_equal(length(result), 0L)
})

test_that("indexmap_duplicate_key keeps last value", {
  skip_if_missing_feature("indexmap")
  result <- indexmap_duplicate_key()
  expect_equal(result$key, 2L)
  expect_equal(length(result), 1L)
})

test_that("indexmap_order_preserved returns keys in insertion order", {
  skip_if_missing_feature("indexmap")
  result <- indexmap_order_preserved()
  expect_equal(result, c("z", "a", "m", "b"))
})

test_that("indexmap_single handles single entry", {
  skip_if_missing_feature("indexmap")
  result <- indexmap_single()
  expect_equal(result$only, "value")
  expect_equal(length(result), 1L)
})

# =============================================================================
# Bytes feature tests
# =============================================================================

test_that("bytes_roundtrip preserves raw data", {
  skip_if_missing_feature("bytes")
  raw_data <- as.raw(c(0x01, 0x02, 0x03, 0xff))
  result <- bytes_roundtrip(raw_data)
  expect_equal(result, raw_data)
})

test_that("bytes_len returns correct length", {
  skip_if_missing_feature("bytes")
  expect_equal(bytes_len(as.raw(1:10)), 10L)
  expect_equal(bytes_len(raw(0)), 0L)
})

test_that("bytes_mut_roundtrip preserves raw data", {
  skip_if_missing_feature("bytes")
  raw_data <- as.raw(c(0xde, 0xad, 0xbe, 0xef))
  result <- bytes_mut_roundtrip(raw_data)
  expect_equal(result, raw_data)
})

test_that("bytes_concat joins two raw vectors", {
  skip_if_missing_feature("bytes")
  a <- as.raw(c(1, 2))
  b <- as.raw(c(3, 4))
  result <- bytes_concat(a, b)
  expect_equal(result, as.raw(c(1, 2, 3, 4)))
})

test_that("bytes_slice extracts subrange", {
  skip_if_missing_feature("bytes")
  data <- as.raw(c(10, 20, 30, 40, 50))
  result <- bytes_slice(data, 1L, 4L)
  expect_equal(result, as.raw(c(20, 30, 40)))
})

test_that("bytes_empty returns empty raw vector", {
  skip_if_missing_feature("bytes")
  result <- bytes_empty()
  expect_equal(result, raw(0))
})

test_that("bytes_empty_len returns 0", {
  skip_if_missing_feature("bytes")
  expect_equal(bytes_empty_len(), 0L)
})

test_that("bytes_large handles 1000-byte buffer", {
  skip_if_missing_feature("bytes")
  result <- bytes_large()
  expect_equal(length(result), 1000L)
  expect_true(all(result == as.raw(0xAB)))
})

test_that("bytes_all_values roundtrips 0x00..0xFF", {
  skip_if_missing_feature("bytes")
  result <- bytes_all_values()
  expect_equal(length(result), 256L)
  expect_equal(result[1], as.raw(0x00))
  expect_equal(result[256], as.raw(0xFF))
})

# =============================================================================
# Bitflags feature tests
# =============================================================================

test_that("bitflags_roundtrip preserves flags", {
  skip_if_missing_feature("bitflags")
  # READ=1, WRITE=2, READ|WRITE=3
  expect_equal(bitflags_roundtrip(3L), 3L)
})

test_that("bitflags_from_strict rejects invalid flags", {
  skip_if_missing_feature("bitflags")
  # Valid: 7 = READ|WRITE|EXECUTE

  expect_equal(bitflags_from_strict(7L), 7L)
  # Invalid: 8 has no flag bit
  expect_true(is.na(bitflags_from_strict(8L)))
})

test_that("bitflags_from_truncate masks invalid bits", {
  skip_if_missing_feature("bitflags")
  # 15 = 0b1111, but only 0b111 are valid, so truncate to 7
  expect_equal(bitflags_from_truncate(15L), 7L)
})

test_that("bitflags_has_read/write check individual flags", {
  skip_if_missing_feature("bitflags")
  # READ=1, WRITE=2
  expect_true(bitflags_has_read(1L))
  expect_false(bitflags_has_write(1L))
  expect_true(bitflags_has_write(2L))
  expect_true(bitflags_has_read(3L))  # READ|WRITE
  expect_true(bitflags_has_write(3L))
})

test_that("bitflags_union combines flags", {
  skip_if_missing_feature("bitflags")
  # READ=1 | WRITE=2 = 3
  expect_equal(bitflags_union(1L, 2L), 3L)
  # EXECUTE=4 | READ=1 = 5
  expect_equal(bitflags_union(4L, 1L), 5L)
})

test_that("bitflags_intersect computes AND", {
  skip_if_missing_feature("bitflags")
  # READ|WRITE (3) & READ (1) = READ (1)
  expect_equal(bitflags_intersect(3L, 1L), 1L)
  # READ (1) & WRITE (2) = 0 (empty)
  expect_equal(bitflags_intersect(1L, 2L), 0L)
})

test_that("bitflags_empty returns 0", {
  skip_if_missing_feature("bitflags")
  expect_equal(bitflags_empty(), 0L)
})

test_that("bitflags_all returns all flags combined", {
  skip_if_missing_feature("bitflags")
  # READ|WRITE|EXECUTE = 7
  expect_equal(bitflags_all(), 7L)
})

test_that("bitflags_has_execute checks EXECUTE flag", {
  skip_if_missing_feature("bitflags")
  expect_true(bitflags_has_execute(4L))   # EXECUTE
  expect_true(bitflags_has_execute(7L))   # ALL
  expect_false(bitflags_has_execute(3L))  # READ|WRITE
})

test_that("bitflags_display formats Debug output", {
  skip_if_missing_feature("bitflags")
  result <- bitflags_display(3L)  # READ|WRITE
  expect_type(result, "character")
  expect_true(grepl("READ", result))
  expect_true(grepl("WRITE", result))
})

test_that("bitflags_xor computes symmetric difference", {
  skip_if_missing_feature("bitflags")
  # READ|WRITE (3) XOR WRITE|EXECUTE (6) = READ|EXECUTE (5)
  expect_equal(bitflags_xor(3L, 6L), 5L)
})

test_that("bitflags_complement inverts flags", {
  skip_if_missing_feature("bitflags")
  # complement of READ (1) within all (7) = WRITE|EXECUTE (6)
  expect_equal(bitflags_complement(1L), 6L)
})

test_that("bitflags_names returns set flag names", {
  skip_if_missing_feature("bitflags")
  expect_identical(bitflags_names(5L), c("READ", "EXECUTE"))
  expect_identical(bitflags_names(7L), c("READ", "WRITE", "EXECUTE"))
  expect_identical(bitflags_names(0L), character())
})

test_that("bitflags are read from their names", {
  skip_if_missing_feature("bitflags")
  expect_identical(bitflags_parse("READ | EXECUTE"), 5L)
  expect_identical(bitflags_parse("WRITE"), 2L)
  expect_identical(bitflags_parse("READ|READ"), 1L)
  expect_identical(bitflags_parse(""), 0L)
  # Every subset survives the trip through its names.
  for (bits in 0:7) {
    expect_identical(bitflags_parse(paste(bitflags_names(bits), collapse = " | ")), bits)
    expect_identical(bitflags_from_names(bitflags_names(bits)), bits)
  }
})

test_that("text that names no flag is an error", {
  skip_if_missing_feature("bitflags")
  expect_error(
    bitflags_parse("READ | DELETE"),
    'can\'t read "READ | DELETE" as permissions: unrecognized named flag',
    fixed = TRUE
  )
  # Names are case-sensitive, and an empty part is not an empty set.
  expect_error(bitflags_parse("read"), "unrecognized named flag")
  expect_error(bitflags_parse("READ | "), "encountered empty flag")
  # The strict reader takes names only, never raw bits.
  expect_error(bitflags_parse("0x8"), "invalid hex flag")
  expect_error(
    bitflags_from_names(c("READ", "DELETE", "write")),
    'unknown flags: "DELETE", "write"',
    fixed = TRUE
  )
  expect_identical(bitflags_from_names(character()), 0L)
})

test_that("bitflags_count counts set bits", {
  skip_if_missing_feature("bitflags")
  expect_equal(bitflags_count(0L), 0L)
  expect_equal(bitflags_count(1L), 1L)
  expect_equal(bitflags_count(7L), 3L)
})

# =============================================================================
# Bitvec feature tests
# =============================================================================

test_that("bitvec_roundtrip preserves logical vector", {
  skip_if_missing_feature("bitvec")
  bits <- c(TRUE, FALSE, TRUE, TRUE, FALSE)
  result <- bitvec_roundtrip(bits)
  expect_equal(result, bits)
})

test_that("packed logical vectors distinguish missing bits, empty vectors and NULL", {
  skip_if_missing_feature("bitvec")
  bits <- c(TRUE, NA, FALSE, rep(NA, 5), TRUE, NA)
  expect_identical(bitvec_na_roundtrip(bits), bits)
  expect_identical(bitvec_na_roundtrip(NA), NA)
  expect_identical(bitvec_na_roundtrip(logical()), logical())
  expect_null(bitvec_na_roundtrip(NULL))
  expect_error(bitvec_roundtrip(bits), "NA is not allowed")
})

test_that("bitvec_ones counts TRUE values", {
  skip_if_missing_feature("bitvec")
  expect_equal(bitvec_ones(c(TRUE, TRUE, FALSE, TRUE)), 3L)
  expect_equal(bitvec_ones(c(FALSE, FALSE)), 0L)
})

test_that("bitvec_zeros counts FALSE values", {
  skip_if_missing_feature("bitvec")
  expect_equal(bitvec_zeros(c(TRUE, TRUE, FALSE, TRUE)), 1L)
  expect_equal(bitvec_zeros(c(FALSE, FALSE)), 2L)
})

test_that("bitvec_from_vec/to_vec roundtrips", {
  skip_if_missing_feature("bitvec")
  input <- c(TRUE, FALSE, FALSE, TRUE)
  result <- bitvec_to_vec(bitvec_from_vec(input))
  expect_equal(result, input)
})

test_that("bitvec_len returns correct length", {
  skip_if_missing_feature("bitvec")
  expect_equal(bitvec_len(c(TRUE, FALSE, TRUE)), 3L)
  expect_equal(bitvec_len(logical(0)), 0L)
})

test_that("bitvec_empty returns empty logical", {
  skip_if_missing_feature("bitvec")
  result <- bitvec_empty()
  expect_equal(length(result), 0L)
})

test_that("bitvec_all_ones creates all-TRUE vector", {
  skip_if_missing_feature("bitvec")
  result <- bitvec_all_ones(5L)
  expect_equal(result, rep(TRUE, 5))
})

test_that("bitvec_all_zeros creates all-FALSE vector", {
  skip_if_missing_feature("bitvec")
  result <- bitvec_all_zeros(4L)
  expect_equal(result, rep(FALSE, 4))
})

test_that("bitvec_toggle flips all bits", {
  skip_if_missing_feature("bitvec")
  input <- c(TRUE, FALSE, TRUE, FALSE)
  result <- bitvec_toggle(input)
  expect_equal(result, c(FALSE, TRUE, FALSE, TRUE))
})

# =============================================================================
# TinyVec feature tests
# =============================================================================

test_that("tinyvec_roundtrip_int preserves integer vector", {
  skip_if_missing_feature("tinyvec")
  x <- c(1L, 2L, 3L)
  expect_equal(tinyvec_roundtrip_int(x), x)
})

test_that("tinyvec_roundtrip_dbl preserves double vector", {
  skip_if_missing_feature("tinyvec")
  x <- c(1.1, 2.2, 3.3)
  expect_equal(tinyvec_roundtrip_dbl(x), x)
})

test_that("tinyvec_len returns correct length", {
  skip_if_missing_feature("tinyvec")
  expect_equal(tinyvec_len(c(10L, 20L, 30L)), 3L)
  expect_equal(tinyvec_len(integer(0)), 0L)
})

test_that("arrayvec_roundtrip_int preserves integer vector", {
  skip_if_missing_feature("tinyvec")
  x <- c(1L, 2L, 3L, 4L)
  expect_equal(arrayvec_roundtrip_int(x), x)
})

test_that("arrayvec_roundtrip_dbl preserves double vector", {
  skip_if_missing_feature("tinyvec")
  x <- c(1.5, 2.5, 3.5)
  expect_equal(arrayvec_roundtrip_dbl(x), x)
})

test_that("tinyvec_empty returns empty integer vector", {
  skip_if_missing_feature("tinyvec")
  result <- tinyvec_empty()
  expect_equal(result, integer(0))
})

test_that("tinyvec_at_capacity returns 8 elements (inline)", {
  skip_if_missing_feature("tinyvec")
  result <- tinyvec_at_capacity()
  expect_equal(result, 1:8)
})

test_that("tinyvec_over_capacity handles heap spillover", {
  skip_if_missing_feature("tinyvec")
  result <- tinyvec_over_capacity()
  expect_equal(result, 1:20)
})

test_that("arrayvec_empty returns empty integer vector", {
  skip_if_missing_feature("tinyvec")
  result <- arrayvec_empty()
  expect_equal(result, integer(0))
})

# =============================================================================
# SHA-2 feature tests
# =============================================================================

test_that("sha2_sha256 produces correct hash", {
  skip_if_missing_feature("sha2")
  # Known SHA-256 of empty string
  expect_equal(
    sha2_sha256(""),
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
  )
})

test_that("sha2_sha512 produces correct hash", {
  skip_if_missing_feature("sha2")
  # Known SHA-512 of empty string
  expect_equal(
    sha2_sha512(""),
    "cf83e1357eefb8bdf1542850d66d8007d620e4050b5715dc83f4a921d36ce9ce47d0d13c5d85f2b0ff8318d2877eec2f63b931bd47417a81a538327af927da3e"
  )
})

test_that("sha2_sha256_len returns 64", {
  skip_if_missing_feature("sha2")
  expect_equal(sha2_sha256_len(), 64L)
})

test_that("sha2_sha512_len returns 128", {
  skip_if_missing_feature("sha2")
  expect_equal(sha2_sha512_len(), 128L)
})

test_that("sha2_sha256 is deterministic", {
  skip_if_missing_feature("sha2")
  expect_equal(sha2_sha256("hello"), sha2_sha256("hello"))
  expect_false(sha2_sha256("hello") == sha2_sha256("world"))
})

test_that("sha2_sha256_hello returns known hash", {
  skip_if_missing_feature("sha2")
  expect_equal(
    sha2_sha256_hello(),
    "b94d27b9934d3e08a52e52d7da7dabfac484efe37a5380ee9088f7ace2efcde9"
  )
})

test_that("sha2_sha256_large handles large input", {
  skip_if_missing_feature("sha2")
  result <- sha2_sha256_large()
  expect_equal(nchar(result), 64L)
})

test_that("sha2_sha256_binary_content handles special chars", {
  skip_if_missing_feature("sha2")
  result <- sha2_sha256_binary_content()
  expect_equal(nchar(result), 64L)
})

test_that("sha2_different_inputs_differ returns TRUE", {
  skip_if_missing_feature("sha2")
  expect_true(sha2_different_inputs_differ())
})

# =============================================================================
# URL feature tests
# =============================================================================

test_that("url_roundtrip preserves URL", {
  skip_if_missing_feature("url")
  url <- "https://example.com/path?query=1"
  expect_equal(url_roundtrip(url), url)
})

test_that("url_scheme extracts scheme", {
  skip_if_missing_feature("url")
  expect_equal(url_scheme("https://example.com"), "https")
  expect_equal(url_scheme("ftp://files.example.com"), "ftp")
})

test_that("url_host extracts host", {
  skip_if_missing_feature("url")
  expect_equal(url_host("https://example.com/path"), "example.com")
})

test_that("url_path extracts path", {
  skip_if_missing_feature("url")
  expect_equal(url_path("https://example.com/foo/bar"), "/foo/bar")
})

test_that("url_roundtrip_vec preserves vector of URLs", {
  skip_if_missing_feature("url")
  # URL normalization adds trailing slash to bare domains
  urls <- c("https://a.com/path", "https://b.com/other")
  expect_equal(url_roundtrip_vec(urls), urls)
})

test_that("url_is_valid checks URL validity", {
  skip_if_missing_feature("url")
  expect_true(url_is_valid("https://example.com"))
  expect_false(url_is_valid("not a url"))
})

test_that("url_query extracts query params", {
  skip_if_missing_feature("url")
  expect_equal(url_query("https://example.com/path?key=value"), "key=value")
  expect_true(is.na(url_query("https://example.com/path")))
})

test_that("url_fragment extracts fragment", {
  skip_if_missing_feature("url")
  expect_equal(url_fragment("https://example.com/path#section"), "section")
  expect_true(is.na(url_fragment("https://example.com/path")))
})

test_that("url_port_or_default returns known defaults", {
  skip_if_missing_feature("url")
  expect_equal(url_port_or_default("https://example.com"), 443L)
  expect_equal(url_port_or_default("http://example.com"), 80L)
})

test_that("url_full_components extracts all parts", {
  skip_if_missing_feature("url")
  parts <- url_full_components()
  expect_equal(parts[1], "https")
  expect_equal(parts[2], "example.com")
  expect_equal(parts[3], "/path")
  expect_equal(parts[4], "q=1")
  expect_equal(parts[5], "frag")
})

# =============================================================================
# Aho-Corasick feature tests
# =============================================================================

test_that("aho_test_is_match finds patterns", {
  skip_if_missing_feature("aho-corasick")
  expect_true(aho_test_is_match(c("foo", "bar"), "hello foobar"))
  expect_false(aho_test_is_match(c("foo", "bar"), "hello world"))
})

test_that("aho_test_count counts all matches", {
  skip_if_missing_feature("aho-corasick")
  expect_equal(aho_test_count(c("a"), "banana"), 3L)
  expect_equal(aho_test_count(c("na"), "banana"), 2L)
})

test_that("aho_test_find_flat returns 1-based positions", {
  skip_if_missing_feature("aho-corasick")
  # "ab" in "xabxab" at positions 2 and 5 (1-based)
  result <- aho_test_find_flat(c("ab"), "xabxab")
  # find_all_flat returns (pattern_id, start, end) triples, 1-based
  expect_true(length(result) > 0)
})

test_that("aho_test_replace replaces all matches", {
  skip_if_missing_feature("aho-corasick")
  result <- aho_test_replace(c("cat", "dog"), "I have a cat and a dog", "pet")
  expect_equal(result, "I have a pet and a pet")
})

test_that("aho_test_count handles multiple patterns", {
  skip_if_missing_feature("aho-corasick")
  # "she" matches twice in "she sells seashells" (non-overlapping)
  expect_equal(aho_test_count(c("he", "she"), "she sells seashells"), 2L)
})

test_that("aho_test_no_match returns 0 for no matches", {
  skip_if_missing_feature("aho-corasick")
  expect_equal(aho_test_no_match(c("xyz"), "hello world"), 0L)
})

test_that("aho_test_overlapping handles overlapping patterns", {
  skip_if_missing_feature("aho-corasick")
  # "she" contains "he" in standard semantics
  result <- aho_test_overlapping("she")
  expect_true(result >= 1L)
})

test_that("aho_test_unicode matches unicode patterns", {
  skip_if_missing_feature("aho-corasick")
  expect_true(aho_test_unicode(c("\u00e9"), "caf\u00e9"))
  expect_false(aho_test_unicode(c("\u00e9"), "cafe"))
})

test_that("every RAhoCorasickOps method reads the same matches", {
  skip_if_missing_feature("aho-corasick")
  text <- "a\u00e9bc\u00e9"
  out <- aho_ops_via_trait(c("\u00e9", "bc"), text, "-")
  expect_identical(out$patterns, 2L)
  expect_true(out$match)
  expect_identical(out$count, 3L)
  # Pattern, first and last byte; an accented letter takes two.
  expect_identical(out$bytes, c(1L, 2L, 3L, 2L, 4L, 5L, 1L, 6L, 7L))
  expect_identical(out$first, c(1L, 2L, 3L))
  # The same in characters, which substring() takes.
  spans <- matrix(out$chars, nrow = 3)
  expect_identical(substring(text, spans[2, ], spans[3, ]), c("\u00e9", "bc", "\u00e9"))
  expect_identical(out$replaced, "a---")

  none <- aho_ops_via_trait("z", text, "-")
  expect_false(none$match)
  expect_identical(none[c("count", "bytes", "chars", "first", "replaced")], list(
    count = 0L, bytes = integer(), chars = integer(), first = integer(), replaced = text
  ))
})

test_that("aho_test_replace_empty deletes matched patterns", {
  skip_if_missing_feature("aho-corasick")
  result <- aho_test_replace_empty(c("world"), "hello world")
  expect_equal(result, "hello ")
})

# =============================================================================
# TOML feature tests
# =============================================================================

test_that("toml_roundtrip parses and re-serializes", {
  skip_if_missing_feature("toml")
  input <- 'key = "value"'
  result <- toml_roundtrip(input)
  expect_type(result, "character")
  expect_true(grepl("key", result))
  expect_true(grepl("value", result))
})

test_that("toml_pretty produces formatted output", {
  skip_if_missing_feature("toml")
  input <- 'key = "value"\n[section]\nfoo = 42'
  result <- toml_pretty(input)
  expect_type(result, "character")
})

test_that("toml_type_name identifies TOML type", {
  skip_if_missing_feature("toml")
  expect_equal(toml_type_name('key = "value"'), "table")
})

test_that("toml_is_table identifies tables", {
  skip_if_missing_feature("toml")
  expect_true(toml_is_table('key = "value"'))
})

test_that("toml_table_keys extracts keys", {
  skip_if_missing_feature("toml")
  keys <- toml_table_keys('alpha = 1\nbeta = 2')
  expect_true("alpha" %in% keys)
  expect_true("beta" %in% keys)
})

test_that("toml_nested_keys extracts top-level keys from nested TOML", {
  skip_if_missing_feature("toml")
  input <- '[server]\nhost = "localhost"\nport = 8080'
  keys <- toml_nested_keys(input)
  expect_true("server" %in% keys)
})

test_that("toml_array_of_tables serializes array of tables", {
  skip_if_missing_feature("toml")
  result <- toml_array_of_tables()
  expect_type(result, "character")
  expect_true(grepl("items", result))
})

test_that("toml_parse_invalid returns error for bad TOML", {
  skip_if_missing_feature("toml")
  result <- toml_parse_invalid("invalid toml [")
  expect_true(grepl("error:", result))
})

test_that("toml_mixed_types handles bool, int, and string", {
  skip_if_missing_feature("toml")
  result <- toml_mixed_types()
  expect_type(result, "character")
  expect_true(grepl("flag", result))
  expect_true(grepl("count", result))
  expect_true(grepl("name", result))
})

test_that("TOML enum values in every form decode and serialize to JSON", {
  skip_if_missing_feature("toml")
  skip_if_missing_feature("serde_json")
  input <- '
items = [
  "Plain",
  { Plain = {} },
  { Tuple = { 0 = 123, 1 = true } },
  { NewType = "value" },
  { Struct = { value = -5 } },
]'
  expect_identical(
    toml_enums_to_json(input),
    paste0(
      '{"items":["Plain","Plain",{"Tuple":[123,true]},',
      '{"NewType":"value"},{"Struct":{"value":-5}}]}'
    )
  )
  expect_identical(toml_enums_to_json("items = []"), '{"items":[]}')
  expect_error(toml_enums_to_json('items = ["Other"]'), "unknown variant `Other`")
  expect_error(toml_enums_to_json("items = [{ Tuple = { 0 = 1 } }]"), "tuple")
  expect_error(toml_enums_to_json("other = 1"), "missing field `items`")
})

test_that("a TOML document converts to JSON text", {
  skip_if_missing_feature("toml")
  skip_if_missing_feature("serde_json")
  input <- '
name = "caf\u00e9"
count = 9223372036854775807
rate = 0.5
on = true
day = 2024-02-29
at = 2024-02-29T12:30:00Z
[[items]]
id = 1
[[items]]
id = 2'
  expect_identical(
    jsonlite::fromJSON(toml_to_json(input), bigint_as_char = TRUE),
    list(
      at = "2024-02-29T12:30:00Z", count = "9223372036854775807", day = "2024-02-29",
      items = data.frame(id = 1:2), name = "caf\u00e9", on = TRUE, rate = 0.5
    )
  )
  expect_identical(toml_to_json(""), "{}")
  # JSON has no spelling for these numbers.
  expect_error(toml_to_json("x = nan"), "JSON can't represent NaN", fixed = TRUE)
  expect_error(toml_to_json("x = [1.0, -inf]"), "JSON can't represent -inf", fixed = TRUE)
})

test_that("toml_decode_config extracts typed fields", {
  skip_if_missing_feature("toml")
  input <- 'title = "My App"\nversion = "1.0"\nauthor = "Alice"'
  result <- toml_decode_config(input)
  expect_equal(result, c("My App", "1.0", "Alice"))
})

test_that("toml_get_string extracts string by key", {
  skip_if_missing_feature("toml")
  input <- 'name = "test"\nversion = "2.0"'
  expect_equal(toml_get_string(input, "name"), "test")
  expect_equal(toml_get_string(input, "version"), "2.0")
  expect_true(is.na(toml_get_string(input, "missing")))
})

test_that("toml_array_count counts array entries", {
  skip_if_missing_feature("toml")
  input <- '[[items]]\nname = "a"\n\n[[items]]\nname = "b"\n\n[[items]]\nname = "c"'
  expect_identical(toml_array_count(input, "items"), 3L)
  expect_identical(toml_array_count(input, "missing"), 0L)
  err <- tryCatch(toml_array_count("invalid =", "items"), error = identity)
  expect_s3_class(err, "rust_error")
  expect_identical(err$kind, "result_err")
  expect_match(conditionMessage(err), "invalid TOML")
})

# =============================================================================
# Tabled feature tests
# =============================================================================

test_that("tabled_simple returns formatted table string", {
  skip_if_missing_feature("tabled")
  result <- tabled_simple()
  expect_type(result, "character")
  expect_true(grepl("Name", result))
  expect_true(grepl("pi", result))
  expect_true(grepl("3.14", result))
})

test_that("tabled_from_vecs creates table from vectors", {
  skip_if_missing_feature("tabled")
  result <- tabled_from_vecs(c("Col1", "Col2"), c("a", "b"), c("1", "2"))
  expect_type(result, "character")
  expect_true(grepl("Col1", result))
  expect_true(grepl("Col2", result))
})

test_that("tabled_empty_rows returns headers-only table", {
  skip_if_missing_feature("tabled")
  result <- tabled_empty_rows()
  expect_type(result, "character")
  expect_true(grepl("Name", result))
  expect_true(grepl("Value", result))
})

test_that("tabled_many_columns handles wide tables", {
  skip_if_missing_feature("tabled")
  headers <- c("A", "B", "C", "D", "E", "F", "G", "H")
  result <- tabled_many_columns(headers)
  expect_type(result, "character")
  for (h in headers) {
    expect_true(grepl(h, result))
  }
})

test_that("tabled_special_chars handles pipes and unicode", {
  skip_if_missing_feature("tabled")
  result <- tabled_special_chars()
  expect_type(result, "character")
  expect_true(nchar(result) > 0)
})

test_that("tabled_single_cell creates minimal table", {
  skip_if_missing_feature("tabled")
  result <- tabled_single_cell()
  expect_type(result, "character")
  expect_true(grepl("Only", result))
  expect_true(grepl("cell", result))
})

test_that("tabled_builder_demo builds table row-by-row", {
  skip_if_missing_feature("tabled")
  result <- tabled_builder_demo(c("foo", "bar", "baz"))
  expect_type(result, "character")
  expect_true(grepl("Item", result))
  expect_true(grepl("Index", result))
  expect_true(grepl("foo", result))
  expect_true(grepl("bar", result))
})

test_that("tabled_struct_table formats derive struct", {
  skip_if_missing_feature("tabled")
  result <- tabled_struct_table()
  expect_type(result, "character")
  expect_true(grepl("Rust", result))
  expect_true(grepl("2010", result))
  expect_true(grepl("1972", result))
})

test_that("tabled_styled applies different styles", {
  skip_if_missing_feature("tabled")
  ascii <- tabled_styled("ascii")
  markdown <- tabled_styled("markdown")
  expect_type(ascii, "character")
  expect_type(markdown, "character")
  # Markdown style uses pipes
  expect_true(grepl("\\|", markdown))
})

test_that("tabled_with_max_width truncates long columns", {
  skip_if_missing_feature("tabled")
  result <- tabled_with_max_width(10L)
  expect_type(result, "character")
  # The output should be shorter than without truncation
  full <- tabled_with_max_width(100L)
  expect_true(nchar(result) <= nchar(full))
})

test_that("tabled_aligned centers columns", {
  skip_if_missing_feature("tabled")
  result <- tabled_aligned()
  expect_type(result, "character")
  expect_true(grepl("short", result))
})

test_that("tabled_compact builds simple table from vectors", {
  skip_if_missing_feature("tabled")
  result <- tabled_compact(c("a", "b"), c("1", "2"))
  expect_type(result, "character")
  expect_true(grepl("Col1", result))
  expect_true(grepl("Col2", result))
})

test_that("tabled_concat_horizontal merges columns", {
  skip_if_missing_feature("tabled")
  cells <- function(x) {
    rows <- grep("^\\|", strsplit(x, "\n", fixed = TRUE)[[1]], value = TRUE)
    lapply(strsplit(rows, "|", fixed = TRUE), function(row) trimws(row[-1]))
  }
  expect_identical(
    cells(tabled_concat_horizontal(c("x", "y"), c("10", "20"))),
    list(c("Key", "Value"), c("x", "10"), c("y", "20"))
  )
  # The shorter table is filled with empty cells, and no row is lost.
  expect_identical(
    cells(tabled_concat_horizontal(c("x", "y"), "10")),
    list(c("Key", "Value"), c("x", "10"), c("y", ""))
  )
})

test_that("a tabled title cell spans the columns below it", {
  skip_if_missing_feature("tabled")
  lines <- function(x) strsplit(x, "\n", fixed = TRUE)[[1]]
  spanned <- lines(tabled_column_span("Languages", 2L))
  plain <- lines(tabled_column_span("Languages", 1L))
  # The title covers the cell next to it, and the rows below keep two cells.
  expect_false(any(grepl("hidden", spanned, fixed = TRUE)))
  expect_match(spanned[[2]], "^\\| Languages +\\|$")
  expect_match(spanned[[4]], "^\\| name +\\| year +\\|$")
  expect_match(spanned[[6]], "^\\| Rust +\\| 2010 +\\|$")
  expect_length(unique(nchar(spanned)), 1L)
  # A span of one is an ordinary row.
  expect_match(plain[[2]], "^\\| Languages \\| hidden \\|$")
  # The span no longer widens the first column.
  expect_lt(nchar(spanned[[1]]), nchar(plain[[1]]))
})

# =============================================================================
# nalgebra feature tests
# =============================================================================

test_that("nalgebra_dvector_roundtrip preserves vector", {
  skip_if_missing_feature("nalgebra")
  x <- c(1.0, 2.0, 3.0)
  expect_equal(nalgebra_dvector_roundtrip(x), x)
})

test_that("nalgebra_dvector_len returns correct length", {
  skip_if_missing_feature("nalgebra")
  expect_equal(nalgebra_dvector_len(c(1.0, 2.0, 3.0, 4.0)), 4L)
})

test_that("nalgebra_dvector_sum sums elements", {
  skip_if_missing_feature("nalgebra")
  expect_equal(nalgebra_dvector_sum(c(1.0, 2.0, 3.0)), 6.0)
})

test_that("nalgebra_dvector_norm computes L2 norm", {
  skip_if_missing_feature("nalgebra")
  # norm of (3, 4) = 5
  expect_equal(nalgebra_dvector_norm(c(3.0, 4.0)), 5.0)
})

test_that("nalgebra_dvector_dot computes dot product", {
  skip_if_missing_feature("nalgebra")
  expect_equal(nalgebra_dvector_dot(c(1.0, 2.0, 3.0), c(4.0, 5.0, 6.0)), 32.0)
})

test_that("nalgebra_dmatrix_roundtrip preserves matrix", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(c(1, 2, 3, 4, 5, 6), nrow = 2, ncol = 3)
  result <- nalgebra_dmatrix_roundtrip(m)
  expect_equal(result, m)
})

test_that("nalgebra_dmatrix_nrows/ncols return correct dimensions", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(as.double(1:6), nrow = 2, ncol = 3)
  expect_equal(nalgebra_dmatrix_nrows(m), 2L)
  expect_equal(nalgebra_dmatrix_ncols(m), 3L)
})

test_that("nalgebra_dmatrix_transpose transposes correctly", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(c(1, 2, 3, 4), nrow = 2, ncol = 2)
  result <- nalgebra_dmatrix_transpose(m)
  expect_equal(result, t(m))
})

test_that("nalgebra_dmatrix_trace computes trace", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(c(1, 0, 0, 2), nrow = 2, ncol = 2)
  expect_equal(nalgebra_dmatrix_trace(m), 3.0)
})

test_that("nalgebra_solve solves Ax=b via LU", {
  skip_if_missing_feature("nalgebra")
  # Identity matrix: solution is b itself
  a <- c(1, 0, 0, 1)  # column-major 2x2 identity

  b <- c(3.0, 7.0)
  result <- nalgebra_solve(a, b, 2L)
  expect_equal(result, b)
})

test_that("nalgebra_determinant computes determinant", {
  skip_if_missing_feature("nalgebra")
  # det([[1,2],[3,4]]) = 1*4 - 2*3 = -2
  m <- matrix(c(1, 3, 2, 4), nrow = 2, ncol = 2)
  expect_equal(nalgebra_determinant(m), -2.0)
})

test_that("nalgebra_inverse inverts a matrix", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(c(1, 0, 0, 2), nrow = 2, ncol = 2)
  inv <- nalgebra_inverse(m)
  expect_equal(inv, matrix(c(1, 0, 0, 0.5), nrow = 2, ncol = 2))
})

test_that("nalgebra_eigenvalues returns sorted eigenvalues", {
  skip_if_missing_feature("nalgebra")
  # Eigenvalues of diag(1, 3) are 1 and 3
  m <- matrix(c(1, 0, 0, 3), nrow = 2, ncol = 2)
  result <- nalgebra_eigenvalues(m)
  expect_equal(result, c(1.0, 3.0))
})

test_that("nalgebra_from_row_slice constructs row-major matrix", {
  skip_if_missing_feature("nalgebra")
  # Row-major: [[1,2],[3,4]] → column-major R matrix
  result <- nalgebra_from_row_slice(c(1, 2, 3, 4), 2L, 2L)
  expect_equal(result[1, 1], 1.0)
  expect_equal(result[1, 2], 2.0)
  expect_equal(result[2, 1], 3.0)
  expect_equal(result[2, 2], 4.0)
})

test_that("nalgebra_from_fn builds matrix from formula", {
  skip_if_missing_feature("nalgebra")
  # Element[r,c] = r * ncol + c (0-indexed)
  result <- nalgebra_from_fn(2L, 3L)
  expect_equal(result[1, 1], 0.0)  # 0*3+0
  expect_equal(result[1, 2], 1.0)  # 0*3+1
  expect_equal(result[2, 3], 5.0)  # 1*3+2
})

test_that("nalgebra_svector3_roundtrip preserves static vector", {
  skip_if_missing_feature("nalgebra")
  result <- nalgebra_svector3_roundtrip(1.0, 2.0, 3.0)
  expect_equal(result, c(1.0, 2.0, 3.0))
})

test_that("nalgebra_reshape changes matrix dimensions", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(as.double(1:6), nrow = 2, ncol = 3)
  result <- nalgebra_reshape(m, 3L, 2L)
  expect_equal(nrow(result), 3L)
  expect_equal(ncol(result), 2L)
  # Same data in column-major order
  expect_equal(as.vector(result), as.vector(m))
})

test_that("nalgebra_rotate_point_2d rotates a point via a rotation matrix", {
  skip_if_missing_feature("nalgebra")
  # Rotating (1, 0) by 90 degrees -> (0, 1)
  result <- nalgebra_rotate_point_2d(pi / 2, 1.0, 0.0)
  expect_equal(result, c(0.0, 1.0), tolerance = 1e-10)

  # Rotating by 0 radians is the identity
  result0 <- nalgebra_rotate_point_2d(0.0, 3.0, 4.0)
  expect_equal(result0, c(3.0, 4.0), tolerance = 1e-10)
})

test_that("nalgebra_scale_matrix builds a diagonal scaling matrix", {
  skip_if_missing_feature("nalgebra")
  result <- nalgebra_scale_matrix(2.5)
  expect_equal(result, diag(c(2.5, 2.5)), tolerance = 1e-10)
})

test_that("a static matrix argument takes exactly its dimensions", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(c(1.5, NA, -3, 4, NaN, 6, Inf, 8, 9), nrow = 3)
  expect_identical(nalgebra_smatrix3_roundtrip(m), m)
  expect_error(nalgebra_smatrix3_roundtrip(diag(2)), "expected 3x3 matrix, got 2x2")
  expect_error(nalgebra_smatrix3_roundtrip(matrix(0, 3, 0)), "expected 3x3 matrix, got 3x0")
  # Nine numbers without dimensions are a 9x1 column, not a 3x3 matrix.
  expect_error(nalgebra_smatrix3_roundtrip(as.numeric(1:9)), "expected 3x3 matrix, got 9x1")
  expect_error(nalgebra_smatrix3_roundtrip(array(0, c(3, 3, 1))), "expected length 2, got length 3")
  expect_error(nalgebra_smatrix3_roundtrip(matrix(1:9, 3)), "expected numeric, got integer")
})

test_that("a static matrix keeps rows and columns apart", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(1:6, nrow = 2)
  expect_identical(nalgebra_smatrix_transpose(m), t(m))
  expect_error(nalgebra_smatrix_transpose(t(m)), "expected 2x3 matrix, got 3x2")
})

test_that("a static vector is read from a vector or a column and returned as a column", {
  skip_if_missing_feature("nalgebra")
  x <- c(1, 0, 0)
  y <- c(0, 1, 0)
  z <- matrix(c(0, 0, 1), ncol = 1)
  expect_identical(nalgebra_svector_cross(x, y), z)
  expect_identical(nalgebra_svector_cross(matrix(y), x), -z)
  expect_error(nalgebra_svector_cross(x, c(0, 1)), "expected 3x1 matrix, got 2x1")
  expect_error(nalgebra_svector_cross(t(x), y), "expected 3x1 matrix, got 1x3")
})

test_that("an optional static matrix is NULL in both directions", {
  skip_if_missing_feature("nalgebra")
  m <- matrix(c(2, 0, 0, 4), nrow = 2)
  expect_identical(nalgebra_smatrix2_inverse(m), diag(c(0.5, 0.25)))
  expect_null(nalgebra_smatrix2_inverse(matrix(1, 2, 2)))
  expect_null(nalgebra_smatrix2_inverse(NULL))
  expect_error(nalgebra_smatrix2_inverse(diag(3)), "expected 2x2 matrix, got 3x3")
})

# =============================================================================
# Either feature tests
# =============================================================================

test_that("either_int_or_str accepts integer", {
  skip_if_missing_feature("either")
  expect_equal(either_int_or_str(42L), "int:42")
})

test_that("either_int_or_str accepts string", {
  skip_if_missing_feature("either")
  expect_equal(either_int_or_str("hello"), "str:hello")
})

test_that("either_dbl_or_vec accepts double", {
  skip_if_missing_feature("either")
  result <- either_dbl_or_vec(3.14)
  expect_true(grepl("dbl:", result))
})

test_that("either_dbl_or_vec accepts integer vector", {
  skip_if_missing_feature("either")
  result <- either_dbl_or_vec(c(1L, 2L, 3L))
  expect_true(grepl("vec:", result))
})

test_that("either_make_left returns integer", {
  skip_if_missing_feature("either")
  expect_equal(either_make_left(99L), 99L)
})

test_that("either_make_right returns string", {
  skip_if_missing_feature("either")
  expect_equal(either_make_right("test"), "test")
})

test_that("either_is_left detects integer variant", {
  skip_if_missing_feature("either")
  expect_true(either_is_left(42L))
  expect_false(either_is_left("hello"))
})

test_that("either_is_right detects string variant", {
  skip_if_missing_feature("either")
  expect_true(either_is_right("hello"))
  expect_false(either_is_right(42L))
})

test_that("either_nested handles bool/int/string", {
  skip_if_missing_feature("either")
  expect_equal(either_nested(TRUE), "bool:true")
  expect_equal(either_nested(42L), "int:42")
  expect_equal(either_nested("hello"), "str:hello")
})

test_that("either_zero returns 0 as Left variant", {
  skip_if_missing_feature("either")
  expect_equal(either_zero(), 0L)
})

# =============================================================================
# serde_json feature tests
# =============================================================================

test_that("json_roundtrip preserves R list as JSON", {
  skip_if_missing_feature("serde_json")
  input <- list(a = 1L, b = "hello", c = TRUE)
  result <- json_roundtrip(input)
  expect_type(result, "list")
  expect_equal(result$b, "hello")
  expect_equal(result$c, TRUE)
})

test_that("json_type_name identifies JSON type", {
  skip_if_missing_feature("serde_json")
  expect_equal(json_type_name(list(a = 1L)), "object")
  expect_equal(json_type_name(list(1L, 2L, 3L)), "array")
})

test_that("json_is_object identifies objects", {
  skip_if_missing_feature("serde_json")
  expect_true(json_is_object(list(key = "value")))
  expect_false(json_is_object(list(1L, 2L)))
})

test_that("json_object_keys extracts keys", {
  skip_if_missing_feature("serde_json")
  keys <- json_object_keys(list(x = 1L, y = 2L))
  expect_true("x" %in% keys)
  expect_true("y" %in% keys)
})

test_that("json_serialize_point produces JSON string", {
  skip_if_missing_feature("serde_json")
  result <- json_serialize_point(1.0, 2.0)
  expect_type(result, "character")
  expect_true(grepl('"x"', result))
  expect_true(grepl('"y"', result))
})

test_that("json_to_pretty produces formatted JSON", {
  skip_if_missing_feature("serde_json")
  result <- json_to_pretty(list(a = 1L))
  expect_type(result, "character")
  # Pretty-printed JSON has newlines
  expect_true(grepl("\n", result))
})

test_that("json_is_array identifies arrays", {
  skip_if_missing_feature("serde_json")
  expect_true(json_is_array(list(1L, 2L, 3L)))
  expect_false(json_is_array(list(a = 1L)))
})

test_that("json_is_string identifies strings", {
  skip_if_missing_feature("serde_json")
  expect_true(json_is_string("hello"))
  expect_false(json_is_string(42L))
})

test_that("json_is_number identifies numbers", {
  skip_if_missing_feature("serde_json")
  expect_true(json_is_number(42L))
  expect_true(json_is_number(3.14))
  expect_false(json_is_number("hello"))
})

test_that("json_is_null identifies null", {
  skip_if_missing_feature("serde_json")
  expect_true(json_is_null(NULL))
  expect_false(json_is_null(1L))
})

test_that("json_array_len returns array length", {
  skip_if_missing_feature("serde_json")
  expect_identical(json_array_len(list(1L, 2L, 3L)), 3L)
  # Non-array returns 0
  expect_identical(json_array_len(list(a = 1L)), 0L)
})

test_that("json_from_key_values builds JSON object string", {
  skip_if_missing_feature("serde_json")
  result <- json_from_key_values(c("x", "y"), c(10L, 20L))
  expect_type(result, "character")
  expect_true(grepl('"x"', result))
  expect_true(grepl("10", result))
})

# =============================================================================
# num-complex feature tests
# =============================================================================

test_that("complex_roundtrip preserves complex number", {
  skip_if_missing_feature("num-complex")
  z <- 3+4i
  expect_equal(complex_roundtrip(z), z)
})

test_that("complex_add adds complex numbers", {
  skip_if_missing_feature("num-complex")
  expect_equal(complex_add(1+2i, 3+4i), 4+6i)
})

test_that("complex_norm computes magnitude", {
  skip_if_missing_feature("num-complex")
  # |3+4i| = 5
  expect_equal(complex_norm(3+4i), 5.0)
})

test_that("complex_conj returns conjugate", {
  skip_if_missing_feature("num-complex")
  expect_equal(complex_conj(3+4i), 3-4i)
})

test_that("complex_re/im extract parts", {
  skip_if_missing_feature("num-complex")
  expect_equal(complex_re(3+4i), 3.0)
  expect_equal(complex_im(3+4i), 4.0)
})

test_that("complex_roundtrip_vec preserves vector", {
  skip_if_missing_feature("num-complex")
  v <- c(1+2i, 3+4i, 5+6i)
  expect_equal(complex_roundtrip_vec(v), v)
})

test_that("complex_is_finite checks finiteness", {
  skip_if_missing_feature("num-complex")
  expect_true(complex_is_finite(1+2i))
})

test_that("complex_from_parts constructs complex", {
  skip_if_missing_feature("num-complex")
  expect_equal(complex_from_parts(3, 4), 3+4i)
})

# =============================================================================
# num-traits feature tests
# =============================================================================

test_that("num_is_zero/num_is_one check identity values", {
  skip_if_missing_feature("num-traits")
  expect_true(num_is_zero(0))
  expect_false(num_is_zero(1))
  expect_true(num_is_one(1))
  expect_false(num_is_one(0))
})

test_that("signed_abs computes absolute value", {
  skip_if_missing_feature("num-traits")
  expect_equal(signed_abs(-3.5), 3.5)
  expect_equal(signed_abs(3.5), 3.5)
})

test_that("signed_signum returns sign", {
  skip_if_missing_feature("num-traits")
  expect_equal(signed_signum(-5), -1)
  expect_equal(signed_signum(5), 1)
})

test_that("signed_is_positive/negative classify sign", {
  skip_if_missing_feature("num-traits")
  expect_true(signed_is_positive(1))
  expect_false(signed_is_positive(-1))
  expect_true(signed_is_negative(-1))
  expect_false(signed_is_negative(1))
})

test_that("float_floor/ceil round correctly", {
  skip_if_missing_feature("num-traits")
  expect_equal(float_floor(3.7), 3)
  expect_equal(float_ceil(3.2), 4)
})

test_that("float_sqrt computes square root", {
  skip_if_missing_feature("num-traits")
  expect_equal(float_sqrt(4), 2)
  expect_equal(float_sqrt(9), 3)
})

test_that("float_is_finite/is_nan classify values", {
  skip_if_missing_feature("num-traits")
  expect_true(float_is_finite(1))
  expect_false(float_is_finite(Inf))
  expect_true(float_is_nan(NaN))
  expect_false(float_is_nan(1))
})

test_that("float_powi computes integer power", {
  skip_if_missing_feature("num-traits")
  expect_equal(float_powi(2, 3L), 8)
  expect_equal(float_powi(3, 2L), 9)
})

# =============================================================================
# Borsh feature tests
# =============================================================================

test_that("borsh_roundtrip_doubles preserves numeric vector", {
  skip_if_missing_feature("borsh")
  result <- borsh_roundtrip_doubles(c(1.5, 2.5, 3.5))
  expect_equal(result, c(1.5, 2.5, 3.5))
})

test_that("borsh_roundtrip_doubles handles empty vector", {
  skip_if_missing_feature("borsh")
  result <- borsh_roundtrip_doubles(numeric(0))
  expect_equal(result, numeric(0))
})

test_that("Borsh rejects NaN and missing doubles as serialization errors", {
  skip_if_missing_feature("borsh")
  for (x in list(NaN, NA_real_)) {
    err <- tryCatch(borsh_roundtrip_doubles(c(1.5, x)), error = identity)
    expect_s3_class(err, "rust_error")
    expect_identical(err$kind, "result_err")
    expect_match(conditionMessage(err), "NaN")
  }
  expect_identical(borsh_roundtrip_doubles(c(-Inf, Inf)), c(-Inf, Inf))
})

test_that("borsh_roundtrip_string preserves string", {
  skip_if_missing_feature("borsh")
  expect_equal(borsh_roundtrip_string("hello borsh"), "hello borsh")
  expect_equal(borsh_roundtrip_string(""), "")
})

test_that("borsh_tuple_size returns correct byte count", {
  skip_if_missing_feature("borsh")
  # (i32=4, String="hello"=4+5=9, bool=1) = 14 bytes
  expect_equal(borsh_tuple_size(), 14L)
})

test_that("borsh_nested_roundtrip succeeds", {
  skip_if_missing_feature("borsh")
  expect_true(borsh_nested_roundtrip())
})

test_that("borsh_invalid_data returns error message", {
  skip_if_missing_feature("borsh")
  result <- borsh_invalid_data()
  expect_true(grepl("borsh deserialization failed", result))
})

test_that("borsh_option_roundtrip succeeds", {
  skip_if_missing_feature("borsh")
  expect_true(borsh_option_roundtrip())
})

test_that("borsh_hashmap_roundtrip preserves HashMap", {
  skip_if_missing_feature("borsh")
  expect_true(borsh_hashmap_roundtrip())
})

test_that("borsh_vec_bool_roundtrip preserves bool vector", {
  skip_if_missing_feature("borsh")
  expect_true(borsh_vec_bool_roundtrip())
})

test_that("a JSON value survives Borsh inside a derived struct", {
  skip_if_missing_feature("borsh")
  skip_if_missing_feature("serde_json")
  # Objects come back in key order, so the input is written in key order.
  json <- paste0(
    '{"array":[0,-1,1.5,[],[null,true]],"big":18446744073709551615,',
    '"empty":{},"low":-9223372036854775808,"text":"h\u00e9llo"}'
  )
  bytes <- borsh_json_write("settings", json)
  expect_type(bytes, "raw")
  expect_identical(borsh_json_read(bytes), c("settings", json))
  # Name length and text, then the tag of a boolean and its value.
  expect_identical(borsh_json_write("x", "true"), as.raw(c(1, 0, 0, 0, 0x78, 1, 1)))
  expect_identical(borsh_json_write("", "null"), as.raw(c(0, 0, 0, 0, 0)))
})

test_that("bytes that are no JSON document are refused", {
  skip_if_missing_feature("borsh")
  skip_if_missing_feature("serde_json")
  bytes <- borsh_json_write("x", "true")
  expect_error(borsh_json_read(head(bytes, -1)), "borsh deserialization failed")
  expect_error(borsh_json_read(c(bytes, as.raw(0))), "borsh deserialization failed")
  expect_error(borsh_json_read(as.raw(c(0, 0, 0, 0, 9))), "9 is not a JSON tag")
  expect_error(borsh_json_read(raw()), "borsh deserialization failed")
  expect_error(borsh_json_write("x", "{"), "EOF while parsing")
})

# =============================================================================
# Indicatif feature tests (snapshot-based)
# =============================================================================

# Helper: strip ANSI escape codes from snapshot output
strip_ansi <- function(x) {
  gsub("\033\\[[0-9;]*[A-Za-z]", "", x)
}

test_that("indicatif_rterm_debug snapshot", {
  skip_if_missing_feature("indicatif")
  # width and terminal kind depend on the execution environment (tty vs pipe,
  # COLUMNS) — normalize both so the snapshot is stable across local/CI runs.
  normalize_rterm <- function(lines) {
    lines <- gsub("width: [0-9]+", "width: <width>", lines)
    gsub("kind: .*$", "kind: <kind>", lines)
  }
  expect_snapshot(indicatif_rterm_debug(), cnd_class = TRUE,
                  transform = normalize_rterm)
})

test_that("indicatif_factories_compile snapshot", {
  skip_if_missing_feature("indicatif")
  before <- showConnections(all = TRUE)
  expect_snapshot(indicatif_factories_compile(), cnd_class = TRUE)
  expect_identical(showConnections(all = TRUE), before)
})

test_that("indicatif_hidden_bar snapshot", {
  skip_if_missing_feature("indicatif")
  expect_snapshot(indicatif_hidden_bar(), cnd_class = TRUE, transform = strip_ansi)
})

test_that("indicatif_short_bar snapshot", {
  skip_if_missing_feature("indicatif")
  expect_snapshot(indicatif_short_bar(), cnd_class = TRUE, transform = strip_ansi)
})

test_that("indicatif_spinner_demo returns done", {
  skip_if_missing_feature("indicatif")
  expect_equal(indicatif_spinner_demo(), "done")
})

test_that("indicatif_download_style completes", {
  skip_if_missing_feature("indicatif")
  expect_equal(indicatif_download_style(10L), "complete")
})

test_that("indicatif_with_messages processes all steps", {
  skip_if_missing_feature("indicatif")
  steps <- c("step1", "step2", "step3")
  expect_equal(indicatif_with_messages(steps), "step3")
})

test_that("indicatif_elapsed_demo finishes", {
  skip_if_missing_feature("indicatif")
  expect_equal(indicatif_elapsed_demo(), "finished")
})

# -----------------------------------------------------------------------------
# Connection-routed indicatif (issue #178)
# -----------------------------------------------------------------------------

test_that("indicatif routes bytes through a rawConnection", {
  skip_if_missing_feature("indicatif")
  # NOT textConnection: text connections implement only the text-mode write
  # method, while the Rust side writes through the byte `write` callback
  # (R_WriteConnection, or writeBin/writeChar before R 4.6) — a
  # textConnection fails with "'write' not enabled for this connection".
  # rawConnection is binary and still captures in memory.
  conn <- rawConnection(raw(0), open = "wb")
  on.exit(try(close(conn), silent = TRUE), add = TRUE)
  result <- indicatif_drive_connection(conn, 3L)
  # Driver always returns "ok" on success.
  expect_equal(result, "ok")
  # The rawConnection buffer receives the bytes. Indicatif emits clear-line
  # / cursor-position ANSI sequences plus the rendered bar — assert we saw at
  # least one bar tick by matching the literal pos/len fragment we templated.
  rendered <- rawToChar(rawConnectionValue(conn))
  expect_match(rendered, "3/3", fixed = TRUE,
               info = paste("captured:", rendered))
})

test_that("indicatif routes bytes through a file connection", {
  skip_if_missing_feature("indicatif")
  path <- tempfile(fileext = ".txt")
  on.exit(unlink(path), add = TRUE)
  conn <- file(path, open = "w")
  on.exit(try(close(conn), silent = TRUE), add = TRUE, after = FALSE)
  result <- indicatif_drive_connection(conn, 2L)
  expect_equal(result, "ok")
  # Close so the buffer flushes before we read it.
  try(close(conn), silent = TRUE)
  contents <- paste(readLines(path, warn = FALSE), collapse = "\n")
  expect_match(contents, "2/2", fixed = TRUE,
               info = paste("file contents:", contents))
})

test_that("indicatif routes through RNullConnection without panicking", {
  skip_if_missing_feature("indicatif")
  before <- showConnections(all = TRUE)
  expect_equal(indicatif_to_null_connection(), "ok")
  expect_identical(showConnections(all = TRUE), before)
})

test_that("indicatif survives failing connection writes and keeps drawing (#2044)", {
  skip_if_missing_feature("indicatif")
  skip_if_missing_feature("connections")
  failing <- failing_io_connection()
  replacement <- rawConnection(raw(0), "wb")
  on.exit(suppressWarnings(close(failing)), add = TRUE)
  on.exit(close(replacement), add = TRUE)
  error <- miniextendr:::indicatif_connection_error_recovery(failing, replacement, FALSE)
  expect_match(error, "write refused", fixed = TRUE)
  bytes <- rawToChar(rawConnectionValue(replacement))
  expect_match(bytes, "recovered")
  expect_match(bytes, "second")
})

test_that("indicatif survives a connection closed while a bar is live (#2044)", {
  skip_if_missing_feature("indicatif")
  target <- rawConnection(raw(0), "wb")
  on.exit(try(close(target), silent = TRUE), add = TRUE)
  replacement <- rawConnection(raw(0), "wb")
  on.exit(close(replacement), add = TRUE)
  error <- miniextendr:::indicatif_connection_error_recovery(target, replacement, TRUE)
  expect_match(error, "invalid connection", fixed = TRUE)
  bytes <- rawToChar(rawConnectionValue(replacement))
  expect_match(bytes, "recovered")
  expect_match(bytes, "second")
})

test_that("indicatif writes multibyte output whole in a single-byte locale", {
  skip_if_missing_feature("indicatif")
  # Before R 4.6, a text-mode write goes through writeChar(), whose `nchars`
  # counts bytes here: a character count would cut the output short.
  template <- "\u2588\u2591 done"
  expected <- charToRaw(enc2utf8(template))
  ctype <- Sys.getlocale("LC_CTYPE")
  on.exit(Sys.setlocale("LC_CTYPE", ctype), add = TRUE)
  skip_if(identical(suppressWarnings(Sys.setlocale("LC_CTYPE", "C")), ""))
  skip_if(l10n_info()$MBCS)
  path <- tempfile()
  on.exit(unlink(path), add = TRUE)
  conn <- file(path, "w")
  miniextendr:::indicatif_draw_template(conn, template)
  close(conn)
  expect_gt(length(grepRaw(expected, readBin(path, "raw", 1000L), fixed = TRUE)), 0L)
})

# =============================================================================
# BLAKE3 feature tests
# =============================================================================

test_that("blake3_str of empty string matches the official test vector", {
  skip_if_missing_feature("blake3")
  expect_identical(
    blake3_str(""),
    "af1349b9f5f9a1a6a0404dea36dcc9499bcb25c9adc112b7cc9a93cae41f3262"
  )
})

test_that("blake3_bytes returns a 32-byte raw digest agreeing with blake3_str", {
  skip_if_missing_feature("blake3")
  digest <- blake3_bytes(charToRaw("abc"))
  expect_type(digest, "raw")
  expect_length(digest, 32L)
  expect_identical(paste(as.character(digest), collapse = ""), blake3_str("abc"))
})

test_that("blake3 is deterministic and input-sensitive", {
  skip_if_missing_feature("blake3")
  expect_identical(blake3_str("hello"), blake3_str("hello"))
  expect_false(blake3_str("hello") == blake3_str("world"))
})

test_that("blake3_hex on raw equals blake3_str on the same content", {
  skip_if_missing_feature("blake3")
  expect_identical(blake3_hex(charToRaw("hello")), blake3_str("hello"))
})

test_that("blake3 keyed and derive-key modes match the official test vectors", {
  skip_if_missing_feature("blake3")
  # test_vectors/test_vectors.json in the BLAKE3-team/BLAKE3 repository, first
  # 32 bytes of each digest. The input repeats the bytes 0 to 250.
  key <- charToRaw("whats the Elvish word for friend")
  lengths <- c(0L, 1L, 1023L, 1024L, 1025L)
  keyed <- c(
    "92b2b75604ed3c761f9d6f62392c8a9227ad0ea3f09573e783f1498a4ed60d26",
    "6d7878dfff2f485635d39013278ae14f1454b8c0a3a2d34bc1ab38228a80c95b",
    "c951ecdf03288d0fcc96ee3413563d8a6d3589547f2c2fb36d9786470f1b9d6e",
    "75c46f6f3d9eb4f55ecaaee480db732e6c2105546f1e675003687c31719c7ba4",
    "357dc55de0c7e382c900fd6e320acc04146be01db6a8ce7210b7189bd664ea69"
  )
  derived <- c(
    "2cc39783c223154fea8dfb7c1b1660f2ac2dcbd1c1de8277b0b0dd39b7e50d7d",
    "b3e2e340a117a499c6cf2398a19ee0d29cca2bb7404c73063382693bf66cb06c",
    "74a16c1c3d44368a86e1ca6df64be6a2f64cce8f09220787450722d85725dea5",
    "7356cd7720d5b66b6d0697eb3177d9f8d73a4a5c5e968896eb6a689684302706",
    "effaa245f065fbf82ac186839a249707c3bddf6d3fdda22d1b95a3c970379bcb"
  )
  for (i in seq_along(lengths)) {
    input <- as.raw(rep_len(0:250, lengths[[i]]))
    digest <- blake3_keyed_bytes(key, input)
    expect_type(digest, "raw")
    expect_identical(paste(as.character(digest), collapse = ""), keyed[[i]])
    expect_identical(blake3_keyed_hex(key, input), keyed[[i]])
    derived_key <- blake3_derive_key(input)
    expect_type(derived_key, "raw")
    expect_identical(paste(as.character(derived_key), collapse = ""), derived[[i]])
  }
  expect_identical(blake3_keyed_str(key, ""), keyed[[1L]])
  expect_identical(
    blake3_keyed_str(key, "hello"),
    blake3_keyed_hex(key, charToRaw("hello"))
  )
})

test_that("blake3 keyed hashing refuses a key that is not 32 bytes", {
  skip_if_missing_feature("blake3")
  data <- charToRaw("abc")
  for (n in c(0L, 31L, 33L)) {
    key <- raw(n)
    message <- paste0("BLAKE3 key must be exactly 32 bytes, got ", n)
    expect_error(blake3_keyed_str(key, "abc"), message, fixed = TRUE)
    expect_error(blake3_keyed_bytes(key, data), message, fixed = TRUE)
    expect_error(blake3_keyed_hex(key, data), message, fixed = TRUE)
  }
})

test_that("blake3 plain, keyed and derived digests of one input differ", {
  skip_if_missing_feature("blake3")
  data <- charToRaw("abc")
  digests <- list(
    blake3_bytes(data),
    blake3_keyed_bytes(raw(32L), data),
    blake3_derive_key(data)
  )
  expect_identical(anyDuplicated(digests), 0L)
})

# =============================================================================
# MD5 feature tests
# =============================================================================

test_that("md5_str matches RFC 1321 test vectors", {
  skip_if_missing_feature("md5")
  expect_identical(md5_str(""), "d41d8cd98f00b204e9800998ecf8427e")
  expect_identical(md5_str("abc"), "900150983cd24fb0d6963f7d28e17f72")
})

test_that("md5_bytes returns a 16-byte raw digest agreeing with md5_str", {
  skip_if_missing_feature("md5")
  digest <- md5_bytes(charToRaw("abc"))
  expect_type(digest, "raw")
  expect_length(digest, 16L)
  expect_identical(paste(as.character(digest), collapse = ""), md5_str("abc"))
})

test_that("md5 agrees with R's digest-style hex on raw input", {
  skip_if_missing_feature("md5")
  expect_identical(md5_hex(charToRaw("abc")), md5_str("abc"))
})

# =============================================================================
# globset feature tests
# =============================================================================

test_that("globset_is_match is path-aware by default (issue #301 acceptance)", {
  skip_if_missing_feature("globset")
  expect_identical(
    globset_is_match("*.R", c("a.R", "a.Rmd", "sub/a.R")),
    c(TRUE, FALSE, FALSE)
  )
})

test_that("globset matches any of multiple patterns", {
  skip_if_missing_feature("globset")
  expect_identical(
    globset_is_match(c("*.R", "*.Rmd"), c("a.R", "a.Rmd", "a.py")),
    c(TRUE, TRUE, FALSE)
  )
})

test_that("globset_which_match reports 1-based pattern indices", {
  skip_if_missing_feature("globset")
  expect_identical(globset_which_match(c("*.R", "*.Rmd"), "a.Rmd"), 2L)
  expect_identical(globset_which_match(c("*.R", "*.Rmd"), "a.py"), integer(0))
})

test_that("invalid glob produces an R error, not a crash", {
  skip_if_missing_feature("globset")
  expect_error(globset_is_match("a[", "a.R"))
})

test_that("globset builder options work", {
  skip_if_missing_feature("globset")
  # literal_separator = FALSE: * crosses /
  expect_identical(
    globset_is_match_opts("*.R", "sub/a.R", FALSE, FALSE, TRUE),
    TRUE
  )
  # case_insensitive = TRUE
  expect_identical(
    globset_is_match_opts("*.r", "A.R", TRUE, TRUE, TRUE),
    TRUE
  )
})

test_that("recursive ** glob matches nested paths", {
  skip_if_missing_feature("globset")
  expect_identical(
    globset_is_match("**/*.rs", c("src/lib.rs", "a/b/c.rs", "lib.py")),
    c(TRUE, TRUE, FALSE)
  )
})

# =============================================================================
# zstd feature tests
# =============================================================================

test_that("zstd round-trips random raw data", {
  skip_if_missing_feature("zstd")
  set.seed(42)
  data <- as.raw(sample(0:255, 5000, replace = TRUE))
  compressed <- zstd_compress(data, 3L)
  expect_type(compressed, "raw")
  expect_identical(zstd_decompress(compressed), data)
})

test_that("zstd compresses repetitive data smaller than input", {
  skip_if_missing_feature("zstd")
  data <- rep(as.raw(7L), 10000)
  expect_lt(length(zstd_compress(data, 3L)), length(data))
})

test_that("bounded zstd decoding counts bytes across frames", {
  skip_if_missing_feature("zstd")
  data <- charToRaw("abc")
  frame <- zstd_compress(data, 3L)
  both <- c(frame, frame)
  expect_identical(zstd_decompress_bounded(both, 6L), c(data, data))
  expect_error(zstd_decompress_bounded(both, 5L), "limit of 5 bytes")
  expect_error(zstd_decompress_bounded(frame, -1L))
  expect_identical(zstd_decompress_bounded(zstd_compress(raw(), 0L), 0L), raw())
})

test_that("zstd_roundtrip returns the input unchanged", {
  skip_if_missing_feature("zstd")
  data <- charToRaw("round trip me")
  expect_identical(zstd_roundtrip(data, 3L), data)
})

test_that("zstd level 0 and NA select the default level", {
  skip_if_missing_feature("zstd")
  data <- charToRaw("hello hello hello")
  expect_identical(zstd_decompress(zstd_compress(data, 0L)), data)
  expect_identical(zstd_decompress(zstd_compress(data, NA_integer_)), data)
})

test_that("zstd rejects out-of-range levels with an R error", {
  skip_if_missing_feature("zstd")
  data <- charToRaw("x")
  # 23 is above the max level (22); negative levels below -131072 are also out of range
  expect_error(zstd_compress(data, 23L))
  expect_error(zstd_compress(data, 100L))
})

test_that("zstd_decompress on garbage input is an R error", {
  skip_if_missing_feature("zstd")
  expect_error(zstd_decompress(as.raw(c(0xDE, 0xAD, 0xBE, 0xEF))))
})

test_that("zstd round-trips empty raw", {
  skip_if_missing_feature("zstd")
  expect_identical(zstd_decompress(zstd_compress(raw(0), 1L)), raw(0))
})

# =============================================================================
# Adapter Ops-trait fixtures (audit A7 — methods called *through* the traits)
# =============================================================================

test_that("uuid_ops_via_trait drives RUuidOps methods", {
  skip_if_missing_feature("uuid")
  u <- "550e8400-e29b-41d4-a716-446655440000"
  res <- uuid_ops_via_trait(u)
  expect_identical(res[1], "4") # version
  expect_identical(res[2], "RFC4122") # variant
  expect_identical(res[3], "false") # is_nil
  expect_identical(res[4], "false") # is_max
  expect_identical(res[5], u) # to_hyphenated
  expect_identical(res[6], gsub("-", "", u)) # to_simple
  expect_identical(res[7], paste0("urn:uuid:", u)) # to_urn
  expect_identical(res[8], "16") # as_bytes length
})

test_that("regex_ops_via_trait drives RRegexOps methods", {
  skip_if_missing_feature("regex")
  res <- regex_ops_via_trait("[0-9]+", "abc123def456", "X")
  expect_identical(res[1], "true") # is_match
  expect_identical(res[2], "123") # find
  expect_identical(res[3], "abcXdef456") # replace_first
  expect_identical(res[4], "abcXdefX") # replace_all
  expect_identical(res[5], "123,456") # find_all
  expect_identical(res[6], "abc|def|") # split (trailing empty segment)
  expect_identical(res[7], "1") # captures_len (whole match only)
})

test_that("regex_ops_via_trait flags an invalid pattern", {
  skip_if_missing_feature("regex")
  expect_identical(regex_ops_via_trait("(", "x", "y"), "INVALID_PATTERN")
})

test_that("CaptureGroups returns all groups including non-participating as NA", {
  skip_if_missing_feature("regex")
  res <- regex_capture_groups_all(
    "([0-9]{4})-([0-9]{2})-([0-9]{2})", "Date: 2024-01-15"
  )
  expect_identical(res, c("2024-01-15", "2024", "01", "15"))

  alt <- regex_capture_groups_all("(a)|(b)", "a")
  expect_identical(alt, c("a", "a", NA))

  expect_length(regex_capture_groups_all("[0-9]+", "no digits here!"), 0)
})

test_that("CaptureGroups named lookup works via RCaptureGroups", {
  skip_if_missing_feature("regex")
  res <- regex_capture_group_named("(?P<year>[0-9]{4})", "in 2024", "year")
  expect_identical(res, c("2024", "2024", "2"))
})

test_that("time_duration_ops_via_trait drives RDuration methods", {
  skip_if_missing_feature("time")
  res <- time_duration_ops_via_trait(3661.5)
  expect_equal(res, c(3661.5, 3661500, 0, 1, 61, 3661, 5e8, 0, 0, 3661.5))
})

test_that("RDuration handles negative durations", {
  skip_if_missing_feature("time")
  res <- time_duration_ops_via_trait(-90)
  expect_equal(res[1], -90) # as_seconds_f64
  expect_equal(res[2], -90000) # as_milliseconds
  expect_equal(res[5], -1) # whole_minutes
  expect_equal(res[8], 1) # is_negative
  expect_equal(res[10], 90) # abs
})

test_that("ordered_float_ops_via_trait drives ROrderedFloatOps numerics", {
  skip_if_missing_feature("ordered-float")
  res <- ordered_float_ops_via_trait(2.7)
  expect_equal(
    res,
    c(2.7, 2, 3, 3, 2, 0.7, 2.7, 1, 0, 2.7, 1)
  )
})

test_that("ordered_float_ops_predicates classifies specials via the trait", {
  skip_if_missing_feature("ordered-float")
  expect_identical(
    ordered_float_ops_predicates(NaN),
    c(TRUE, FALSE, FALSE, FALSE, FALSE)
  )
  expect_identical(
    ordered_float_ops_predicates(Inf),
    c(FALSE, TRUE, FALSE, TRUE, FALSE)
  )
  expect_identical(
    ordered_float_ops_predicates(-3),
    c(FALSE, FALSE, TRUE, FALSE, TRUE)
  )
})

test_that("bigint_ops_via_trait drives RBigIntOps methods", {
  skip_if_missing_feature("num-bigint")
  res <- bigint_ops_via_trait("-12", "5")
  expect_identical(
    res,
    c("-12", "-1", "4", "12", "12", "-7", "-60", "144")
  )
})

test_that("bigint_bit_ops agrees with R's bitwise functions", {
  skip_if_missing_feature("num-bigint")
  for (x in c(-12L, -1L, 0L, 1L, 10L)) {
    for (y in c(-7L, 0L, 6L)) {
      out <- bigint_bit_ops(as.character(x), as.character(y), 3L)
      expect_identical(
        out[c("and", "or", "xor", "not")],
        c(
          and = as.character(bitwAnd(x, y)), or = as.character(bitwOr(x, y)),
          xor = as.character(bitwXor(x, y)), not = as.character(bitwNot(x))
        )
      )
    }
  }
  # Shifts round toward minus infinity, and a negative number has infinitely
  # many leading ones. Counts use the absolute value.
  expect_identical(
    bigint_bit_ops("-12", "0", 3L)[c("shl", "shr", "set", "clear", "bit", "ones", "zeros")],
    c(
      shl = "-96", shr = "-2", set = "-4", clear = "-12", bit = "false",
      ones = "2", zeros = "2"
    )
  )
  expect_identical(bigint_bit_ops("-1", "0", 200L)[["bit"]], "true")
  expect_identical(bigint_bit_ops("0", "0", 0L)[["zeros"]], "none")
})

test_that("bit operations work past the range of a double", {
  skip_if_missing_feature("num-bigint")
  two_100 <- "1267650600228229401496703205376"
  expected <- c(
    shr = "1", clear = "0", bit = "true", ones = "1", zeros = "100",
    or = "1267650600228229401496703205377"
  )
  expect_identical(bigint_bit_ops(two_100, "1", 100L)[names(expected)], expected)
  expect_identical(biguint_bit_ops(two_100, "1", 100L)[names(expected)], expected)
})

test_that("biguint_bit_ops covers the unsigned operations", {
  skip_if_missing_feature("num-bigint")
  expect_identical(
    biguint_bit_ops("12", "6", 2L),
    c(
      and = "4", or = "14", xor = "10", shl = "48", shr = "3", set = "12",
      clear = "8", bit = "true", ones = "2", zeros = "2"
    )
  )
  expect_error(biguint_bit_ops("12", "-1", 0L), "invalid digit found in string")
  expect_error(biguint_bit_ops("-12", "1", 0L), "invalid")
  expect_error(bigint_bit_ops("12", "x", 0L), "invalid digit found in string")
})

test_that("bigint_ops_bytes returns byte-length of both endiannesses", {
  skip_if_missing_feature("num-bigint")
  expect_identical(bigint_ops_bytes("65536"), c(3L, 3L))
})

test_that("biguint_ops_via_trait drives RBigUintOps methods", {
  skip_if_missing_feature("num-bigint")
  res <- biguint_ops_via_trait("12", "5")
  expect_identical(res, c("12", "false", "false", "4", "17", "7", "1"))
})

test_that("RBigUintOps sub_str refuses to go negative", {
  skip_if_missing_feature("num-bigint")
  res <- biguint_ops_via_trait("3", "5")
  expect_match(res[6], "negative")
})

test_that("decimal_ops_via_trait drives RDecimalOps methods", {
  skip_if_missing_feature("rust_decimal")
  res <- decimal_ops_via_trait("123.456", "0.001", 2L)
  expect_identical(res[1], "123.456") # as_string
  expect_identical(res[2], "1") # sign
  expect_identical(res[3], "3") # scale
  expect_identical(res[4], "false") # is_integer
  expect_identical(res[5], "123.46") # round(2)
  expect_identical(res[6], "123") # floor
  expect_identical(res[7], "124") # ceil
  expect_identical(res[8], "123") # trunc
  expect_identical(res[9], "0.456") # fract
  expect_identical(res[10], "123.456") # normalize
  expect_identical(res[11], "123.457") # add_str
  expect_match(res[12], "^123456") # div_str
})

test_that("decimal_ops_numeric_views exposes as_f64/as_i64 and predicates", {
  skip_if_missing_feature("rust_decimal")
  expect_equal(decimal_ops_numeric_views("42"), c(42, 42, 0, 1, 0))
  res <- decimal_ops_numeric_views("-1.5")
  expect_equal(res[1], -1.5) # as_f64
  expect_true(is.nan(res[2])) # as_i64: non-integer -> None -> NaN
  expect_equal(res[3:5], c(0, 0, 1))
})

test_that("indexmap_ops_via_trait drives RIndexMapOps methods", {
  skip_if_missing_feature("indexmap")
  res <- indexmap_ops_via_trait(list(a = 1L, b = 2L, c = 3L), "b")
  expect_identical(
    res,
    c("3", "false", "a,b,c", "true", "1", "a=1", "c=3", "a=1", "b")
  )
})

test_that("RIndexMapOps reports missing keys", {
  skip_if_missing_feature("indexmap")
  res <- indexmap_ops_via_trait(list(a = 1L), "zz")
  expect_identical(res[4], "false") # contains_key
  expect_identical(res[5], "-1") # get_index_of
})

test_that("rbuf_trait_read reads a raw vector through RBuf", {
  skip_if_missing_feature("bytes")
  # bytes: 0x01, 0xFF, 0x03 -> remaining 3, has_remaining, get_u8 = 1,
  # get_i8 reinterprets 0xFF as -1, one byte left to drain
  res <- rbuf_trait_read(as.raw(c(0x01, 0xFF, 0x03)))
  expect_identical(res, c(3L, 1L, 1L, -1L, 1L))

  empty <- rbuf_trait_read(raw(0))
  expect_identical(empty, c(0L, 0L, -1L, -999L, 0L))
})

test_that("rbufmut_trait_build writes through RBufMut", {
  skip_if_missing_feature("bytes")
  out <- rbufmut_trait_build(c(65L, 66L), as.raw(0x43))
  expect_identical(out, as.raw(c(0x41, 0x42, 0x43, 0x2A, 0x2A)))
})

test_that("rbufmut_trait_clear exercises len/is_empty/clear via RBufMut", {
  skip_if_missing_feature("bytes")
  expect_identical(rbufmut_trait_clear(), c(1L, 3L, 0L))
})

test_that("sha256_bytes/sha512_bytes match the *_str variants", {
  skip_if_missing_feature("sha2")
  s <- "hello world"
  expect_identical(sha2_sha256_bytes_input(charToRaw(s)), sha2_sha256(s))
  expect_identical(sha2_sha512_bytes_input(charToRaw(s)), sha2_sha512(s))
  # SHA-256 of empty input is a well-known constant
  expect_identical(
    sha2_sha256_bytes_input(raw(0)),
    "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
  )
})

test_that("table_to_string renders Tabled rows", {
  skip_if_missing_feature("tabled")
  out <- tabled_to_string_rows()
  expect_match(out, "name")
  expect_match(out, "rust")
  expect_match(out, "2015")
  expect_match(tabled_to_string_empty(), "name")
})

# =============================================================================
# serde_json: RDeserialize trait + JsonOptions (audit A7)
# =============================================================================

test_that("RDeserialize::from_json parses valid JSON and NaNs on failure", {
  skip_if_missing_feature("serde_json")
  expect_equal(json_rdeserialize_from_json('{"x":1.5,"y":2.5}'), 4)
  expect_true(is.nan(json_rdeserialize_from_json("not json")))
})

test_that("RDeserialize::from_json_result surfaces the parse error", {
  skip_if_missing_feature("serde_json")
  expect_identical(
    json_rdeserialize_from_json_result('{"x":1.5,"y":2.5}'),
    "ok:4"
  )
  expect_match(json_rdeserialize_from_json_result("{"), "^err:")
})

test_that("JsonOptions::permissive turns NA/NaN/Inf into null", {
  skip_if_missing_feature("serde_json")
  expect_identical(
    json_options_permissive(c(1.5, NA, NaN, Inf)),
    "[1.5,null,null,null]"
  )
})

test_that("JsonOptions::strict errors on special values", {
  skip_if_missing_feature("serde_json")
  expect_identical(json_options_strict(c(1L, 2L)), "[1,2]")
  expect_error(json_options_strict(NA_real_))
})

test_that("JsonOptions builder customizes NA/NaN/Inf handling", {
  skip_if_missing_feature("serde_json")
  expect_identical(
    json_options_builder(c(1.5, NA, NaN, Inf)),
    '[1.5,"NA",null,null]'
  )
})

test_that("rbuf_trait_chunks drives chunk/advance/copy_to_vec/to_vec", {
  skip_if_missing_feature("bytes")
  res <- rbuf_trait_chunks(as.raw(c(10, 20, 30, 40)))
  expect_identical(res, c(4L, 2L, 20L, 30L, 1L))
})
