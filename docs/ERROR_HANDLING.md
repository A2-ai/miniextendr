# Error Handling in miniextendr

This guide covers error handling patterns, panic safety, and best practices for robust R-Rust interop.

## Overview

miniextendr handles three types of errors:

1. **Rust panics** → Converted to R errors
2. **R exits from protected operations** → Rust locals drop, then R resumes the exit
3. **Result errors** → Can be returned as R values or converted to R errors

---

## Panics

### Basic Panic Handling

Rust panics in `#[miniextendr]` functions are automatically caught and converted to R errors:

```rust
#[miniextendr]
pub fn divide(a: i32, b: i32) -> i32 {
    if b == 0 {
        panic!("Division by zero!");
    }
    a / b
}
```

```r
divide(10L, 0L)
# Error: Division by zero!
```

### Panic with Destructors

RAII resources are properly cleaned up when panics occur:

```rust
#[miniextendr]
pub fn process_file(path: &str) -> i32 {
    let _file = File::open(path)?;  // RAII - closed on drop
    let _lock = mutex.lock();        // RAII - released on drop

    if some_condition {
        panic!("Something went wrong!");
        // _file and _lock are STILL dropped before R sees the error
    }
    42
}
```

### How It Works

A wrapper catches Rust panics. A protected R operation also catches an R jump at the call site.

```text
┌─────────────────────────────────────────────────────────┐
│  #[miniextendr] function called from R                  │
├─────────────────────────────────────────────────────────┤
│  1. Enter R_UnwindProtect context                       │
│  2. Create Rust resources (RAII)                        │
│  3. Execute user code                                   │
│     ├── Success: return result                          │
│     ├── Panic: catch_unwind catches it                  │
│     │   └── Drop all Rust resources                     │
│     │   └── Convert panic message to R error            │
│     └── R exit caught at the individual operation       │
│         ├── Unwind the surrounding Rust frames          │
│         └── Continue R's unwind                         │
└─────────────────────────────────────────────────────────┘
```

---

## Result Types

### Automatic Error Conversion

Return `Result<T, E>` for automatic error conversion. A conversion error, such
as the `SexpError` of `list.get_named::<f64>("dose")?`, has its own words for R:
`entry 'dose': expected numeric, got character`. For any other type the R message
is `E`'s `Debug` text, so a `String` error arrives quoted. With the `serde` feature on,
an `E: Serialize + Display` (`String` included) uses its `Display` text
instead:

```rust
#[miniextendr]
pub fn parse_number(s: &str) -> Result<i32, String> {
    s.parse().map_err(|e| format!("Parse error: {}", e))
}
```

```r
parse_number("42")    # 42
parse_number("abc")   # Error: "Parse error: invalid digit found in string"
                      # (no quotes with the serde feature)
```

### Classed errors for R handlers

By default an `Err` is a bare `rust_error` whose message is the error's
`Debug` rendering. Implement `RConditionData` on the error type (or return
`RError`) to raise a custom class vector plus structured fields (`e$value`)
that `tryCatch()` can dispatch on, while keeping `?` composition in Rust.
With `#[derive(RCondition)]` and `#[condition(message = "...")]`, an error
type can supply its own message for both a `Result` return and an argument
conversion without implementing `Debug` or `Display`. See
[CONDITIONS.md](CONDITIONS.md#classed-result-errors-with-rconditiondata-and-rerror).

### Custom Error Types

Any `Debug` error type works, and the message is its `Debug` text:
`validate(101)` below raises `OutOfRange { min: 0, max: 100, got: 101 }`, not
the `Display` text (only an `E: Serialize + Display` under the `serde` feature
uses `Display`). To raise the `Display` text, return an `RError`
(`.map_err(|e| RError::new(e.to_string()))`) or implement `RConditionData`
(see [Classed errors](#classed-errors-for-r-handlers) above):

```rust
use std::fmt;

#[derive(Debug)]
pub enum MyError {
    InvalidInput(String),
    OutOfRange { min: i32, max: i32, got: i32 },
}

impl fmt::Display for MyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            MyError::InvalidInput(s) => write!(f, "Invalid input: {}", s),
            MyError::OutOfRange { min, max, got } =>
                write!(f, "Value {} out of range [{}, {}]", got, min, max),
        }
    }
}

#[miniextendr]
pub fn validate(x: i32) -> Result<i32, MyError> {
    if x < 0 || x > 100 {
        Err(MyError::OutOfRange { min: 0, max: 100, got: x })
    } else {
        Ok(x)
    }
}
```

### Error reports in R

Enable `rootcause` or `exn` on `miniextendr-api` to return that crate's
`Result` directly. Both features can be enabled together. The `rootcause`
feature requires Rust 1.89 or later.

<!-- docs-examples-check -->
```rust
use miniextendr_api::{miniextendr, rootcause};
use rootcause::prelude::ResultExt;

#[miniextendr]
pub fn parse_count(text: &str) -> rootcause::Result<i32> {
    Ok(text.parse::<i32>().context("invalid count").attach("column n")?)
}
```

<!-- docs-examples-check -->
```rust
use miniextendr_api::{exn, miniextendr};
use exn::ResultExt;

#[miniextendr]
pub fn read_count(text: &str) -> exn::Result<i32, std::io::Error> {
    text.parse::<i32>().or_raise(|| std::io::Error::other("invalid count"))
}
```

Both functions return an integer on success. On failure R signals one
`rust_error` with `kind = "result_err"` and the outer context as its message.
Catch the report by its specific class to inspect the cause.

```r
e <- tryCatch(parse_count("bad"), miniextendr_rootcause_error = identity)
conditionMessage(e)         # "invalid count"
conditionMessage(e$parent)  # "invalid digit found in string"
e$attachments               # includes "column n"

e <- tryCatch(read_count("bad"), miniextendr_exn_error = identity)
e$location                  # file, line and column of the outer frame
```

Each level has its own fields. A single cause is a condition in `e$parent`.
When several causes share a level, `e$errors` lists all of them in order.
Each entry has a one-based `index` and a `condition`, so
`conditionMessage(e$errors[[2]]$condition)` reads the second cause.
For `rootcause`, a context's standard error source precedes any child reports.
Visible attachments are formatted as text. Hidden and opaque attachments
stay out of the R condition.

The same conversion works for `rootcause::ReportRef`, `ReportMut`, the
compatibility wrappers `ReportAsError` and `MainReport`, and `exn::Frame`.
Returning a bare `rootcause::report_collection::ReportCollection` reports
the count as the message (for example, `"2 errors"`) and keeps the same
parent and sibling fields. Use `reports.context("invalid rows")` to supply
a message instead. An empty collection returned as `Err` remains an error.

To combine different error types in a function returning `Result<T, RError>`,
use `.map_err(RError::from_condition)?` to keep the report's class and fields.

### Using `anyhow` or `thiserror`

For complex error handling, use standard error crates:

```rust
// With thiserror
use thiserror::Error;

#[derive(Error, Debug)]
pub enum DataError {
    #[error("IO error: {0}")]
    Io(#[from] std::io::Error),
    #[error("Parse error at line {line}: {message}")]
    Parse { line: usize, message: String },
}

#[miniextendr]
pub fn load_data(path: &str) -> Result<Vec<f64>, DataError> {
    let contents = std::fs::read_to_string(path)?;  // Auto-converts io::Error
    // ...
}
```

```rust
// With anyhow
use anyhow::{Context, Result};

#[miniextendr]
pub fn process(path: &str) -> Result<i32> {
    let data = std::fs::read_to_string(path)
        .context("Failed to read input file")?;
    // ...
}
```

### A return value whose conversion fails

The generated code converts the value a function, method, trait method or
`#[r_data]` field returns with `IntoR::try_into_sexp`. When that conversion
fails, R gets the error an `Err` return gives (`e$kind == "result_err"`, the
call of the wrapper): the error's message, classes and fields. Every
`IntoR::Error` implements `RConditionData`, so the classes and fields reach R
wherever the conversion fails; an error type with only a message implements
`message()` alone, and a foreign error converts into `RError`. It is not a
panic, so the message names no file of the framework (#2272).

When a return conversion calls R and fails with the condition R raised
(`IntoR::Error = REvalError`), its handler receives that original condition,
including its class, fields and call. This also applies through a trait View,
including nested calls. The consumer signals any queued warnings first.

`AsSerialize<T>` (and `#[miniextendr(serialize)]`) fails this way when serde
refuses the value, for example a map whose keys are not strings, and so do
`AsJson<T>` / `AsJsonPretty<T>` when `serde_json` refuses it. Their error,
`RSerdeError`, has the class `miniextendr_serde_error`:

```r
tryCatch(int_keyed_map(), miniextendr_serde_error = conditionMessage)
#> [1] "map keys must be strings for R named lists"
```

#### Failed elements of a tuple

Tuples, maps with string keys, lists of vectors and `AsJsonVec<T>` convert
every element before reporting failures. Rows of tuples or maps also check
every row. The conversion raises one error (#2282, #2301):

- the message names every failing position, in the grammar of every batched
  conversion (`... (element 2)`);
- the classes are the ones every failing element has, when they all have the
  same, so a handler for the element's class catches the tuple as it catches
  the element alone; when the classes differ, the error has only the
  `rust_error` classes;
- `e$errors` has one entry per failing element, `list(index, condition)`:
  `index` is its position as R counts it (`2L` for a tuple's second field,
  `c(3L, 2L)` for the second field of the third row of a `Vec` of tuples), and
  `condition` is the condition the element raises when returned alone, with
  its own classes, message and fields. Map value errors also carry `key`, the
  entry's name. In a list of maps the index is `c(row, entry)`. Use the key
  to identify an entry across runs when returning a `HashMap`. For a list of
  vectors, each failed row retains its own condition and any nested errors.

```rust
#[miniextendr]
pub fn summary_pair() -> (i32, AsSerialize<BTreeMap<i32, f64>>) {
    (1, AsSerialize(BTreeMap::from([(1, 2.5)])))
}
```

```r
e <- tryCatch(summary_pair(), miniextendr_serde_error = identity)
conditionMessage(e)
#> [1] "map keys must be strings for R named lists (element 2)"
e$errors[[1]]$index
#> [1] 2
class(e$errors[[1]]$condition)
#> [1] "miniextendr_serde_error" "rust_error" "simpleError" "error" "condition"
```

The element fields stay in `e$errors`, not on the error itself. `e$errors`
lists every failure; only the message stops at the first ten and counts the
rest (`; and N more`). The shared class is decided over all of them. A tuple
inside a tuple field is one element: its entry's condition carries its own
`e$errors`.

---

## R Error API

### panic!() for Errors

Use `panic!()` for unrecoverable errors. The `#[miniextendr]` framework catches panics
and converts them to structured R error conditions via the tagged-condition transport:

```rust
#[miniextendr]
pub fn validate_positive(x: i32) -> i32 {
    if x < 0 {
        panic!("x must be non-negative, got {}", x);
    }
    x
}
```

For recoverable errors, return `Result<T, E>`:

```rust
#[miniextendr]
pub fn check_input(x: i32) -> Result<i32, String> {
    if x < 0 {
        return Err("x must be positive".to_string());
    }
    Ok(x)
}
```

> **Note**: `r_stop()` exists internally but is not part of the public API.
> The `r_error!` macro has been removed. Always use `panic!()` or `Err(...)` instead.

---

## Never Call Rf_error / Rf_errorcall Directly

`miniextendr_api::sys` omits both error functions, including their
`_unchecked` forms. Declaring the symbols yourself bypasses the normal
condition path. A direct `longjmp` skips Rust destructors between the
call and R's jump target. An outer `R_UnwindProtect` can resume the
exit, but the jump has already skipped any local resources, locks, or
borrow guards in those frames.

To evaluate R while holding Rust values, use `RCall::eval_with_handlers`
or `expression::eval_with_handlers`. For a lower-level operation, use
`unwind_protect::call_unwinding` with a callback that holds nothing to drop
across the R call. A thread check alone gives no protection against a jump.

These operations catch the exit immediately and carry its private, rooted
continuation through the surrounding Rust frames. After their destructors
run, the original boundary resumes the R exit. The caller's condition or
restart survives even if cleanup triggers another protected call and GC.

Use `RCall::eval` to receive an R error as a Rust result.

### Use panic!() or Err(...) instead

Both alternatives route through the safe wrapper:

```rust
// Good: framework catches this and raises a simpleError on the R side
#[miniextendr]
pub fn check(x: i32) -> i32 {
    if x < 0 {
        panic!("x must be non-negative");
    }
    x
}

// Also good: Err is transported as a value, raised as simpleError in the R wrapper
#[miniextendr]
pub fn parse(s: &str) -> Result<i32, String> {
    s.parse().map_err(|e| format!("parse failed: {e}"))
}
```

Both produce an R condition with class `c("rust_error", "simpleError", "error", "condition")` --
the same hierarchy as `stop()`. R code can catch them at any level:

```r
tryCatch(check(-1L), error = function(e) cat("caught:", conditionMessage(e), "\n"))
# caught: x must be non-negative
```

### Resources skipped by a raw R exit

The outer guard's cleanup marker accounts only for its own bookkeeping.
There is no fixed bound on what a raw `longjmp` may skip. A file handle,
lock or buffer owned by a skipped frame can remain live. A Rust panic
caught by a generated wrapper instead unwinds Rust locals and returns a
tagged condition to R.

### Warnings

`r_warning` calls R immediately. A handler can exit, and `options(warn = 2)`
turns a warning into an error. Use `defer_warning!` to finish the Rust
body before signalling.

```rust
use miniextendr_api::defer_warning;

#[miniextendr]
pub fn risky_operation(x: i32) -> i32 {
    if x > 1000 {
        defer_warning!("Large value may cause performance issues");
    }
    expensive_computation(x)
}
```

### Console Output

Print to R's console (not stderr):

```rust
use miniextendr_api::{r_print, r_println};

#[miniextendr]
pub fn verbose_function() {
    r_println!("Starting computation...");
    // ... work ...
    r_println!("Done!");
}
```

---

## Tagged-Condition Transport

Rust-origin failures (panics, `Result::Err`, `Option::None`) are transported as
**tagged SEXP values** back to R, and the generated R wrapper inspects the value and raises a
structured R condition. This ensures all Rust destructors have fully completed before R sees
the error, and gives R code a typed condition class to catch.

This is the **only** transport for `#[miniextendr]` functions and methods. The
`unwrap_in_r` attribute (orthogonal to the transport) instead returns `Result<T, E>`
to R as a value: `Ok(v)` is `v` and `Err(e)` is `list(error = "<message>")`, so `Err`
never traverses the condition pipeline.

### What Gets Caught

The transport intercepts three failure modes:

| Failure | Error kind | Example |
|---------|-----------|---------|
| Rust panic | `"panic"` | `panic!("oops")` |
| `Result::Err` | `"result_err"` | `Err("bad input".to_string())` |
| A failed return conversion | `"result_err"` | an `AsSerialize` of a map whose keys are not strings ([above](#a-return-value-whose-conversion-fails)) |
| `Option::None` | `"none_err"` | Returning `None` from `-> Option<()>` or `-> Option<SEXP>` (any other `Option<T>`, a method's `Option<Self>` included, converts `None` to `NULL` / `NA`) |

For a method returning `None` where a value is required, the message names the
R entry in the original call. A generic, a class-prefixed static function and
an S7 shortcut can have different names even when they enter the same Rust
method. A direct native call with no R entry uses the declared method name.

**Not affected**: `Result<T, ()>` (unit error type) always returns `NULL` on `Err(())`,
since a unit error is a deliberate sentinel, not a failure.

### The Error Value (Rust Side)

When a failure occurs, the generated C wrapper calls `make_rust_condition_value(message, kind, None, call)` from
`miniextendr_api::error_value`. This builds a tagged SEXP -- a named list with:

- `$error`: the error message (character scalar)
- `$kind`: machine-readable kind (`"panic"`, `"result_err"`, `"none_err"`, `"conversion"`)
- `$class`: optional user-supplied class name (or `NULL`)
- `$call`: the R call SEXP (or `NULL`)
- class attribute: `"rust_condition_value"`
- `__rust_condition__` attribute: `TRUE`

The value leaves the guarded Rust code as a normal SEXP. No R error is raised
at this point -- all Rust stack frames have already unwound.

### Raising the condition

One R helper, `.miniextendr_raise_condition`, turns the value into a condition
and raises it. Who calls it depends on the wrapper.

A function with the default call attribution whose arguments are all plain
formals passes its frame to a second routine, its frame entry. The frame
entry forces the arguments, calls the C wrapper and raises the condition
that comes back: outside the guarded Rust code it evaluates
`return(.miniextendr_raise_condition(.val, <frame>))` in that frame. The R
function has nothing to check.

```r
my_function <- function(x) {
  .Call(C_mypkg__mx_frame_my_function, environment())
}
```

Every other wrapper (a class or trait method, a function with `...`,
`Missing<T>`, `NArgs`, an unevaluated argument or another call attribution)
gets the value back and checks it, and so does code that calls a C wrapper
directly, from R or from Rust. A wrapper that directly returns its result
calls a shared helper when the value has the transport class.

```r
my_method <- function(x, ...) {
  .val <- .Call(C_mypkg_my_method, .call = sys.call(), x, list(...))
  if (inherits(.val, "rust_condition_value")) .miniextendr_value(.val, sys.call()) else .val
}
```

The helper checks the `__rust_condition__` marker. An ordinary value carrying
the same class passes through. A marked error becomes an R condition with
`rust_error`, `simpleError`, `error` and `condition` in its class vector.
Wrappers that construct a class or return a receiver check both the class and
marker before performing that work.

### Catching Errors in R

Catch by the specific `rust_error` class:

```r
tryCatch(
  parse_data("not a number"),
  rust_error = function(e) {
    message("Rust error (", e$kind, "): ", e$message)
  }
)
```

Or with `tryCatch`/`withCallingHandlers` using the generic `error` class:

```r
tryCatch(
  parse_data("bad"),
  error = function(e) {
    if (inherits(e, "rust_error")) {
      # Structured Rust error with e$kind
    } else {
      # Other R error
    }
  }
)
```

The condition object has these fields:

| Field | Type | Description |
|-------|------|-------------|
| `message` | character | Human-readable error message |
| `call` | call | The R call that triggered the error |
| `kind` | character | `"panic"`, `"result_err"`, or `"none_err"` |

### Works with All Class Systems

The tagged-condition transport applies to methods in any class system; no extra attribute is needed:

```rust
#[miniextendr]            // env class (default)
impl Counter {
    fn get(&self) -> i32 { self.value }
}

#[miniextendr(r6)]        // R6 class
impl Widget {
    pub fn name(&self) -> String { self.name.clone() }
}

#[miniextendr(s7)]        // S7 class
impl Gauge {
    pub fn read(&self) -> f64 { self.level }
}
```

It also works on trait impl methods:

```rust
#[miniextendr]
impl Fallible for MyType {
    fn get_value(&self) -> i32 { self.value }
}
```

### Object Survival After Errors

Objects remain valid after an error. Since the error is transported as a value
(not a longjmp), the object's internal state is never corrupted:

```r
counter <- Counter$new()
counter$inc()

# Error does not corrupt the object
tryCatch(counter$panic_method(), error = function(e) NULL)

counter$get()  # Still returns 1
```

### `unwrap_in_r` — Result-as-value opt-out

The default transport treats `Result::Err` as a Rust-origin failure (kind `"result_err"`,
class `rust_error`). The `unwrap_in_r` attribute, or the return type `AsResult<T, E>`,
instead returns the `Result<T, E>` to R as a value, leaving the caller to decide what to do. `Ok(v)` is `v` itself, with no
list around it. `Err(e)` is a one-element list holding `e`'s `Display` text:

| | default | `unwrap_in_r` |
|---|---|---|
| `Ok(v)` reaches R | as `v` | as `v` |
| `Err(e)` reaches R | as a `rust_error` condition (via `stop()`) | as `list(error = "<message>")` |
| Catchable by class | Yes (`tryCatch(..., rust_error = ...)`) | n/a: no error is raised |
| Use case | Most code; cleanly maps Rust errors to R errors | Callers that branch on the failure message instead of using `tryCatch` |

```rust
#[miniextendr(unwrap_in_r)]
pub fn double_non_negative(x: i32) -> Result<i32, String> {
    if x >= 0 { Ok(x * 2) } else { Err(format!("negative input: {x}")) }
}
```

or, with the same R function:

<!-- docs-examples-check -->
```rust
use miniextendr_api::{AsResult, miniextendr};

// `?` needs a function that returns `Result`, so the work happens here.
fn double_checked(x: i32) -> Result<i32, String> {
    let doubled = x.checked_mul(2).ok_or("too large")?;
    if x >= 0 { Ok(doubled) } else { Err(format!("negative input: {x}")) }
}

/// @param x Integer to double.
#[miniextendr]
pub fn double_non_negative(x: i32) -> AsResult<i32, String> {
    AsResult(double_checked(x))
}
```

```r
double_non_negative(5L)          # 10L
res <- double_non_negative(-1L)  # list(error = "negative input: -1")
is.list(res) && !is.null(res$error)  # TRUE
```

Test with `is.list()` first: an `Ok` value can be atomic, and `$` on an atomic vector
is an R error.

Three things are the same in both modes:

- **`Result<T, ()>`.** `Err(())` returns `NULL`. A unit error has no message to report.
- **An `Ok` value that fails to convert to R.** Its conversion raises its own condition.
- **Arguments.** A failed R-side check or argument conversion raises before the function
  runs.

---

## Panic Hook and Backtraces

### The Panic Hook

miniextendr installs a custom panic hook at package load time via `miniextendr_panic_hook()`,
which is called from `R_init_<pkg>()` in the C entrypoint. The hook is registered once using
`std::sync::Once` and controls whether Rust backtraces are printed to stderr on panic.

By default, **backtraces are suppressed**. Panic messages are still captured and forwarded to
R as error messages, but the noisy default Rust backtrace output is hidden. This keeps R
console output clean for end users.

### Enabling Backtraces

Set the `MINIEXTENDR_BACKTRACE` environment variable to see full Rust backtraces on panic:

```r
Sys.setenv(MINIEXTENDR_BACKTRACE = "1")
my_function_that_panics()
# thread 'main' panicked at 'something went wrong', src/lib.rs:42:5
# stack backtrace:
#    0: std::panicking::begin_panic
#    1: mypackage::my_function
#    ...
```

Accepted values: `"1"` or `"true"` (case-insensitive). Any other value or unset = backtraces
suppressed.

To disable again:

```r
Sys.unsetenv("MINIEXTENDR_BACKTRACE")
```

This variable is read at panic time, not at hook registration time, so it can be toggled
during a session without restarting R.

### How It Works

The hook replaces Rust's default panic hook with a wrapper that checks `MINIEXTENDR_BACKTRACE`
on every panic:

```text
Panic occurs
  -> Custom hook runs
  -> Reads MINIEXTENDR_BACKTRACE env var
  -> If "true" or "1": delegates to default hook (prints backtrace to stderr)
  -> Otherwise: suppresses output (panic message still captured for R error)
```

The panic message itself is always captured by `catch_unwind` in the generated C wrapper and
forwarded to R -- the hook only controls whether the backtrace is additionally printed to
stderr.

### Poisoning Recovery

If the panic hook installation itself panics (e.g., `take_hook` fails), `Once` marks the
state as poisoned. On the next call, the hook retries via `call_once_force` and prints a
warning:

```text
warning: miniextendr panic hook is retrying after a previous failed attempt
```

This is a defensive measure -- in practice, hook installation should not fail.

---

## Thread Safety

### Main Thread Requirement

R API calls must happen on R's main thread. Checked FFI wrappers run the call
inline there and panic for any off-main caller in every build mode:

```rust
#[miniextendr]
pub fn my_function() {
    // Runs directly here: every export executes on R's main thread.
    r_println!("Hello from R!");
}
```

### Thread Detection

Explicitly check thread context:

```rust
use miniextendr_api::is_r_main_thread;

pub fn internal_function() {
    if is_r_main_thread() {
        r_println!("On main thread");
    } else {
        eprintln!("On another thread");
    }
}
```

---

## Type Conversion Errors

A bad argument is caught in one of three places:

- by an **R guard** in the generated wrapper: `no_na`, `inherits`,
  `not_inherits`, the `match_arg` / `choices` validation, and in some wrappers
  the type and length checks
  ([ARGUMENT_CHECKS.md](ARGUMENT_CHECKS.md#guards-that-stay-in-r) lists them);
- by the **frame entry** of a standalone function, which checks the type and
  length of a built-in argument type before it evaluates the next argument;
- by the **Rust conversion** (`TryFromSexp`), for what only the value can say,
  such as a non-numeric string given to `AsNumeric` or a fraction given to
  `AsInteger`, and for the arguments without a type check: every custom
  `TryFromSexp` type, `Either<L, R>`, the `AsFromStr` family, and an argument
  whose R guards are dropped (`Unchecked<T>`, `no_preconditions`, the crate's
  `preconditions = false`, or `no-preconditions-default`).

All raise the same error condition (#1591):

- the class vector `c("rust_error", "simpleError", "error", "condition")`,
  preceded by the crate's `conversion_error_class` when set
  ([below](#a-crate-level-class-for-every-conversion-error)), and, for a
  conversion whose error type implements `RConditionData`, by that type's
  own classes first ([below](#classed-conversion-errors));
- `e$kind == "conversion"`;
- `e$param`, the R name of the failing parameter;
- a message in R terms. An R guard says the one requirement that failed
  (`'x' must have length 1`, `'x' must not contain NA`,
  `'mode' should be one of "fast", "slow"`), or gives the package author's
  own message for an `inherits` check (which also covers that parameter's
  type checks), a `not_inherits` check or a `no_na` check that sets one
  ([MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md#parameter-attributes)).
  An `inherits` check can also pick its message by the refused value's
  class: a `when(class = "data.frame", message = "...")` hint
  ([MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md#hints-for-common-wrong-classes)).
  The frame entry and the conversion say what the argument must be and why it
  is not:
  `'<p>' must be <expected>: <reason>`, or `invalid '<p>' argument: <reason>`
  for an opaque custom type without an R-facing expectation;
- from the frame entry and the conversion only, `e$rust_type`, the Rust type
  as written in the signature, for the package author.

So one handler, `rust_error` or the crate's class, catches every argument
error, whichever side found it:

```rust
#[miniextendr(internal)]
pub fn ratio(num: AsNumeric, den: AsNumeric) -> Option<f64> { Some(num.0? / den.0?) }

#[miniextendr(internal)]
pub fn peak(dv: AsNumericVec) -> Option<f64> { dv.0.into_iter().flatten().reduce(f64::max) }
```

```r
e1 <- tryCatch(ratio(c(1, 2), 3), error = identity)   # length, in the frame entry
class(e1)
#> [1] "rust_error" "simpleError" "error" "condition"
conditionMessage(e1)
#> [1] "'num' must be a single number: got length 2"
e1$param
#> [1] "num"

e2 <- tryCatch(peak(c("1", "BLQ")), error = identity)  # the conversion
class(e2)
#> [1] "rust_error" "simpleError" "error" "condition"
conditionMessage(e2)
#> [1] "'dv' must be numeric: non-numeric value(s): \"BLQ\" (element 2)"
e2$param
#> [1] "dv"
e2$rust_type
#> [1] "AsNumericVec"
```

`conditionCall(e)` is the same call whichever side refused the argument: the
wrapper's call as written (what `stopifnot()` reports), or under
`call = caller` the caller's call, or under `call_arg` the call passed as
`.call` ([CALL_ATTRIBUTION.md](CALL_ATTRIBUTION.md)).

`no_na` on a reading marker (`AsNumeric*`, `AsInteger*`, `AsCharacter*`) runs on both
sides: the R guard refuses R's `NA`, and the C wrapper refuses what the
marker reads as missing after the conversion (`"NA"`, a blank string, a
factor `NA` level). On an `Either`, only the C wrapper checks, for the arm
the value converted to
([MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md#parameter-attributes)).
A handler sees one condition either way, with the same classes, `e$param`,
message and call:

```r
peak_no_na <- function(dv) ...   # #[miniextendr(no_na)] dv: AsNumericVec
e_r <- tryCatch(peak_no_na(c("1", NA)), error = identity)     # R guard
e_rust <- tryCatch(peak_no_na(c("1", "NA")), error = identity) # after the conversion
identical(class(e_r), class(e_rust))
#> [1] TRUE
identical(conditionCall(e_r)[[1]], conditionCall(e_rust)[[1]])
#> [1] TRUE
conditionMessage(e_rust)
#> [1] "'dv' must not contain NA"
e_rust$rust_type
#> NULL
```

Each R-side check calls `.miniextendr_arg_error("<p>", "<requirement>")`
only on failure. The wrapper tests a base storage predicate such as
`is.integer(x)` directly. Other predicates use `isTRUE()` so a check that
returns `NA` also raises the argument error. A check with the
author's message passes it instead of the requirement,
`.miniextendr_arg_error("<p>", message = "<message>")`, and the helper uses
it as the condition message unchanged. The receiver check of an S7 method
registered for `S7::class_any` (`s7(fallback)`) raises the same condition on
`x`: `'x' must be an S7 object, got integer`.

### The reasons in Rust

A conversion's error type is usually `SexpError`, whose variants carry a small
struct each: `SexpTypeError` (the storage type), `SexpClassError` (the kind of
object, for a type told by its class, such as a data frame), `SexpLengthError`
(the length) and `SexpNaError` (a missing value). A `TryFromSexp` impl of your
own builds the one that fits and returns it with `.into()` or `?`, and the
wrapper words the R message from it. A type that is parsed from text gets the
whole set from `try_from_sexp_via_str_parse!`
([EXTENDING_MINIEXTENDR.md](EXTENDING_MINIEXTENDR.md#example-type-parsed-from-a-string)).
In the other direction, `value.into_r_as::<i32>()` (`IntoRAs`) converts to the
storage type it names and reports a value that doesn't fit as
`StorageCoerceError`.

### Conversion wording

The wrapper gets `<expected>` from the same type table as the type checks
(with `coerce` widening it the same way). When the table has no entry, it asks
the type and then the error. The built-in errors (`SexpError` and its parts)
give the `<reason>` in R terms.

| Argument type | `<expected>` |
|---------------|--------------|
| `i32` / `f64` | `a single integer` / `a single double` (`a single whole number` / `a single number` under `coerce`) |
| `f32`, `i8`, `i16`, `i64`, `isize`, `AsNumeric` | `a single number` |
| `AsInteger` | `a single whole number` |
| `u16`, `u32`, `u64`, `usize` | `a single non-negative number` |
| `bool` | `TRUE or FALSE` |
| `String`, `&str`, `char`, `PathBuf` | `a single string` |
| `u8` / `Rcomplex` | `a single raw value` / `a single complex value` |
| `Vec<T>` / `&[T]` | the R type: `integer`, `double`, `numeric`, `logical`, `character`, `raw`, `complex`, or `integer or whole-number numeric` (`non-negative integer or whole-number numeric` for `u16`, `u32`, `u64`, `usize` elements) |
| `AsNumericVec` / `AsIntegerVec` | `numeric` / `integer` |
| `AsCharacter` / `AsCharacterVec` | `coercible to a single string` / `coercible to character` |
| `AsFromStr<T>` / `AsFromStrVec<T>` | `a single string` / `character` (what `T` is parsed from) |
| `Either<L, R>` | `<expected of L> or <expected of R>` (`a single integer or a single string`), the same whichever arm got further. An arm with no entry here is named by its `TryFromSexp::R_EXPECTATION`, else by its own error at run time (`numeric` for a type error, the choices of a `match_arg` enum: `one of "fast", "slow", or a single double`), else by its `@param` noun when the other arm is named. An `Option<T>` or `Result<T, ()>` arm reads `NULL or <expected of T>` |
| `(A, B, ...)` | `a list of length N` |
| `DataFrame` | `a data frame` |
| a `#[derive(TryFromSexp)]` newtype | the inner type's (`struct Dose(AsNumeric)`: `a single number`), declared by the derive; none for an inner type that has none |
| a `match_arg` enum | none: a choice error is worded whole, as the R-side `match_arg` check words it (`'mode' should be one of "fast", "slow"`, `'mode' must not be NA`, `'mode' must be of length 1`, `'mode' must be NULL or a character vector`), with or without `#[miniextendr(match_arg)]` (#1767). As an `Either` arm it is named `one of "fast", "slow"` |
| `HashMap`, `BTreeMap`, `NamedList`, `List` | `a list` |
| `RFunction` | `a function` |
| `Option<T>` (or `Nullable<T>`, which reads as `Option<T>`, #2294) | `NULL or <expected of T>` |
| `i64`, `u64`, `isize`, `usize` under `strict` | `a single whole number` / `a single non-negative whole number` (`NULL or` in front for an `Option<T>`) |
| `i128` / `u128` | `a single whole number or integer string` / `a single non-negative whole number or integer string`, or `integer, whole-number numeric or character` (with `non-negative` in front for `u128`) for their `Vec<T>` and `Vec<Option<T>>` conversions |
| `Ratio<i32>`, `Ratio<i64>`, `BigRational` | `a single whole number or "p/q" string`, or `integer, whole-number numeric or "p/q" character` for their `Vec<T>` and `Vec<Option<T>>` conversions |
| `Uuid`, `Url`, `Regex`, `BigInt`, `BigUint` | `a single string`, or `character` for their `Vec<T>` and `Vec<Option<T>>` conversions |
| `time` and `jiff` date and timestamp adapters | `a single double`, or `double` for vectors. The conversion reads the double storage and does not require an R class |
| `std::time::Duration`, `time::Duration`, `jiff::SignedDuration` | `a single difftime or number`, or `a difftime or numeric` for vectors |
| `ExternalPtr<T>` | `an external pointer or a miniextendr class object wrapping one` |
| a custom `TryFromSexp` type | its `R_EXPECTATION` if declared, else the expectation supplied by the error, if any |

| Built-in error | `<reason>` |
|----------------|------------|
| type | `got character` (`expected integer, got character` without an `<expected>`) |
| an object R does not call numeric, where the type reads numbers | `got an object of class "Date"` |
| class (a `DataFrame` given a non-list, or a list that is not a data frame; an `RFunction` given a non-function) | `got list` (`expected a data frame, got list` without an `<expected>`) |
| length | `got length 2` (`expected length 1, got length 2` without an `<expected>`) |
| NA | `NA is not allowed` |
| invalid value | the value's own text, e.g. `non-numeric value(s): "BLQ" (element 2)` |
| `Either` (both branches failed) | the reason of the branch that took the kind of value (`got length 2`, `data.frame has no column names`), else one for the value's type (`got numeric`) |
| `match_arg` enum, as an `Either` arm | `got "zzz"`, `got numeric`, `got length 2`, `NA is not allowed` |

A vector conversion checks every element and reports them together, each
reason once with the 1-based positions that failed with it, as R numbers them:
`'xs' must be integer or whole-number numeric: NA is not allowed (element 1);
value out of range (elements 2, 4)`. The first 10 failing elements are
listed, the rest counted (`; and 5 more`). The Rust type is in
`e$rust_type`, not in the message.

### Type mismatch

```rust
#[miniextendr]
pub fn needs_integer(x: i32) -> i32 {
    x * 2
}
```

```r
needs_integer("abc")
# Error: 'x' must be a single integer: got character

e <- tryCatch(needs_integer("abc"), error = identity)
e$kind       # "conversion"
e$param      # "x"
e$rust_type  # "i32"
```

An `Either<L, R>` names both sides, and its reason is the one of the branch
that got furthest; the full Rust type is in `e$rust_type`:

```r
either_int_or_str(3.5)   # value: Either<i32, String>
# Error: 'value' must be a single integer or a single string: got numeric
either_int_or_str(1:2)
# Error: 'value' must be a single integer or a single string: got length 2
```

A list that is not a data frame is not a data frame at all, so a `DataFrame`
arm (or parameter) refuses it by its type: `'x' must be double or a data
frame: got list`. An arm is refused by its kind when it fails with a type or
class error, or when a `match_arg` enum is given a value that is not a string
or factor. When both arms are refused that way, the message names both, even
when the macro knows neither arm's expectation (an opaque type, or a
`match_arg` enum without `#[miniextendr(match_arg)]`):

```r
either_route_or_number(TRUE)   # x: Either<Route, f64>
# Error: 'x' must be one of "oral", "bolus", "infusion", or numeric: got logical
```

A `match_arg` / `choices` parameter on `Either<T, R>` is decoded differently
("Choice or Another Value" in [ENUMS_AND_FACTORS.md](ENUMS_AND_FACTORS.md)):
the R prelude checks character or factor input against the choices, and
anything else is converted to `R` alone. A value `R` refuses is refused
against the whole parameter, in the words of its `@param` line, and `R`'s
error gives the reason:

```r
choices_either_level(TRUE)   # level: Either<String, f64>, choices("low", "mid", "high")
# Error: 'level' must be one of "low", "mid", "high", or a number: got logical
```

When one arm took the kind of value and failed later, its reason is the
message's: `either_route_or_number("zzz")` reads `'x' must be one of "oral",
"bolus", "infusion", or a single double: got "zzz"`.

A hand-written `TryFromSexp` implementation can describe its input to R callers.
Set `R_EXPECTATION` to the words that follow `must be`, including any required
length. For example, a type parsed from one string can declare

```rust
const R_EXPECTATION: Option<&'static str> = Some("a single string");
```

The wrapper uses the declaration when it lacks wording for that parameter or
`Either` arm. This changes only the message. The error still supplies the reason,
classes and fields. Leave the default `None` for an expectation known only on
failure, such as a set of choices. With no wording from the wrapper, type or
error, the message starts with `invalid '<p>' argument`.

A derived `struct DocId(Uuid)` inherits `a single string`. In `Either<DocId, i32>`
the message starts with `'x' must be a single string or a single integer` even
if the string fails to parse. The container conversions `Vec<DocId>` and
`Vec<Option<DocId>>` use their inner vector conversions' wording, `character`.
They keep the failing elements' positions.

### NA Handling

NA-rejecting scalar types such as `i32` and `bool` report conversion errors;
their `Option` forms preserve NA as `None`:

```rust
#[miniextendr]
pub fn needs_value(x: i32) -> i32 { x }

#[miniextendr]
pub fn handles_na(x: Option<i32>) -> i32 {
    x.unwrap_or(-1)
}
```

```r
needs_value(NA_integer_)
# Error: 'x' must be a single integer: NA is not allowed
handles_na(NA_integer_)   # -1
```

### Coercion Errors

When coercion fails:

```rust
#[miniextendr(coerce)]
pub fn needs_int(x: i32) -> i32 { x }
```

```r
needs_int(1.5)   # Error: 'x' must be a single whole number: precision loss
needs_int(1e20)  # Error: 'x' must be a single whole number: value out of range
```

### Classed conversion errors

When the `TryFromSexp::Error` of an argument type implements
[`RConditionData`](CONDITIONS.md#classed-result-errors-with-rconditiondata-and-rerror),
a failed conversion takes that error's class vector, message and data, the
same way a `Result<T, E: RConditionData>` return does. `kind` stays
`"conversion"`, the message keeps the parameter context, and `e$param` and
`e$rust_type` are added, so a package can put the conversion failures of its
own argument types in its condition family:

```rust
use miniextendr_api::RCondition;
use miniextendr_api::named_vector::NamedVector;
use miniextendr_api::{SEXP, TryFromSexp};
use std::collections::BTreeMap;

pub struct Hyperparams(BTreeMap<String, f64>);

#[derive(Debug, RCondition)]
#[condition(class = "pkg_error")]
pub enum HyperparamError {
    #[condition(class = "pkg_error_bad_arg", message = "expected a named numeric vector ({reason})")]
    NotNamedNumeric { reason: String },
    #[condition(class = "pkg_error_negative", message = "hyperparameter '{param}' must be non-negative, got {value}")]
    Negative { param: String, value: f64 },
}

impl TryFromSexp for Hyperparams {
    miniextendr_api::owned_sexp!();
    type Error = HyperparamError;

    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let NamedVector(map) = NamedVector::<BTreeMap<String, f64>>::try_from_sexp(sexp)
            .map_err(|e| HyperparamError::NotNamedNumeric { reason: e.to_string() })?;
        if let Some((param, value)) = map.iter().find(|(_, v)| **v < 0.0) {
            return Err(HyperparamError::Negative { param: param.clone(), value: *value });
        }
        Ok(Hyperparams(map))
    }
}

#[miniextendr]
pub fn hyperparams_total(hyper: Hyperparams) -> f64 {
    hyper.0.values().sum()
}
```

```r
e <- tryCatch(hyperparams_total(1:3), error = identity)
class(e)
# [1] "pkg_error_bad_arg" "pkg_error" "rust_error" "simpleError" "error" "condition"
e$kind       # "conversion"
e$param      # "hyper"
e$rust_type  # "Hyperparams"
e$reason     # "invalid value: NamedVector requires a names attribute on the input vector"
conditionMessage(e)
# invalid 'hyper' argument: expected a named numeric vector (invalid value: ...)

tryCatch(hyperparams_total("a"), pkg_error = function(e) "caught by the family handler")
```

Rules:

- **`param` / `rust_type` precedence.** When the error type's own `data()`
  already has a field named `param` (or `rust_type`), the type's value is
  kept and the framework adds none: the type author owns the fields they
  chose, and the parameter's name stays in the message. Above,
  `hyperparams_total(c(alpha = 1, beta = -2))` gives `e$param == "beta"` (the
  hyperparameter) and the message
  `invalid 'hyper' argument: hyperparameter 'beta' must be non-negative, got -2`.
- **Reserved names.** `data()` fields must not be `message`, `call`,
  `kind` or `.mx_parent`; a reserved name raises a plain `rust_error`
  explaining the clash, as for `Result` errors. A cause is not a field: an
  `RCondition` or `RError` with one (`with_parent`, a refusal
  `catch_condition` caught) or an `REvalError` (its cause is R's condition),
  converted into `SexpError`, gives the argument error that cause as
  `e$parent`.
- **Fallback.** An error type without the impl keeps the plain class vector.
  The built-in `SexpError` family and `MatchArgError` are reworded as in the
  table above; any other type is rendered with `Display`. The error type
  must implement `RConditionData` or `Display`.
- **A newtype's refusal.** The `Option` / `Vec` / `Vec<Option>` conversions of
  a `#[derive(TryFromSexp)]` newtype never call its own `try_from_sexp`, so a
  refusal written there would not hold for them. A newtype refuses values its
  inner type accepts with `#[try_from_sexp(validate = path)]`, a check on the
  R value that every shape runs. It returns an `RError` (or any
  `RConditionData` type), which becomes `SexpError::Condition`: the
  `SexpError` arm above then carries its classes and fields, with its message
  as the reason after the prefix, also from an `Either` arm whose other arm
  refused the kind of value. For a `Vec` of a newtype over `List` (a list of
  R objects) the check runs on each element, and the error reports every
  refused element with its position, `(element 2)`, with the classes of
  every refusal.
- **The whole message.** An error whose `RConditionData::argument_message`
  is `Some` (`RError::argument_message(...)`,
  `#[condition(argument_message = "…")]`) gives the argument error's whole
  message, as an `inherits(..., message = )` guard does: no prefix, the
  classes, `kind`, `e$param`, `e$rust_type` and the call as above. It holds
  for a type's own `TryFromSexp` error and for a `validate` refusal under
  `Option` / `Vec`; inside an `Either` the `Either` words the message. In a
  list of objects (`Vec` of a newtype over `List`) it is the reason of the
  element it refused, before that element's position, after the prefix.
  See [EXTENDING_MINIEXTENDR.md](EXTENDING_MINIEXTENDR.md#example-newtype-that-refuses-some-values).
- **Raising instead of returning.** `rust_error!(class = ...)` inside a
  `try_from_sexp` raises the function's error: its class and the call as
  written, but `kind = "error"`, no `e$param` / `e$rust_type`, no crate class
  and no parameter in the message. Return the error, or refuse in a newtype's
  check, for an argument error.
- **`call = caller`.** The class, data and `e$param` are the same;
  `conditionCall(e)` follows the function's call attribution.
- **Sidecar setters** (`Type_set_<field>`, and the R6 / S7 bindings over them)
  raise the same condition on their `value` formal, naming the field:
  `'<field>' must be <expected>: <reason>` (`'count' must be a single integer: got character`,
  `'tags' must be character: got integer`), with `e$param == "value"` and the
  field's Rust type as `e$rust_type`. The field is in the message because an
  R6 active binding's or S7 property's condition call is the binding's own
  anonymous function, which does not name it.
- **Strict mode** (`#[miniextendr(strict)]` on lossy integer types) rejects a
  logical or raw input before the next argument is evaluated (`'n' must be a
  single whole number: got logical`), and a fractional, out-of-range or `NA`
  input in the conversion, with the same condition (`'n' must be a single whole
  number: precision loss`), every failing element of a vector at once. A strict *return value* that does not fit an R
  integer is still a panic (`kind = "panic"`): that is the function's fault,
  not the argument's.

### A crate-level class for every conversion error

To put every argument error of a package in its condition family without an
`RConditionData` impl on each type, name the classes once in the crate's
`Cargo.toml`:

```toml
[package.metadata.miniextendr]
conversion_error_class = ["pkg_error_argument", "pkg_error"]   # or one string: "pkg_error"
```

Every argument error raised by the package then carries those classes before the
`rust_error` layering: the Rust conversions (free functions, methods, trait
methods and sidecar setters) and the R-side checks alike, so a package can
document one argument-error class for its users. An error type with its own
`RConditionData` classes keeps them first; the crate classes follow,
skipping any the error already names:

```r
# A wrong type or length, any other conversion error without classes of its own,
# or an R-side check (`no_na`, `inherits`, `not_inherits`, a bad choice):
class(tryCatch(f("a"), error = identity))
# [1] "pkg_error_argument" "pkg_error" "rust_error" "simpleError" "error" "condition"

# An error type classed c("pkg_error_negative", "pkg_error"):
class(tryCatch(g(-1L), error = identity))
# [1] "pkg_error_negative" "pkg_error" "pkg_error_argument" "rust_error" "simpleError" "error" "condition"
```

Without the key nothing is added. The value is a string or a single-line
array of strings, set once; the entries must be non-empty and distinct and
must not name `rust_error`, `simpleError`, `error` or `condition`, which every
argument error already carries. `miniextendr_init!` registers the package's
classes. Rust conversions, including wrappers and sidecar setters from linked
library crates, read those classes on failure. The generated wrappers bind
them as `.miniextendr_conversion_error_class` for the R-side checks (`NULL`
without the key).
`tests/cross-package/producer.pkg` sets the key and tests it in
`test-conversion-error-class.R`.

A function body raises the same argument error, with these classes, through
`arg_error!(param = "mode", "...")`, and `match_arg_param` matches a raw
choice argument with the wrapper's own check and message (#1740, #1741). The
Rust side sends a marker class that the wrappers file replaces with
`.miniextendr_conversion_error_class`; see
[CONDITIONS.md](CONDITIONS.md#argument-errors-from-a-body).

---

## Best Practices

### 1. Prefer Result Over Panic

```rust
// Good: Clear error handling
#[miniextendr]
pub fn parse_config(json: &str) -> Result<Config, String> {
    serde_json::from_str(json)
        .map_err(|e| format!("Invalid JSON: {}", e))
}

// Avoid: Panics hide the problem
#[miniextendr]
pub fn parse_config(json: &str) -> Config {
    serde_json::from_str(json).unwrap()  // Panic message is cryptic
}
```

### 2. Use Option for NA-Safe Operations

```rust
// Good: Explicit NA handling
#[miniextendr]
pub fn safe_divide(a: Option<f64>, b: Option<f64>) -> Option<f64> {
    match (a, b) {
        (Some(x), Some(y)) if y != 0.0 => Some(x / y),
        _ => None,  // Returns NA
    }
}

// Avoid: Will panic on NA
#[miniextendr]
pub fn unsafe_divide(a: f64, b: f64) -> f64 {
    a / b
}
```

### 3. Validate Early

```rust
#[miniextendr]
pub fn process_matrix(data: Vec<f64>, rows: i32, cols: i32) -> Vec<f64> {
    // Validate at entry point
    if rows <= 0 || cols <= 0 {
        panic!("rows and cols must be positive");
    }
    let expected_len = (rows * cols) as usize;
    if data.len() != expected_len {
        panic!("data length {} doesn't match {}x{}", data.len(), rows, cols);
    }

    // Now process with confidence
    compute(data, rows as usize, cols as usize)
}
```

### 4. Context in Error Messages

```rust
#[miniextendr]
pub fn load_model(path: &str) -> Result<Model, String> {
    let bytes = std::fs::read(path)
        .map_err(|e| format!("Failed to read '{}': {}", path, e))?;

    Model::from_bytes(&bytes)
        .map_err(|e| format!("Invalid model format in '{}': {}", path, e))
}
```

### 5. Don't Swallow Errors

```rust
// Bad: Silent failure
#[miniextendr]
pub fn maybe_compute(x: i32) -> i32 {
    risky_operation(x).unwrap_or(0)  // Error silently becomes 0
}

// Good: Return Option to signal failure
#[miniextendr]
pub fn maybe_compute(x: i32) -> Option<i32> {
    risky_operation(x).ok()  // Caller sees NA on failure
}

// Also good: Explicit error
#[miniextendr]
pub fn compute(x: i32) -> Result<i32, String> {
    risky_operation(x).map_err(|e| e.to_string())
}
```

### 6. Document Error Conditions

```rust
/// Compute factorial.
///
/// @param n Non-negative integer (max 20 to avoid overflow)
/// @return n! as integer
/// @examples
/// factorial(5L)   # 120
/// factorial(-1L)  # Error
#[miniextendr]
pub fn factorial(n: i32) -> Result<i64, String> {
    if n < 0 {
        return Err("n must be non-negative".into());
    }
    if n > 20 {
        return Err("n > 20 would overflow i64".into());
    }
    Ok((1..=n as i64).product())
}
```

---

## Error Recovery Patterns

### Fallback Values

```rust
#[miniextendr]
pub fn safe_log(x: f64) -> f64 {
    if x <= 0.0 {
        f64::NEG_INFINITY  // Mathematical convention
    } else {
        x.ln()
    }
}
```

### Partial Results

```rust
#[miniextendr]
pub fn parse_numbers(strings: Vec<String>) -> Vec<Option<f64>> {
    strings.iter()
        .map(|s| s.parse().ok())  // Failed parses become None (NA in R)
        .collect()
}
```

### Cleanup on Error

```rust
#[miniextendr]
pub fn transactional_write(path: &str, data: &[u8]) -> Result<(), String> {
    let temp_path = format!("{}.tmp", path);

    // Write to temp file first
    std::fs::write(&temp_path, data)
        .map_err(|e| format!("Write failed: {}", e))?;

    // Atomic rename - if this fails, temp file is left for debugging
    std::fs::rename(&temp_path, path)
        .map_err(|e| {
            // Clean up temp file on rename failure
            let _ = std::fs::remove_file(&temp_path);
            format!("Rename failed: {}", e)
        })
}
```

---

## Debugging Tips

### Enable Backtraces

See [Panic Hook and Backtraces](#panic-hook-and-backtraces) above for full details.

```r
Sys.setenv(MINIEXTENDR_BACKTRACE = "1")
my_function_that_panics()
```

### Nested Panic Location

Panics preserve the original location:

```rust
fn inner_function() {
    panic!("Inner error");  // This location is reported
}

fn middle_function() {
    inner_function();
}

#[miniextendr]
pub fn outer_function() {
    middle_function();  // Error shows inner_function location
}
```

### Print Debugging

Use R's console for visibility:

```rust
#[miniextendr]
pub fn debug_function(x: i32) -> i32 {
    r_println!("Input: {}", x);
    let result = complex_computation(x);
    r_println!("Result: {}", result);
    result
}
```

Or Rust's stderr (visible in R console):

```rust
#[miniextendr]
pub fn debug_function(x: i32) -> i32 {
    eprintln!("[Rust] Input: {}", x);
    // ...
}
```

---

## Common Pitfalls

### 1. Panicking in Drop

Avoid panicking in destructors - it can cause double-panic abort:

```rust
// Bad
impl Drop for MyResource {
    fn drop(&mut self) {
        if self.is_invalid() {
            panic!("Resource in bad state!");  // Don't do this
        }
    }
}

// Good
impl Drop for MyResource {
    fn drop(&mut self) {
        if self.is_invalid() {
            eprintln!("Warning: dropping invalid resource");
        }
    }
}
```

### 2. Calling R from Wrong Thread

```rust
// Bad: Crashes or causes undefined behavior
std::thread::spawn(|| {
    r_println!("Hello!");  // R API call from wrong thread
});

// Good: keep arbitrary spawned threads Rust-only
std::thread::spawn(|| {
    eprintln!("Hello!");  // Rust-only output is safe
});

```

### 3. Ignoring Result

```rust
// Bad: Error silently ignored
#[miniextendr]
pub fn risky() {
    let _ = fallible_operation();  // What if this failed?
}

// Good: Handle or propagate
#[miniextendr]
pub fn risky() -> Result<(), String> {
    fallible_operation()?;
    Ok(())
}
```

---

## Known Limitations

- **Spawned-thread panics** can be returned through a generated wrapper with `miniextendr_api::thread::join_result(worker.join())`. See [Thread safety](THREADS.md#main-thread-invariant).
- **Thread safety debug assertions** for direct SEXP access only run in debug
  builds. Checked FFI wrappers route through `with_r_thread` in all build modes.
  See [GAPS.md, section 5.5](GAPS.md#5-behavioral-contracts).

See [GAPS.md](GAPS.md) for the full catalog of known limitations.

---

## See Also

- [FEATURE_DEFAULTS.md](FEATURE_DEFAULTS.md) -- Project-wide feature defaults
- [MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md) -- Complete `#[miniextendr]` option reference
- [ENVIRONMENT_VARIABLES.md](ENVIRONMENT_VARIABLES.md) -- `MINIEXTENDR_BACKTRACE` and other env vars
- [THREADS.md](THREADS.md) -- The main-thread invariant and thread safety
- [SAFETY.md](SAFETY.md) -- Safety invariants (R_UnwindProtect, GC protection)
- [TYPE_CONVERSIONS.md](TYPE_CONVERSIONS.md#error-cases) -- Type conversion error messages
- [MACRO_ERRORS.md](MACRO_ERRORS.md) -- Proc-macro and lint error codes
