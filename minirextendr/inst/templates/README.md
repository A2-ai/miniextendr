# miniextendr Templates

This directory contains the project templates consumed by `minirextendr`.
They are derived from the repo's `rpkg/` example package and kept in sync by
the template snapshot checks in the root `justfile`.

## Template types

### 1. `rpkg/` - standalone R package

A traditional R package with embedded Rust code in `src/rust/`.

```text
my.package/
├── DESCRIPTION
├── R/
│   └── my.package-package.R
├── src/
│   ├── Makevars.in
│   ├── stub.c
│   └── rust/
│       ├── Cargo.toml
│       ├── lib.rs
│       └── build.rs
├── configure.ac
└── bootstrap.R
```

Generated later during the build:

- `configure`
- `R/<package>-wrappers.R`
- `NAMESPACE` / man pages via roxygen

Use this template when:

- building an R package that happens to use Rust internally
- R is the primary interface
- you want the standard CRAN package workflow

Create it with:

```r
minirextendr::create_miniextendr_package("path/to/package")
minirextendr::use_miniextendr()
```

### 2. `monorepo/` - Rust workspace with embedded R package

A Rust workspace where the R package lives as a subdirectory, similar to this
repository.

```text
my-project/
├── Cargo.toml
├── my-crate/
│   ├── Cargo.toml
│   └── src/
│       └── lib.rs
└── rpkg/
    ├── DESCRIPTION
    ├── R/
    ├── src/
    │   ├── Makevars.in
    │   ├── stub.c
    │   └── rust/
    │       ├── Cargo.toml
    │       ├── lib.rs
    │       └── build.rs
    └── configure.ac
```

Use this template when:

- building a Rust project that also ships R bindings
- Rust is the primary project
- you want workspace-level dependency and tooling management

Create it with:

```r
minirextendr::create_miniextendr_monorepo("path/to/project")

minirextendr::create_miniextendr_monorepo(
  "path/to/project",
  crate_name = "my-lib",
  rpkg_name = "r-bindings"
)

minirextendr::use_miniextendr()
minirextendr::use_miniextendr(rpkg_name = "r-bindings")
```

Both layouts support the optional `thread_control.rs` template.
`minirextendr::use_rayon()` adds the module to the package crate on demand.
`just templates-sync` sources it from `rpkg/src/rust/thread_control.rs`.

## GitHub Actions workflows

`use_check_workflow()`, `use_rust_workflow()` and `use_webr_workflow()` render
`R-CMD-check.yaml`, `rust.yml` and `webr.yml` in `.github/workflows/`.
Only the R check needs a root rv project. The monorepo workflow helpers
replace only `{{rpkg_name}}` and `{{crate_name}}` to leave
GitHub Actions expressions intact. `use_release_workflow()` also supports
standalone packages.

## Template placeholders

Templates use mustache-style `{{variable}}` substitution:

- `{{package}}` - R package name
- `{{package_rs}}` - Rust-safe package name
- `{{Package}}` - title-cased package name
- `{{version}}` - the package version (DESCRIPTION's `Version`), in `configure.ac`'s `AC_INIT`
- `{{rust_version}}` - minimum Rust version for the generated workspace
- `{{crate_name}}` - Rust crate name (monorepo only)
- `{{rpkg_name}}` - R package subdirectory name (monorepo only)
- `{{year}}` - current year

Additionally, `.in` files use autoconf `@PLACEHOLDER@` markers expanded during
`bash ./configure`:

- `@CARGO_STATICLIB_NAME@`

## Template snapshot testing (minirextendr maintainers)

The miniextendr repo's root `justfile` verifies that these templates have not
drifted from the `rpkg/` master (an internal maintenance task — scaffolded
packages never need this):

```bash
just templates-sync     # Apply approved differences to both layouts
just templates-check
just templates-approve   # Record intentional layout-specific edits
```

`patches/templates.patch` captures the approved differences between the live
`rpkg/` package and the templated copies. Add shared R helpers under
`rpkg/tools/` and run `just templates-sync`. The R scaffolds and upgrades
discover the resulting helpers, including scripts in subdirectories.

## Vendor tarball for CRAN

For offline/CRAN builds, vendored crates are compressed into
`inst/vendor.tar.xz`. Produce that tarball with
`minirextendr::miniextendr_vendor()`.

During install, `configure` / `Makevars` use the tarball when `vendor/` is not
present, so end users do not need network access during build.

## Generated-file merges

Both layouts ship `.gitattributes` rules for `NAMESPACE`, `R/*-wrappers.R`,
`configure`, and `man/*.Rd`. The monorepo root rules also match nested package
paths. Git's built-in `-merge` attribute leaves generated files without textual
conflict markers when both branches change them. Regenerate those files from
the merged sources, then `git add` the results to resolve the conflict.

The R scaffolder and CLI preserve existing attribute rules and append missing
ones. Run `minirextendr::upgrade_miniextendr_package()` to add the rules to an
existing R package, including one inside a monorepo.
