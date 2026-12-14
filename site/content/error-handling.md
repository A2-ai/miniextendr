+++
title = "Error Handling"
weight = 7
description = "Panics, Result types, and unwind protection"
+++

miniextendr handles three types of errors:

1. **Rust panics** -- converted to R errors
2. **R errors** can return as `Err` or propagate to the caller’s R handlers
3. **Result errors** -- can be returned as R values or converted to R errors

## Panics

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
divide(1L, 0L)
# Error: Division by zero!
```

## Result Types

Return `Result<T, E>` for structured error handling. `Err` values are transported as tagged SEXP values across the Rust boundary, then the generated R wrapper raises a structured R condition:

```rust
#[miniextendr]
pub fn parse_int(s: &str) -> Result<i32, String> {
    s.parse().map_err(|e| format!("Parse error: {}", e))
}
```

To return `Result<T, E>` to R as a value instead of an error, use `#[miniextendr(unwrap_in_r)]`:

```rust
#[miniextendr(unwrap_in_r)]
pub fn try_parse(s: &str) -> Result<i32, String> {
    s.parse().map_err(|e| e.to_string())
}
```

```r
try_parse("42")      # 42
try_parse("abc")     # list(error = "invalid digit...")
```

## R_UnwindProtect

Generated wrappers use `R_UnwindProtect` at the Rust boundary. A direct
R jump can skip a function's local destructors before that boundary
sees the exit. For R evaluation, use `RCall::eval` to receive an error
as a Rust result or `eval_with_handlers` to keep the caller’s condition
handlers and unwind Rust locals on an R exit.

## Never Call Rf_error() Directly

`miniextendr_api::sys` omits `Rf_error` and `Rf_errorcall`. A package
that declares its own raw binding can jump past Rust cleanup, leaving
locks held or a receiver borrowed. Use `error!`, `Err(...)` or
`panic!()` inside a generated wrapper. R receives a condition after
Rust cleanup, with classes that handlers can match.

## Best Practices

- Use `panic!()` instead of `Rf_error()` -- the framework converts panics safely
- Return `Result<T, String>` for recoverable errors
- Use `#[miniextendr(unwrap_in_r)]` when callers should handle errors in R as values
- Use `error!` to give a condition a class that R handlers can match

## Full reference

This page is a curated entry point. See the [user manual](/manual/error-handling/) for the exhaustive treatment, edge cases, and every feature switch.
