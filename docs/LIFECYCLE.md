# Lifecycle Integration

miniextendr integrates with the [lifecycle](https://lifecycle.r-lib.org/) R package to mark functions as experimental, superseded, deprecated or defunct. You name the stage in the return type or in an attribute, and the macro writes the badge, the runtime signal and the roxygen tags.

## Quick Start

Name the stage in the return type:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{Experimental, miniextendr};

/// Fit the model with the new solver.
/// @param x Observations.
#[miniextendr]
pub fn fit_fast(x: Vec<f64>) -> Experimental<f64> {
    Experimental(x.iter().sum())
}
```

or in the attribute:

```rust
use miniextendr_api::miniextendr;

/// Fit the model with the new solver.
/// @param x Observations.
#[miniextendr(lifecycle = "experimental")]
pub fn fit_fast(x: Vec<f64>) -> f64 {
    x.iter().sum()
}
```

Both write the same R function. It

1. shows the stage's badge on its help page,
2. calls lifecycle when it runs, here `lifecycle::signal_stage("experimental", "fit_fast()")`,
3. adds `@importFrom lifecycle badge signal_stage` to its roxygen block.

## Lifecycle Stages

| Stage | Type | Attribute | A call from R | Badge |
|-------|------|-----------|---------------|-------|
| Experimental | `Experimental<T>` | `lifecycle = "experimental"` | `signal_stage("experimental", ...)`, silent | experimental |
| Stable | (no marker) | `lifecycle = "stable"` | (nothing) | (none) |
| Superseded | `Superseded<T>` | `lifecycle = "superseded"` | `signal_stage("superseded", ...)`, silent | superseded |
| Soft-deprecated | `SoftDeprecated<T>` | `lifecycle = "soft-deprecated"` | `deprecate_soft(...)`, warns those who call it directly | deprecated |
| Deprecated | Rust's `#[deprecated]` | `lifecycle = "deprecated"` | `deprecate_warn(...)`, warns | deprecated |
| Defunct | `Defunct<T>` | `lifecycle = "defunct"` | `deprecate_stop(...)`, is an error | deprecated |

A stage doesn't change whether the function is exported: a `pub` function is, whatever
its stage, and `noexport` or `internal` keeps it out of `NAMESPACE`.

### Where the marker goes

Around the whole return type, or around the value of a `Result`, `Option` or
`Nullable`, so that `?` works in the body. It combines with `Invisible<T>` and
`Visible<T>` in either order:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{Invisible, SoftDeprecated, miniextendr};

/// Read one number.
/// @param text Text to read.
#[miniextendr]
pub fn read_number(text: String) -> Result<SoftDeprecated<Invisible<f64>>, std::num::ParseFloatError> {
    let value: f64 = text.parse()?;
    Ok(SoftDeprecated(Invisible(value)))
}
```

From Rust, a marker derefs to its value, and `into_inner()` or `.0` takes it out.

The macro recognises a marker by its name. A type alias hides it, and the
function then doesn't compile, since a marker has no conversion of its own. A type
of your own with one of these names gets an error that says so; see
[MACRO_ERRORS.md](MACRO_ERRORS.md#a-type-of-your-own-with-the-name-of-a-return-marker).

## Version, Replacement and Other Details

A type holds no text, so the details are always in `lifecycle(...)`. Next to a
marker it needs no `stage`:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{SoftDeprecated, miniextendr};

/// Fit the model.
/// @param x Observations.
#[miniextendr(lifecycle(
    when = "0.4.0",
    with = "fit_fast()",
    details = "The new solver converges in fewer steps.",
    id = "fit-0.4.0"
))]
pub fn fit(x: Vec<f64>) -> SoftDeprecated<f64> {
    SoftDeprecated(x.iter().sum())
}
```

The attribute form says `lifecycle(stage = "soft-deprecated", when = "0.4.0", ...)`.

| Parameter | Description |
|-----------|-------------|
| `stage` | One of the stages above. Required, unless a marker or `#[deprecated]` names the stage |
| `when` | The version the change came in, `"0.4.0"`. Without it the message says 0.0.0 |
| `what` | What the message calls the function: `"old_fn"`, `"old_fn()"`, `"Person$old()"`, or `"old_fn(arg)"` for one argument. The item's own R name by default |
| `with` | The replacement, in the same spellings |
| `details` | More text for the message |
| `id` | The id lifecycle uses to show a warning once per 8 hours |

## Rust's `#[deprecated]`

`#[deprecated]` is the type-side form of the deprecated stage. It warns Rust callers
and R callers:

```rust
#[deprecated(since = "0.3.0", note = "Use new_fn() instead")]
#[miniextendr]
pub fn old_fn(x: i32) -> i32 {
    x + 1
}
```

This is `lifecycle(stage = "deprecated", when = "0.3.0", with = "new_fn()", details = "Use new_fn() instead")`.
A note that names no call, such as "Use the new API instead", is shown as written and
gives no `with`.

Next to another deprecation stage, `#[deprecated]` gives that stage its version and
note, so Rust callers get the compiler's warning and R users the gentler or the
harder one:

```rust
#[deprecated(since = "0.3.0", note = "Use new_fn() instead")]
#[miniextendr]
pub fn old_fn(x: i32) -> SoftDeprecated<i32> {
    SoftDeprecated(x + 1)
}
```

What `lifecycle(...)` says comes first. `lifecycle = "stable"` next to `#[deprecated]`
warns Rust callers only.

## When Two Places Name a Stage

The same stage twice is fine. These are compile errors:

- a marker and a `stage` that differ, or two different markers;
- `#[deprecated]` on an experimental or superseded function;
- `lifecycle(...)` with details on a function that names no stage anywhere.

## Class Methods

Lifecycle works on impl methods too. Imports are aggregated at the class level:

```rust
#[miniextendr(r6)]
impl MyClass {
    #[miniextendr(lifecycle = "deprecated")]
    pub fn old_method(&self) -> i32 { 0 }

    pub fn new_method(&self) -> Experimental<i32> { Experimental(1) }

    // Constructors and chained methods too.
    pub fn bump(&mut self) -> Superseded<&mut Self> { Superseded(self) }
}
```

A marker in the signature of a `#[miniextendr]` trait's method holds for every type
that implements the trait. For one type, use the attribute on its impl method.

Two kinds of members do half of it so far (#3025): an R6 active binding or an S7
property shows its badge and signals nothing, and a method of a trait impl signals and
shows no badge.

The class-level roxygen block gets a single `@importFrom lifecycle badge deprecate_warn signal_stage` tag covering all methods.

## Requirements

The generated R code imports the `lifecycle` package. Add it to your package's `DESCRIPTION`:

```text
Imports: lifecycle
```

## See Also

- [FEATURES.md](FEATURES.md) -- Feature flags reference
- [CLASS_SYSTEMS.md](CLASS_SYSTEMS.md) -- How lifecycle interacts with class generators
