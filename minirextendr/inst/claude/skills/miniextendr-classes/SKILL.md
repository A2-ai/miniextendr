---
name: miniextendr-classes
description: Use when exposing a Rust struct as an R class in a miniextendr package — choosing between R6, S3, S4, S7, Env, or vctrs; writing `#[miniextendr]` impl blocks; constructors, methods, properties/active bindings; trait methods callable from R; or debugging class dispatch ("could not find method", vctrs errors, S7 parent errors).
---

# Exposing Rust structs as R classes

Annotate an `impl` block with `#[miniextendr(...)]` and the framework
generates the complete R class — constructor, methods, documentation — backed
by your Rust struct held as an external pointer. You write Rust; the R side
is generated into `R/<pkg>-wrappers.R` on every build.

## Choosing a class system

| System | Attribute | R usage | Reach for it when |
|---|---|---|---|
| **Env** | `#[miniextendr]` | `Type$new(...)`, `obj$method()` | simplest wrapper, zero R dependencies |
| **R6** | `#[miniextendr(r6)]` | `Type$new(...)`, `obj$method()` | reference semantics, active bindings, private methods, chaining |
| **S3** | `#[miniextendr(s3)]` | `new_type(...)`, `generic(obj)` | idiomatic R generics, broad ecosystem interop |
| **S4** | `#[miniextendr(s4)]` | `Type(...)`, `setMethod` dispatch | formal/multiple dispatch, S4-heavy codebases |
| **S7** | `#[miniextendr(s7)]` | `Type(...)`, `method(obj)` | modern OOP, declared properties, inheritance |
| **vctrs** | `#[miniextendr(vctrs)]` | `new_type(...)` vectors | tidyverse-compatible vector/record types |

Default to **R6** for stateful objects and **S3** for lightweight
generic-style APIs. R6/S7/vctrs add the corresponding R package to your
`DESCRIPTION` — `minirextendr::use_r6()` / `use_s7()` / `use_vctrs()` /
`use_s4()` set that up.

**S7 packages need `S7::methods_register()` in `.onLoad()`.** S7 records
methods for generics owned by other packages (base operators such as `[` and
`[[`, base generics such as `format()`, `s7(generic = "pkg::name")`) at build
time, and only that call registers them in a new session. Without it,
`obj[i]` works right after install and fails with "S7 objects are not
subsettable" in the next session. `minirextendr::use_s7()` writes the hook to a
`zzz.R` file in the package's R directory, or names the line to add when the
package already has an `.onLoad()`; `minirextendr::miniextendr_doctor()` warns when it is missing.
The generated S7 code needs **S7 1.0.0 or later** (a subclass constructor
passes an instance of its parent class to `S7::new_object()`): `use_s7()`
requires `S7 (>= 1.0.0)` in `Imports`, and the doctor warns about an older
requirement.

## A complete R6 example

<!-- docs-examples-check: counter -->
```rust
use miniextendr_api::{miniextendr, ExternalPtr};

#[derive(ExternalPtr)]
pub struct Counter {
    value: i32,
}

#[miniextendr(r6)]
impl Counter {
    /// Create a new counter.
    pub fn new(start: i32) -> Self {
        Counter { value: start }
    }

    /// Increment and return self for chaining.
    pub fn increment(&mut self) {
        self.value += 1;
    }

    pub fn get(&self) -> i32 {
        self.value
    }
}
```

After `minirextendr::miniextendr_build()`:

```r
c <- Counter$new(10L)
c$increment()$increment()   # `()` methods hand back the object → chainable
c$get()
#> [1] 12
```

### Builders and S3 methods for an R6 class

For a builder called `counter()`, give the builder an explicit
`#' @rdname counter-builder`. Otherwise `counter.Rd` and `Counter.Rd`
can overwrite each other on a case-insensitive filesystem. Check that
both `?counter` and `?Counter` work in the installed package.

Use a standalone S3 method when an R generic needs to reach the Rust
implementation. The method can borrow the same instance as `$get()`.

<!-- docs-examples-check: counter -->
```rust
/// Format a counter.
/// @param x A counter.
/// @param ... Unused.
#[miniextendr(s3(generic = "format", class = "Counter"))]
pub fn format_counter(x: &Counter, _dots: ...) -> String {
    format!("Counter({})", x.get())
}
```

For choices on an impl method, use a method attribute such as
`#[miniextendr(choices(mode = "fast, slow"))]`. For an ordinary default
use `#[miniextendr(defaults(size = "10L"))]`. Check the generated constructor
or method formals before adding a second layer of defaults in R.

## How receivers map

| Rust receiver | Becomes |
|---|---|
| `&self` | instance method (read-only) |
| `&mut self` | instance method (mutating; a `()` return hands back the object, visibly) |
| no receiver, returns `Self` or `ExternalPtr<Self>` | constructor (`new`) or static factory |
| no receiver, other return | static method: `Type$method()` / `Type_method()` |

Objects as other arguments: `&T` / `&mut T` borrow one for the call, and
`Vec<&T>` / `Vec<&mut T>` borrow every element of an R `list()` of them. The
same object twice where one borrow is mutable raises an error of class
`miniextendr_borrow_conflict`; take `Vec<ExternalPtr<T>>` and `borrow_mut()`
one element at a time for a list that may repeat an object.

The constructor is the method marked `#[miniextendr(r6(constructor))]` (spelled
with the class system), else a receiver-less `new` returning `Self` or
`ExternalPtr<Self>`, else the type's one receiver-less method returning bare
`Self` whatever its name. The others are static factories. Several
such methods and no `new` or marker is an error: mark one. A constructor not
named `new` keeps its own name as a static method too (`Type$from_value()`
next to `Type$new()`). A type with no such method (its factories return
`Result<Self, E>` or `Option<Self>`) has no constructor: R6's `Type$new()` and
S7's `Type()` raise an error without a `.ptr`, and env, S3, S4 and vctrs
define none (no `Type$new`, `new_type()` or `Type()`), so a package can write
its own. The build warns (MXL121) when nothing returns the type at all.

A type's methods can be split over several `impl` blocks: they are merged into
one class. Keep the constructor in one block, and repeat the class options
(`#[miniextendr(r6)]`, `class = "..."`, `internal`, `@noRd`, ...) on every
block. Each block's doc comment adds to the class docs, the constructor's block
first; give the class one `@title`, and put `@name` / `@rdname` on the
constructor's block. The install stops with an error naming the blocks
otherwise.

## What the generated code already handles (don't re-do it)

- **Constructor error propagation**: a `panic!` in `new()` becomes a proper R
  error. The generated constructors validate the low-level result before
  wrapping it — if you hand-write an R constructor around a `.Call`, you lose
  that guard and a panicking constructor silently yields a corrupt object.
  Prefer the generated constructors.
- **S7 parent ordering**: parent classes are emitted before children in the
  wrappers file automatically. A parent written by hand in R
  (`s7(parent = "Shape")`, `Shape <- S7::new_class("Shape", abstract = TRUE)`)
  must be in a file R sources before the wrappers file: without a `Collate`
  field, R sources the files in name order. A parent constructor that takes
  `.ptr` or runs with no arguments initializes its stored properties. An
  abstract parent with only dynamic getters needs no constructor call.
  For required arguments, use
  `s7(parent = "pkg::Base", parent_args = "label = 'child', source = .ptr")`.
  Supply the full R argument list, using `.ptr` to refer to the new pointer.
  The same expressions run when wrapping a returned `Self`, so the child's
  constructor formals are unavailable.
- **vctrs load order**: the generated `@importFrom vctrs ...` lines in
  NAMESPACE force the vctrs DLL to load first. If vctrs dispatch fails,
  check those lines survived your last `document()` run.
- **Method documentation**: `///` doc comments with `@param`/`@return` flow
  into `man/` per method.

## Per-system notes

- **Env**: methods are functions in an environment; `obj$method()` works via
  a generated `$` S3 method that binds the object as `.mx_self`, so method
  arguments may be named `self` or `x` (`_self` in Rust). No dependencies;
  not a formal class system (no inheritance).
- **R6 extras**: `#[miniextendr(r6(private))]` for private methods,
  `#[miniextendr(r6(prop = "name"))]` for active bindings (computed
  properties), `r6(finalize)` for a GC destructor, `r6(deep_clone)` for
  custom clone logic.
- **S3**: constructor is `new_<type>()` (lowercase); each instance method
  gets a generic with a guard so it won't clobber a generic already defined
  by another package.
- **S4**: the struct is held in a single `ptr` slot; generics/methods are
  registered via `methods::setGeneric`/`setMethod`. Don't name Rust methods
  `s4_*` — the generator prefixes `s4_` itself, and the macro refuses a name
  that would become `s4_s4_*`.
- **Existing S3/S4 generics**: `s3(generic = "summary")` or
  `s4(generic = "show", no_dots)` adds a method to a generic another package
  owns instead of defining a new one. The wrapper takes the generic's first
  argument as the receiver (`object` here) for R's own generics; for another
  package's, name it with `receiver = "..."` unless it is `x`.
- **S7**: properties come from `#[miniextendr(s7(getter))]` /
  `s7(setter)` / `s7(validate)` methods; multiple dispatch via
  `s7(dispatch = "x,y")`.
- **vctrs**: constructor wraps `vctrs::new_vctr()` / `new_rcrd()` /
  `new_list_of()`. Constructors must return the vector payload (such as
  `Vec<f64>`). The impl block supports only static methods.

## Traits callable from R

Annotate the trait and each impl:

<!-- docs-examples-check: counter -->
```rust
#[miniextendr]
pub trait Describe {
    fn describe(&self) -> String;
}

#[miniextendr(r6)]
impl Describe for Counter {
    fn describe(&self) -> String {
        format!("Counter at {}", self.value)
    }
}
```

A trait impl does not inherit the type's class system: a bare
`#[miniextendr]` is env, so name the system of the type's own impl block
(`r6` for the `Counter` above), or use `s3`, which works with every class
system. The wrapper writer reports both source locations on a mismatch during installation. For an env class, R gets
dual calling forms: `Counter$Describe$describe(obj)` and
`obj$Describe$describe()`. This is how you share one method surface across
several Rust types.

## Conversions with `as.<class>()`

`as.character(x)`, `as.data.frame(x)` and the like have two forms that write
the same R method. Use one of them per target:

```rust
#[miniextendr(r6)]
impl Counter {
    /// The count as text.
    #[miniextendr(as = "character")]
    pub fn text(&self) -> String {
        self.value.to_string()
    }
}

#[miniextendr]
impl RCoerceInteger for Counter {
    /// The count.
    fn as_integer(&self) -> Result<i32, RCoerceError> {
        Ok(self.value)
    }
}
```

- The trait form can be in any module and takes a plain `#[miniextendr]` for
  every class system. It writes the S3 method only. The attribute's method is
  an ordinary method of the class too (`counter$text()`).
- The trait's method takes `&self` alone and returns `Result<T, RCoerceError>`.
  Use the attribute for further R arguments or another return type.
- Targets: `data.frame`, `list`, `character`, `numeric` (also `double`),
  `integer`, `logical`, `matrix`, `array`, `vector`, `Date`, `POSIXct`,
  `complex`, `raw`, `environment`, `function`, `ts`, `tibble`, `data.table`,
  with the traits `RCoerceDataFrame`, `RCoerceList`, ... in the prelude.
- The methods for `tibble` and `data.table` register when that package loads.
  Add it to `Suggests` or `Imports` if the method uses it.
- vctrs classes have neither form: write `vctrs::vec_cast()` methods.

## Export control

- Default: class and methods are exported.
- `#[miniextendr(internal)]` — not exported; documented with
  `@keywords internal` (hidden from the docs index, still found by `?name`).
- `#[miniextendr(noexport)]` — not exported and not documented. Combining
  it with `internal` is a compile error.

## Pitfalls

- **Editing `R/<pkg>-wrappers.R`** — regenerated on every build; all edits
  lost. Change the Rust and rebuild.
- **Forgetting the rebuild**: class shape changes (new method, renamed
  property) need `minirextendr::miniextendr_build()`, which regenerates the
  wrappers, refreshes NAMESPACE and `man/`, then installs.
- **Holding references across mutations**: the R object is a pointer to the
  Rust value. `obj2 <- obj` aliases the same Rust state in every class system
  (external-pointer semantics), even in "value-semantics" systems like S4/S7.
  Provide an explicit `clone`/copy method if callers need independent copies.
- **Panics in methods** become R errors — fine and intended. But a panic
  mid-mutation leaves the Rust struct in whatever state it reached; design
  mutating methods to validate before mutating.

Full manual (class systems chapter): https://a2-ai.github.io/miniextendr
