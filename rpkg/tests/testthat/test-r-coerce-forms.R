# The two forms of an as.<class>() method: `#[miniextendr(as = "...")]` on a
# method of the class, and `#[miniextendr] impl RCoerce* for T` (#3016).
#
# Fixtures in src/rust/r_coerce_form_tests.rs: per class system `CoerceAttr*`
# uses the attribute and `CoerceTrait*` the traits, with the same bodies.

ns <- asNamespace("miniextendr")
methods <- getNamespaceInfo(ns, "S3methods")
methods <- data.frame(generic = unlist(methods[, 1]), class = unlist(methods[, 2]))

forms <- list(
  s3 = list(attr = new_coerceattrs3, trait = new_coercetraits3),
  env = list(attr = CoerceAttrEnv$new, trait = CoerceTraitEnv$new),
  r6 = list(attr = CoerceAttrR6$new, trait = CoerceTraitR6$new),
  s4 = list(attr = CoerceAttrS4, trait = CoerceTraitS4),
  s7 = list(attr = CoerceAttrS7, trait = CoerceTraitS7)
)

# The class is in the call too: `as.double.CoerceAttrS3(x)`.
raised <- function(expr, class) {
  err <- tryCatch(expr, error = identity)
  call <- gsub(class, "<class>", deparse(conditionCall(err)), fixed = TRUE)
  list(message = conditionMessage(err), class = class(err), call = call)
}
suffixes <- c(s3 = "S3", env = "Env", r6 = "R6", s4 = "S4", s7 = "S7")

for (system in names(forms)) {
  test_that(paste0(system, ": base R's generics reach the method of both forms"), {
    for (new in forms[[system]]) {
      x <- new("Ada", 36L)
      expect_identical(as.character(x), "Ada (36)")
      # as.numeric() dispatches as as.double().
      expect_identical(as.numeric(x), 36)
      expect_identical(as.double(x), 36)
    }
  })

  test_that(paste0(system, ": both forms raise the same error"), {
    x <- forms[[system]]$attr("Ada", -1L)
    from_attribute <- raised(as.double(x), paste0("CoerceAttr", suffixes[[system]]))
    expect_identical(from_attribute$message, "invalid data: -1 is not an age")
    x <- forms[[system]]$trait("Ada", -1L)
    from_trait <- raised(as.double(x), paste0("CoerceTrait", suffixes[[system]]))
    expect_identical(from_trait, from_attribute)
  })

  test_that(paste0(system, ": both forms write the same R function"), {
    for (generic in c("as.character", "as.double")) {
      text <- function(form) {
        f <- get(paste0(generic, ".Coerce", form, suffixes[[system]]), envir = ns)
        # On one line: the length of the routine's name moves the line breaks.
        text <- paste(trimws(deparse(f)), collapse = " ")
        gsub("C_miniextendr_[A-Za-z0-9_]+", "routine", text)
      }
      expect_match(text("Attr"), ".Call(routine, .call = sys.call(), x)", fixed = TRUE)
      expect_identical(text("Trait"), text("Attr"))
    }
  })
}

test_that("both forms are the class's S3 methods", {
  registered <- function(class) sort(methods$generic[methods$class == class])
  for (class in c("CoerceAttrS3", "CoerceAttrEnv", "CoerceAttrR6", "CoerceAttrS4")) {
    expect_true(all(c("as.character", "as.double") %in% registered(class)), info = class)
    expect_true(
      all(c("as.character", "as.double") %in% registered(sub("Attr", "Trait", class))),
      info = class
    )
  }
  # The class attribute of an S7 object has the package in it.
  for (class in c("miniextendr::CoerceAttrS7", "miniextendr::CoerceTraitS7")) {
    expect_true(all(c("as.character", "as.double") %in% registered(class)), info = class)
  }
})

test_that("only the attribute's method is an ordinary method too", {
  expect_true(is.function(CoerceAttrR6$new("Ada", 36L)$coerced_text))
  expect_null(CoerceTraitR6$new("Ada", 36L)$as_character)
})

test_that("an S7 subclass inherits a conversion, and its own wins", {
  parent <- CoerceAttrS7("Ada", 36L)
  child_class <- S7::new_class("CoerceWrittenInR", parent = CoerceAttrS7, package = "miniextendr")
  child <- child_class(.ptr = parent@.ptr)
  expect_identical(
    class(child)[1:2],
    c("miniextendr::CoerceWrittenInR", "miniextendr::CoerceAttrS7")
  )
  expect_identical(as.character(child), "Ada (36)")
  expect_identical(as.double(child), 36)

  own <- CoerceChildS7("Lovelace School")
  expect_true(S7::S7_inherits(own, CoerceAttrS7))
  expect_identical(as.character(own), "pupil of Lovelace School")
})

test_that("a renamed class has its methods under its R name", {
  x <- CoerceRenamedClass(3L)
  expect_identical(as.character(x), "3 days")
  expect_identical(as.integer(x), 3L)
  expect_false(exists("as.integer.CoerceRenamed", envir = ns, inherits = FALSE))
})

test_that("noexport keeps the methods of a class, or one of them, to the package", {
  expect_false(any(grepl("CoerceHiddenS7", methods$class)))
  x <- CoerceHiddenS7(3L)
  expect_error(as.character(x), "cannot coerce")
  expect_identical(as.character.CoerceHiddenS7(x), "3 days")
  expect_identical(as.integer.CoerceHiddenS7(x), 3L)

  expect_false("as.logical" %in% methods$generic[methods$class == "CoerceTraitS3"])
  expect_true(as.logical.CoerceTraitS3(new_coercetraits3("Ada", 36L)))
})

test_that("the impl can be in another module than the class", {
  x <- CoerceGated$new(3L)
  expect_identical(as.integer(x), 3L)
  # The trait's Result behind an alias still raises its error.
  expect_error(as.integer(CoerceGated$new(-1L)), "^no days$")
  expect_identical(as.list(CoerceTraitR6$new("Ada", 36L)), list("Ada"))
})

test_that("the traits work in Rust for both forms", {
  expect_identical(
    coerce_forms_in_rust(new_coerceattrs3("Ada", 36L), new_coercetraits3("Eve", 1L)),
    c("Ada (36)", "Eve (1)")
  )
})
