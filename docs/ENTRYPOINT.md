# Automatic Registration & Package Initialization

This document explains how miniextendr automatically registers R-callable
functions and initializes the runtime when an R package loads.

## Overview

When R loads a package's shared library, it calls `R_init_<pkgname>()`. In
miniextendr, this function is **generated entirely in Rust** via the
`miniextendr_init!` proc macro. No C entry point file is needed.

## How It Works

### 1. Annotate with `#[miniextendr]`

Every function, impl block, or trait annotated with `#[miniextendr]`
self-registers at link time via [linkme](https://docs.rs/linkme) distributed
slices. No manual module declarations are needed.

```rust
use miniextendr_api::miniextendr;

#[miniextendr]
pub fn hello() -> &'static str {
    "Hello from Rust!"
}
```

### 2. Add `miniextendr_init!` to lib.rs

The `miniextendr_init!` macro generates the `R_init_<pkgname>()` function:

```rust
// lib.rs
use miniextendr_api::miniextendr;

#[miniextendr]
pub fn hello() -> &'static str {
    "Hello from Rust!"
}

miniextendr_api::miniextendr_init!();
```

The macro reads `CARGO_CRATE_NAME` at expansion time, so the package
name is auto-detected from the `[lib] name` (with hyphens→underscores)
. No argument is needed. The explicit form `miniextendr_init!(mypkg)`
still works for edge cases where the R init symbol should differ from
the crate name.

### 3. Package loads

When R runs `library(mypkg)`, it calls `R_init_mypkg()`, which the macro
expanded into Rust code that does all initialization.

## What `miniextendr_init!` Does

The macro generates a single `#[no_mangle] unsafe extern "C-unwind"` function
that calls `package_init()`. This consolidates all initialization into one step:

```rust
// Expanded (simplified) - you never write this manually
#[no_mangle]
unsafe extern "C-unwind" fn R_init_mypkg(dll: *mut DllInfo) {
    package_init(dll, b"mypkg\0");
}
```

`package_init()` performs the following in order:

1. **Install panic hook**: captures panic messages for R error reporting
2. **Initialize runtime**: records main thread ID
3. **Register ALTREP classes**: registers all `#[derive(Altrep*)]` classes
4. **Register trait ABI**: calls `mx_abi_register()` for cross-package
   trait dispatch (`mx_wrap`, `mx_get`, `mx_query`)
5. **Register routines**: calls `R_registerRoutines()` with all linkme-
   collected `.Call` entries
6. **Lock down symbols**: `R_useDynamicSymbols(dll, FALSE)` and
   `R_forceSymbols(dll, TRUE)`

There is no locale check: the package loads in any locale, and string
conversions translate per string ([ENCODING.md](ENCODING.md)).

The macro also defines the crate's marker type, `__MiniextendrInitMarker`, at
the crate root. A shape declared with `serde_error_shape!` is a trait impl
keyed by it, and under the `serde` feature every generated `Err` arm names it,
so call the macro at the crate root (`lib.rs`), not inside a module. See
[CONDITIONS.md](CONDITIONS.md#field-types-and-shared-shapes).

## The C registration stub

R's build system requires at least one `.c` file in `src/` to invoke the
linker. Since all entry points are now defined in Rust, we include a minimal
`stub.c`:

```c
// Minimal stub so R's build system produces a shared library.
// All entry points (R_init_*) are defined in Rust via miniextendr_init!().
```

The `extern` reference to `miniextendr_force_link` forces the linker to pull
in the archive member containing `R_init_<pkg>` and the bridge’s linkme entries.
Without it, the linker would extract nothing from the staticlib.

## Linkme Distributed Slices

The `#[miniextendr]` proc macro generates a `#[distributed_slice]` entry for
each annotated item. At link time, all entries are collected into a static
slice. During `package_init()`, this slice is iterated to build the
`R_CallMethodDef` array for `R_registerRoutines()`.

```text
#[miniextendr] fn foo() → linkme slice entry for "C_foo"
#[miniextendr] fn bar() → linkme slice entry for "C_bar"
                          ↓
              package_init() iterates slice
                          ↓
              R_registerRoutines(dll, NULL, call_methods, NULL, NULL)
```

### Linker Anchor (`codegen-units = 1`)

A native linker extracts archive members to satisfy symbol references.
The reference from `stub.c` pulls in the bridge’s `miniextendr_force_link`.
The bridge in turn references `miniextendr-api`. Both crates contribute
linkme entries, including the API’s built-in ALTREP registrations. If either
crate spans multiple object files, the linker can skip an object whose
only contribution is a distributed slice entry.

In `src/rust/Cargo.toml`, the scaffold sets `codegen-units = 1` for both
packages in the dev and release profiles. The pure Rust core library in a
monorepo and other dependencies use Cargo’s defaults, so Cargo can compile
them in parallel. The dev profile sets `debug = 0` to omit Rust debug information
while preserving debug assertions. For source-level debugging, set
`CARGO_PROFILE_DEV_DEBUG=2` when building. The macOS exemplar still
sets `opt-level = 1` in its dev configuration to keep compact-unwind
offsets in range (#1505). Omitting debugger information leaves the
unwind tables in use.

Existing packages own their Cargo manifests. To adopt these settings,
remove the profile-wide `codegen-units` keys and add an override for each
package in both profiles. Use the Cargo package name, even if the R-facing
library or dependency alias differs. For example, a standalone `my.pkg`
has the following settings.

```toml
[profile.dev]
debug = 0

[profile.dev.package."my_pkg"]
codegen-units = 1

[profile.dev.package."miniextendr-api"]
codegen-units = 1

[profile.release.package."my_pkg"]
codegen-units = 1

[profile.release.package."miniextendr-api"]
codegen-units = 1
```

For the monorepo layout the bridge is `my_pkg-r`. If the core library only
contains Rust logic, remove its package overrides from both profiles. Keep
`codegen-units = 1` for any crate that contributes native registrations.
The wasm32 build reads the registry generated from the host library, so
native registration also determines which classes are available on webR.

## R Wrapper Generation

R wrapper functions (the `.R` file with `.Call()` invocations) are generated by
loading the freshly-built shared object back into R:

1. The staticlib is linked into the package's shared object (`<pkg>.so`/`.dll`),
   which carries every linkme entry (force-loaded via `stub.c`)
2. R loads it via `dyn.load()` (with `MINIEXTENDR_WRAPPER_GEN=1`, so `R_init`
   takes a minimal path) and calls `miniextendr_write_wrappers(c(path, r_dir))`
3. The function reads the linkme slices and writes R wrapper code to a file
4. `roxygen2::roxygenise()` generates NAMESPACE exports from the wrappers

This runs during [`just devtools-document`](https://github.com/A2-ai/miniextendr/blob/main/justfile) or equivalent.

## When APIs Can Be Called

| API Category | When Safe |
|--------------|-----------|
| Panic hook | Anytime after `package_init()` |
| R APIs (value-returning) | After init, on main thread only |
| R APIs (pointer-returning) | Main thread only, after init |
| Trait ABI | After init |
| User Rust functions | After init |

## Minimal Example

For a package named `myrust`:

```rust
// src/rust/lib.rs
use miniextendr_api::miniextendr;

#[miniextendr]
pub fn add(x: i32, y: i32) -> i32 {
    x + y
}

miniextendr_api::miniextendr_init!(myrust);
```

That's it. No C files to write, no module declarations, no manual registration.

## Embedding R (miniextendr-engine)

When embedding R in a Rust application (not an R package), initialization
differs slightly:

```rust
use miniextendr_engine::REngine;

fn main() {
    // SAFETY: initialize embedded R once, on the thread that will own R API work.
    let _r = unsafe {
        REngine::build()
            .init()
            .expect("failed to initialize embedded R")
    };

    // Register that same thread before calling miniextendr-api's checked FFI.
    miniextendr_api::miniextendr_runtime_init();

    // After this, call R APIs only from this thread.
}
```

Additional functions available when embedding:

- `miniextendr_encoding_init()` - Snapshot R's locale flags for debugging (non-API)

These aren't available in R packages because they reference symbols not
exported from libR.

## Troubleshooting

### "miniextendr_runtime_init() must be called"

This panic means R API functions were called before initialization. Ensure
`miniextendr_init!` is present in your `lib.rs`.

### Thread check failures

If `is_r_main_thread()` returns incorrect results, something called
`miniextendr_runtime_init()` from the wrong thread. The init must run on R's
main thread (which `miniextendr_init!` guarantees since `R_init_*` is called
by R on its main thread).

### Symbol not found errors

Ensure `miniextendr_init!(pkgname)` matches the package name in DESCRIPTION
and Cargo.toml. The crate name must use underscores (not hyphens) for the
`R_init_*` C symbol.

## See Also

- [ARCHITECTURE.md](ARCHITECTURE.md): high-level crate and call flow overview
- [MINIEXTENDR_ATTRIBUTE.md](MINIEXTENDR_ATTRIBUTE.md): complete `#[miniextendr]` reference
- [R_BUILD_SYSTEM.md](R_BUILD_SYSTEM.md): how R builds packages with compiled code
- [LINKING.md](LINKING.md): shared library linking strategy (libR discovery)
