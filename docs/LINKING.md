# Linking Strategy

This document explains how miniextendr links against R's shared library (`libR`)
for both R packages and standalone Rust binaries.

## Two Linking Contexts

miniextendr supports two usage patterns with different linking requirements:

| Context | Crate | Linking | rpath |
|---------|-------|---------|-------|
| R package | miniextendr-api | R handles linking | N/A |
| Standalone binary | miniextendr-engine | build.rs | Yes |

## R Packages (miniextendr-api)

When building an R package, R's build system handles all linking:

1. `R CMD INSTALL` compiles the Rust code via `cargo build`
2. R links the resulting static library into the package's shared object
3. The shared object is loaded by R at runtime via `dyn.load()`

**No rpath needed**: R is already running, so `libR` is already loaded.

### Build Configuration

The `Makevars` (generated from `Makevars.in`) tells R how to link:

```makefile
CARGO_AR = $(CARGO_LIBDIR)/lib$(CARGO_STATICLIB_NAME).a
PKG_LIBS = $(CARGO_AR) $(NATIVE_LINK_ARG) $(BLAS_LAPACK_PKG_LIBS)
```

This uses the full path to the static archive (not `-L`/`-l` flags) to ensure
the linker picks up the staticlib directly. `BLAS_LAPACK_PKG_LIBS` is empty
unless the package enables the `blas-lapack` feature (see
[BLAS and LAPACK](#blas-and-lapack-blas-lapack)). On Windows,
`Makevars.win` also adds system libraries (`-lws2_32`, `-lntdll`, etc.).

### Using system libraries from Rust dependencies

Choose the library your R package uses. For example, from the package or its
monorepo root:

```r
minirextendr::use_r_system_deps("zlib")
```

This adds `libz-sys` and the `r-system-zlib` selector to the package's Cargo.toml and records
`Config/miniextendr/SystemLibs: zlib` in DESCRIPTION. Your Rust code can call
`libz_sys` directly. A normal `R CMD INSTALL .` configures the zlib provider
and carries the static archive's remaining native requirements to R's linker.
New packages start with no system libraries selected.

```r
minirextendr::r_system_libraries()                       # library names and bindings
minirextendr::use_r_system_deps(c("blas", "lapack"))     # add just these bindings
minirextendr::use_r_system_deps("zstd", add_crates = FALSE)
```

Use `add_crates = FALSE` when a Rust dependency already provides the bindings.
For example, a core crate using `flate2` with its `zlib` feature can select
`"zlib"` this way. The provider follows the activated dependency through the
Cargo graph. Selecting zlib leaves the bzip2 and zstd build scripts to make
their usual provider choices. The target's pkg-config search path is shared
by build scripts that run in that Cargo invocation.

Repeated calls add to the package selection. Commit DESCRIPTION, Cargo.toml
and Cargo.lock. Source installs and vendored release tarballs use the recorded
selection. On an older scaffold, run
`minirextendr::upgrade_miniextendr_package()` first.

For a one-off build, declare the desired root Cargo selectors (for example,
`r-system-zlib = []` under `[features]`) and pass them through
`CARGO_FEATURES=r-system-zlib R CMD INSTALL .`. Include any
other features your package requires in that list. Package selections from
DESCRIPTION also apply. The explicit umbrella `r-system-libs` configures
providers for the entire active graph. To persist that mode, use
`use_r_system_deps("all", add_crates = FALSE)`. With `add_crates = TRUE`
(the default), `"all"` also adds every binding listed by `r_system_libraries()`;
that package then needs the development prerequisites of those crates.

#### R libraries and their Rust providers

R's core links internal archives for its Unix, numerical and application
code, with configuration-dependent TRE, XDR, gettext and time-zone code.
Other facilities come from external libraries. Their static or shared form
depends on how that installation of R was built. The internet and graphics
modules have separate links. A package that uses the C API of a library
needs compatible headers and a linkable target library. A private copy
inside R can have a different version from that development library.
[R core link](https://github.com/r-devel/r-svn/blob/main/src/main/Makefile.in) ·
[R dependency probes](https://github.com/r-devel/r-svn/blob/main/configure.ac) ·
[Internet module](https://github.com/r-devel/r-svn/blob/main/src/modules/internet/Makefile.in) ·
[Cairo device](https://github.com/r-devel/r-svn/blob/main/src/library/grDevices/src/cairo/Makefile.in)

Two arm64 builds illustrate the difference. CRAN R 4.6.1 on macOS imports
zlib, bzip2, icucore and libRblas. Its libR contains defined zstd, libdeflate,
liblzma, PCRE2, readline and TRE symbols. Ubuntu 26.04 R-devel r90865 has
direct ELF dependencies on zstd, libdeflate, liblzma, PCRE2, readline,
zlib, bzip2, libtirpc, ICU, libgomp and BLAS. The internet module in both
builds links libcurl separately. Inspect the installation used for a package
with `otool -L` or `readelf -d`. R reports its library versions through
`extSoftVersion()`. On Windows, R also builds against Rtools' target library prefix.
[R Windows makefile](https://github.com/r-devel/r-svn/blob/main/src/gnuwin32/Makefile)

| Facility | Rust consumer | How the package selects a provider |
|---|---|---|
| zlib | `flate2` with `zlib` → `libz-sys` 1.x | Probe R's C compiler for `zlib.h` and `-lz`. Export the header location to dependents as `DEP_Z_INCLUDE`. |
| bzip2 | C backend of `bzip2` → `bzip2-sys` 0.1.x | Probe `bzlib.h` and `-lbz2`. A pure-Rust backend keeps its own implementation. |
| libdeflate | `libdeflater` → `libdeflate-sys` 1.x | Probe `libdeflate.h` (1.23 or later in the 1.x series) and `-ldeflate`. Preserve the freestanding build. |
| Zstandard | `zstd` → `zstd-safe` → `zstd-sys` 2.x | For stock pregenerated bindings, probe `zstd.h` and `-lzstd` against the version declared by the sys crate. Native builds can also discover a compatible `libzstd.pc` through the upstream build script, including with bindgen. That probe may bundle a system archive into the Rust archive. Explicit vendored, experimental and implementation-specific features retain upstream selection. |
| xz, PCRE2, libcurl | `xz2` → `lzma-sys`, `pcre2` → `pcre2-sys`, `curl` → `curl-sys` | Their build scripts handle platform discovery, generated files, requested features and fallback. R's library search directories contribute pkg-config roots. Final native requirements are forwarded. |
| Cairo/Pango, PNG, JPEG, TIFF, ICU | e.g. `cairo-sys-rs`, `libpng-sys`, `libtiff-sys`, `rust_icu_sys` | Use each crate's supported provider and its headers. Named implementations such as MozJPEG and versioned ICU bindings can require a particular ABI. |
| BLAS/LAPACK and the Fortran runtime | `blas-sys`, `lapack-sys`, or `miniextendr-api/blas-lapack` | `"blas"` links R's BLAS and Fortran runtime. `"lapack"` links R's LAPACK, BLAS and Fortran runtime in that order. The existing `blas-lapack` API uses R's Fortran declarations, including hidden character lengths. Check third-party Fortran bindings against R’s ABI before calling them. The R providers of `blas-src` and `lapack-src` (via `r-src` 0.2) also use R’s complete link group when selected. |
| Tcl/Tk, Java, OpenMP | e.g. Tcl/Tk bindings, `jni-sys`, `openmp-sys` or custom C code | The package build script can consume the R settings below. Select the corresponding final R make variables when the package actually uses the facility. |

The header probes compile and link a small C program without executing it.
A successful probe can replace the discovery step for a sys crate with
pregenerated bindings. Otherwise the upstream build script runs. Cargo's
explicit static and alternative-backend selections for zlib and bzip2
retain their original behavior. A crate that builds its own implementation
can still use it. [Cargo build-script overrides](https://doc.rust-lang.org/cargo/reference/build-scripts.html#overriding-build-scripts)

#### Reading R settings in a package build script

The scaffold passes the settings expanded by R's make invocation to Cargo.
`MINIEXTENDR_R_TARGET` is the Rust target triple and `MINIEXTENDR_R_SRC_DIR`
is the directory relative to which R interprets paths. Each flags variable
contains one argument per line, preserving spaces inside individual
arguments. Available suffixes are `CC`, `CFLAGS`, `CPPFLAGS`, `LDFLAGS`,
`LAPACK_LIBS`, `BLAS_LIBS`, `FLIBS`, `TCLTK_CPPFLAGS`, `TCLTK_LIBS`,
`JAVA_CPPFLAGS`, `JAVA_LIBS` and `SHLIB_OPENMP_CFLAGS`. A setting can be
empty on a particular R installation.

For example, a package with a C shim using Tcl/Tk can compile it using
the same include flags as its R package build. Add `cc` to the crate's
build dependencies and append `$(TCLTK_LIBS)` to its `PKG_LIBS`. In its
existing `build.rs`:

```rust
println!("cargo::rerun-if-env-changed=MINIEXTENDR_R_TCLTK_CPPFLAGS");
let flags = std::env::var("MINIEXTENDR_R_TCLTK_CPPFLAGS")?;
let mut build = cc::Build::new();
for flag in flags.lines() {
    build.flag(flag);
}
build.file("src/tcl_shim.c").compile("tcl_shim");
```

During a cross-build, build scripts for host tools also inherit the
environment. Apply target settings only when Cargo's `TARGET` equals
`MINIEXTENDR_R_TARGET`. For pkg-config cross-discovery, use the target's
wrapper, sysroot or `PKG_CONFIG_LIBDIR_<target>`. Rtools can supply its
development prefix through `LOCAL_SOFT`.

#### What reaches R's linker

Cargo compiles the root staticlib with `--print=native-static-libs`. The
package writes the remaining libraries in compiler order and the target
build scripts' native and framework search directories to
`rust-target/native-libs.rsp`. R consumes that file immediately after the
Rust archive. A cached Cargo build supplies the same information. R supplies
its own libR link and the package's selected BLAS/LAPACK/Fortran flags.
Libraries already incorporated in the archive need no second link. A
package-specific linker option, such as a custom rpath, still belongs in
the package's Makevars. Caller-supplied Cargo `links` overrides bypass
build-script output, so their additional search directories must also
be available to R's linker. [rustc native static libraries](https://doc.rust-lang.org/rustc/command-line-arguments/print-options.html#native-static-libs)

On Linux, `-L` helps R link the package. When R later loads the installed
package, the dynamic loader must also find each shared library it needs.
For a library in a private directory, add that directory to
`LD_LIBRARY_PATH` before starting R, preserving any existing entries as
in the [Linux launch example](#rpath-behavior). This also applies when a
transitive sys crate supplied the directory during the build.

## Standalone Binaries (miniextendr-engine)

When embedding R in a Rust binary (benchmarks, tools, etc.), the binary must:
1. Link against `libR` at compile time
2. Find `libR` at runtime

### build.rs Strategy

The `miniextendr-engine/build.rs` handles this:

```rust
// 1. Find R_HOME
let r_home = env::var("R_HOME")
    .unwrap_or_else(|_| run_r_rhome());

// 2. Add library search path
let r_libdir = format!("{}/lib", r_home);
println!("cargo:rustc-link-search=native={}", r_libdir);
println!("cargo:rustc-link-lib=R");

// 3. Add rpath for runtime (non-Windows)
println!("cargo:rustc-link-arg=-Wl,-rpath,{}", r_libdir);
```

### R Discovery

R's location is discovered in order:
1. `R_HOME` environment variable (if set)
2. `R RHOME` command output (requires R on PATH)

Set `R_HOME` explicitly for reproducible builds:

```bash
R_HOME=/usr/lib/R cargo build
```

### rpath Behavior

The build script mirrors `R CMD LINK` behavior:

| Platform | rpath Strategy |
|----------|---------------|
| Linux/macOS | `-Wl,-rpath,<R_HOME>/lib` embedded in binary |
| Windows | No rpath; uses PATH at runtime |

**Which targets get the rpath**: `cargo:rustc-link-arg` reaches only the
emitting crate's own binaries, tests, benches and examples. A crate that
depends on `miniextendr-engine` gets no rpath from it. The engine therefore
exports R's locations as `links = "R"` build-script metadata, which a direct
dependent's build script reads as `DEP_R_LIBDIR` / `DEP_R_HOME`:

```rust
// build.rs of a crate with `miniextendr-engine` in [dependencies]
fn main() {
    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if let Ok(libdir) = std::env::var("DEP_R_LIBDIR")
        && target_os != "windows"
    {
        println!("cargo::rustc-link-arg=-Wl,-rpath,{libdir}");
    }
}
```

`miniextendr-bench/build.rs` uses this metadata. Cargo gives `DEP_R_LIBDIR`
to direct dependents only. If your CLI depends on a library that depends on
`miniextendr-engine`, the CLI's build script receives no such variable.
Native link search paths and libraries still reach the final link.

On Linux, set the runtime path when launching a binary that lacks an rpath.
Use the same R installation that built it. If R uses an external BLAS or
LAPACK, these commands show which library directories R uses.

```sh
R CMD config BLAS_LIBS
R CMD config LAPACK_LIBS
```

For example, the following command launches a CLI when the flags include
`-L/opt/openblas/lib`.

```sh
r_home="$(R RHOME)"
blas_dir=/opt/openblas/lib
R_HOME="$r_home" \
LD_LIBRARY_PATH="$r_home/lib${R_ARCH:-}:$blas_dir${LD_LIBRARY_PATH:+:$LD_LIBRARY_PATH}" \
  ./target/release/my-cli
```

Include each required non-system directory once. With system BLAS and
LAPACK, omit `:$blas_dir`. The assignment applies to this process and
preserves any existing loader path. On macOS, the standard R.framework
libraries carry absolute install names.

## Distribution and Special Functions (Rmath)

The functions of R's `Rmath.h` are part of libR, so a package that calls them
links nothing extra and needs no Cargo feature.

| What | Safe Rust API | In R |
|---|---|---|
| Density, probability and quantile of a distribution | `rmath::dgamma`, `rmath::pgamma`, `rmath::qgamma`, ... for every distribution in `stats`; the non-central ones are `dnchisq`, `dnf`, `dnt`, `dnbeta` | `dgamma()`, ... |
| Random draws | methods of `RngGuard`, see [RNG](RNG.md#draws-from-a-distribution) | `rgamma()`, ... |
| Gamma, beta and binomial coefficients | `rmath::gammafn`, `lgammafn`, `lgammafn_sign`, `digamma`, `trigamma`, `psigamma`, `beta`, `lbeta`, `choose`, `lchoose` | `gamma()`, `lgamma()`, ... |
| Bessel functions | `rmath::bessel_i`, `bessel_j`, `bessel_k`, `bessel_y` | `besselI()`, ... |
| Logarithms and powers | `rmath::log1pmx`, `log1pexp`, `log1mexp`, `lgamma1p`, `pow1p`, `logspace_add`, `logspace_sub`, `logspace_sum`, `r_pow`, `r_pow_di` | `^` for `r_pow` |
| Rounding and comparison | `rmath::fround`, `fprec`, `ftrunc`, `sign`, `fsign`, `fmax2`, `fmin2`, `imax2`, `imin2`, `tanpi` | `round()`, `signif()`, `trunc()`, ... |

<!-- docs-examples-check -->
```rust
use miniextendr_api::{miniextendr, rmath};

/// Two-sided p-values of t statistics.
#[miniextendr]
pub fn t_p_values(t: Vec<f64>, df: f64) -> Vec<f64> {
    t.into_iter()
        .map(|t| 2.0 * rmath::pt(-t.abs(), df, true, false))
        .collect()
}
```

The arguments are those of the R function, in its order and without defaults.
The gamma and exponential distributions take `scale`, not `rate`. Results are
R's, including NA, NaN and infinities. An invalid parameter gives NaN without a
warning: "NaNs produced" comes from the vectorised `stats` functions. Call them
on R's main thread. An R exit from a call (a warning under
`options(warn = 2)`, a user interrupt) unwinds Rust before R continues it.

A few names of `Rmath.h` are missing:

- `cospi` and `sinpi`: where the C library has them (glibc 2.41 and later), libR
  doesn't export its own. `rmath::tanpi` is R's own routine on every platform.
- `dpsifn` and the `_ex` Bessel functions, which fill a buffer of the caller, are
  only in `miniextendr_api::sys`.

## BLAS and LAPACK (`blas-lapack`)

The `blas-lapack` feature of miniextendr-api declares the BLAS and LAPACK
that R itself uses. It provides `sys::dgemm_`, `sys::dgesv_` and `sys::dsyev_`
with the safe adapters `linalg::matrix_product`, `linalg::solve` and
`linalg::symmetric_eigen`. These routines live in
`libRblas` / `libRlapack` (or the external BLAS/LAPACK R was configured
with), not in libR, so every consumer links them itself.

### R packages

Writing R Extensions prescribes `PKG_LIBS = $(LAPACK_LIBS) $(BLAS_LIBS)
$(FLIBS)` for packages that call R's BLAS/LAPACK. A Rust staticlib carries no
link directives, so this has to come from Makevars:

1. Declare a package feature that forwards to the api feature, in
   `src/rust/Cargo.toml`:

   ```toml
   [features]
   blas-lapack = ["miniextendr-api/blas-lapack"]
   ```

2. `tools/detect-features.R` enables it like any other declared feature, and
   `configure` sees `blas-lapack` in `CARGO_FEATURES` and substitutes
   `BLAS_LAPACK_PKG_LIBS = $(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS)` into
   `src/Makevars`, which appends it to `PKG_LIBS` after the Rust archive
   (`Makevars.win` reuses the same variable). The value is literal make
   syntax, so the three variables are expanded from R's `Makeconf` (or an
   `R_MAKEVARS_USER` override) when R links the package.

Enabling `features = ["blas-lapack"]` on the `miniextendr-api` dependency
line instead compiles the declarations but bypasses configure, so nothing
links R's libraries. The package still builds, and its unresolved `dgemm_` /
`dgesv_` bind at load time to whatever BLAS/LAPACK the R process already has
(on CRAN macOS R 4.6, `dgesv_` then comes from Apple Accelerate's
`libLAPACK.dylib`, not R's `libRlapack`), or fail to resolve where there is
none. The package build issues MXL205 when Cargo enabled the API feature
without enabling the R package feature. Use the forwarding feature above.

`$(FLIBS)` names the Fortran runtime R was built with. On macOS that is
`-L/opt/gfortran/... -lgfortran`: installing such a package from source needs
CRAN's gfortran, as for any package that follows the WRE recipe.

Named R system library selections and the optional umbrella preserve this R package recipe, including
linker settings that Cargo cannot express as individual library names.

### Cargo-built tests and binaries

With the feature on, `miniextendr-api/build.rs` (non-wasm targets) runs
`$R_HOME/bin/R CMD config LAPACK_LIBS` and `BLAS_LIBS` and turns the flags
into `rustc-link-search` / `rustc-link-lib` directives (dropping `-L`
directories that don't exist). Those propagate to every target that links
miniextendr-api: its own tests, and dependents' tests and CLIs. For the R
package staticlib they are inert.

`FLIBS` is deliberately not linked here: R's BLAS/LAPACK are shared libraries
that record their own Fortran-runtime dependency (CRAN macOS: R's bundled
`libgfortran.5.dylib`, by absolute path), and nothing on the Rust side is
Fortran. `-lgfortran` would fail on machines without the Fortran toolchain.

Two runtime requirements:

- **Start R first.** R replaces the BLAS/LAPACK error handler `xerbla` with
  one in libR that raises an R error, and `libRlapack` links libR. A
  standalone binary must initialise R (`miniextendr-engine`) before calling
  these routines, then call them on R's main thread.
- **Find the libraries.** R's own libRblas / libRlapack sit in R's library
  directory, so the `DEP_R_LIBDIR` rpath above covers them. An external BLAS
  in a non-system directory needs its own runtime path. See the Linux
  launch example under [rpath Behavior](#rpath-behavior).

### webR

webR's R has its own wasm `libRblas.so` / `libRlapack.so` (flang-compiled);
the same `PKG_LIBS` line links them. `rwasm`'s `webr-vars.mk` points
`BLAS_LIBS` / `LAPACK_LIBS` at those wasm libraries. webR's own
`packages/webr-vars.mk` does not: it leaves them at the host R's native
libraries, which `wasm-ld` rejects ("unknown file type"), so a build through
it needs the two overrides (see `.github/workflows/webr.yml`, Phase 2).

## Platform Notes

### Linux

Standard R installations put `libR.so` in `$R_HOME/lib/`. The rpath ensures
the binary finds it at runtime without modifying `LD_LIBRARY_PATH`.

For system R installations (e.g., `/usr/lib/R`), `libR.so` may already be in
a standard library path and work without rpath.

### macOS

Similar to Linux. R.framework installations use `$R_HOME/lib/` for `libR.dylib`.
The rpath uses `-Wl,-rpath,<path>` which macOS linker accepts.

For Homebrew R: `R_HOME=$(brew --prefix r)/lib/R`

### Windows

Windows doesn't use rpath. Instead:
- `R.dll` must be on PATH at runtime
- Typically handled by R's installer adding R to PATH
- Or set `PATH=%R_HOME%\bin\x64;%PATH%` before running

The build script skips rpath emission on Windows.

## Troubleshooting

### "libR.so: cannot open shared object file"

The binary can't find `libR` at runtime. Solutions:
1. Set the loader path for this invocation as shown under [rpath Behavior](#rpath-behavior).
2. Add the rpath in the build script of the crate that produces the executable.
3. Install R to a directory on the system loader's search path.

### "R RHOME failed"

The build script couldn't find R. Solutions:
1. Install R and ensure it's on PATH
2. Set `R_HOME` explicitly: `R_HOME=/path/to/R cargo build`

### Wrong R version linked

If multiple R versions are installed:
1. Set `R_HOME` to the desired version
2. Verify with: `R_HOME=/path/to/R R --version`

### BLAS/LAPACK symbols unresolved, or bound to another library

A package built with miniextendr-api's `blas-lapack` feature but without R's
BLAS/LAPACK in `PKG_LIBS` either fails to resolve `dgemm_` / `dgesv_` or
binds them to another library already in the process. Check the link:

```bash
nm -m src/<pkg>.so | grep -E '_dgemm_|_dgesv_'   # macOS: "(from libRblas)", "(from libRlapack)"
readelf -d src/<pkg>.so | grep NEEDED            # Linux: R's BLAS/LAPACK libraries listed
```

If they are missing, declare the forwarding package feature (see "R packages"
above) so configure adds them.

### Static vs Dynamic Linking

miniextendr always links dynamically to `libR`:
- R is designed for dynamic linking
- Static linking would require R source modifications
- Dynamic linking allows version flexibility

## Environment Variables

| Variable | Purpose | Example |
|----------|---------|---------|
| `R_HOME` | R installation directory | `/usr/lib/R` |
| `R_ARCH` | R architecture subdirectory | `/x64` (Windows) |
| `LD_LIBRARY_PATH` | Runtime library search (Linux) | `$R_HOME/lib` |
| `DYLD_LIBRARY_PATH` | Runtime library search (macOS) | `$R_HOME/lib` |

## See Also

- [OPENMP.md](OPENMP.md)
- [R Installation and Administration](https://cran.r-project.org/doc/manuals/r-release/R-admin.html)
- [Writing R Extensions: Linking](https://cran.r-project.org/doc/manuals/r-release/R-exts.html#Linking-GUIs-and-other-front_002dends-to-R)
