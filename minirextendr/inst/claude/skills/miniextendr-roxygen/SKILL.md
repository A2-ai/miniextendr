---
name: miniextendr-roxygen
description: Use when writing R help in Rust `///` comments for `#[miniextendr]` functions or class methods, or when generated wrappers, NAMESPACE, Rd pages or examples differ from the source.
---

# Write R help in Rust

The macro reads `///` first. The wrapper writer combines related blocks.
Only then does roxygen2 read `R/*-wrappers.R`. If a tag is already missing
there, running roxygen2 again cannot recover it.

## Document the R call

```rust
/// @title Double a number
/// @description Multiply a single number by two.
/// @param x A numeric scalar.
/// @return A numeric scalar equal to twice `x`.
/// @examples
/// scale_it(1)
#[miniextendr]
pub fn scale_it(x: f64) -> f64 {
    x * 2.0
}
```

- Give a standalone function an explicit `@title`. Unlike the first line of
  an R roxygen block, leading Rust prose becomes the description, not the
  title. Without `@title` the page can be titled just `scale_it`.
- With roxygen markdown enabled, put R links such as `[sum()]` in explicit
  tags like `@description`. Links in leading prose can be stripped as
  Rust links. Check `roxygen_prose_links` in the crate's `Cargo.toml`.
- Match `@param` names to the generated R formals, including renamed
  arguments and `...`. Replace `(no documentation available)` by writing
  the missing documentation in the source, never in the generated file.
- Describe the R result in `@return` or `@returns`, including visibility
  and side effects. Write runnable R under `@examples`, not a Rust doctest.
  Keep the entire `@examplesIf` condition on its first line. roxygen2
  parses that line alone and drops the example if the condition is invalid.
- Wrap prose, not arbitrary directives. Keep `@inheritDotParams` on one
  line. For long imports, repeat the full tag rather than relying on a
  continuation. Check every name in `NAMESPACE`: an attached dependency
  can mask a missing import when you try the example interactively.

## Choose a page and check registration separately

- A public standalone `#[miniextendr(s3(...))]` method can get a title and
  parameter tags even when you wrote only `/// @export`. A bare `#' @export`
  in hand-written R is not a reliable model for the generated block.
- For a method of a base generic that should register without a help page,
  use both `/// @noRd` and `/// @export` on separate lines. `@noRd` alone
  suppresses automatic export. For delayed registration keep the qualified
  `@exportS3Method` instead of adding an eager export.
- Use `@rdname topic` to share help. Check each alias, usage and distinct
  return on the combined page. One set of examples can cover several calls.
- For a private implementation, `#[miniextendr(noexport)]` suppresses help.
  `#[miniextendr(internal)]` can still produce an internal help page.

## Check class methods by name

- Document the constructor and methods on their own Rust functions. A
  class page can have Value and Examples even if one method's contribution
  is missing. Compare each authored example with the rendered calls.
- For instance methods use `@rdname` rather than `@describeIn` on Env,
  S4 and S7. Keep R6 public methods on the class page. For separate S3 and
  S7 topics, check the generated usage for `x` or `.mx_self` and `...`.
  Document these on the owning topic if missing.
- Prefer explicit `@param` on R6 methods. Even a hand-written R6 method can
  fail to pick up `@inheritParams`. Inspect the method's Arguments section.
- An R6 trait call takes an explicit object: `Type$Trait$method(obj, arg)`.
  Do not assume the Env bound form `obj$Trait$method(arg)` works there.
- If a method has no usage, do not add detached top-level `@param` entries.
  Explain its arguments in method-specific `@details`. If a class wrapper
  cannot carry the text, a hand-written R block on `NULL` with `@name Type`
  and `@rdname Type` can supplement that page. Check for duplicate content
  after regenerating, especially after framework upgrades.

## Verify the generated help

1. Follow the project's wrapper-first documentation command. In a standalone
   package with devtools available, run this from the package root:

   ```r
   minirextendr::miniextendr_build(install = FALSE)
   tools::checkDocFiles(dir = ".")
   tools::codoc(dir = ".")
   ```

2. Compare the Rust source with its block in `R/*-wrappers.R` and the
   imports, exports and S3 registrations in `NAMESPACE`. Never edit those
   outputs or `man/*.Rd`. If the wrapper is correct, compare its block to
   a minimal hand-written R control to isolate roxygen2 behavior.
3. Find the page by `\alias`, not filename alone. Check the actual text in
   Arguments, Value and Examples, including nested R6 method sections.
   `tools::Rd2ex("man/scale_it.Rd")` extracts code but does not execute it.
4. Install or load fresh public bindings, not a stale installed copy.
   Run the examples and check their results. For S3, verify registration
   with `getS3method()` and call the generic. For imports, check
   `getNamespaceImports()` with the dependency off the search path.
