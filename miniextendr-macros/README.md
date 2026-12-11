# miniextendr-macros

Procedural macros for exporting Rust functions and types to R.

Most users should depend on `miniextendr-api` and use its re-exports, but this
crate can be used directly if you only need the macros.

## Macros

### `#[miniextendr]`

Exports Rust items to R and generates the necessary C and R wrappers.

Applies to:
- functions
- inherent impl blocks
- trait definitions (trait ABI metadata)
- trait impls (`impl Trait for Type`) for vtables and wrappers
- structs for external pointers, list conversions or data-frame rows
- fieldless enums for R factors or character choices

```rust
use miniextendr_api::miniextendr;

#[miniextendr]
pub fn add(a: i32, b: i32) -> i32 {
    a + b
}
```

The placement of an option matters. For example, on a standalone function
`#[miniextendr(default = "1")] n: i32` gives the R argument `n` a default.
On an inherent method, put `#[miniextendr(defaults(n = "1"))]` on the method.
The [attribute reference](../docs/MINIEXTENDR_ATTRIBUTE.md) lists options by placement.

### `#[r_ffi_checked]`

Wraps `extern "C-unwind"` blocks with checked wrappers that run the call on R's
main thread and panic when invoked from any other thread, plus `*_unchecked`
variants that skip the check.

### Derives

- `ExternalPtr` – implement `TypedExternal` and expose fields with `#[r_data]`. [External pointer guide](../docs/EXTERNALPTR.md)
- `RNativeType` – mark newtypes as R-native for vector conversions.
- ALTREP derives (e.g., `AltrepInteger`, `AltrepReal`, `AltrepString`).
- `RFactor` and `MatchArg` – map enum variants to factor levels or character choices. [Enum attributes](../docs/ENUMS_AND_FACTORS.md)
- `DataFrameRow` – map struct or enum fields to columns with `#[dataframe(...)]`. [Data-frame attributes](../docs/DATAFRAME.md)
- `Vctrs` – define an S3 vector class with `#[vctrs(...)]` under the `vctrs` feature. [vctrs attributes](../docs/VCTRS.md)

### Helpers

- `typed_list!` – describe the expected names and types of list elements or `...` arguments.

## Notes

- Attributes like `#[miniextendr(invisible)]` and `#[miniextendr(coerce)]`
  control wrapper behavior.
- R wrapper generation is driven by doc comments and roxygen tags.
- Impl‑block support covers S3/S4/S7/R6 methods plus env‑style dispatch.
- Trait dispatch requires `#[miniextendr]` on both the trait definition and the
  trait impl. Registration is automatic via linkme.

## Publishing to CRAN

This crate is a **build-time** dependency for R packages that use Rust. It is
not shipped to CRAN directly, but the generated wrappers and exported symbols
are part of the package.

Guidelines for CRAN-facing packages:
- Use the macros via `miniextendr-api` re-exports.
- Avoid the `nonapi` feature unless you are prepared for CRAN checks to report
  non-API symbol usage.
- Regenerate the gitignored R wrapper and wasm registry before building the
  tarball; commit the derived `NAMESPACE` and `man/*.Rd` files.
- Keep exported symbol names stable, and document any changes.

## Testing

This crate uses `trybuild` for compile-fail tests:

```sh
cargo test -p miniextendr-macros
```

## Maintainer

- Keep `syn`, `quote`, and `proc-macro2` versions in sync with workspace
  requirements.
- Maintain trybuild fixtures for any macro expansion changes.
- Ensure roxygen/doc extraction logic stays aligned with `miniextendr-api`
  conventions.
- When adding attributes or changing wrapper behavior, update user-facing
  examples and any tests that validate macro output.
