test_that("S3Counter lifecycle works", {
  c <- new_s3counter(1L)
  expect_equal(s3_value(c), 1L)
  expect_equal(s3_inc(c), 2L)
  expect_equal(s3_add(c, 5L), 7L)
  expect_equal(s3_value(s3counter_default_counter()), 0L)
})

test_that("S3Counter S3 helpers exist through method names", {
  c <- new_s3counter(2L)
  expect_equal(s3_value.S3Counter(c), 2L)
  expect_equal(s3_inc.S3Counter(c), 3L)
  expect_equal(s3_add.S3Counter(c, 4L), 7L)
})

# Regression test for #213 — a prior bug had `#' @export` drift onto the
# method block in s3_class.rs, emitting `export(s3_value.S3Counter)` without
# the bare `export(s3_value)` generic. Inside the package's own tests the bare
# call still worked (methods are in-namespace), but external callers of the
# generic from a downstream package or a fresh R session would hit
# "could not find function s3_value". Assert the generic is in the package's
# exported names so the wrapper regeneration can never silently drop it again.
test_that("S3 generics are exported from the package namespace (#213)", {
  exports <- getNamespaceExports(asNamespace("miniextendr"))
  for (generic in c("s3_value", "s3_inc", "s3_add")) {
    expect_true(
      generic %in% exports,
      info = sprintf(
        "bare S3 generic `%s` missing from NAMESPACE exports; expected it alongside `%s.S3Counter`",
        generic, generic
      )
    )
  }
})

test_that("S4Counter lifecycle works", {
  c <- S4Counter(2L)
  expect_equal(s4_value(c), 2L)
  expect_equal(s4_inc(c), 3L)
  expect_equal(s4_add(c, 4L), 7L)
  expect_equal(s4_value(S4Counter_default_counter()), 0L)
})

test_that("S4 default generics follow the R method name (#1677)", {
  c <- S4Counter(5L)
  ns <- asNamespace("miniextendr")
  # `r_name = "current"` on the Rust method `peek` names the generic.
  expect_equal(s4_current(c), 5L)
  expect_true(methods::existsMethod("s4_current", "S4Counter", where = ns))
  expect_false(exists("s4_peek", envir = ns, inherits = FALSE))
  # The raw identifier `r#type` gives `s4_type`, not `s4_r#type`.
  expect_equal(s4_type(c), "counter")
  expect_true(methods::existsMethod("s4_type", "S4Counter", where = ns))
  expect_false(exists("s4_r#type", envir = ns, inherits = FALSE))
})

test_that("S7Counter lifecycle works", {
  c <- S7Counter(3L)
  expect_equal(s7_value(c), 3L)
  expect_equal(s7_inc(c), 4L)
  expect_equal(s7_add(c, 6L), 10L)
  expect_equal(s7_value(S7Counter_default_counter()), 0L)
})

test_that("S7 fast-path shortcuts agree with generic dispatch (#949)", {
  c <- S7Counter(3L)
  # Direct-return method: shortcut result matches generic.
  expect_equal(S7Counter_s7_value(c), s7_value(c))
  # &mut self method: shortcut mutates in place and returns the new value,
  # just like the generic (3 -> 4).
  expect_equal(S7Counter_s7_inc(c), 4L)
  expect_equal(s7_value(c), 4L)
  # Method with an argument routes the argument through (4 + 6 -> 10).
  expect_equal(S7Counter_s7_add(c, 6L), 10L)
  expect_equal(s7_value(c), 10L)
})

test_that("ReceiverCounter env-style methods work", {
  rc <- ReceiverCounter$new(5L)
  expect_equal(rc$value(), 5L)
  expect_equal(rc$inc(), 6L)
  expect_equal(rc$add(4L), 10L)
  expect_equal(ReceiverCounter$default_counter()$value(), 0L)
})

test_that("R6Counter class works", {
  c <- R6Counter$new(10L)
  expect_equal(c$value(), 10L)
  expect_equal(c$inc(), 11L)
  expect_equal(c$add(9L), 20L)
  expect_equal(R6Counter$default_counter()$value(), 0L)
})

test_that("R6Accumulator tracks totals", {
  acc <- R6Accumulator$new()
  expect_equal(acc$total(), 0)
  expect_equal(acc$count(), 0)
  expect_equal(acc$accumulate(1.5), 1.5)
  expect_equal(acc$accumulate(2.5), 4.0)
  expect_equal(acc$count(), 2)
  expect_equal(acc$average(), 2.0)
})

test_that("Calculator defaults and methods work", {
  calc <- Calculator$new()
  expect_equal(calc$get(), 0.0)
  expect_equal(calc$add(), 1.0)
  calc$set(10.5)
  expect_equal(calc$get(), 10.5)
  expect_equal(calc$add(0.5), 11.0)
})

test_that("r6_standalone_add sums", {
  expect_equal(r6_standalone_add(2L, 3L), 5L)
})

test_that("R6Rectangle methods and active bindings work", {
  r <- R6Rectangle$new(3, 4)
  expect_equal(r$get_width(), 3)
  expect_equal(r$get_height(), 4)
  # active bindings — computed property access, no parentheses
  expect_equal(r$area, 12)
  expect_equal(r$perimeter, 14)
})

test_that("R6Temperature active binding getters work", {
  t <- R6Temperature$new(100)  # Boiling point in Celsius
  expect_equal(t$celsius, 100)
  expect_equal(t$fahrenheit, 212)  # 100 C = 212 F
})

test_that("R6Temperature active binding setters work", {
  t <- R6Temperature$new(0)  # Freezing point in Celsius
  expect_equal(t$celsius, 0)
  expect_equal(t$fahrenheit, 32)  # 0 C = 32 F

  # Set via Celsius setter
  t$celsius <- 100
  expect_equal(t$celsius, 100)
  expect_equal(t$fahrenheit, 212)

  # Set via Fahrenheit setter
  t$fahrenheit <- 32
  expect_equal(t$fahrenheit, 32)
  expect_equal(t$celsius, 0)  # Should be back to 0 C
})

# Audit 2026-07-06 finding 4 (#1196): the active-binding setter branch used to
# be a bare .Call() — no stopifnot precondition (unlike the standalone set_*
# method) and no rust_condition_value re-raise guard, so a bad assignment was
# a silent no-op instead of an error.
test_that("R6 active-binding setter enforces the R-level precondition (#1196)", {
  t <- R6Temperature$new(0)

  # Wrong type: same friendly message as the standalone setter method.
  expect_error(t$celsius <- "x", "'value' must be double", fixed = TRUE)
  expect_equal(t$celsius, 0) # assignment must not have gone through

  # Wrong length.
  expect_error(t$fahrenheit <- c(1, 2), "'value' must have length 1", fixed = TRUE)
  expect_equal(t$celsius, 0)

  # Parity with the standalone setter method's message.
  expect_error(t$set_celsius("x"), "'value' must be double", fixed = TRUE)
})

test_that("R6 active-binding setter re-raises Rust conditions (#1196)", {
  t <- R6Temperature$new(0)

  # Passes the stopifnot precondition (numeric, length 1) but the Rust setter
  # raises — the transported condition must re-raise, not be discarded.
  expect_error(t$kelvin <- -5, "kelvin must be non-negative", fixed = TRUE)
  expect_equal(t$celsius, 0) # assignment must not have gone through

  # A valid assignment through the same guarded branch still works.
  t$kelvin <- 273.15
  expect_equal(t$celsius, 0)
  t$kelvin <- 373.15
  expect_equal(t$celsius, 100)
})

test_that("S7Range computed property (length) works", {
  r <- S7Range(0, 10)
  # Computed property - read-only via @
  expect_equal(r@length, 10)

  # Regular methods still work
  expect_equal(s7_start(r), 0)
  expect_equal(s7_end(r), 10)
})

test_that("S7Range dynamic property (midpoint) read/write works", {
  r <- S7Range(0, 10)
  # Read the midpoint
  expect_equal(r@midpoint, 5)

  # Write the midpoint - this should adjust start and end
  r@midpoint <- 10
  # New range should be centered at 10 with same length (10)
  expect_equal(r@midpoint, 10)
  expect_equal(s7_start(r), 5)  # 10 - 5
  expect_equal(s7_end(r), 15)   # 10 + 5

  # Length should still be 10
  expect_equal(r@length, 10)
})

test_that("S7Range property helpers are not user-facing generics", {
  # get_midpoint and set_midpoint are internal to the property, accessed via @midpoint.
  # They should not be exported as user-facing functions in the package namespace.
  expect_false(exists("get_midpoint", mode = "function", envir = asNamespace("miniextendr")))
  expect_false(exists("set_midpoint", mode = "function", envir = asNamespace("miniextendr")))
})

# =============================================================================
# S7 Phase 2: Property patterns (defaults, required, deprecated)
# =============================================================================

test_that("S7Config property with default value works", {
  # Create config with explicit score
  config <- S7Config("test", 75.0, 1L)
  expect_equal(config@score, 75.0)

  # Modify via setter
  config@score <- 90.0
  expect_equal(config@score, 90.0)
})

test_that("S7Config required property is accessible", {
  # The 'name' property is marked as required (no default).
  # Construction error cannot be tested from R because Rust always provides the value.
  config <- S7Config("test", 50.0, 1L)
  expect_equal(config@name, "test")
})

test_that("S7Config deprecated property emits warning", {
  config <- S7Config("test", 50.0, 42L)

  # Accessing deprecated property should emit a warning
  expect_warning(
    result <- config@old_version,
    "deprecated"
  )
  expect_equal(result, 42L)

  # Regular accessor doesn't warn
  expect_equal(get_version(config), 42L)
})

# =============================================================================
# S7 Phase 3: Generic dispatch control
# =============================================================================

test_that("S7Strict no_dots generic works", {
  strict <- S7Strict(42L)

  # strict_length should work normally
  expect_equal(strict_length(strict), 42L)

  # The generic signature should be function(x), not function(x, ...)
  # This means extra arguments would cause an error (in strict S7)
})

test_that("S7Strict describe_any method works", {
  strict <- S7Strict(123L)
  expect_equal(describe_any(strict), "S7Strict with value 123")
})

test_that("S7 fallback does not fail with slot-access error on ordinary objects", {
  # describe_any is registered for class_any (fallback). Calling it on a
  # non-S7Strict object should produce a type-conversion error from Rust,
  # NOT a raw slot-access failure like "no applicable method for `@`".
  msg <- tryCatch(
    { describe_any(1L); NA_character_ },
    error = function(e) conditionMessage(e)
  )

  # Must NOT be a slot-access error
  expect_false(grepl("no applicable method for `@`", msg, fixed = TRUE))
})

# =============================================================================
# S7 Phase 4: convert() methods - type coercion
# =============================================================================

test_that("S7 convert_from works (Celsius to Fahrenheit)", {
  c <- S7Celsius(100.0)  # Boiling point
  expect_equal(value(c), 100.0)

  # Convert using S7::convert() - uses convert_from on S7Fahrenheit
  f <- S7::convert(c, S7Fahrenheit)
  expect_equal(value(f), 212.0)  # 100C = 212F
})

test_that("S7 convert_to works (Fahrenheit to Celsius)", {
  f <- S7Fahrenheit(32.0)  # Freezing point

  # Convert using S7::convert() - uses convert_to on S7Fahrenheit
  c <- S7::convert(f, S7Celsius)
  expect_equal(value(c), 0.0)  # 32F = 0C
})

test_that("S7 bidirectional conversion works", {
  # Start with Celsius
  c1 <- S7Celsius(25.0)

  # Convert to Fahrenheit (uses convert_from on S7Fahrenheit)
  f <- S7::convert(c1, S7Fahrenheit)
  expect_equal(value(f), 77.0)  # 25C = 77F

  # Convert back to Celsius (uses convert_to on S7Fahrenheit)
  c2 <- S7::convert(f, S7Celsius)
  expect_equal(value(c2), 25.0, tolerance = 1e-10)
})

# =============================================================================
# R6 cloneable tests
# =============================================================================

test_that("R6Cloneable supports $clone()", {
  obj <- R6Cloneable$new(42L)
  expect_equal(obj$get_value(), 42L)

  # Clone the object (shallow clone - shares the same ExternalPtr)
  cloned <- obj$clone()
  expect_equal(cloned$get_value(), 42L)

  # Shallow clone shares the underlying pointer, so mutations are visible in both
  cloned$set_value(99L)
  expect_equal(cloned$get_value(), 99L)
  expect_equal(obj$get_value(), 99L)  # Same pointer, same value
})

test_that("R6Cloneable has lock_class = TRUE", {
  # With lock_class = TRUE, we cannot add new methods/fields to the class
  expect_error(R6Cloneable$set("public", "extra", function() "nope"))
})

# =============================================================================
# S7 abstract/parent tests
# =============================================================================

test_that("S7Shape is abstract and cannot be instantiated", {
  expect_error(S7Shape())
})

test_that("S7Circle has parent S7Shape", {
  c <- S7Circle(3.0)
  # Check area computation
  expect_equal(circle_area(c), pi * 9.0, tolerance = 1e-10)
})

# =============================================================================
# S7 Multi-Level Inheritance (3-level chain)
# =============================================================================

test_that("S7 3-level inheritance chain works", {
  skip_if_not_installed("S7")

  # Grandchild construction
  goldie <- S7GoldenRetriever("Buddy")
  expect_s3_class(goldie, "miniextendr::S7GoldenRetriever")
  expect_equal(retriever_name(goldie), "Buddy")

  # Mid-level construction
  dog <- S7Dog("Labrador")
  expect_s3_class(dog, "miniextendr::S7Dog")
  expect_equal(dog_breed(dog), "Labrador")

  # Abstract class should not be directly constructable
  # (S7 abstract classes generate a validator that errors)
  expect_error(S7Animal("cat", 4L))
})

test_that("S7 multi-level class hierarchy is recognized by S7", {
  skip_if_not_installed("S7")

  goldie <- S7GoldenRetriever("Max")

  # S7 should recognize the inheritance chain
  expect_true(S7::S7_inherits(goldie, S7GoldenRetriever))
  expect_true(S7::S7_inherits(goldie, S7Dog))
  expect_true(S7::S7_inherits(goldie, S7Animal))

  dog <- S7Dog("Poodle")
  expect_true(S7::S7_inherits(dog, S7Dog))
  expect_true(S7::S7_inherits(dog, S7Animal))
  expect_false(S7::S7_inherits(dog, S7GoldenRetriever))
})

test_that("S7 multi-level inheritance: own and inherited methods", {
  skip_if_not_installed("S7")

  # Test own methods on each level
  goldie <- S7GoldenRetriever("Buddy")
  expect_equal(color(goldie), "golden")
  expect_equal(retriever_name(goldie), "Buddy")

  dog <- S7Dog("Labrador")
  expect_equal(bark(dog), "woof")
  expect_equal(dog_breed(dog), "Labrador")

  # Note: bark() is defined on S7Dog. S7 dispatch correctly finds the method
  # for S7GoldenRetriever (inherits from S7Dog), but the underlying Rust function
  # expects ExternalPtr<S7Dog>. Since each Rust struct has a distinct type tag,
  # cross-type dispatch requires explicit S7 method registration on the child class.
  # This is a known limitation of ExternalPtr-based S7 inheritance.
})

test_that("an S7 class's abstract parent can be written in R (#2387)", {
  skip_if_not_installed("S7")

  square <- MxS7HandSquare(3)
  expect_s3_class(square, "miniextendr::MxS7HandShape")
  expect_true(S7::S7_inherits(square, MxS7HandSquare))
  expect_true(S7::S7_inherits(square, MxS7HandShape))
  expect_equal(hand_square_area(square), 9)
  # The parent's method and dynamic property, written in R, reach the Rust
  # subclass.
  expect_equal(mx_hand_shape_kind(square), "hand-written shape")
  expect_equal(square@family, "shape")
  expect_identical(square@tags, character())
  expect_identical(square@label, "shape")
  expect_type(square@state, "environment")

  # A returned `Self` goes through the constructor's `.ptr` branch.
  bigger <- hand_square_scaled(square, 2)
  expect_true(S7::S7_inherits(bigger, MxS7HandShape))
  expect_equal(hand_square_area(bigger), 36)
  expect_identical(bigger@label, "shape")
  expect_false(identical(square@state, bigger@state))

  # S7 still refuses to construct the abstract parent itself.
  expect_error(MxS7HandShape(), "abstract")
})

test_that("a generated S7 subclass supplies required parent arguments (#2387)", {
  x <- MxS7Tagged()
  expect_true(S7::S7_inherits(x, MxS7HandTag))
  expect_identical(x@label, "child")
  expect_type(x@.ptr, "externalptr")
  expect_identical(x@source, x@.ptr)

  # A returned Self enters through .ptr, with a different Rust allocation.
  y <- copy_tagged(x)
  expect_true(S7::S7_inherits(y, MxS7HandTag))
  expect_identical(y@label, "child")
  expect_false(identical(x@.ptr, y@.ptr))
  expect_identical(y@source, y@.ptr)
})

# =============================================================================
# R6 Inheritance tests
# =============================================================================

test_that("R6Animal base class works independently", {
  cat <- R6Animal$new("Whiskers", "meow")
  expect_equal(cat$name(), "Whiskers")
  expect_equal(cat$speak(1L), "Whiskers says meow")
})

test_that("R6 single inheritance works", {
  dog <- R6Dog$new("Labrador")
  expect_equal(dog$breed(), "Labrador")
  expect_equal(dog$fetch(), "Labrador fetches the ball!")
  # Inherited method from parent should NOT be accessible via .ptr
  # (R6 inherit only affects R-level class hierarchy)
  expect_true(inherits(dog, "R6Dog"))
})

test_that("R6 multi-level inheritance chain works", {
  goldie <- R6GoldenRetriever$new("Alice")
  expect_equal(goldie$owner(), "Alice")
  expect_true(inherits(goldie, "R6GoldenRetriever"))
  # R6 inheritance chain
  expect_true(inherits(goldie, "R6Dog"))
  expect_true(inherits(goldie, "R6Animal"))
})

# =============================================================================
# R6 Portable flag test
# =============================================================================

test_that("R6 non-portable class works", {
  np <- R6NonPortable$new(42L)
  expect_equal(np$get_value(), 42L)
  # Non-portable classes can access self$... directly (R6 feature)
  expect_true(inherits(np, "R6NonPortable"))
})

# =============================================================================
# class = "Override" resolution — placeholder → R class name
# =============================================================================

test_that("S7 class = 'Shape' override is reflected in the wrapper file", {
  skip_if_not_installed("S7")

  # The parent type S7OverrideShape has class = "Shape".
  # S7OverrideCircle has s7(parent = "S7OverrideShape").
  # After placeholder resolution, the generated wrapper must say
  # `parent = Shape` (not `parent = S7OverrideShape`).

  wrapper_path <- system.file("../R/miniextendr-wrappers.R", package = "miniextendr")
  if (!nzchar(wrapper_path)) {
    wrapper_path <- file.path(find.package("miniextendr"), "..", "..", "rpkg", "R", "miniextendr-wrappers.R")
  }

  # The wrappers file must not contain any unresolved placeholders. It exists
  # only in a source tree (load_all); a tarball check runs without it.
  skip_if_not(file.exists(wrapper_path), "needs the generated wrappers of a source tree")
  wrapper_content <- readLines(wrapper_path, warn = FALSE)
  placeholder_lines <- grep("\\.__MX_CLASS_REF_", wrapper_content, value = TRUE)
  expect_length(placeholder_lines, 0L)
})

test_that("S7OverrideCircle parent is resolved to 'Shape'", {
  skip_if_not_installed("S7")

  # S7OverrideCircle parent should be the `Shape` class (overridden name),
  # not `S7OverrideShape` (the Rust type name).
  circ <- S7OverrideCircle(2.5)
  expect_equal(override_radius(circ), 2.5)

  # S7 should recognise S7OverrideCircle as inheriting from Shape
  expect_true(S7::S7_inherits(circ, Shape))
})

test_that("S7OverrideShape constructor works with overridden class name", {
  skip_if_not_installed("S7")

  s <- Shape("rectangle")
  expect_equal(shape_kind(s), "rectangle")
  expect_true(S7::S7_inherits(s, Shape))
})


test_that("R6 active setters honour markers and options on direct binding calls", {
  obj <- R6Temperature$new(0)
  for (case in list(list("celsius", 0, FALSE),
                   list("fahrenheit", 32, TRUE),
                   list("kelvin", 273.15, TRUE))) {
    setter <- activeBindingFunction(case[[1]], obj)
    result <- withVisible(setter(case[[2]]))
    expect_identical(result$value, obj)
    expect_identical(result$visible, case[[3]])
  }
  expect_true(withVisible(obj$set_fahrenheit(212))$visible)
  expect_equal(obj$celsius, 100)
  expect_false(withVisible(obj$fahrenheit <- 32)$visible)
  expect_equal(obj$celsius, 0)
  setter <- activeBindingFunction("kelvin", obj)
  expect_error(setter(-1), "kelvin must be non-negative", fixed = TRUE)
  expect_equal(obj$celsius, 0)
})
