# Cross-Package Trait Dispatch Test

The `shared-traits` crate declares `Counter`. In `producer.pkg`,
`SimpleCounter` increments by one. In `consumer.pkg`, `DoubleCounter`
increments by two. The same consumer function can operate on either object.

## Building the packages

### Quick start

```bash
cd tests/cross-package
just build-all
just test-all
```

Common helpers from `tests/cross-package/justfile`:

- `just configure-all` - run `autoconf` when available and generate build files
- `just document-all` - regenerate wrapper files and roxygen output
- `just build-all` - install both packages in dependency order
- `just test-all` - run both test suites and the C ABI regression
- `just test-abi` - compare the source and installed headers, then compile and run the C caller
- `just test-darwin-links` - on macOS with Xcode's LLVM tools, relink each installed fixture's archive in a temporary library and run the C caller with only the producer, only the consumer, then both localized. The check compares the actual export set to the ordinary DLL minus the exact Rust definitions.
- `just sync-headers` - copy `rpkg/inst/include/mx_abi.h` to both fixtures; run `just build-all` afterward
- `just clean` - remove build artifacts and the package library
- `just bench-interop` - run `bench-interop.R` against the installed packages

The recipes that start R run it in the repo root, where the root `.Rprofile`
activates rv, so the dependencies come from rv's library. They install both
packages into `.r-lib/` in this directory (gitignored) and put it first on
`.libPaths()` inside each R session (rv replaces `.libPaths()` and drops
`R_LIBS`), so each checkout keeps its own installs.

### Manual build

If you are not using `just`, the equivalent manual flow is:

```bash
# .libPaths() ignores a directory that does not exist yet
mkdir -p .r-lib

# Configure producer.pkg and consumer.pkg
cd producer.pkg
if command -v autoconf >/dev/null 2>&1; then autoconf; fi
bash ./configure
cd ../consumer.pkg
if command -v autoconf >/dev/null 2>&1; then autoconf; fi
bash ./configure

# Install both from the repo root, where rv activates
cd ../../..
Rscript -e '.libPaths(c("tests/cross-package/.r-lib", .libPaths()))' \
  -e 'devtools::install("tests/cross-package/producer.pkg", upgrade=FALSE, quick=TRUE)' \
  -e 'devtools::install("tests/cross-package/consumer.pkg", upgrade=FALSE, quick=TRUE)'
```

If you change exported Rust functions or methods, regenerate wrappers and
roxygen output before reinstalling:

```bash
cd tests/cross-package
just document-all
```

## Package structure

Each package is a complete R package with a Rust backend:

```text
producer.pkg/
├── DESCRIPTION
├── NAMESPACE
├── configure.ac
├── configure
├── cleanup*
├── R/
├── src/
│   ├── Makevars.in
│   ├── stub.c
│   └── rust/
│       ├── Cargo.toml
│       ├── lib.rs
│       └── build.rs
└── tests/testthat/
```

## Testing the installed C interface

`just test-abi` builds [a C caller](counter_probe.c) with the installed
producer header. It resolves `mx_get` and `mx_query` through each package's
registered C-callables and calls the first three slots of the shared `Counter`
trait on objects from both packages. The receiver determines whether
`increment` adds one or two. The caller treats the data pointer as opaque and
returns the raw result to R, including the tagged error from an invalid `add`.

## How dispatch works

Both packages depend on the same Rust trait declaration. Applying
`#[miniextendr]` to the trait generates its tag, vtable type and
`CounterView`. The tag identifies the trait interface, including its
method signatures and their order. [Shared trait](shared-traits/src/lib.rs)

In the producer, `#[miniextendr] impl Counter for SimpleCounter` registers
the methods. The exported `new_counter()` constructs a `SimpleCounter`,
wraps it with the generated `__mx_wrap_SimpleCounter`, and returns the
trait-ABI external pointer to R through `ccall::mx_wrap`.
[Producer implementation](producer.pkg/src/rust/lib.rs)

The consumer imports `CounterView` from `shared_traits`. The view roots
the R receiver, looks up the trait vtable and calls the implementation for
the concrete object. [Consumer implementation](consumer.pkg/src/rust/lib.rs)

```rust
#[miniextendr]
pub fn increment_twice(counter_sexp: SEXP) -> i32 {
    let mut counter = unsafe { CounterView::from_sexp(counter_sexp) };
    counter.increment();
    counter.increment();
    counter.value()
}
```

From the repository root, start R after building both packages. The calls
below check the return value and the mutation the next call observes.

```r
.libPaths(c("tests/cross-package/.r-lib", .libPaths()))

simple <- producer.pkg::new_counter(10L)
stopifnot(identical(consumer.pkg::increment_twice(simple), 12L))
stopifnot(identical(consumer.pkg::add_and_get(simple, 5L), 17L))
stopifnot(identical(consumer.pkg::peek_value(simple), 17L))

double <- consumer.pkg::new_double_counter(10L)
stopifnot(identical(consumer.pkg::increment_twice(double), 14L))
```

The consumer suite also tests read-only calls, multiple implementations,
and propagation of method failures across the package boundary.
[Interop tests](consumer.pkg/tests/testthat/test-interop.R) ·
[Error-class tests](consumer.pkg/tests/testthat/test-error-classes.R)
