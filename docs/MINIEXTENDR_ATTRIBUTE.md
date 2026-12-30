# `#[miniextendr]` Attribute Reference

Complete reference for `#[miniextendr]` on every Rust item type.

## Dispatch Overview

`#[miniextendr]` adapts its behavior based on the item it's applied to:

| Item | Default Behavior | Example |
|------|-----------------|---------|
| `fn` | Generate C wrapper + R wrapper | `#[miniextendr] pub fn add(x: i32, y: i32) -> i32` |
| `impl` (inherent) | Env-class methods | `#[miniextendr] impl Counter { ... }` |
| `impl Trait for Type` | Trait ABI shims | `#[miniextendr(s3)] impl Display for Counter { ... }` |
| `trait` | Vtable + ABI generation | `#[miniextendr] pub trait Counter { ... }` |
| `struct` (any field count) | ExternalPtr | `#[miniextendr] struct Point { x: f64, y: f64 }` |
| fieldless `enum` | RFactor | `#[miniextendr] #[derive(Copy, Clone)] enum Color { Red, Green, Blue }` |

---

## Functions

```rust
#[miniextendr]
pub fn greet(name: String) -> String {
    format!("Hello, {}!", name)
}
```

Generates:
- C wrapper (`C_mypkg_greet` — prefixed with your crate's name for webR cross-package uniqueness, see `docs/WEBR.md`) handling SEXP conversion
- R wrapper (`greet <- function(name) { .Call(C_mypkg_greet, name) }`)
- `pub` functions get an automatic export by default. A documented private
  function keeps its help page. See [Function exports and help](VISIBILITY.md#function-exports-and-help).
- Each function documents its own page, `man/greet.Rd`, as in roxygen2; a
  block without a `@title` is titled with the function name. Grouping is
  opt-in: `@rdname topic` puts the function on `topic`'s page (give the
  functions of `zero_copy_tests.rs` `@rdname zero_copy_tests` to share
  `zero_copy_tests.Rd`), and `@describeIn` / `@name` work as in roxygen2
  (#1289).
- Each parameter the doc comment does not document gets a generated `@param`
  line (`(no documentation available)`, or the choice list of a `choices` /
  `match_arg` parameter), except in a block with `@describeIn`,
  `@inheritParams`, or an `@rdname` naming another page than its own or its
  file-stem page: there the page it joins, or the topic it inherits from,
  documents the arguments. On a file-stem page (`@rdname <file stem>`) the
  line is kept only when no function on the page documents that argument. A
  block that joins another topic also gets `@order NaN`, so that topic's own
  block names and titles the page whatever the R file order. See
  [Documentation pages for standalone methods](S3_METHODS.md#documentation-pages-for-standalone-methods)
  and [Parameters on shared pages](S3_METHODS.md#parameters-on-shared-pages).

### Async functions and methods

With the [`tokio` feature](FEATURES.md#tokio), write `#[miniextendr]` on
an `async fn` or its inherent `impl` block. The C wrapper drives the future
before applying any return markers, class wrapping or error conversion.
The same Rust function can be awaited directly from Rust. R receives the
completed value. See [Async calls](THREADS.md#async-calls) for interrupt
and borrowing rules.

### Doc comments to roxygen

The `///` comment is read line by line into the wrapper's `#'` block:

- Text before the first `@tag` line is leading prose. It becomes
  `@description` unless the comment has one, with its lines, blank lines and
  indentation, so a markdown list or a fenced block renders as one. Rustdoc
  intra-doc links (`` [`Foo`] ``) lose their brackets, outside code, and so
  does a roxygen2 link such as `[other_fn()]`, unless the crate sets
  `roxygen_prose_links = "keep"` ([below](#links-in-leading-prose)). A link
  that only rustdoc can resolve, such as `[crate::Foo]`, loses them under
  either setting and in tag text too
  ([rustdoc-only links](#rustdoc-only-links)).
- A tag runs from its `@tag` line to the next one.
- A multi-line tag (`@description`, `@details`, `@param`, `@return`,
  `@examples`, `@examplesIf`, `@eval`, `@templateVar`, `@section`, ...)
  keeps its line breaks, so a `#` comment in R code ends at the newline.
  Blank lines start a new paragraph or leave a blank line in an example.
  Continuation lines keep their indentation, less the one space after `///`.
  Trailing blank lines are dropped.
- roxygen2 markdown reads a continuation indented 4 or more spaces after a
  blank line as a code block, as rustdoc does.
- `@title`, `@keywords`, `@concept` and `@aliases` fold a wrapped line onto
  one line.
- To wrap `/// @importFrom stats median`, indent the remaining names on
  the next line, for example `///   sd mad`. The same rule applies to
  `@importClassesFrom` and `@importMethodsFrom`. A blank line, a line no
  further indented than the tag or a new tag ends the list.
- A single-line tag (`@export`, `@noRd`, `@rdname topic`, ...) ends at its
  line. The lines after it, up to the next tag, stay in rustdoc only.
- rustdoc keeps the leading prose and those rustdoc-only lines, and drops
  every tag with its text.

```rust
/// @description First paragraph.
///
/// Second paragraph.
/// @examples
/// x <- c(1, 2) |>
///   sum()
```

gives `#' @description First paragraph.`, `#'`, `#' Second paragraph.`,
`#' @examples`, `#' x <- c(1, 2) |>`, `#'   sum()`.

#### Links in leading prose

rustdoc and roxygen2 (markdown on) share the `[...]` link syntax:
`[other_fn()]`, `[pkg::fn()]` and `[Topic]` are intra-doc links to Rust items
for `cargo doc` and `\link{}`s to R help topics for roxygen2. rustdoc resolves
`[other_fn()]` to an in-scope Rust fn and warns
`rustdoc::broken_intra_doc_links` when there is none, so the text cannot tell
which reader it was written for. By default leading prose is taken as written
for rustdoc: its links lose their brackets (`[other_fn()]` becomes
`other_fn()`, `` [`Foo`][crate::Foo] `` becomes `` `Foo` ``), so roxygen2 never
tries to resolve a Rust item as an R topic. Markdown links `[text](url)`, code
spans and fenced blocks are left alone, except rustdoc's inline form
`[text](crate::x)` (see [rustdoc-only links](#rustdoc-only-links)). The text
of an explicit tag (`@description`, `@details`, `@param`, ...) keeps its
links, except the [rustdoc-only](#rustdoc-only-links) ones.

When the crate leaves `roxygen_prose_links` unset, the build-time lint
MXL206 points out each bare `[name()]` or `[pkg::name()]` that loses its link
as leading prose becomes `@description`. To keep the links for one item, put
its prose under an explicit `@description`. If these links are meant for
rustdoc, set `"strip"` explicitly to silence the note.

To keep the links throughout the crate, set `"keep"` in `Cargo.toml`.

```toml
[package.metadata.miniextendr]
roxygen_prose_links = "keep"    # or "strip", the default
```

Leading prose then keeps its links, like an explicit `@description`:

```rust
/// `summary()`: 50 unless [set_threshold()] set another; see [stats::median()].
/// @param x An object.
#[miniextendr(s3(generic = "summary", class = "thing"))]
fn summary_thing(x: List) -> List { /* ... */ }
```

renders `\code{\link[=set_threshold]{set_threshold()}}` and
`\code{\link[stats:median]{stats::median()}}` in the Rd. Every link in the
crate's leading prose but the [rustdoc-only](#rustdoc-only-links) ones is then
roxygen2's to resolve, so a rustdoc link written in one of roxygen2's own
forms (`` [`RustType`] ``, `` [`Type::method`] ``) is a roxygen2 warning there
("could not resolve link", "refers to un-installed package"). Give it a
rustdoc-only target or move it to a rustdoc-only line (both below). The key
must be `"strip"` or `"keep"`, set once. Anything else is a compile error
(see [MACRO_ERRORS.md](MACRO_ERRORS.md)).

A block that renders no help page (`noexport`, or an
explicit `@noRd`; on an impl block, its methods too) keeps no links whatever
the setting: every link in its leading prose and in its non-code tag text loses
its brackets, since none could render and roxygen2 would still try to resolve
each one (rustdoc keeps them).

#### Rustdoc-only links

roxygen2 reads a link target `pkg::topic` as a link into the R package `pkg`,
everything before the last `::`. When `pkg` is a Rust path root or cannot be
an R package name, no R package can resolve the link, so it was written for
rustdoc. Such a link loses its brackets wherever it is: in leading prose under
either `roxygen_prose_links` setting, and in the text of every explicit tag
except the code ones (`@examples`, `@examplesIf`, `@usage`, `@eval`,
`@evalRd`, `@evalNamespace`, `@rawRd`, `@rawNamespace`). The target, bracketed
(with or without backticks), after `[text]`, or in rustdoc's inline form
`[text](target)`, is rustdoc-only when its `pkg` part is:

- `crate`, `self` or `Self`;
- not a valid R package name (ASCII letters, digits and `.`, at least two
  characters, starting with a letter and not ending in `.`): a path with two
  or more `::` (`a::b::c`), or a module with a `_` (`my_mod::f()`).

| Written | roxygen2 gets |
|---|---|
| `` [`crate::Foo`] `` | `` `crate::Foo` `` |
| `[Self::new()]` | `Self::new()` |
| `[the registry][crate::registry]` | `the registry` |
| `` [`Sources::prepare`][crate::Sources::prepare] `` | `` `Sources::prepare` `` |
| `` [`a::b::c`] ``, `[my_mod::f()]` | `` `a::b::c` ``, `my_mod::f()` |
| `[text](crate::x)`, `` [`Foo`](crate::Foo) ``, `[new](Self::new())` | `text`, `` `Foo` ``, `new` |

Everything else stays as written outside the default `"strip"` prose, because
roxygen2 may read it as its own link: `[fn()]`, `[pkg::fn()]`, `[topic]`,
`` [`topic`] ``, `` [`pkg::topic`] ``, `[text][topic]`. That includes
`` [`Type::method`] `` and `[Type::method]`, since R package names can be
capitalised (`R6`, `S7`, `Matrix`), and `[super::x]`, since `super` is a CRAN
package. Code spans and fenced blocks are never rewritten.

An inline link `[text](target)` loses its link when the target is a Rust path:
identifiers joined by at least one `::`, with an optional `()` or `!` suffix
and an optional rustdoc disambiguator prefix (`fn@`, `struct@`, `enum@`,
`trait@`, `macro@`, `mod@`, `type@`, `const@`, `static@`, `method@`, `field@`,
`variant@`, `union@`, `value@`, `prim@`, ...). Unlike the bracketed forms, the
root does not matter: roxygen2 never reads an inline destination as an R
topic, only as the web link `\href{crate::x}{text}` (dead, and without a
warning). Every other markdown link stays: any URL (`[text](https://a.b/c::d)`,
`[text](./x.html)`, since a `/`, `.`, `#`, `?` or lone `:` is never part of a
Rust path), and a bare `[text](Foo)`, which may be a relative URL.

| Written | roxygen2 gets |
|---|---|
| ``[`Serialize`](serde::Serialize)``, `[text](fn@crate::x)` | `` `Serialize` ``, `text` |
| `[text](Foo)` | `[text](Foo)` |

A bracketed ``[`Type::method`]`` or `[Type::method]` in tag text (or in leading
prose under `roxygen_prose_links = "keep"`) is the case the macro cannot
classify: it is a roxygen2 link into the R package `Type` when that package
exists. The lint rule MXL204 reports each `pkg::` link (outside a block that
renders no page, whose links never reach roxygen2) whose `pkg` is not the
package itself, not declared in `DESCRIPTION` (Depends, Imports, Suggests,
Enhances, LinkingTo) and not a base or recommended R package, and names the
`[text][crate::path]` rewrite below. It reads `DESCRIPTION` from
`<crate dir>/../../DESCRIPTION` and skips when there is none.

So to link a Rust item from text that reaches R without the link reaching
roxygen2, root its target at the crate: `` [`Sources::prepare`][crate::Sources::prepare] ``
is a link in rustdoc and `` `Sources::prepare` `` on the R page. Inside an
`impl`, `` [`Self::prepare`] `` does the same.

To keep a whole line out of R help, put it after a single-line tag
(`@export`, `@noRd`, `@rdname topic`, ...): the lines after such a tag, up
to the next tag, stay in rustdoc only.

```rust
/// Prepares the sources.
///
/// @export
///
/// Rust callers: see [`Sources::prepare`] and [`Prepared`].
#[miniextendr]
pub fn prepare_sources() { /* ... */ }
```

The R page gets "Prepares the sources." and rustdoc gets both paragraphs.

### `unsafe fn`

`#[miniextendr]` rejects an `unsafe fn`, at its `unsafe` keyword: the
generated wrapper's R callers cannot uphold the function's safety
preconditions. Expose a safe function that checks them and makes the unsafe
call:

```rust
/// # Safety
/// `i` must be less than `xs.len()`.
unsafe fn nth_unchecked(xs: &[i32], i: usize) -> i32 {
    unsafe { *xs.get_unchecked(i) }
}

#[miniextendr]
pub fn nth(xs: &[i32], i: i32) -> i32 {
    let i = usize::try_from(i).expect("`i` must not be negative");
    assert!(i < xs.len(), "`i` is past the end of `xs`");
    // SAFETY: `i` was checked against `xs.len()` above.
    unsafe { nth_unchecked(xs, i) }
}
```

Methods follow the same rule: an `unsafe fn` may stay in a `#[miniextendr]`
impl block or trait only when it gets no wrapper, marked
[`#[miniextendr(skip)]`](#shared-method-attributes-all-class-systems). An `unsafe trait` is accepted:
implementing it is the author's promise, and calling its methods is safe. A
raw `extern "C-unwind"` function is separate: R's `.Call()` reaches it
directly through `unsafe_<name>()`, with the `SEXP` arguments as they are,
whether or not it is marked `unsafe`.

### Function Attributes

On a standalone function, boolean flags accept explicit boolean literals.
For example, `#[miniextendr(coerce = false)]` and `#[miniextendr(no_coerce)]`
both disable function-wide coercion. Parameter and method options have their
own syntax in the tables below.

#### Visibility & Export

| Attribute | Effect |
|-----------|--------|
| `internal` | Add `@keywords internal`, suppress `@export` |
| `noexport` | Suppress automatic export and add `@noRd` to omit the help page or alias. |
| `export` | Request automatic export for a non-`pub` function. On a standalone S3 method this requests method registration. See [Function exports and help](VISIBILITY.md#function-exports-and-help). |
| `invisible` | Wrap R return in `invisible()` (same as an `Invisible<T>` return type) |
| `visible` | Force visible return (same as a `Visible<T>` return type) |
| `call = wrapper \| caller \| none` | Which call conditions are attributed to (`wrapper` and `caller` are the same as a `Call` / `CallerCall` parameter); `caller` needs `noexport` / `internal`; `none` drops the call from every condition, argument errors included. An S3 method's `wrapper` call is the generic's. See [below](#condition-call-markers-and-defaults) |
| `call_arg` | A trailing `.call = NULL` formal, exported functions included: `NULL` is the wrapper's own call, and a function composing it passes `.call = environment()`. Not with `call = caller` or `s3(...)`. See [below](#condition-call-markers-and-defaults) |
| `doc = "..."` | Custom roxygen block (replaces auto-generated) |

```rust
#[miniextendr(internal)]
pub fn helper() -> i32 { 42 }

#[miniextendr(invisible)]
pub fn set_option(key: String, value: i32) -> i32 { /* ... */ }
```

##### Return visibility: markers and defaults

Nothing is invisible unless it says so, with one carve-out: a bare function
whose R value is `NULL` (no return type, `-> ()`, `Option<()>`,
`Result<(), E>` on success) returns `invisible(NULL)`, because a side-effect
call should not print `NULL`. Everything else is visible, **including the
receiver a method hands back for chaining** (`&mut self -> ()`,
`&mut self -> &mut Self`, `self -> Self`): `obj$mutate()` prints the object
at the console, like an R function returning `self` would; `obj$a()$b()` and
`obj |> a() |> b()` keep working either way.

Two spellings change the decision and do the identical codegen: the return
type markers `Invisible<T>` / `Visible<T>` (`miniextendr_api::{Invisible,
Visible}`, transparent newtypes around the real value, `IntoR` forwards to
`T`) and the attribute `invisible` / `visible` (on a function, or on a method
as `#[miniextendr(invisible)]` / `#[miniextendr(r6(invisible))]` & co.). A
marker and an attribute that disagree are a compile error; markers are
return-position only, and `Invisible<Visible<T>>` is an error.

```rust
use miniextendr_api::{Invisible, Visible, miniextendr};

#[miniextendr]
pub fn quiet_value() -> Invisible<i32> { Invisible(42) }   // withVisible()$visible == FALSE

#[miniextendr]
pub fn loud_null() -> Visible<()> { Visible(()) }          // prints NULL

#[miniextendr(r6)]
impl Counter {
    pub fn tick(&mut self) {}                                 // chainable, prints the counter
    pub fn tick_quietly(&mut self) -> Invisible<()> { Invisible(()) } // chainable, silent
    pub fn add(&mut self, k: i32) -> Invisible<&mut Self> { self.n += k; Invisible(self) }
    pub fn copy(&self) -> Invisible<Self> { Invisible(self.clone()) } // invisible classed copy
}
```

The marker may also sit around the value of a `Result`, `Option` or
`Nullable`, which lets the body use `?`. The R function is the same:

```rust
#[miniextendr]
pub fn quiet_parse(text: String) -> Result<Invisible<i32>, std::num::ParseIntError> {
    Ok(Invisible(text.parse()?))
}
```

The marker is peeled before any other analysis, so `Invisible<Option<T>>`
converts `None` as `Option<T>` does, `Invisible<Result<T, E>>` still raises
on `Err`, and `Invisible<Self>` still wraps the handle in the class. It
describes the R function and not one value, so the `NA` or `NULL` of a `None`
is invisible in `Option<Invisible<T>>` as well. Trait
methods take the marker in the impl's signature (which must match the trait's
declaration): `fn poke(&mut self) -> Invisible<()>`.

Generated standalone sidecar setters and R6 active-binding setters return the
receiver invisibly by default. On a public sidecar field, use
`#[r_data(setter = "visible")]` or `#[r_data(setter = "invisible")]` to choose
explicitly; this can share the attribute with `prop_doc = "..."`. It controls
both the standalone setter and the class-integrated setter. S7 property setters
keep their existing visible default when the field option is absent.

For an inherent R6 setter method, the existing `Visible<T>` / `Invisible<T>`
return marker or `#[miniextendr(visible)]` / `#[miniextendr(invisible)]` option
also controls the generated active-binding setter branch. A direct call via
`activeBindingFunction("field", obj)(value)` returns `obj` with that visibility.
An unmarked binding setter stays invisible even though an ordinary unmarked
Rust method call is visible. R assignment (`obj$field <- value`) is always
invisible, regardless of the setter's choice.

```rust
use miniextendr_api::{ExternalPtr, miniextendr};
use miniextendr_api::externalptr::RSidecar;

#[derive(ExternalPtr)]
#[externalptr(r6)]
pub struct Settings {
    #[r_data]
    sidecar: RSidecar,
    #[r_data(setter = "visible")]
    pub label: String,
}

#[miniextendr(r6(r_data_accessors))]
impl Settings {
    pub fn new(label: String) -> Self { Self { sidecar: RSidecar, label } }
}
```

```r
obj <- Settings$new("before")
set_label <- activeBindingFunction("label", obj)
withVisible(set_label("after"))$visible  # TRUE; returns obj
withVisible(obj$label <- "assigned")$visible  # FALSE: R assignment
```

Two syntactic limits, shared with `Dots` and `Missing<T>`: a type alias or a
`use Invisible as Quiet` rename defeats the last-segment detection. The miss
is fail-safe (the value converts through the marker's `IntoR`; only the
visibility falls back to the default).

**Migrating from the old default.** Before #1213, R6 and Env chainable
tails and every trait-impl void method were `invisible(self)` /
`invisible(x)` implicitly. A package that relied on the silence adds
`#[miniextendr(invisible)]` or returns `Invisible<()>` /
`Invisible<&mut Self>` on those methods; pipes and `$`-chains need no change.

##### Return markers and their attributes

The other options that shape the whole R function have a return type as well.
Each pair writes the same R code, and a marker that contradicts its attribute is a
compile error:

| Return type | Attribute | The R function | Page |
|---|---|---|---|
| `Invisible<T>` / `Visible<T>` | `invisible` / `visible` | returns without / with printing | above |
| `Experimental<T>`, `Superseded<T>`, `SoftDeprecated<T>`, `Defunct<T>` | `lifecycle = "experimental"`, `"superseded"`, `"soft-deprecated"`, `"defunct"` | shows and signals its stage | [LIFECYCLE.md](LIFECYCLE.md) |
| `AsResult<T, E>` | `unwrap_in_r` on a `Result<T, E>` | returns an `Err` as `list(error = ...)` | [below](#error-handling) |

All of them go around the whole return type, in any order. The first two rows also go
around the value of a `Result`, `Option` or `Nullable`:

```rust
pub fn a() -> Invisible<Experimental<f64>> { /* ... */ }
pub fn b() -> Result<Experimental<Invisible<f64>>, String> { /* ... */ }
pub fn c() -> Experimental<AsResult<f64, String>> { /* ... */ }
```

The macro recognises them by the last part of the type's path. A type of your own with
one of these names is [an error that says so](MACRO_ERRORS.md#a-type-of-your-own-with-the-name-of-a-return-marker).

##### Explicit cross-class return wrapping

Use `WrapAsR6<T>`, `WrapAsS7<T>`, `WrapAsS4<T>`, `WrapAsS3<T>`,
`WrapAsEnv<T>`, or `WrapAsVctrs<T>` when a return needs a specific R class
system. The equivalent attribute is `#[miniextendr(wrap = "r6")]`, with
`"s7"`, `"s4"`, `"s3"`, `"env"`, and `"vctrs"` selecting the other systems.
Both spellings work on free functions, inherent methods, and trait impl
methods. Nested method syntax such as `#[miniextendr(env(wrap = "r6"))]`
is also accepted.

For example, an Env factory can return a usable R6 board:

```rust
use miniextendr_api::{WrapAsR6, miniextendr};

#[miniextendr(env)]
impl Factory {
    pub fn build(&self, w: i32, h: i32) -> WrapAsR6<Board> {
        WrapAsR6(Board::new(w, h))
    }

    #[miniextendr(wrap = "r6")]
    pub fn build_attr(&self, w: i32, h: i32) -> Board {
        Board::new(w, h)
    }
}
```

Both R methods finish with `Board$new(.ptr = .val)`, so callers can use
`factory$build(3L, 4L)$dimensions()`. The explicit system takes precedence
over automatic return-class detection. A trait factory can similarly return
`WrapAsR6<Self>` (in both the trait declaration and implementation), or put
`#[miniextendr(wrap = "r6")]` on an implementation returning bare `Self`.

The wrapper ends in the chosen wrapping expression, where `T` is the R
name of the class:

| Selection | R expression |
|---|---|
| R6 | `T$new(.ptr = .val)` |
| S7 | `T(.ptr = .val)` |
| S4 | `methods::new("T", ptr = .val)` |
| S3 / Env | `structure(.val, class = "T")` |
| Vctrs | Prepend `T` to the existing class vector, retaining vctrs parent classes |

The marker forwards ordinary `IntoR` conversion to its payload; it does not
turn an arbitrary external pointer into vctrs vector data. A vctrs payload
must already provide a valid vctrs representation, for example through
`#[derive(Vctrs, PreferVctrs)]`.

Put containers outside the marker: `Option<WrapAsR6<Board>>`,
`Result<WrapAsR6<Board>, Error>`, `Vec<WrapAsR6<Board>>`,
`Option<Vec<WrapAsR6<Board>>>`, or `Result<Vec<WrapAsR6<Board>>, Error>`.
The attribute accepts the same shapes with bare `Board` payloads. `Err`
retains normal error transport; vectors wrap each element. An optional class
return gives `NULL` for `None`, from a function or a method, as an unwrapped
`Option<Vec<T>>` does: the wrap passes `NULL` through instead of constructing
from it. `Result<T, ()>` is not supported by explicit wrapping.
Put visibility outside the complete return, e.g.
`Invisible<Result<WrapAsR6<Board>, Error>>`.

The payload must be an owned named type, named by its final Rust path
segment. The R class name is the one the type's `#[miniextendr]` impl block
registers, resolved when the wrappers are written, so a class renamed with
`class = "..."` is wrapped under its R name from any function or method;
`Self` uses the implementing class. The class system is always the marker's
(or the attribute's), never the registered one, and nothing checks that the
two agree: a mismatch fails when R constructs or uses the object. A type
with no impl block keeps its Rust name, quietly for S3, Env and vctrs (any
string is a class there) and with a warning at wrapper generation for R6,
S7 and S4, whose class object must exist.
As with visibility markers, aliases and renamed imports do not select the
marker behavior. Different marker/attribute systems, nested wrapping markers,
argument-position markers, and combinations with `serialize` or `unwrap_in_r`
are compile errors. Raw `extern "C-unwind"` functions cannot use `wrap`.

##### S7 conversion return markers

`ConvertTo<T>` and `ConvertFrom<T>` add the type spellings of
`s7(convert_to = "Target")` and `s7(convert_from = "Source")`. They are
restricted to inherent S7 methods because these attributes register methods
with `S7::convert()` as well as wrapping the returned class.

```rust
use miniextendr_api::{ConvertFrom, ConvertTo, miniextendr};

#[miniextendr(s7)]
impl Fahrenheit {
    pub fn from_celsius(source: &Celsius) -> ConvertFrom<Self> {
        ConvertFrom(Self { value: source.value * 9.0 / 5.0 + 32.0 })
    }

    pub fn to_celsius(&self) -> ConvertTo<Celsius> {
        ConvertTo(Celsius { value: (self.value - 32.0) * 5.0 / 9.0 })
    }
}
```

`ConvertTo<T>` selects `T` as the target of an instance method with no
additional parameters. `ConvertFrom<T>` keeps `T` as the returned payload
(`Self` or the enclosing class type); its static method's sole source
parameter supplies the source class name. That parameter may be a named
class, a reference to it (`&Source`), a view (`ExternalPtrRef<'_, Source>`)
or `ExternalPtr<Source>`. The equivalent attributes
keep the plain return types and state the target/source name explicitly.

Both spellings feed the existing S7 class-reference resolver, so registered
R class renames work for conversion methods. Ordinary method calls and
`S7::convert(from, to)` use the same return wrapping. This also distinguishes
conversion markers from `WrapAsS7<T>`, which explicitly wraps a return without
registering an S7 conversion.

`Result<ConvertTo<T>, E>` / `Result<ConvertFrom<Self>, E>` preserve error
transport. `Option<ConvertTo<T>>` and `Option<ConvertFrom<Self>>` give `NULL`
for `None`, like any optional class return. Put `Invisible` or `Visible`
outside the complete return. Visibility applies to both ordinary method
calls and `S7::convert()`. Conversion returns represent one class instance,
so vectors of class instances are rejected. Conflicting marker/attribute
names, incompatible class systems, wrong source/receiver arity, and
`serialize`/`unwrap_in_r` combinations are compile errors. As with the other
return markers, renamed imports and type aliases do not select the syntax.

#### Condition call: markers and defaults

Every generated wrapper passes a call object to its C entry point
(`.Call(C_pkg_f, .call = <call>, ...)`), and conditions raised from Rust are
attributed to it, as written. A function with the default attribution whose
arguments are all plain formals passes its frame instead, to a second
routine that calls that entry point
(`.Call(C_pkg__mx_frame_f, environment())`), and the same call is read from
the frame when a condition is raised (see
[CALL_ATTRIBUTION.md](CALL_ATTRIBUTION.md#wrappers-that-pass-their-frame)).
Which call it is has three attributions and up
to three equivalent spellings (#1566, #1851), most specific first:

| | `wrapper` (default) | `caller` | `none` |
|-|---------------------|----------|--------|
| `.call =` | `sys.call()`, or the frame alone | `.mx_call`, the caller's call, or the frame / call passed as `.call` | `FALSE`: no call |
| Marker parameter | `call: Call` | `call: CallerCall` | none |
| Attribute | `call = wrapper` | `call = caller` | `call = none` |
| `Cargo.toml` default | `call_attribution = "wrapper"` | `call_attribution = "caller"` | `call_attribution = "none"` |

An S3 method (`s3(generic = ..., class = ...)`, or a method of a
`#[miniextendr(s3)]` impl block) under `wrapper` reports the generic's call,
`summary(x)` where its own frame's call is `summary.mx_rec(x)`, and a
replacement method `x$f <- value`, a compact call that never holds the new
value; a direct call of the method by name is reported as is. The wrapper
passes `.call = environment()` and the frame is resolved only when a condition
is raised ([S3 methods: the generic call](CALL_ATTRIBUTION.md#s3-methods-the-generic-call)).
`none` drops the call from every condition the function raises, the R-side
argument checks and failed conversions included; it has no marker, and
`call_arg` or a marker next to it is a compile error
([No call](CALL_ATTRIBUTION.md#no-call-at-all-none)).

```rust
use miniextendr_api::{Call, CallerCall, miniextendr};

#[miniextendr]
pub fn scale(x: f64, call: Call) -> f64 {      // R wrapper: scale <- function(x)
    let _ = call.sexp();                        // the wrapper's sys.call()
    x * 2.0
}

#[miniextendr(noexport)]                        // behind a hand-written scale2()
pub fn scale2_impl(x: f64, _call: CallerCall) -> f64 { x * 2.0 }
```

The marker (`miniextendr_api::{Call, CallerCall}`, `repr(transparent)` over
`SEXP`) is not an R formal: the C wrapper binds it from its hidden call slot,
so the body sees exactly the call the wrapper attributed to. `caller`, in either spelling, requires
`noexport` / `internal`; a crate default of `"caller"` applies to those
functions only and leaves exported ones at `wrapper`, while `"none"` applies
to every free function. Two spellings on one
function must agree, a function takes at most one marker, per-parameter
options do not apply to it. Class and trait methods accept only `call = none`,
on the method or its impl block. A `caller` standalone wrapper (S3 methods
aside) ends its formals with `.call = NULL`, so a hand-written helper in
between can pass on its caller's frame (`call = parent.frame()`) or a call
([A helper in between](CALL_ATTRIBUTION.md#a-helper-in-between-call)).
`call_arg` gives a `wrapper` standalone function, exported or not, the same
formal, whose `NULL` is the wrapper's own call: an R function composing
exported functions (an `update()` method applying verbs through `do.call()`)
passes `.call = environment()`, and every condition names its call; a `Call`
parameter receives that call
([An exported function](CALL_ATTRIBUTION.md#an-exported-function-call-arg)).
The attribution is independent of `no_preconditions`, which on an impl block
applies to trait impls too. Details and the fixtures:
[CALL_ATTRIBUTION.md](CALL_ATTRIBUTION.md#choosing-the-attribution-marker-attribute-crate-default).

#### Unevaluated arguments: `Quoted` / `Quosure`

A `Quoted` parameter stays an R formal that the wrapper passes unevaluated, as
`list(substitute(x), parent.frame())`; a `Quosure` parameter passes
`rlang::enquo(x)` (the package then needs rlang in `Imports:`). Rust reads the
expression and its environment and evaluates it in the caller's R context,
against a data frame's columns if it likes. Both work under `Missing<..>`, on
standalone functions and standalone S3 methods only, without per-parameter
options except a `default` under `Missing<..>` (it writes the formal and is
never evaluated). See
[QUOTED_ARGUMENTS.md](QUOTED_ARGUMENTS.md#omitted-arguments).

#### Argument count: `NArgs`

A parameter of type `miniextendr_api::NArgs` receives the number of arguments
in the generated function's own call, as R's `nargs()` gives it: `x[1:3]` is
2 and `x[1:3, ]` is 3, the one difference between the two forms a `[` method
sees (#1860). It is no R formal: the wrapper passes `nargs()` at the
parameter's position in the `.Call()`, and a function without one keeps its
wrapper unchanged.

```rust
#[miniextendr(s3(generic = "[", class = "mx_vec1"))]
pub fn mx_vec1_subset(x: Vec<f64>, i: Missing<Vec<i32>>, _j: Missing<SEXP>,
                      drop: Missing<SEXP>, nargs: NArgs) -> Vec<f64> { /* ... */ }
// `[.mx_vec1` <- function(x, i, j, drop) { ... .Call(..., x, i, j, drop, nargs()) }
```

It is matched by the last path segment (`NArgs`, `miniextendr_api::NArgs`);
`&NArgs` and `Option<NArgs>` are not it. Standalone functions, `s3(...)`
methods, impl-block methods and trait methods accept it; for an R6 or
environment-class inherent method the count leaves out the object. A function
takes at most one, per-parameter options (`default`, `coerce`, `match_arg`,
`no_na`, ... and a method's `defaults(..)`) do not apply to it, and an
`extern "C-unwind"` function cannot take it (no generated wrapper passes the
count). It holds a plain number.
Unlike the call markers it has no attribute or crate-default spelling: it
hands the body a value, and an attribute would compute a count that no
parameter receives. The subscript forms, the count table and the fixtures:
[S3_METHODS.md](S3_METHODS.md#subscript-forms-and-the-argument-count).

#### Dots left unforced: `LazyDots`

A parameter of type `miniextendr_api::LazyDots` is R's `...` at its position,
as `&Dots` is, but the wrapper passes its own frame, `environment()`, where
`&Dots` passes `list(...)` (#1892). Nothing is evaluated on the way in: the
body reads the count, the names and the expressions, sees the empty elements
(`f(a = )`, `x[1, , , ]`) with `is_missing_arg(i)`, and forces the elements
it wants with `force(i)` / `try_force(i)`, each in its own environment;
`get(name)` and `for dot in &rest` give the same per element (#2460).

```rust
#[miniextendr(s3(generic = "update", class = "mx_lazy"))]
pub fn mx_lazy_update(object: SEXP, rest: LazyDots) -> Result<SEXP, LazyUnsupportedArgs> { /* ... */ }
// update.mx_lazy <- function(object, ...) { ... .Call(..., object, environment()) }
```

It is matched by the last path segment (`LazyDots`, `LazyDots<'_>`,
`miniextendr_api::LazyDots`) and taken by value; `&LazyDots`,
`Option<LazyDots>` and `Missing<LazyDots>` are compile errors. Standalone
functions, `s3(...)` functions and the impl-block methods of every class
system (env, R6, S3, S4, S7, vctrs) accept it; trait methods and
`extern "C-unwind"` functions do not. A function takes at most one `...`
(`&Dots` or `LazyDots`), per-parameter options and `dots = typed_list!(..)`
do not apply to it. A function
without one keeps its wrapper unchanged. The methods, missing and forwarded
elements, conditions and the fixtures:
[DOTS_TYPED_LIST.md](DOTS_TYPED_LIST.md#dots-left-unforced-lazydots).

#### R-side preconditions: markers and defaults

Every argument's R type and length are checked before the next argument is
evaluated. These are the *type-derived* checks. In a standalone function whose
wrapper [passes its frame](CALL_ATTRIBUTION.md#wrappers-that-pass-their-frame)
they run in Rust, cost a few nanoseconds and always run. The other wrappers
(methods, functions with `...`, `call = caller`, and the rest of
[this list](ARGUMENT_CHECKS.md#guards-that-stay-in-r)) make them as R guards
before the `.Call()`, one per check (`if (!is.integer(n))
.miniextendr_arg_error("n", "must be integer")`), which cost a few hundred
nanoseconds per argument.

Those R guards can be dropped. The Rust conversion then refuses the argument
with the same condition (`kind = "conversion"`, `e$param`, plus
`e$rust_type`), after every argument is evaluated and in its own words (`'n'
must be a single integer: got character`). On a standalone function that
leaves two cases where `no_preconditions` has an effect: the function doesn't
pass its frame, or a check only R can make (`inherits`, `no_na`, a choice)
follows the guards. On any other standalone function it is accepted and changes
nothing: the arguments' types are still checked, in Rust. Each parameter keeps
or drops its guards as the most specific spelling says (#1566):

| Rank | Keeps | Drops | Where |
|------|-------|-------|-------|
| 1 | `n: Checked<T>` | `n: Unchecked<T>` | a parameter of a function or inherent-impl method |
| 1 | `#[miniextendr(preconditions)] n: T` | `#[miniextendr(no_preconditions)] n: T` | a function or impl method parameter |
| 1 | `preconditions(n, m)` | `no_preconditions(n)` | a method attribute (inherent and trait impls) |
| 2 | `preconditions` (or `= true`) | `no_preconditions` (or `= true`) | the function attribute; bare on a method |
| 3 | `preconditions` | `no_preconditions` | the impl-block attribute (trait impls too) |
| 4 | `preconditions = true` | `preconditions = false` | `[package.metadata.miniextendr]` in `Cargo.toml` |
| 5 | | the `no-preconditions-default` cargo feature | the build ([FEATURE_DEFAULTS.md](FEATURE_DEFAULTS.md#no-preconditions-default)) |
| 6 | the framework default | | |

```toml
[package.metadata.miniextendr]
preconditions = false        # every wrapper of the crate drops its R type guards
```

```rust
use miniextendr_api::{Checked, List, Unchecked, miniextendr};

#[miniextendr(noexport, call = caller)]
pub fn fit_impl(data: List, n_iter: Checked<i32>, tol: f64) -> f64 {
    let n = *n_iter;
    /* ... */
}

#[miniextendr(noexport, call = caller)]
pub fn scale_by(#[miniextendr(no_na)] factor: f64, xs: Unchecked<Vec<f64>>) -> Vec<f64> {
    xs.0.into_iter().map(|x| x * factor).collect()
}
```

Under that crate default `fit_impl` keeps `n_iter`'s two guards and none for
`data` or `tol`; `scale_by` (in any crate) drops `is.double(xs)` and keeps
`factor`'s guards and its `no_na`. Without `call = caller` both would pass
their frame, and only `scale_by`'s `no_na` would be a guard in R. The per-parameter spelling
`#[miniextendr(no_preconditions)] xs: Vec<f64>` generates the same R. On a
class, the method-level forms do the same:

```rust
#[miniextendr(r6, no_preconditions)]
impl Sampler {
    #[miniextendr(preconditions(n))]         // n keeps its guards, scale does not
    pub fn draw(&self, n: i32, scale: f64) -> Vec<f64> { /* ... */ }
    pub fn reseed(&mut self, seed: Checked<i32>) { /* ... */ }
}
```

The switch covers the type-derived R guards only: `inherits`, `not_inherits`, `no_na`, the
`match_arg` / `choices` validation, the `.call` validation and the Rust
conversion stay whatever the spelling. The markers
(`miniextendr_api::{Checked, Unchecked}`, `repr(transparent)`, `Deref` to
`T`) are peeled before any R-side analysis: the formals, `@param` lines and
the conversion see `T` (`e$rust_type` says `i32`), and the C wrapper wraps the
converted value before the call. They implement neither `TryFromSexp` nor
`IntoR`, so a type alias of a marker does not compile (the guards are R text
written from the syntax, so an alias could only silently follow the default).

Two keywords follow the pair rule, the last one written wins (`preconditions,
no_preconditions` at one level, a list naming one parameter twice). A marker
and a keyword on one parameter that disagree are a compile error, as are two
markers on a parameter, a marker not outermost (`Option<Checked<T>>`; write
`Checked<Option<T>>`), a rank-1 spelling on a parameter with no type-derived
check (`SEXP`, `Missing<T>`, `ExternalPtr<T>`, `&Dots`, a type the check table
does not know) or on a `match_arg` / `choices` parameter, a marker in a
`#[miniextendr]` trait's method signature (spell it on the impl), a marker
on an `extern "C-unwind"` function, a marker as a return type, and the
function attribute's `preconditions = true | false` on a parameter (write it
bare there). `Checked<u16>` with `coerce` keeps the
widened guard; `Checked<&str>` and `Checked<&[f64]>` work too. `Checked` means the R-side guard is kept: it is not an
overflow-checked conversion, nor the thread-checked FFI variants.

#### Type Conversion

| Attribute | Effect |
|-----------|--------|
| `coerce` | Convert numeric and logical inputs, eagerly for `Vec` or [on access for `RVector`](TYPE_CONVERSIONS.md#coercion-on-access) |
| `no_coerce` | Reject type mismatches |
| `wrap = "r6"` | Explicitly wrap the return in R6 (also `s7`, `s4`, `s3`, `env`, `vctrs`); see explicit cross-class return wrapping above |
| `serialize` | Return the complete value through serde, equivalent to `AsSerialize<T>`; requires the `serde` feature (see [serde return transport](SERDE_R.md#returning-serde-values)) |
| `strict` | Check supported integer inputs and reject returns that would lose precision or overflow R integers |
| `no_strict` | Allow lossy conversions |
| `prefer = "..."` | Return conversion on a function or inherent method: `"lazy"`, `"list"`, `"dataframe"`, `"named_list"`, `"named_vector"`, `"externalptr"`, `"vector"`, `"native"`, `"auto"` |

```rust
#[miniextendr(strict)]
pub fn exact_value(x: i64) -> i64 { x }

#[miniextendr(prefer = "list")]
pub fn get_record() -> MyStruct { /* ... */ }
```

A [return preference](PREFER_DERIVES.md#function-level-override-prefer) other
than `"auto"` chooses the conversion of a plain value, `Some(value)` or
`Ok(value)`. An outer `None` or `Err(())` returns `NULL`. Other errors follow
the usual error path. This does not change `None` **inside** a vector, which
still represents a missing element. Use `prefer = "dataframe"` for an eager
frame from rows, or `prefer = "lazy"` to project their columns on demand.
Do not combine a preference with `serialize`, `unwrap_in_r`, or explicit class
wrapping.

##### Lazy returns without a Rust wrapper

`prefer = "lazy"` changes the R export, not the Rust signature. The Rust
function runs normally and produces the whole value. R can then read its
elements on demand. This is not a streaming iterator.

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;

#[miniextendr(prefer = "lazy")]
pub fn squares(n: i32) -> Option<Vec<i32>> {
    (n >= 0).then(|| (0..n).map(|i| i * i).collect())
}
```

A supported [vector owner](ALTREP.md#standard-collections) becomes ALTREP.
[Projectable rows](DATAFRAME.md#lazy-fields-from-one-row-allocation) become an
ordinary data frame with lazy columns. Unsupported values fail to compile;
there is no eager fallback. On an inherent method put `prefer` on the method,
not on its `impl` block.

`Lazy<T>` is the type form: `-> Lazy<Vec<i32>>` does what the attribute does,
and the signature shows it. It can stand inside one `Option` or `Result`. The
attribute keeps the plain type for Rust callers. Another `prefer` next to
`Lazy<T>` is a compile error.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{Lazy, miniextendr};

#[miniextendr]
pub fn cubes(n: i32) -> Lazy<Vec<i32>> {
    Lazy((0..n).map(|i| i * i * i).collect())
}
```

Use `Altrep(values)` in Rust when a nested value or a shaped array needs an
explicit marker.

##### Named returns from pairs

`prefer = "named_list"` collects pairs in the R wrapper, so the function
still returns its declared Rust type. Unlike `prefer = "list"` (one child
per tuple), each key becomes a name and only the value becomes a child.
`prefer = "named_vector"` writes a named atomic vector instead. Both options
work on inherent methods.

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;

#[miniextendr(prefer = "named_list")]
pub fn scores(present: bool) -> Option<Vec<(&'static str, i32)>> {
    present.then(|| vec![("a", 1), ("a", 2)])
}
// R: scores(TRUE) -> list(a = 1L, a = 2L); scores(FALSE) -> NULL

#[miniextendr(prefer = "named_vector")]
pub fn totals(present: bool) -> Option<Vec<(&'static str, i32)>> {
    scores(present)
}
// R: totals(TRUE) -> c(a = 1L, a = 2L); totals(FALSE) -> NULL
```

To build the [named list](TYPE_CONVERSIONS.md#returning-named-pairs)
inside Rust instead, use `pairs.into_iter().collect::<NamedList>()` on R's
main thread. The handle keeps it rooted across allocations.

##### Choosing one input or return

Use `Strict<T>` for a checked input or return. Use `Lax<T>` for a coercing
input. Both markers are in the prelude. Each holds a `T` you can read with
`*x` or take with `x.into_inner()`.

```rust
use miniextendr_api::prelude::*;

#[miniextendr(no_strict)]
pub fn count(x: Strict<i64>, step: Lax<i32>) -> Strict<i64> {
    Strict(*x + i64::from(*step))
}
```

`Strict` accepts `i64`, `u64`, `isize` and `usize`, including `Option<T>`,
`Vec<T>` and `Vec<Option<T>>` of those integers. Values must come from R
integer or whole-valued double inputs. Logical and raw input is refused
before later arguments are evaluated (`'x' must be a single whole number: got
logical`).
For an optional scalar, `NULL` and
`NA` both read as `None`, which returns as `NA_integer_`. A checked return
must fit in an R integer and cannot collide with `NA_integer_`.
`Lax` accepts the [coercible parameters](COERCE.md#the-coerce-attribute-recommended).
A marker on an unsupported type is a compile error. A wider setting still
leaves parameters outside its domain alone.

To handle omission, write `Missing<Strict<i64>>` or `Missing<Lax<i32>>`.
The conversion runs only for a supplied value. Other markers can make
independent choices, for example `Checked<Strict<i64>>`.

To keep each number marked in Rust, use `Vec<Strict<i64>>` or
`Vec<Strict<Option<i64>>>` on an input or a return. Put the optional value
inside `Strict`. The same spelling works for `u64`, `isize` and `usize`.
Both return R integer vectors. Only the optional form accepts missing
elements and writes them as `NA_integer_`. The return check and overflow
message are the same as for `Strict<Vec<i64>>` and `Strict<Vec<Option<i64>>>`.
Spell the marker in the generated signature so the macro can check it
against parameter attributes. A type alias would hide that choice.

For marked elements only the storage is checked before the next argument is
evaluated: character, logical or raw storage and a factor are refused there.
Everything else is the reader's, which runs after every argument, so that a
fractional value, a negative or out-of-range value and a disallowed `NA`
appear in the same error with their positions: `f(c(1, 2.5), stop("later"))`
reports `later`. The reader also refuses a double object unless R's
`is.numeric()` returns `TRUE`, so a `Date`, `POSIXct` or `difftime` is refused.
An outer marker (`Strict<Vec<i64>>`) refuses such an object before later
arguments. Where a wrapper keeps its R guards, an outer marker's guards also
stop at a fractional or negative element, one rule at a time. See
[what callers can rely on](ARGUMENT_CHECKS.md#what-callers-can-rely-on).

On R's main thread, `let Strict(values) = Strict::<Vec<i64>>::try_from(sexp)?;`
reads a plain `Vec<i64>`. Use `Vec::<Strict<i64>>::try_from(sexp)?` instead
to mark each element. Both forms also accept `Option<i64>` elements. Strict
reads allocate the Rust vector but request ALTREP values in bounded regions
rather than asking R for a contiguous copy. Write either marked vector with
`SEXP::try_from(marked)?`. The conversions return
`SexpError` on failure. The message lists the first ten one-based positions
and counts further failures. A generated argument error also includes the
parameter name. The direct `TryFrom` conversions also cover `Strict<T>`
and `Strict<Option<T>>` for individual values.

**Parameter grammar (#1338).** A parameter of a function or impl method takes bare conversion flags,
for example `#[miniextendr(strict)] x: i64`. A method can also name
parameters in a list, for example `#[miniextendr(strict(x), coerce(y))]`.
For values, use `key = "..."` on the parameter or `key(param = "...")`
on the method. Use the Rust parameter names, even with `r_name`. On a trait, put
conversion policies on the impl method. The trait's View passes R values
to the implementation.

The marker and the parameter attribute have equal priority and must agree.
Both override function or method flags. A method can override its impl's
`strict` setting. The `strict-default` and `coerce-default` features supply
the lowest priority defaults. Selecting `strict` for a parameter overrides
inherited `coerce` and conversely. `no_strict` and `no_coerce` each switch
off only the named setting. A `Strict<T>` return checks the return
independently of all input settings. `Lax` is for inputs only.

The R guard follows the reader the setting selects. Wherever a strict
reader reads a lossy integer, the guard refuses logical and raw input:
`is.numeric(x)` for a scalar, `is.integer(x) || (is.numeric(x) && ...)`
for a vector. A function's or impl's `strict`, like `strict-default`,
covers `T`, `Vec<T>` and `Vec<Option<T>>`. An `Option<T>` keeps the
ordinary reader and guard there unless the parameter itself is strict.

The macro looks at the final path segment of a marker type. Spell the name
directly or qualify it. Type aliases and renamed imports hide the marker.
The conversion markers have no independent `TryFromSexp` or `IntoR` impl,
so a hidden marker fails to compile.

#### Parameter Attributes

Put the options on a function or impl method parameter. For example,
the Rust function below exports `choose_mode(mode)` in R. The caller must
supply `mode`, and R validates it against the two choices before calling Rust.

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;

#[miniextendr(export, r_name = "choose_mode")]
fn choose(#[miniextendr(choices("fast", "safe"), no_default)] mode: String) -> String {
    mode
}
```

| Attribute | Effect |
|-----------|--------|
| `strict` / `no_strict` | Select or disable checked integer conversion for this argument |
| `coerce` / `no_coerce` | Select or disable coercion for this argument (see [COERCE.md](COERCE.md)). On a custom `&T` / `&mut T` (or an `Option` or `Nullable` of either), `coerce` reads through the reference's own `TryFromSexp` instead of borrowing an external value: for a type alias (`type Text = str`) or a custom `impl TryFromSexp for &MyView`, which the macro cannot tell from an `ExternalPtr` type (see [EXTERNALPTR.md](EXTERNALPTR.md#arguments)). Not on a `Vec` of references, whose elements are borrowed external values unless the type is written as an R one (`Vec<&str>`). Not with `strict`, `match_arg` or `choices` |
| `default = "..."` | R formal default (an R expression). On a `Missing<T>` parameter it only writes the formal (#2161): an omitted argument is still `Absent` and the default is never evaluated, while a supplied value is `Present`, even one `identical()` to the default, as R's `missing()` says. The generated `@param` line reads "Omitting the argument means the function's own handling." Not on a `Missing<..>` `match_arg` / `choices` parameter (see [ENUMS_AND_FACTORS.md](ENUMS_AND_FACTORS.md#omitted-choice)) |
| `match_arg` | Validate against the parameter type's `MatchArg` choices (`Option<T>`: `NULL` is no choice; `Missing<..>`: the formal keeps the choices (none under `no_default`) and an omitted argument is `Absent`, as is the formal's own vector passed whole unless `several_ok`; `Either<T, R>` / `Either<Vec<T>, R>` (`several_ok`): non-character input goes to `R`, so `R` must read more than character or factor input; see [ENUMS_AND_FACTORS.md](ENUMS_AND_FACTORS.md#omitted-choice)). The type's aliases (`#[match_arg(alias = "grey")]` on a variant) are accepted when typed in full, and the errors name them after the choices unless `listed = false` ([ENUMS_AND_FACTORS.md](ENUMS_AND_FACTORS.md#aliases)) |
| `choices("a", "b")` | Validate a string against a literal choice list (the formal is `c("a", "b")`; the same type layers and `no_default` as `match_arg`) |
| `aliases(grey = "gray")` | Accept an exact alternative spelling for a literal choice. Quote spellings such as `"light grey"`. Add `listed = false` inside a group to keep its aliases out of errors. The formal and help list the choices only ([Aliases](ENUMS_AND_FACTORS.md#aliases)). |
| `several_ok` | With `match_arg` / `choices`: accept several values (`Either<Vec<T>, R>`: several values or a value of another kind; see [ENUMS_AND_FACTORS.md](ENUMS_AND_FACTORS.md#several-choices-or-another-value)) |
| `option = "pkg.mode"` | For `match_arg` or `choices`, read `getOption("pkg.mode")` for an omitted or `NULL` argument. An unset option keeps the usual default. Choice errors name the option and keep the original parameter and call ([Choice from an R option](ENUMS_AND_FACTORS.md#choice-from-an-r-option)). |
| `no_default` | With `match_arg` / `choices`: the R formal has no default (the bare name instead of the choice vector or `NULL`), and the generated `@param` line drops its omission note. An omitted `Missing<..>` argument is still `Absent`; any other type gets R's missing-argument error. Not with `default` (see [ENUMS_AND_FACTORS.md](ENUMS_AND_FACTORS.md#without-a-default-no-default)) |
| `inherits = "cls"` / `inherits("a", "b")` | R check `inherits(x, c(...))`: the argument must inherit from one of the classes |
| `inherits(class = "cls", message = "...")` / `inherits("a", "b", message = "...")` | The same check, failing with your message |
| `inherits(class = "cls", when(class = "data.frame", message = "..."))` | The same check; a refused value of a `when` class gets that message instead (see [Hints for common wrong classes](#hints-for-common-wrong-classes)) |
| `not_inherits = "cls"` / `not_inherits("a", "b")` | R check `!inherits(x, c(...))`: the argument must inherit from none of the classes (see [Refusing classes](#refusing-classes)) |
| `not_inherits(class = "cls", message = "...")` / `not_inherits("a", "b", message = "...")` | The same check, failing with your message |
| `no_na` | R check `!anyNA(x)`: the argument must not be (or contain) `NA`; `NaN` is refused too. On a type that reads more values as missing than `anyNA()` sees (`AsNumeric*`, `AsInteger*`, `AsCharacter*`, and aliases or derived newtypes of them), the converted value is checked too. On an `Either` written out in the signature (not behind an alias), the check runs only after the conversion, for the arm taken (see below) |
| `no_na(message = "...")` | The same check, failing with your message |
| `NonNa<T>` (a type, not an attribute) | `no_na` written in the parameter type: the body receives a `NonNa<T>`, which holds no `NA` (see [Refusing NA in the type](#refusing-na-in-the-type-nonna)) |
| `range = 1..=24` | The number, or every number of a vector, lies in this range (see [Limits on numbers](#limits-on-numbers)) |
| `range(1..=24, message = "...")` | The same check, failing with your message |
| `finite` | No infinite number and no `NaN` |
| `finite(message = "...")` | The same check, failing with your message |
| `InRange<T, MIN, MAX>` / `Finite<T>` (types, not attributes) | `range` and `finite` written in the parameter type |
| `preconditions` / `no_preconditions` | Keep or drop this argument's type-derived R guards, where the wrapper has them, whatever the function, impl or crate says (the `Checked<T>` / `Unchecked<T>` spelling; see [R-side preconditions](#r-side-preconditions-markers-and-defaults)) |
| `r_name = "row.names"` | The parameter's R formal, for an R name that is no Rust identifier (see [Declared R formals](#declared-r-formals)) |

```rust
#[miniextendr]
pub fn obj_summary(#[miniextendr(inherits = "pkg_obj")] x: List) -> String { /* ... */ }

#[miniextendr]
pub fn scale_by(#[miniextendr(no_na)] factor: f64, #[miniextendr(no_na)] xs: Vec<f64>) -> Vec<f64> { /* ... */ }
```

```r
obj_summary <- function(x) {
  if (!isTRUE(inherits(x, "pkg_obj"))) .miniextendr_arg_error("x", "must inherit from 'pkg_obj'")
  .Call(C_mypkg__mx_frame_obj_summary, environment())
}
```

`no_na` runs first, then `inherits` and `not_inherits`, then the parameter's
type checks, one guard per check (under `call = caller`, the same guards
raising with the caller's call). The type checks after a function's last named
check run in Rust, as `is.list(x)` does here. So an argument holding `NA` is refused as
`NA` whatever its class, type or range: a logical `NA` given for a `PathBuf`,
or `NA_real_` for a `u64`, says `'x' must not be NA`, not a type or range
message.
A failure raises the same condition as a failed Rust conversion: the crate's
`conversion_error_class`, `rust_error`, `kind = "conversion"` and `e$param`,
with the message `'x' must inherit from 'pkg_obj'`
([ERROR_HANDLING.md](ERROR_HANDLING.md#type-conversion-errors)). The
`match_arg` / `choices` validation raises it too
(`'mode' should be one of "fast", "slow"`, and `'mode' must not be NA` for an
`NA` that matches no choice, `no_na` or not). An `Option<T>` or `Nullable<T>`
parameter checks for `NULL` once and skips the whole block for it.
The explicit `no_na` and class checks run first. On a classed logical,
each scalar check tests for a plain `NA` separately to preserve
`length()` and `is.na()` method dispatch. For an unclassed input to
an optional `AsNumeric` or `AsInteger` without explicit checks, the
storage and length checks already accept a plain `NA`.
`Missing<T>` skips the checks when omitted. The explicit checks stay under
`Unchecked` / `no_preconditions` / the crate's `preconditions = false`: the
Rust conversion does not repeat them. A
plain `f64` accepts `NA_real_` (it is a valid double; `Option<f64>` is the
NA-carrying form), so `no_na` is the way to refuse it before Rust sees it.
The `no_na` message says `'x' must not contain NA` for an argument that holds
several values (`Vec<T>`, slices, arrays, maps and lists, and the vector
markers such as `AsNumericVec` or `AsFromStrVec<T>`) and `'x' must not be NA`
for a scalar. It looks through `Option<T>`, `Missing<T>` and `Result<T, _>` to
`T`, and an `Either<L, R>` holds several values when either arm does.

The reading markers read some inputs as missing that `anyNA()` passes, so on
them `no_na` also checks the converted value, in the C wrapper right after the
conversion. `AsNumeric` / `AsNumericVec` refuse the text `"NA"` and blank
strings (and factor labels among those), and `NaN` read from the text `"NaN"`,
as the R guard refuses a numeric `NaN`. `AsInteger` / `AsIntegerVec` refuse
the same values (`"NaN"` reads as `None` there). `AsCharacter` / `AsCharacterVec`
refuse a factor `NA` level (`factor(x, exclude = NULL)`) and an `NA` returned
by a class's `as.character()` method; `"NA"` and `""` stay values there. The
check follows the type, not its name, so a type alias (`type Dose =
AsNumeric`) or a `#[derive(TryFromSexp)]` newtype of a marker is checked too.
The condition is the R guard's (same classes, `kind`, `e$param`, message,
your `message` when given, no `e$rust_type`, the same call: the caller's
under `call = caller`). It stays under `no_preconditions`. On
`Option<AsNumeric>`, `NULL` is still "not given" and passes as `None`.

On a list or map, `no_na` checks the top-level elements only: R's `anyNA()`
on the list, and for a map of reading markers (`HashMap<String, AsNumeric>`)
each value as the marker reads it. `list(a = c(1, NA))` passes.

On an `Either<L, R>` (also under `Missing` or `Option`), `no_na` emits no R guard. The
check runs in the C wrapper after the conversion, for the arm the value
converted to. That arm makes `anyNA()`'s check on the input in Rust, then its
marker check, so every arm refuses what the guard refused. The exception is a
`DataFrame` arm, which refuses nothing: a data frame whose cells are `NA`
reaches it. A plain `DataFrame` parameter keeps the R guard, which refuses
any `NA` cell. With no guard in front, an input that neither arm converts gets
the conversion's refusal (`'x' must be raw or a single number: got length 2`)
before any NA check. A `match_arg` / `choices` parameter typed `Either` keeps
the R guard, because its conversion has no Rust check.

```rust
#[miniextendr]
pub fn value_or_table(#[miniextendr(no_na)] x: Either<AsNumeric, DataFrame>) -> String { /* ... */ }
```

```r
value_or_table(NA)                                    # Error: 'x' must not be NA
value_or_table(data.frame(id = 1:2, v = c(1, NA)))    # reaches the DataFrame arm
```

An arm can be optional. For an optional number or a table, write
`#[miniextendr(no_na, default = "NULL")] x: Either<Option<AsNumeric>, DataFrame>`.
The left arm is tried first, so `NULL` (given or by default) converts to
`Left(None)` and passes as not given; it never reaches the `DataFrame` arm.
`NA` and `"NA"` are still refused, with the same condition as on
`Either<AsNumeric, DataFrame>`: the check reads the input, so an `NA` that the
arm converts to `None` (as `Option<f64>` does) is refused too.

The whole `Either` can be optional instead: `Option<Either<AsNumericVec,
DataFrame>>` reads `NULL` as `None` before either arm is tried, and `None`
passes. A given value is checked by the arm it converted to, as above, so a
data frame with `NA` cells still reaches the `DataFrame` arm. An
`Option<DataFrame>` parameter is not an `Either`: it keeps the R guard
(`is.null(x) || !anyNA(x)`), which refuses any `NA` cell.

The macro finds an `Either` by the type as written. An `Either` behind a type
alias (`type NumberOrTable = Either<AsNumeric, DataFrame>`), a newtype or
`Result<Either<..>, ()>` keeps the R guard, so a data frame with `NA` cells is
refused again: write the outer `Either` out in the signature. The arms
themselves can be wrapped. A `#[derive(TryFromSexp)]` newtype arm or a
`Result<T, ()>` arm is checked as the `T` it wraps: with
`struct Table(DataFrame)`, `Either<AsNumeric, Table>` lets a data frame with
`NA` cells through, and a `Result<AsNumeric, ()>` arm still refuses `NA`.

##### Limits on numbers

`range` and `finite` say which numbers an argument takes. The wrapper refuses
the others before the body runs:

```rust
#[miniextendr]
pub fn run(
    #[miniextendr(range = 1..=24)] workers: u32,
    #[miniextendr(range = 0.0..=1.0, r_name = "conf.level")] level: f64,
    #[miniextendr(finite, default = "NULL")] lower: Option<f64>,
) -> f64 { /* ... */ }
```

```r
run(25, 0.95)
#> Error: 'workers' must be a single non-negative number, from 1 to 24: got 25
run(4, 0.95, Inf)
#> Error: 'lower' must be NULL or a single double, finite: got Inf
```

This is the argument error of a failed conversion, with `e$param` and
`e$rust_type`. On a method, name the parameters:
`#[miniextendr(range(workers = 1..=24, by = 0.0..), finite(lower))]`.

- `range` takes any Rust range of the parameter's number type, with constants
  if you like: `1..=MAX_WORKERS`, `0.0..1.0`, `0.0..`. A double needs double
  limits (`0.0..=1.0`, not `0..=1`). To leave out the lower limit, which
  Rust's range syntax cannot do, see [below](#leaving-out-the-lower-limit).
- For a whole number, take an integer type: it refuses a fraction.
- `NA` and `NaN` are outside every range. `None` (a `NULL`, or an `NA` that
  the type reads as `None`) and an omitted `Missing` are not checked.
- In a vector every element is checked. The error lists those outside, and
  `e$index` has their positions.
- Integers and floats work, with `Option`, `Nullable`, `Missing`, `Vec` and
  slices of them, and `AsNumeric` / `AsInteger` with their vectors. For a type
  of your own, implement `miniextendr_api::limits::Numbers`. An `RVector` is
  refused at compile time, since a check would read every element.

###### Your own message

Give either check a `message`. It is the whole condition message, verbatim, as
for `no_na(message = "...")`. The class, `e$kind`, `e$param`, `e$rust_type` and
`e$index` stay, and so does the error of an argument that is no such number:

```rust
#[miniextendr]
pub fn run(
    #[miniextendr(range(1..=24, message = "`workers` must be from 1 to 24"))] workers: u32,
    #[miniextendr(finite(message = "`lower` must be a finite number"))] lower: f64,
) -> f64 { /* ... */ }
```

On a method: `#[miniextendr(range(workers(1..=24, message = "...")),
finite(lower(message = "...")))]`. When a parameter has both limits, the
message is that of the limit that refused, the range first. One without a
`message` keeps the generated sentence.

###### Leaving out the lower limit

`range` takes a pair of `std::ops::Bound`s too. For a level strictly between 0
and 1, or a number above 0:

```rust
use std::ops::Bound::{Excluded, Unbounded};

#[miniextendr]
pub fn interval(
    #[miniextendr(range = (Excluded(0.0), Excluded(1.0)))] level: f64,
    #[miniextendr(range = (Excluded(0.0), Unbounded))] sd: f64,
) -> f64 { /* ... */ }
```

```r
interval(1, 2)
#> Error: 'level' must be a single double, above 0 and below 1: got 1
```

A pair used often can be a constant:
`const LEVEL: (Bound<f64>, Bound<f64>) = (Excluded(0.0), Excluded(1.0));` and
`range = LEVEL`.

###### Limits in the type

The type forms are `InRange<T, MIN, MAX>`, with both limits included, and
`Finite<T>`. The body receives a value that says what was checked, and reads
it with `*` or `into_inner()`:

```rust
#[miniextendr]
pub fn run(workers: InRange<u32, 1, 24>, level: InRange<f64, 0, 1>) -> f64 {
    f64::from(*workers) * *level
}
```

Rust allows only whole numbers as limits in a type, and no text. For other
limits, a limit left out or your own message, use the attributes; they do not
combine with a type form on the same parameter. Like `NonNa` these types go outermost (`InRange<Option<f64>, 0, 1>`),
and in Rust code `InRange::new(value)` returns `None` for a value outside.

##### Refusing NA in the type: `NonNa`

`miniextendr_api::NonNa<T>` is the `no_na` check written in the parameter's
type. The parameter converts as `T` and gets `no_na`'s R guard, message and
post-conversion check, with your `no_na(message = "...")` when both are
written. The body receives a `NonNa<T>`, so the type says what the check
established:

```rust
use miniextendr_api::{NonNa, miniextendr};

#[miniextendr]
pub fn total(xs: NonNa<Vec<f64>>) -> f64 {
    xs.iter().sum()                      // Deref to Vec<f64>
}

#[miniextendr]
pub fn greet(name: NonNa<String>) -> String {
    format!("hello {}", *name)   // NA_character_ never arrives as ""
}
```

The C wrapper checks the argument once more before converting it, with
`anyNA()`'s rules in Rust, so a `.Call()` that skips the R wrapper's guard
meets the same refusal, on every conversion path (borrowed `&[f64]` / `&str`
included). `NA` means what `anyNA()` counts: `NaN` is refused as well.

`NonNa<T>` is `repr(transparent)` and has `Deref`, `AsRef` and `Borrow` to
`T`. Use `*x` to copy a scalar or `x.into_inner()` to take ownership. It has no `DerefMut` / `AsMut`, which could write an `NA` into
it. Outside a wrapper, `NonNa::new(value)` returns `None` for a value holding
an `NA` (by `MaybeNa`, implemented for the scalars, strings, `Option` and
vectors), and the `unsafe` `NonNa::new_unchecked` skips the check.

It composes with the precondition markers: `Unchecked<NonNa<Vec<f64>>>` drops
the type check and keeps the NA check. Like them it goes outermost and is a
parameter type only. Refused: `NonNa<Option<T>>` (a value without `NA` leaves
`Option` only `NULL` to mean; write `Option<T>` with `#[miniextendr(no_na)]`
to accept `NULL`), `NonNa<NonNa<T>>`, a `NonNa` inside `Option` / `Vec`, a
`#[miniextendr]` trait method's parameter (spell `no_na(x)` on the impl), an
`extern "C-unwind"` function and a return type.

The generated message states the rule (`'model' must inherit from
'pkg_model'`). To say where the object comes from instead, give the check a
`message`:

```rust
#[miniextendr]
pub fn fit_summary(
    #[miniextendr(inherits(
        class = "pkg_model",
        message = "`model` must be a `pkg_model` object; create one with `pkg_model()`."
    ))]
    model: List,
    #[miniextendr(no_na(message = "`weight` must be a number, not NA"))] weight: f64,
) -> String { /* ... */ }
```

```r
if (!isTRUE(inherits(model, "pkg_model"))) .miniextendr_arg_error("model", message = "`model` must be a `pkg_model` object; create one with `pkg_model()`.")
if (!is.list(model)) .miniextendr_arg_error("model", message = "`model` must be a `pkg_model` object; create one with `pkg_model()`.")
if (!isTRUE(!anyNA(weight))) .miniextendr_arg_error("weight", message = "`weight` must be a number, not NA")
```

The `inherits` message also replaces the messages of the parameter's type
checks, which stay in R to carry it. Any value that is not a list of that class
gets it: a number, `NULL`, or a classed double. A parameter without a message
keeps the generated type messages: `weight`'s type and length are checked in
Rust. Under `no_preconditions`, and on a type without a type check
(`Missing<T>`, `DataFrame`, custom newtypes), no type check carries the
message: a value of the right class that the Rust conversion refuses gets the
conversion's message. `no_na` keeps its own message.

The message becomes the condition message as written, without a `'model'`
prefix. Everything else stays the same: the classes, `kind = "conversion"`,
`e$param` and the call (under `call = caller`, the caller's). Inside
`inherits(...)` and `not_inherits(...)`, each string literal and each
`class = "..."` names one class, and one `message` covers all of them. Each
check takes at most one message, and it must not be empty. The macro escapes
it for the R string literal: quotes, backslashes, newlines and other control
characters, and non-ASCII text as `\u{..}` (R code in a package must be
ASCII).

You can also configure a parameter by name on an inherent or trait impl
method. Use one location per parameter. Different parameters on the same
method can use different locations. For example, these methods generate
the same argument checks and defaults.

```rust
#[miniextendr(env)]
impl Fit {
    pub fn choose(&self, #[miniextendr(choices("fast", "safe"))] mode: String) -> String {
        mode
    }

    #[miniextendr(choices(mode = "fast, safe"))]
    pub fn choose_by_name(&self, mode: String) -> String {
        mode
    }
}
```

On a trait declaration only `coerce` on a custom reference applies to a parameter. Each impl
inherits that conversion. Put R checks, defaults and other wrapper options
on the impl. The R argument name still comes from the declaration.
Trait impls accept literal `choices`. Use `match_arg` and a parameter's
`r_name` on functions or inherent methods.

The method-level spellings include `strict(p)`, `no_strict(p)`,
`coerce(p)`, `no_coerce(p)`, `match_arg(p)`,
`match_arg_several_ok(p)`, `choices(p = "a, b")`, `choices_several_ok(p = "a, b")`,
`aliases(p(grey = "gray"))`, `option(p = "pkg.mode")`, `no_default(p, q)`, `inherits(p = "cls_a, cls_b")`, `not_inherits(p = "cls_a, cls_b")`,
`no_na(p, q)`. A message goes in parentheses after the parameter:
`inherits(p(class = "cls_a, cls_b", message = "..."))`,
`not_inherits(p(class = "cls_a, cls_b", message = "..."))`,
`no_na(p(message = "..."), q)`. At method level the classes are one
comma-separated string, as in `choices(p = "a, b")`, because a nested option
cannot hold a list of literals. At parameter level no class name is split, so
`inherits(class = "a, b")` names one class, `a, b`.

#### Hints for common wrong classes

Some wrong values are common enough to deserve their own advice: a data frame
passed where a model object is expected should be told which function takes a
data frame, but `NULL` or a number should not. A `when(...)` inside
`inherits(...)` gives a refused value of the listed classes its own message:

```rust
#[miniextendr]
pub fn set_dose(
    #[miniextendr(inherits(
        class = "pkg_model",
        message = "`model` must be a `pkg_model` object; start from `pkg_model()`.",
        when(
            class = "data.frame",
            message = "`model` must be a `pkg_model` object; start from `pkg_model()`. To name the dose column of a data frame, use `col_dose()`."
        ),
        when("pkg_fit", "pkg_results", message = "`model` is a fit; pass its `$model`."),
    ))]
    model: List,
) -> List { /* ... */ }
```

```r
if (!isTRUE(inherits(model, "pkg_model"))) {
  if (inherits(model, "data.frame")) .miniextendr_arg_error("model", message = "`model` must be a `pkg_model` object; start from `pkg_model()`. To name the dose column of a data frame, use `col_dose()`.")
  if (inherits(model, c("pkg_fit", "pkg_results"))) .miniextendr_arg_error("model", message = "`model` is a fit; pass its `$model`.")
  .miniextendr_arg_error("model", message = "`model` must be a `pkg_model` object; start from `pkg_model()`.")
}
if (!is.list(model)) .miniextendr_arg_error("model", message = "`model` must be a `pkg_model` object; start from `pkg_model()`.")
```

The wrapper tests the required classes once. A `c("pkg_model", "data.frame")`
object passes without consulting the hints. On failure the first matching
hint in declaration order supplies the message. If none matches, the check
uses its own message, or `'model' must inherit from 'pkg_model'` by default.

A hint raises the condition the check raises (the classes,
`kind = "conversion"`, `e$param`, the call, under `call = caller` the
caller's), its message is escaped like any other, and an `Option<T>` /
`Missing<T>` parameter still passes `NULL` / an omitted argument. Inside
`when(...)` the classes are spelled as in `inherits(...)` (each string
literal and each `class = "..."` names one class), and `message` is
required. At method level the classes are one comma-separated string:
`inherits(model(class = "pkg_model", when(class = "pkg_fit, pkg_results", message = "...")))`.

The hints of several `inherits` attributes on one parameter run in the order
written, and each one accepts every required class. A `when` class that
`inherits` requires is a compile error, since a value of that class passes
the check and never sees the hint. `when(...)` belongs to `inherits` only:
`not_inherits` has one message for every class it refuses. A class may be
both a hint class and a `not_inherits` class: a value of that class alone gets
the hint, and one that also inherits from a required class gets the
`not_inherits` refusal.

#### Refusing classes

`not_inherits` is the negative of `inherits`: the argument must inherit from
none of the listed classes. It takes the same spellings
(`not_inherits = "cls"`, `not_inherits("a", "b", message = "...")`, method
level `not_inherits(p = "a, b")` / `not_inherits(p(class = "a, b", message = "..."))`),
raises the same condition, lets `NULL` through on an `Option<T>` and an
omitted argument on a `Missing<T>`, and stays under `no_preconditions`.

Use it to keep a marker's checks while refusing the classes whose value the
marker would read wrongly. `AsNumeric` reads a `difftime` as its bare number,
which drops the unit, and a `Date` or date-time as days or seconds since 1970:

```rust
#[miniextendr]
pub fn set_interval(
    #[miniextendr(
        no_na,
        default = "NULL",
        not_inherits(
            "difftime",
            "Date",
            "POSIXt",
            message = "`tau` must be a plain number in the time unit of the data"
        )
    )]
    tau: Option<AsNumeric>,
) { /* ... */ }
```

```r
if (!is.null(tau)) {
  if (!isTRUE(!anyNA(tau))) .miniextendr_arg_error("tau", "must not be NA")
  if (!isTRUE(!inherits(tau, c("difftime", "Date", "POSIXt")))) .miniextendr_arg_error("tau", message = "`tau` must be a plain number in the time unit of the data")
}
```

The refusal runs before the type checks (after `no_na`, and after `inherits`
when both are given). Here that order matters: `is.numeric()` is `FALSE` for a `difftime`, a
`Date` and a `POSIXt`, so the type check would refuse them first, with its own
message. A value of any other class passes the refusal and meets the type
checks as before: `list(1)` still gets `'tau' must be NULL or a single number:
got list`. So, unlike the `inherits` message, a
`not_inherits` message does not replace the type checks' messages. Without a
message, a failure reads `'tau' must not inherit from 'difftime', 'Date' or
'POSIXt'`.

The check is plain R on the argument, so it needs no type check: it also runs
on an `Either` parameter, which has none, and under `no_preconditions`.
`inherits` and `not_inherits` can share a parameter
(`inherits = "pkg_model", not_inherits = "pkg_model_v1"`); naming the same
class in both is a compile error.

`not_inherits("NULL")` refuses an explicit `NULL`, whose implicit class is
`"NULL"`. On a `match_arg` / `choices` parameter it runs before the choice is
matched, so `NULL` gets your message instead of becoming the first choice; see
[Refusing an Explicit `NULL`](ENUMS_AND_FACTORS.md#refusing-an-explicit-null).

#### Declared R formals

A parameter's R formal is its Rust name without leading underscores, so it
can't be an R name with a `.` (`row.names`, `na.rm`, `conf.level`, `.data`).
`r_name = "..."` gives the parameter that name. It combines with the other
parameter attributes. An inherent method also accepts `r_name(p = "...")`,
next to the `r_name = "..."` that names the method itself.

```rust
/// @param x A `fit`.
/// @param row.names `NULL`, or the name of the one row.
/// @param optional Ignored.
/// @param ... Ignored.
/// @export
#[miniextendr(s3(generic = "as.data.frame", class = "fit"))]
pub fn as_data_frame_fit(
    x: List,
    #[miniextendr(r_name = "row.names", default = "NULL")] row_names: Option<String>,
    #[miniextendr(default = "FALSE")] optional: bool,
    _dots: ...
) -> DataFrame { /* ... */ }

#[miniextendr(r6)]
impl Tally {
    /// @param by.value The amount.
    /// @param na.rm Whether an `NA` amount is skipped.
    #[miniextendr(r_name(by = "by.value", na_rm = "na.rm"), defaults(na_rm = "FALSE"))]
    pub fn add(&mut self, by: f64, na_rm: bool) -> f64 { /* ... */ }
}
```

```r
as.data.frame.fit <- function(x, row.names = NULL, optional = FALSE, ...) {
  # ...
  if (!isTRUE(is.null(row.names) || is.character(row.names))) .miniextendr_arg_error("row.names", "must be NULL or character", environment())
  # ...
}
```

(A method with `...` keeps its type guards in R.) R matches the argument by its formal, by name, partial name or position:
`as.data.frame(fit, NULL, TRUE)` passes `row.names` and `optional`. Everything
R-facing uses the formal: the usage line, the `.Call()` arguments, a
`Missing<T>` argument's forwarding, the `match_arg` / `choices` check, the
argument checks and their errors (`e$param` is `"row.names"`, also for a
conversion that fails in Rust), and the generated `@param` lines. Your own
`@param` line names the formal (`@param row.names`). The Rust name stays the
key of the method-level attributes (`r_name(row_names = "row.names")`,
`defaults(row_names = "NULL")`).

The formal is checked when the function compiles; each error points at the
string:

- It must be a syntactic R name: letters, digits, `.` and `_`, starting with a
  letter or with a `.` not followed by a digit, and not a reserved word (`if`,
  `TRUE`, `NA_real_`, ...). `...`, `..1` are refused: the dots parameter is
  always `...` and takes no `r_name`.
- It must not be a name the generated wrapper uses itself: `.call`, `.val`,
  `.ptr`, the S3 dispatch variables (`.Generic`, `.Class`, `.Method`,
  `.Group`, `.GenericCallEnv`, `.GenericDefEnv`), and names starting `.mx_`,
  `.miniextendr_`, `.rdata_` or `.__MX_`; nor a method's receiver (`x`, or
  R6's `self` and `private`).
- It must differ from the other formals, declared or not.
- `r_name` is given once per parameter, as a string.

An `NArgs` parameter (no formal) and the parameters of trait methods take no
`r_name`: a trait method's R formals are its declaration's parameter names,
shared by every implementing type. Nor does an S7 property getter, setter or
validator, whose arguments S7 fixes. An R6 setter's `set_*` method takes the
declared formal; its active binding's formal stays `value`.

#### Parameters named like a base function

A parameter may share its name with a base function that generated wrappers
call, such as `length`, `c`, `list`, `missing`, `attr` or `inherits`, or,
declared with `r_name`, `is.null`, `sys.call` or `.Call`. The
wrapper then writes each call to that function as `base::length(...)`, so
omitting the argument, or passing a function there, affects only that argument:

```rust
#[miniextendr(noexport, call = none)]
pub fn resample(overwrite: bool, length: f64) -> f64 { /* ... */ }
```

```r
if (!isTRUE(base::length(overwrite) == 1L)) .miniextendr_arg_error("overwrite", "must have length 1", NULL)
if (!is.double(length)) .miniextendr_arg_error("length", "must be double", NULL)
if (!isTRUE(base::length(length) == 1L)) .miniextendr_arg_error("length", "must have length 1", NULL)
```

Your own R code in the wrapper (`r_entry`, `r_on_exit`, `r_post_checks`, a
`default = "..."`) gets the same treatment, and so does the usage line: a
choice formal next to a parameter named `c` reads `mode = base::c("a", "b")`.
In an impl block, one method's parameter qualifies the calls of the whole
class. Only these calls are qualified: `base::` costs time on every call, so
wrappers without such a parameter keep the unqualified form.

#### Error Handling

| Attribute | Effect |
|-----------|--------|
| (default) | The R wrapper raises Rust panics and `Result::Err` as conditions. |
| `unwrap_in_r` | Return `Result<T, E>` as a value and raise nothing for `Err`: `Ok(v)` is `v`, and `Err(e)` is `list(error = "<message>")`. The same as an `AsResult<T, E>` return type. |
| `serde_error(tag = "kind", skip("detail"), rename(line = "row"))` | Customize the condition classes and payload for a serializable `Err` under the `serde` feature. Functions and methods use the same options. See [Deriving the classes from a serde error type](CONDITIONS.md#deriving-the-classes-from-a-serde-error-type). |

```rust
// Default: Err becomes a `rust_error` R condition
#[miniextendr]
pub fn parse_data(s: String) -> Result<i32, String> {
    s.parse::<i32>().map_err(|e| e.to_string())
}

// `unwrap_in_r`: Ok is the bare value, Err is `list(error = "...")`
#[miniextendr(unwrap_in_r)]
pub fn parse_data_unwrap(s: String) -> Result<i32, String> {
    s.parse::<i32>().map_err(|e| e.to_string())
}

// The same R function, named by its return type.
#[miniextendr]
pub fn parse_data_as_result(s: String) -> AsResult<i32, String> {
    AsResult(parse_data(s))
}
```

`?` does not work in the body of the `AsResult` form, which returns no `Result`. Put
the fallible work in a function that returns one, as above, or keep `Result` and the
attribute.

```r
parse_data_unwrap("42")  # 42L
parse_data_unwrap("x")   # list(error = "invalid digit found in string")
```

`Ok(v)` returns `v` itself, with no list around it. `Err(e)` returns a
one-element list whose `error` is `e`'s `Display` text. An `Ok` value can be
atomic, and `$` on an atomic vector is an R error, so test with
`is.list(x) && !is.null(x$error)`.

Three things are the same with and without `unwrap_in_r`:

- `Err(())` from a `Result<T, ()>` returns `NULL`.
- An `Ok` value that fails to convert to R raises that conversion's own
  condition.
- A failed argument check or argument conversion raises before the function
  runs.

#### Miscellaneous

| Attribute | Effect |
|-----------|--------|
| `check_interrupt` | Insert `R_CheckUserInterrupt()` before call |
| `rng` | Manage R's RNG state (`GetRNGstate`/`PutRNGstate`). A `&RngGuard` parameter does the same without the attribute, and receives the guard (no R argument; see [RNG.md](RNG.md)) |
| `rng(seed = <param>)` | `rng`, plus the seed contract of `stats::simulate()` in the R wrapper: `set.seed()` with the parameter's value (by Rust name), the session's `.Random.seed` put back on exit, and a `seed` attribute on the result. Standalone functions and `s3(...)` methods only (see [Seeded Simulation](RNG.md#seeded-simulation-rng-seed)) |
| `c_symbol = "..."` | Custom C function name |
| `lifecycle = "deprecated"` | Set the lifecycle stage of a function or method. The other stages have a return type too (`Experimental<T>`, `Superseded<T>`, `SoftDeprecated<T>`, `Defunct<T>`), and `#[deprecated]` is the Rust form of this one. The long form `lifecycle(stage = "deprecated", when = "0.4.0", with = "new_fn()")` names the version and replacement. See [Lifecycle stages and options](LIFECYCLE.md). |
| `dots = typed_list!(...)` | Validate `...` arguments (see [DOTS_TYPED_LIST.md](DOTS_TYPED_LIST.md)) |
| `dots = empty` / `empty(allow = [..])` / `forward(allow = [..])` / `data` | What `...` takes; the wrapper refuses the other arguments before evaluating any, with a "did you mean" suggestion (see [DOTS_TYPED_LIST.md](DOTS_TYPED_LIST.md#refusing-unused-arguments-the-dots-role)) |

```rust
#[miniextendr(check_interrupt)]
pub fn long_simulation(n: i32, rng: &RngGuard) -> Vec<f64> { /* ... */ }

// `simulate(fit, nsim, seed = 42)` draws from `set.seed(42)`, then the
// session's stream is put back.
#[miniextendr(rng(seed = _seed), s3(generic = "stats::simulate", class = "my_fit"))]
pub fn simulate_my_fit(
    _object: SEXP,
    #[miniextendr(default = "1")] nsim: usize,
    #[miniextendr(default = "NULL")] _seed: Option<i64>,
    _dots: &Dots,
    rng: &RngGuard,
) -> Vec<f64> { /* ... */ }

#[miniextendr(lifecycle = "deprecated")]
pub fn old_api() -> i32 { 0 }

#[miniextendr]
pub fn new_api() -> Experimental<i32> { Experimental(0) }
```

#### Rust keywords as R names

Rust keywords are ordinary R names (`type`, `where`, `match`, `mod`, `ref`, ...).
Spell them as raw identifiers on the Rust side; the `r#` prefix is Rust syntax
only and is dropped from every generated name — R function and method names,
R formals, `@param` names, list element and data-frame column names, C symbols:

```rust
/// @param where Filter expression.
/// @param type Output type.
#[miniextendr]
pub fn r#match(r#where: &str, r#type: i32) -> String { /* ... */ }
// R: match(where, type)

#[derive(DataFrameRow)]
pub struct Row { pub r#type: String, pub r#where: i32 }
// R: data.frame(type = ..., where = ...)
```

This works in every name position: `#[miniextendr]` fn and method names,
parameters, named dots (`r#dyn: ...`), trait methods, struct fields in the
`IntoList` / `TryFromList` / `DataFrameRow` / `ExternalPtr` derives, and the
`typed_list!` DSL and column structs (`#[miniextendr(dataframe(columns))]`). Names that R itself reserves (`if`,
`for`, `in`, `while`, `break`) are still not valid R formals — use `r_name` or
a different name for those.

#### R Wrapper Customization

These attributes inject custom R code into the generated wrapper function, giving
fine-grained control over the R-side behavior without touching the Rust logic.

| Attribute | Effect |
|-----------|--------|
| `r_name = "..."` | Override R function name (e.g., `"is.widget"`) |
| `postfix = "_impl"` | Append a suffix to the Rust name for the R wrapper. Choose one of `postfix`, `r_name` or `s3(...)`. |
| `r_entry = "..."` | Inject R code at function entry (before all checks) |
| `r_post_checks = "..."` | Inject R code after checks (before `.Call()`) |
| `r_on_exit = "..."` | Register `on.exit()` cleanup (short form, `add = TRUE`) |
| `r_on_exit(expr = "...", add = bool, after = bool)` | Long form with full `on.exit()` control |

Generated wrapper layout:

```r
fn_name <- function(formals) {
  # r_entry code
  on.exit(...)         # r_on_exit
  # missing defaults, lifecycle, preconditions, match.arg
  # r_post_checks code
  # the seed contract of rng(seed = ..)
  .Call(C_mypkg_fn_name, ...)
}
```

```rust
// Rename R function (C symbol still derived from Rust name)
#[miniextendr(r_name = "is.widget")]
pub fn is_widget(x: i32) -> bool { x > 0 }

// Coerce input before Rust sees it
#[miniextendr(r_entry = "x <- as.integer(x)")]
pub fn process(x: i32) -> i32 { x * 2 }

// Validate after built-in checks
#[miniextendr(r_post_checks = "stopifnot(x > 0L)")]
pub fn positive_only(x: i32) -> i32 { x }

// Register cleanup code
#[miniextendr(r_on_exit = "message(\"done\")")]
pub fn with_cleanup(x: i32) -> i32 { x + 1 }

// Full on.exit control (LIFO order)
#[miniextendr(r_on_exit(expr = "close(con)", after = false))]
pub fn with_connection(x: i32) -> i32 { x }

// Combine all four
#[miniextendr(
    r_name = "widget.create",
    r_entry = "n <- as.integer(n)",
    r_on_exit = "message(\"cleanup\")",
    r_post_checks = "stopifnot(n > 0L)",
)]
pub fn create_widget(n: i32) -> i32 { n * 10 }
```

`r_on_exit` defaults: `add = TRUE`, `after = TRUE` (composable, FIFO, following standard R convention).
When `add = FALSE`: omits both `add` and `after` (R ignores `after` when `add = FALSE`).

#### S3 Standalone Functions

Functions can be standalone S3 methods without an impl block:

```rust
#[miniextendr(s3(generic = "format", class = "percent"))]
pub fn format_percent(x: SEXP, _dots: ...) -> Vec<String> { /* ... */ }
```

---

## Impl Blocks (Inherent)

```rust
#[derive(ExternalPtr)]
pub struct Counter { value: i32 }

#[miniextendr]       // default: env-class
impl Counter {
    pub fn new(initial: i32) -> Self { Counter { value: initial } }
    pub fn value(&self) -> i32 { self.value }
    pub fn increment(&mut self) { self.value += 1; }
}
```

### Class System Selection

| Syntax | System | R Pattern |
|--------|--------|-----------|
| `#[miniextendr]` | Env (default) | `obj$method()` environment dispatch |
| `#[miniextendr(r6)]` | R6 | `R6Class` with `$new()` |
| `#[miniextendr(s3)]` | S3 | `generic.Class(x, ...)` |
| `#[miniextendr(s4)]` | S4 | `setClass`/`setMethod` formal OOP |
| `#[miniextendr(s7)]` | S7 | `new_class`/`new_generic` modern OOP |
| `#[miniextendr(vctrs)]` | vctrs | vctrs-compatible S3 vector class |

### Impl-Level Attributes

| Attribute | Applies To | Effect |
|-----------|-----------|--------|
| `class = "..."` | All systems | Custom R class name |
| `strict` / `no_strict` | All systems | Strict type conversion for all methods |
| `internal` | All systems | `@keywords internal` on class |
| `noexport` | All systems | Suppress `@export` on class |
| `preconditions` / `no_preconditions` | All systems, trait impls too | Keep or drop the type-derived R checks of every method whose parameters and own attribute say nothing (see [R-side preconditions](#r-side-preconditions-markers-and-defaults)) |
| `call = none` | All systems, trait impls too | Omit the call from conditions for every method in this block, including argument errors. Other impl blocks keep their own settings. |
| `blanket` | Trait impls | Generate wrappers for a concrete type that already implements the trait through a blanket impl. |

```rust
// A type's methods can be split over several impl blocks
#[miniextendr(s4)]
impl Counter { /* constructor + getters */ }

#[miniextendr(s4)]
impl Counter { /* mutating methods */ }
```

The wrapper writer merges the blocks of a type into one class (#1776). One
block defines the class (the constructor and S7 properties go there), every
block's doc comment documents the class (one `@title`, page tags on the
defining block), every block spells the same class settings (the class system
with its options, `class`, `internal` / `noexport`, `@noRd` /
`@keywords internal`) and the same parent class (or
[`RSubclass`](#the-parent-class-by-type-or-by-name) names it for the type),
and no two blocks bind one member; see
[Multiple Impl Blocks](CLASS_SYSTEMS.md#multiple-impl-blocks).

### R6-Specific Options

```rust
#[miniextendr(r6(
    inherit = "BaseClass",
    portable = true,
    cloneable = true,
    lock_objects = false,
    lock_class = false,
    r_data_accessors,
))]
impl MyClass { /* ... */ }
```

### S7-Specific Options

```rust
#[miniextendr(s7(
    parent = "ParentClass",
    abstract = true,
    r_data_accessors,
    field_syntax,      // x$name, x[["name"]], names(x) over the properties
    unqualified_class, // class(x) starts with "MyClass", not "pkg::MyClass"
))]
impl MyClass { /* ... */ }
```

See [Class Options](CLASS_SYSTEMS.md#class-options) for the last two.

For a hand-written parent with required constructor arguments, supply the
complete R argument list with `s7(parent = "pkg::Base", parent_args = "label = 'child'")`.
The argument expressions can use `.ptr` for both a new object and a returned
Rust pointer. See [S7 subclass constructors](CLASS_SYSTEMS.md#s7-subclass-constructors) for examples.

### The Parent Class, by Type or by Name

An R6 or S7 class has two ways to name its parent. `RSubclass` names the
parent's Rust type:

```rust
use miniextendr_api::{ExternalPtr, RSubclass, miniextendr};

#[miniextendr(s7)]
impl Circle { /* ... */ }

impl RSubclass for Circle {
    type Parent = Shape;
}
```

The attribute names it in a string:

```rust
#[miniextendr(s7(parent = "Shape"))]     // R6: r6(inherit = "Shape")
impl Circle { /* ... */ }
```

Both write the same R code, `Circle <- S7::new_class("Circle", parent = Shape,
...)`, and both use the parent's R name when its impl block renames it with
`class = "..."`.

| | `RSubclass` | `parent = "..."` / `inherit = "..."` |
|---|---|---|
| Misspelled or renamed parent | compile error | warning during the install, which then fails (S7), or an error from the first `$new()` (R6) |
| Type with several impl blocks | stated once | repeated on each block |
| Parent from another package (`"pkg::Base"`), or written by hand in R | no, it is not a Rust type of this package | yes |
| Parent type less visible than the child | no, Rust refuses it | yes |

`RSubclass` is a plain Rust impl without an attribute. It can be in any module.
It also takes `s7(parent_args = "...")`, which stays an attribute because it is
R code.

- Both forms on one type must name the same class. The string may be the
  parent's Rust name or its R name. If they differ, the install stops with an
  error that names the impl block and the `RSubclass` impl.
- The parent needs an impl block of the same class system. Without one, the
  install stops too.
- On a type with an `env`, `s3`, `s4` or `vctrs` impl block, `RSubclass` is a
  compile error, because these classes have no parent option.
- On a type without a `#[miniextendr]` impl block, `RSubclass` does nothing in
  R.

### S3, S4 and env Options

```rust
#[miniextendr(s3(r_data_accessors))]          // or s4(...), env(...)
impl MyClass { /* ... */ }

#[miniextendr(s3(r_data_accessors = "get"))]  // reading methods only
impl MyClass { /* ... */ }

#[miniextendr(s3(r_data_accessors = "read_only"))]  // writes refused
impl MyClass { /* ... */ }
```

`r_data_accessors` gives the class `$` / `[[` methods that read the `pub`
`#[r_data]` fields of the type and `$<-` / `[[<-` methods that write them in
place. S4 takes one exact field name. Its `[[` and `[[<-` refuse unused
arguments, as `dots = empty` does, as do `[[`, `as.list()` and `[[<-` on an
S3 bare pointer. All three systems accept `exact` on reads via `[[`.
`r_data_accessors = "get"` generates the
reading methods only, for a class that keeps its own `$<-`.
`r_data_accessors = "read_only"` generates the reading methods and a `$<-` /
`[[<-` that refuses every field with `miniextendr_read_only_field` (#2268);
one field is made read-only with `#[r_data(read_only)]` on it, which R6 and
S7 classes use too. The type needs an
`#[r_data] _r: RSidecar` selector and at least one `pub` `#[r_data]` field.
The impl block is refused when one of its own methods is a generated method
(`s3(generic = "$<-")` next to the setters, for example). The R behaviour
is described in [Field syntax on S3, S4 and env classes](CLASS_SYSTEMS.md#field-syntax-on-s3-s4-and-env-classes).

| Option alongside `r_data_accessors` | Where | Effect |
|---|---|---|
| `lookup = "strict"` (default) or `lookup = "list"` | `s3(...)` | Strict lookup reports an unknown field name. List lookup returns `NULL` for an unknown name. Both match names exactly. |
| `list_methods` | `s3(...)`, alongside `lookup = "list"` | Also generate `length`, `[`, `c`, `unlist` and `with`, plus validated `[<-` on writable classes. Use `list_methods(selective)` to skip unselected getters on `[`. See [The other list operations](CLASS_SYSTEMS.md#the-other-list-operations). |
| `fallback = "Self::column"` | `s3(...)`, `s4(...)`, `env(...)` | Call `fn(&Self, &str) -> Option<T>` for a name the fields do not supply. `Some(value)` supplies the result. |
| `fallback_names = "Self::column_names"` | Alongside `fallback` | Call `fn(&Self) -> Vec<String>` to include the dynamic names in completion. See [A fallback for names no field has](CLASS_SYSTEMS.md#a-fallback-for-names-no-field-has). |

### vctrs-Specific Options

What the constructor returns says what the class holds. The attribute can say the
same, and generates the same R code:

```rust
#[miniextendr(vctrs(abbr = "pct"))]                                 // from the type
impl Percent {
    pub fn new(x: Vec<f64>) -> Vec<f64> { x }
}

#[miniextendr(vctrs(kind = "vctr", base = "double", abbr = "pct"))] // from the attribute
impl Percent {
    pub fn new(x: Vec<f64>) -> Vec<f64> { x }
}
```

| Option | Type form: the constructor returns | Effect |
|---|---|---|
| `kind = "vctr"`, `base = "double"` | `Vec<f64>`, and likewise for the other vectors | A vector of that R type (`new_vctr()`) |
| `kind = "list_of"`, `ptype = "integer()"` | `Vec<Vec<i32>>` | A list whose elements have that prototype (`new_list_of()`). `ptype` is an R expression. |
| `kind = "rcrd"` | a struct of two or more named fields with `#[derive(IntoList)]` | A record (`new_rcrd()`) |
| `inherit_base_type = true` | | Put the base type in the class vector |
| `abbr = "pct"` | | `vec_ptype_abbr()` |

Written options are checked against the type: a contradiction is a compile error at
the option. Options left out come from the type, so a return type that doesn't fix the
R type (`Vec<i64>`, `SEXP`, `List`, `-> impl IntoR`) needs them, and so does a class
without a constructor. `base` alone means `kind = "vctr"`. `#[derive(Vctrs)]` reads its
fields in the same way. See
[The Base Vector](VCTRS.md#the-base-vector-type-or-attribute).

On a static method, `#[miniextendr(vctrs(format))]` supplies the class's
`format` implementation. Other protocol names include `vec_proxy`,
`vec_proxy_equal`, `vec_proxy_compare`, `vec_proxy_order`, `vec_restore`,
`obj_print_data`, `obj_print_header` and `obj_print_footer`. See the
[vctrs impl block examples](VCTRS.md#impl-block-approach-rust-backed-protocol-methods).

### Method-Level Attributes

Methods inside impl blocks can have per-method attributes nested under the class
system keyword:

```rust
#[miniextendr(s3)]
impl Person {
    // Override the S3 generic name
    #[miniextendr(s3(generic = "print"))]
    pub fn show(&mut self) { println!("{}", self.name); }

    // Override the class suffix for double-dispatch
    #[miniextendr(s3(generic = "vec_ptype2", class = "my_vctr.my_vctr"))]
    pub fn ptype2_self(&self) -> SEXP { /* ... */ }

    // Generate as.data.frame.Person
    #[miniextendr(as = "data.frame")]
    pub fn as_df(&self) -> List { /* ... */ }

    // Rust-only: no R wrapper
    #[miniextendr(skip)]
    pub fn internal_helper(&self) { /* ... */ }

    // Parameter defaults
    #[miniextendr(defaults(n = "1"))]
    pub fn increment_by(&mut self, n: i32) { self.value += n; }
}
```

#### Shared Method Attributes (all class systems)

| Attribute | Effect |
|-----------|--------|
| `skip` | Don't generate an R wrapper for this method, in any class system and on trait methods alike. The method stays Rust-only, so its signature is free: it may be `unsafe`, `async` or generic, and take or return types R can't convert |
| `constructor` | Mark as the constructor, in any class system. Without a mark, a receiver-less `new` returning `Self` or `ExternalPtr<Self>` is the constructor, else the type's one receiver-less method returning `Self`. A constructor not named `new` is also a static method under its own name (see [Constructor Patterns](CLASS_SYSTEMS.md#constructor-patterns)) |
| `generic = "..."` | Override S3/S4/S7 generic name |
| `receiver = "..."` | S3/S4 with `generic`: the receiver formal, for another package's generic whose first argument is not `x`. R's own generics (`summary(object, ...)`) are known; see [Methods on an existing generic](CLASS_SYSTEMS.md#methods-on-an-existing-generic-s3-and-s4) |
| `no_dots` | S3/S4 with `generic`: no `...` after the parameters (`show(object)`, `length(x)`); S7: see below |
| `class = "..."` | Override S3 class suffix |
| `as = "..."` | Generate `as.<target>()` coercion method; the trait form is `#[miniextendr] impl RCoerceCharacter for Person` (below) |
| `defaults(p = "val")` | R-side parameter defaults (on `Missing<T>`, as `default = "..."` above) |
| `check_interrupt` | Insert interrupt check |
| `strict` / `no_strict` | Override checked integer conversion for this method |
| `coerce` / `no_coerce` | Type coercion override |
| `strict(p, ...)` / `no_strict(p, ...)` / `coerce(p, ...)` / `no_coerce(p, ...)` | Override conversion for the named parameters |
| `wrap = "r6"` | Explicitly wrap the return in R6 (also `s7`, `s4`, `s3`, `env`, `vctrs`); see explicit cross-class return wrapping above |
| `serialize` | Convert the complete return value through `AsSerialize<T>` |
| `rng` | RNG state management. A `&RngGuard` parameter does the same without the attribute, and receives the guard. `rng(seed = ..)` is for standalone functions only (a compile error here) |
| `unwrap_in_r` | Return `Result<T, E>` as a value instead of raising on `Err`: `Ok(v)` is `v`, `Err(e)` is `list(error = "<message>")`. The same as an `AsResult<T, E>` return type |
| `lifecycle = "..."` / `lifecycle(...)` | The method's lifecycle stage and its details, or a stage marker in the return type ([LIFECYCLE.md](LIFECYCLE.md)) |
| `r_name = "..."` / `postfix = "_impl"` | Set the R method name or append a suffix to its Rust name. |
| `r_entry = "..."` | Inject R code at method entry |
| `r_post_checks = "..."` | Inject R code after checks |
| `r_on_exit = "..."` | Register `on.exit()` cleanup |
| `match_arg(p)` / `choices(p = "a, b")` | Validate `p` with `match.arg()` (see [Parameter Attributes](#parameter-attributes)) |
| `match_arg_several_ok(p)` / `choices_several_ok(p = "a, b")` | Accept multiple choices for the named parameter. For the inline spelling, put `several_ok` alongside `match_arg` or `choices(...)` on the parameter. |
| `aliases(p(grey = "gray"))` | Accept an exact alias for a choice of `p` declared by `choices` or `choices_several_ok`. The same spelling works on a trait impl method. |
| `option(p = "pkg.mode")` | Use the R option for an omitted or `NULL` choice parameter `p` ([Parameter Attributes](#parameter-attributes)) |
| `no_default(p, q)` | The R formals of the choice parameters `p` and `q` have no default ([Parameter Attributes](#parameter-attributes)) |
| `inherits(p = "cls_a, cls_b")` | R check `inherits(p, c(...))` |
| `inherits(p(class = "cls_a, cls_b", message = "..."))` | The same check, failing with your message |
| `inherits(p(class = "cls", when(class = "df_a, df_b", message = "...")))` | The same check; a refused value of a `when` class gets that message instead ([Hints for common wrong classes](#hints-for-common-wrong-classes)) |
| `not_inherits(p = "cls_a, cls_b")` | R check `!inherits(p, c(...))`: `p` must inherit from none of the classes |
| `not_inherits(p(class = "cls_a, cls_b", message = "..."))` | The same check, failing with your message |
| `no_na(p, q)` | R check `!anyNA(p)`; on a type that reads more values as missing than `anyNA()` sees (`AsNumeric*`, `AsInteger*`, `AsCharacter*`, and aliases or derived newtypes of them), the converted value is checked too; on an `Either`, only after the conversion, for the arm taken ([Parameter Attributes](#parameter-attributes)) |
| `no_na(p(message = "..."))` | The same check, failing with your message |
| `coerce(p, q)` on references | Convert the custom reference parameters `p` and `q` through their own `TryFromSexp` instead of borrowing external values ([Parameter Attributes](#parameter-attributes)); also on trait declarations, whose impls take it from the declaration ([TRAIT_ABI.md](TRAIT_ABI.md#argument-types)) |
| `preconditions` / `no_preconditions` | Keep or drop the type-derived R checks of this method's parameters, over the impl block's (see [R-side preconditions](#r-side-preconditions-markers-and-defaults)) |
| `call = none` | Omit the call on this method, including on S3 dispatch. Omit the option on both method and impl for [normal attribution](CALL_ATTRIBUTION.md#omitting-calls-on-class-and-trait-methods). |
| `preconditions(p, q)` / `no_preconditions(p)` | The same for the named parameters only, over the method's own |
| `r_name(p = "p.name")` | The R formal of `p` ([Declared R formals](#declared-r-formals)); not on trait methods or S7 property accessors |

An S4 instance method uses `s4_<R method name>` as its default generic:
`r#type` becomes `s4_type`, `r_name = "kind"` gives `s4_kind`, and
`postfix = "_code"` gives `s4_type_code`. An explicit `s4(generic = "category")`
uses exactly `category`, without the prefix (it can't be combined with
`r_name`), and defines it only when no generic or function of that name is
visible, so `s4(generic = "show", no_dots)` adds a method
to `methods::show`. Two instance methods of one impl block on the same generic
are a compile error, since the second `setMethod()` would replace the first.

Valid `as = "..."` targets: `data.frame`, `list`, `character`, `numeric`, `double`,
`integer`, `logical`, `matrix`, `vector`, `Date`, `POSIXct`, `complex`,
`raw`, `environment`, `function`, `tibble`, `data.table`, `array`, `ts`.
Each has a trait that writes the same R method from an impl of its own:

```rust
#[miniextendr]
impl RCoerceDataFrame for Person {
    /// One row.
    fn as_data_frame(&self) -> Result<DataFrame, RCoerceError> { /* ... */ }
}
```

The impl takes no class system, because the impl block of the class decides it.
[R_COERCE.md](R_COERCE.md) compares the two forms and lists the traits.

#### R6-Specific Method Attributes

```rust
#[miniextendr(r6)]
impl MyClass {
    // Private method (R6 convention: prefixed with .)
    #[miniextendr(r6(private))]
    pub fn internal_calc(&self) -> f64 { /* ... */ }

    // Active binding getter
    #[miniextendr(r6(active, prop = "count"))]
    pub fn get_count(&self) -> i32 { self.count }

    // Active binding setter
    #[miniextendr(r6(setter, prop = "count"))]
    pub fn set_count(&mut self, value: i32) { self.count = value; }

    // Destructor
    #[miniextendr(r6(finalize))]
    pub fn cleanup(&mut self) { /* ... */ }
}
```

R6 uses the name `finalize` during garbage collection. Give ordinary public,
private and active members a different R name. To declare a finalizer, use
`r6(finalize)` as above. On a cloneable class, mark the private deep-copy
hook with `r6(deep_clone)`. A public method named `deep_clone` remains an
ordinary method.

#### S7-Specific Method Attributes

`s7(no_shortcut)` omits the direct `Class_method()` shortcut for an instance
method. Call the generic for S7 dispatch. When there is no shortcut (including
operator names such as `[[`), the method's `@param` descriptions appear with
its call in Details. With a shortcut they appear in Arguments instead.

`s7(fallback)` registers a method
for `class_any`, and `s7(getter, deprecated = "Use size instead")` marks a
property as deprecated.

```rust
#[miniextendr(s7)]
impl MyClass {
    // Computed property getter
    #[miniextendr(s7(getter, prop = "area"))]
    pub fn get_area(&self) -> f64 { self.width * self.height }

    // Property setter
    #[miniextendr(s7(setter, prop = "area"))]
    pub fn set_area(&mut self, value: f64) { /* ... */ }

    // Property validator: runs before the setter and in the constructor
    #[miniextendr(s7(validate, prop = "area"))]
    pub fn validate_area(value: f64) -> Result<(), String> {
        if value < 0.0 { Err("area must be non-negative".into()) } else { Ok(()) }
    }

    // Property with defaults + constraints
    #[miniextendr(s7(getter, required))]      // no default, must be provided
    pub fn name(&self) -> String { self.name.clone() }

    #[miniextendr(s7(getter, frozen))]        // immutable after creation
    pub fn id(&self) -> i32 { self.id }

    #[miniextendr(s7(getter, default = "0"))] // R expression for default
    pub fn score(&self) -> f64 { self.score }

    // Remove ... from generic signature
    #[miniextendr(s7(no_dots))]
    pub fn length(&self) -> i32 { self.len }

    // Multiple dispatch: the receiver `x`, then the leading parameter `other`
    #[miniextendr(s7(dispatch = "x, other"))]
    pub fn combine(&self, other: &Self) -> Self { /* ... */ }

    // Ops operator: dispatches on (e1, e2); the operand is named `e2`
    #[miniextendr(s7(generic = "+"))]
    pub fn add(&self, e2: &Self) -> Self { /* ... */ }

    // Another package's generic, attached when that package loads
    #[miniextendr(s7(generic = "generics::tidy"))]
    pub fn tidy(&self) -> DataFrame { /* ... */ }

    // Type conversion methods
    #[miniextendr(s7(convert_from = "OtherClass"))]
    pub fn from_other(other: OtherClass) -> Self { /* ... */ }

    #[miniextendr(s7(convert_to = "OtherClass"))]
    pub fn to_other(&self) -> OtherClass { /* ... */ }
}
```

---

## Trait Definitions

```rust
#[miniextendr]
pub trait Counter {
    fn value(&self) -> i32;
    fn increment(&mut self);
    fn default_initial() -> i32 { 0 }  // static method
}
```

Generates cross-package ABI:
- `TAG_Counter`: type tag constant
- `CounterVTable`: function pointer table
- Method shims: `extern "C"` trampolines with `with_r_unwind_protect`
- `CounterView`: runtime dispatch wrapper

Put `#[miniextendr]` on the trait itself. On a method **in the trait declaration**,
three options describe the interface inherited by its implementations:

| Method attribute | Effect |
|---|---|
| `#[miniextendr(skip)]` | Leave this Rust method out of the vtable and R wrappers. |
| `#[miniextendr(r_name = "size")]` | Name the method in R. An explicit `r_name` on an impl method overrides the inherited name. |
| `#[miniextendr(coerce(values))]` or `#[miniextendr(coerce)] values: &Values` | Use the named reference parameter's own conversion in the view, vtable shim and implementing wrappers. See [Trait ABI argument types](TRAIT_ABI.md#argument-types). |

**Constraints:**
- Methods must take `&self` or `&mut self` (not `self` by value)
- No async methods
- No generic method parameters (trait-level generics are OK)
- No `unsafe fn` methods, except `#[miniextendr(skip)]` ones (see [`unsafe fn`](#unsafe-fn))
- Static methods work (resolved at compile time, not in vtable)

### Trait Impl Blocks

```rust
#[miniextendr(s3)]
impl Counter for MyCounter {
    fn value(&self) -> i32 { self.val }
    #[miniextendr(dots = empty)]
    fn increment(&mut self) { self.val += 1; }
}
```

Here `increment(counter, by = 2)` reports an unused argument before mutating
the counter. Put the [dots check](DOTS_TYPED_LIST.md#refusing-unused-arguments-the-dots-role)
on the impl method whose R wrapper accepts `...`. Trait methods support
`empty` and `empty(allow = [...], class = ...)` only.

Use `#[miniextendr(env, blanket)]` on `impl Trait for ConcreteType` when a
blanket Rust implementation already covers that type. The macro uses the
method signatures in the annotated block to generate ABI and R wrappers.
Calls run the existing blanket implementation.

---

## Structs

### ALTREP via `#[miniextendr]` Is Removed

`#[miniextendr]` no longer generates ALTREP classes. Applying the old ALTREP
attributes (`class`, `base`) to a struct of any shape is a compile error with
migration guidance. Use the per-family ALTREP derives instead:

```rust
use miniextendr_api::prelude::*;

#[derive(AltrepInteger)]
#[altrep(len = "len", elt = "value", class = "MyInts")]
pub struct LazyInts {
    value: i32,
    len: usize,
}
```

See [ALTREP.md](ALTREP.md) for the full derive surface.

### Struct → ExternalPtr (default)

```rust
#[miniextendr]
pub struct Point { x: f64, y: f64 }
```

Derives `ExternalPtr`, which implements `TypedExternal`. The struct lives as an opaque
R external pointer. This is the default for **any** field count — a bare 1-field
struct is ExternalPtr too, not ALTREP.

The type accepts the same helpers as `#[derive(ExternalPtr)]`. For example,
`#[externalptr(s3, restored(class = "pkg_saved"))]` below `#[miniextendr]`
selects the field-accessor class system and adds an error class for a restored
pointer. `#[r_data]` goes on the `RSidecar` selector and individual fields.
See the [external pointer field guide](EXTERNALPTR.md#rsidecar-r-data-fields).

Override with an explicit mode:

```rust
#[miniextendr(externalptr)]
pub struct Wrapper(Vec<i32>);   // ExternalPtr (same as the default)

#[miniextendr(list)]
pub struct Wrapper(Vec<i32>);   // List conversion instead of ExternalPtr
```

### Struct Mode Overrides

When no explicit mode attribute (`list` / `dataframe` / `externalptr`) is also
present, `prefer = "list"` and `prefer = "dataframe"` resolve to the **same full
mode** as their explicit counterparts. Only `prefer = "native"` has no
explicit-mode counterpart: it generates `ExternalPtr` with
`#[externalptr(no_into_r)]` plus the
`PreferRNativeType` derive, whose `IntoR` needs the struct to implement
`RNativeType` (a `#[repr(transparent)]` newtype with
`#[derive(Clone, Copy, RNativeType)]`). See `expand_struct` in
`miniextendr-macros/src/struct_enum_dispatch.rs` for the resolution logic.

| Syntax | Result |
|--------|--------|
| `#[miniextendr]` (no mode attr) | ExternalPtr |
| `#[miniextendr(list)]` | `IntoList` + `TryFromList` + `PreferList` + `TryFromSexp` |
| `#[miniextendr(dataframe)]` | `DataFrameRow` + companion type |
| `#[miniextendr(dataframe(columns))]` | A whole frame as named `RVector` fields, for both arguments and returns |
| `#[miniextendr(externalptr)]` | `ExternalPtr` + `TypedExternal` |
| `#[miniextendr(prefer = "list")]` | Same as `#[miniextendr(list)]` — full list mode (`IntoList` + `TryFromList` + `PreferList` + `TryFromSexp`) |
| `#[miniextendr(prefer = "dataframe")]` | Same as `#[miniextendr(dataframe)]` — full dataframe mode (`DataFrameRow` + companion type) |
| `#[miniextendr(prefer = "externalptr")]` | ExternalPtr (explicit; identical to the no-mode-attr default) |
| `#[miniextendr(prefer = "native")]` | `ExternalPtr` + `#[externalptr(no_into_r)]` + `PreferRNativeType` (needs `RNativeType`) |

`#[externalptr(no_into_r)]` keeps the `PreferRNativeType` derive's concrete
`IntoR` (which routes through `AsRNative`) from colliding with the blanket
`impl<T: IntoExternalPtr> IntoR` (E0119, #1283): such a type does not implement
`IntoExternalPtr`, so its default `IntoR` is the native representation. The
`AsExternalPtr` call-site wrapper and a function-level `prefer = "externalptr"`
still return it as an external pointer.

#### List Mode

`#[miniextendr(list)]` makes a struct round-trip with an R **list**. It expands
to three derives and a `TryFromSexp` implementation that reads the struct
directly from a list argument:

| Derive | Direction | Role |
|--------|-----------|------|
| `IntoList` | Rust → R | `struct` → R list (one element per field) |
| `TryFromList` | R → Rust | R list → `struct` (one field per element) |
| `PreferList` | Rust → R | writes the `IntoR` impl so the struct can be **returned directly** from a `#[miniextendr]` fn — it routes through `IntoList` |

```rust
#[miniextendr(list)]
pub struct Record {
    pub name: String,
    pub value: i32,
}

#[miniextendr]
pub fn make_record() -> Record {
    Record { name: "test".into(), value: 42 }
}
// R: make_record()  ->  list(name = "test", value = 42L)
```

**Field shape determines list shape:**

| Struct kind | R list produced |
|-------------|-----------------|
| Named (`struct R { a, b }`) | named list — `list(a = …, b = …)` |
| Tuple (`struct R(A, B)`)    | unnamed list — `list(…, …)` (positional) |
| Unit (`struct R`)           | empty list — `list()` |

**Field type requirements.** Each field's type must implement `IntoR` where the
field is written (`IntoList`) and an owned `TryFromSexp` conversion where it is
read (`TryFromList`). Use `Vec<f64>` rather than `&[f64]` for a numeric field.
Use `RVector<f64>` instead to keep a numeric child rooted without copying it
into Rust or forcing ALTREP storage. Nested list-mode structs work as fields
too. The list holds each element at its natural R type. This
includes scalars (`i32`, `f64`, `String`, `bool`), vectors (`Vec<f64>`,
`Vec<i32>`, `Vec<String>`), and `Option<T>` (`None` → `NA` for a scalar `T`,
`NULL` for a vector):

```rust
#[miniextendr(list)]
pub struct FitResult {
    pub estimate: Vec<f64>,   // numeric vector element
    pub sigma: f64,           // length-1 numeric element
}
```

The derive and `list!` evaluate and convert values in order. Each result gets
its own names and class vectors. Editing the attributes in place leaves other
results and future calls unchanged. Literal labels are cached as UTF-8 once
per expansion, including repeated or empty names in `list!`.

**Skipping fields.** `#[list(...)]` on a field omits it. Reading is R to Rust
(`TryFromList`), writing is Rust to R (`IntoList`):

| Field option | Reading an R list | Writing an R list | The field's type needs |
|---|---|---|---|
| none | read | written | `TryFromSexp`, `IntoR` |
| `#[list(skip)]` | `Default::default()` | left out | `Default` |
| `#[list(skip_read)]` | `Default::default()` | written | `Default`, `IntoR` |
| `#[list(skip_write)]` | read | left out | `TryFromSexp` |

`skip_read` and `skip_write` together mean the same as `skip`. The options work
with `#[miniextendr(list)]` and with `#[derive(IntoList)]` and
`#[derive(TryFromList)]`, alone or together; a derive on its own asks only for
the traits of its direction. An element of the R list named like a field that is
not read is ignored, as any other unknown name is.

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;

#[miniextendr(list)]
pub struct Fit {
    pub coefficients: Vec<f64>,
    #[list(skip)]
    temporary: Vec<f64>,           // never in the list; empty after reading
    #[list(skip_read)]
    pub converged: bool,           // in the list; `false` after reading
    #[list(skip_write)]
    pub starting_values: Vec<f64>, // read from the list, not written back
}
// Reads:  list(coefficients = ..., starting_values = ...)
// Writes: list(coefficients = ..., converged = ...)
```

In a tuple struct, each direction counts only its own fields. `struct
P(#[list(skip_read)] bool, i32)` writes `list(TRUE, 1L)` and reads `list(1L)`,
so it does not read back the list it writes.

**Classing the list.** `#[into_list(class = "...")]` on the struct sets the
list's `class` attribute, with one name or a bracketed list of them. The list
gets exactly those classes (no implicit `"list"`), so S3 methods dispatch on
it. It applies wherever `IntoList` builds the list: list mode, `PreferList`,
and `AsList`. `TryFromList` does not check the class. Put the attribute after
`#[miniextendr(list)]`; `class = ...` inside `#[miniextendr(list, ...)]` is an
error.

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;

#[miniextendr(list)]
#[into_list(class = ["fit_summary", "summary"])]
pub struct FitSummary {
    pub estimate: f64,
    pub n: i32,
}
// R: structure(list(estimate = ..., n = ...), class = c("fit_summary", "summary"))
```

**Reading a list.** Use the type itself as an argument. Named fields are read
by name, so R callers need not supply them in declaration order. The returned
list is new; changing the Rust value does not edit the caller's list.

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;

#[miniextendr(list)]
pub struct Config {
    pub name: String,
    pub enabled: bool,
}

#[miniextendr]
pub fn toggle(mut config: Config) -> Config {
    config.enabled = !config.enabled;
    config
}
// R: toggle(list(enabled = TRUE, name = "test"))
//    -> list(name = "test", enabled = FALSE)
```

If the type has a different default input representation, derive just
`TryFromList` for explicit `Config::try_from(list)` or `list.try_into()`.
Both paths use the same field reader.

A field whose type is written `Option<T>` or `Nullable<T>` is optional: it is
`None` when the list has no element of its name, as it is for `NULL`. An absent
field of any other type is a `MissingField` error. A value of the wrong type is
an error that names the field, for optional fields too:

<!-- docs-examples-check -->
```rust
use miniextendr_api::miniextendr;

#[miniextendr(list)]
pub struct Rule {
    start: f64,
    every: Option<f64>,
}

#[miniextendr]
pub fn next_dose(rule: Rule) -> f64 {
    rule.start + rule.every.unwrap_or(24.0)
}
// next_dose(list(start = 1))                 25
// next_dose(list(every = 12))                Error: ... missing field 'start'
// next_dose(list(start = 1, every = "x"))    Error: ... entry 'every': expected numeric, got character
```

A `DuplicateName` error says that a field's name appears more than once in the
list, since the struct could keep only one of the values. Other repeated names
are ignored, as unknown names are.

#### DataFrame Mode

```rust
#[miniextendr(dataframe)]
pub struct Obs {
    pub id: i32,
    pub score: f64,
}

#[miniextendr]
pub fn make_obs() -> ObsDataFrame {  // companion type
    ObsDataFrame::from(vec![
        Obs { id: 1, score: 0.5 },
        Obs { id: 2, score: 0.8 },
    ])
}
// R: data.frame(id = c(1L, 2L), score = c(0.5, 0.8))
```

Row mode derives only `DataFrameRow`; the companion already implements
`IntoR`. Add `#[derive(IntoList)]` explicitly if individual rows also need list
conversion.

`#[dataframe(...)]` options work on the struct and its fields with either
`#[miniextendr(dataframe)]` or `#[derive(DataFrameRow)]`. For example,
`#[dataframe(name = "ObsFrame")]` changes the companion type's name, and
`#[dataframe(rename = "observation_id")]` changes a field's column name. See
[DATAFRAME.md](DATAFRAME.md) for the available options.

Use `#[miniextendr(dataframe(columns))]` when the struct holds whole columns
rather than a single row. There is no companion type. `RVector<Option<T>>`
allows missing cells; `Option<RVector<T>>` allows the column to be absent.
Use `#[dataframe(rename = "...")]` for the R name of a field and
`#[miniextendr(dataframe(columns, exact))]` to reject extra columns.
See [typed columns](DATAFRAME_INTERFACE.md#typed-columns-without-decoding-rows).

---

## Enums (Fieldless)

### Default → RFactor

```rust
#[miniextendr]
#[derive(Copy, Clone)]
pub enum Season {
    Spring,
    Summer,
    Autumn,
    Winter,
}
```

Generates `MatchArg` + `RFactor` + `IntoR` + `TryFromSexp`. The enum maps to
an R factor with levels matching variant names, and so do `Vec<Season>`,
`Box<[Season]>` and `Vec<Option<Season>>` (`NA` for `None`).

```r
s <- get_season()  # factor("Summer", levels = c("Spring", "Summer", "Autumn", "Winter"))
```

### MatchArg Mode

```rust
#[miniextendr(match_arg)]
#[derive(Copy, Clone)]
pub enum Verbosity {
    Quiet,
    Normal,
    Verbose,
}
```

Like RFactor but uses R's `match.arg()` semantics with partial matching. The enum
maps to a character scalar in R, validated against the allowed choices.

### Explicit Factor

```rust
#[miniextendr(factor)]  // same as default, but explicit
#[derive(Copy, Clone)]
pub enum Color { Red, Green, Blue }
```

---

## Conditional Compilation

`#[cfg(...)]` and `#[cfg_attr(...)]` work wherever Rust accepts them in a
`#[miniextendr]` item, and the generated code follows the compiled item:

| Gate on | A gated-off member has no |
|---|---|
| the function, impl block or trait itself (before or after `#[miniextendr]`) | C wrapper, registration, R function or class |
| a function, inherent method or trait method parameter | R formal or native argument |
| an impl method or associated item | C wrapper, registration, R method or docs |
| a trait method | vtable slot or R method |
| a trait impl method | wrapper (an alternative under another gate takes its place) |
| an enum variant | factor level or `match_arg` choice |
| a struct field | column, list element or sidecar accessor |

```rust
#[miniextendr]
pub fn read(path: &str, #[cfg(feature = "json")] json: bool) -> String { todo!() }

#[miniextendr(r6)]
impl Reader {
    #[cfg(feature = "json")]
    pub fn read_json(&self, text: &str) -> String { todo!() }

    #[cfg_attr(feature = "short-names", miniextendr(r_name = "read"))]
    pub fn read_text(&self, text: &str) -> String { todo!() }
}

#[miniextendr]
pub enum Format {
    Csv,
    #[cfg(feature = "json")]
    Json,
}
```

The macro resolves the gates before it reads the item, so item-wide decisions
use only the enabled members: constructor inference, S7 property pairing, name
collisions, factor levels and R formals. A `cfg_attr` can add `miniextendr`
options (`r_name`, `skip`, `check_interrupt`, ...) as well as other gates. Keep a
conditional S7 property's getter and setter under compatible gates so the
enabled methods still form a property. When a method option names a conditional
parameter, put the option under the same predicate using `cfg_attr`.
A trait's ABI tag covers its enabled
methods, so a trait method gated differently in two packages gives them
different tags: objects of one package then don't implement the other's trait.
Build a producer and its consumers with the same features (#2129).

---

## Automatic Registration

All `#[miniextendr]` items are automatically registered via linkme distributed slices. No manual module declarations are needed -- simply annotate your items with `#[miniextendr]` and they will be available to R at load time.

---

## Derive Macros

These are separate from `#[miniextendr]` but complementary:

| Derive | What It Generates |
|--------|-------------------|
| `ExternalPtr` | Type-safe external pointer wrapper |
| `Altrep` | Full ALTREP class (IntoR + TryFromSexp + registration) |
| `AltrepInteger` / `AltrepReal` / ... | ALTREP for specific vector types |
| `IntoList` | Struct → R list |
| `TryFromList` | R list → Struct |
| `DataFrameRow` | Struct or enum rows → data frame and companion type. See [`#[dataframe(...)]` options](DATAFRAME.md#container-attributes). |
| `RFactor` | Enum ↔ R factor. For tuple variants wrapping another factor, see [`interaction` and `sep`](ENUMS_AND_FACTORS.md#interaction-factors). |
| `MatchArg` | Enum ↔ R character with `match.arg()` |
| `RNativeType` | Newtype for native R types |
| `PreferList` | `IntoR` through list |
| `PreferExternalPtr` | `IntoR` through ExternalPtr, for a hand-written `TypedExternal` |
| `PreferRNativeType` | `IntoR` through native SEXP |
| `AllEqual` | Field-by-field comparison with `#[all_equal(...)]` on the type or field. See [Class systems](CLASS_SYSTEMS.md). |
| `RCondition` | R condition classes, messages and data fields from `#[condition(...)]`. See [Conditions](CONDITIONS.md). |
| `TryFromSexp` / `IntoR` | Newtype conversions in each direction. `#[try_from_sexp(validate = path)]` validates incoming values. See [Extending miniextendr](EXTENDING_MINIEXTENDR.md). |
| `IsNA` | Delegate the NA check to the inner type of a transparent newtype. |
| `Vctrs` | vctrs-compatible S3 class (feature-gated). See the [vctrs attribute tables](VCTRS.md#attributes-reference). |
| `PreferVctrs` | `IntoR` through `Vctrs` (feature-gated) |

The `#[miniextendr]` attribute on structs/enums is a convenience that calls the
appropriate derives internally. List and dataframe modes expand to normal
`#[derive(...)]` invocations, so `#[into_list(...)]` and `#[list(...)]` in list mode and
`#[dataframe(...)]` in dataframe mode work alongside other derives on the struct.

## See Also

- [CLASS_SYSTEMS.md](CLASS_SYSTEMS.md): all 6 class systems with examples
- [S3_METHODS.md](S3_METHODS.md): detailed S3 print/format guide
- [DOTS_TYPED_LIST.md](DOTS_TYPED_LIST.md): dots and typed_list validation
- [ALTREP.md](ALTREP.md): ALTREP deep dive
- [DATAFRAME.md](DATAFRAME.md): DataFrame conversion (derive + serde + columnar)
- [SERDE_R.md](SERDE_R.md): serde integration for direct Rust-R serialization
- [ERROR_HANDLING.md](ERROR_HANDLING.md): tagged-condition transport, `unwrap_in_r`, panic handling
- [LIFECYCLE.md](LIFECYCLE.md): deprecation/experimental lifecycle attributes
- [TRAIT_ABI.md](TRAIT_ABI.md): cross-package trait dispatch
