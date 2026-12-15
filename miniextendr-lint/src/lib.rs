//! miniextendr-lint: internal build-time lint helpers for the workspace.
//!
//! This crate scans Rust sources for miniextendr macro usage and emits
//! cargo warnings with actionable diagnostics. It is intended for local
//! development and CI, not as a public API.
//!
//! ## Usage in build.rs
//!
//! ```ignore
//! fn main() {
//!     miniextendr_lint::build_script();
//! }
//! ```
//!
//! ## Configuration
//! - Controlled by the `MINIEXTENDR_LINT` env var (enabled by default).
//! - Set it to `0`, `false`, `no`, or `off` to disable.
//!
//! ## Lint Codes
//!
//! Each diagnostic carries a stable `MXL###` code. See [`LintCode`] for the full catalog.

#![cfg_attr(not(test), warn(clippy::unwrap_used, clippy::expect_used))]

pub mod crate_index;
pub mod crate_root;
pub mod description;
pub mod diagnostic;
mod doc_links;
pub mod helpers;
pub mod lint_code;
mod misplaced_dots;
pub mod rules;

use std::env;
use std::path::{Path, PathBuf};

pub use crate_index::{CrateIndex, IndexError, LintItem, LintKind};
pub use crate_root::{CrateRoot, RootOrigin};
pub use diagnostic::{Diagnostic, Severity};
pub use lint_code::LintCode;

/// A `cargo::warning` directive for `message`, on one line.
fn warning_directive(message: &str) -> String {
    let message = message.replace(['\n', '\r'], " ");
    format!("cargo::warning={}", message.trim())
}

/// A `cargo::rerun-if-changed` directive for `path`.
fn rerun_directive(path: &Path) -> String {
    format!("cargo::rerun-if-changed={}", path.display())
}

/// The `// generator-version: N` header that a wasm32 build of an R package
/// requires in its `wasm_registry.rs` (see [`wasm_registry_directives`]).
///
/// miniextendr-api's writer stamps its own `GENERATOR_VERSION` into that
/// header, and a test in miniextendr-api fails while the two differ. A
/// package pins miniextendr-api and miniextendr-lint at the same commit, so
/// its build script expects the version its host install writes.
pub const WASM_REGISTRY_GENERATOR_VERSION: u32 = 7;

/// Entry point for build.rs. Sets miniextendr-api's R-version cfgs for the
/// crate (see [`r_version_cfg_directives`]), checks `wasm_registry.rs` on a
/// wasm32 target (see [`wasm_registry_directives`]), then runs the lint and
/// prints its cargo directives.
///
/// The lint is controlled by the `MINIEXTENDR_LINT` env var (enabled by
/// default). Set it to `0`, `false`, `no`, or `off` to disable; the cfgs and
/// the wasm32 check run either way.
///
/// # Panics
///
/// On a wasm32 target, when `wasm_registry.rs` next to `Cargo.toml` is
/// absent or carries another generator version.
pub fn build_script() {
    let set = env::var("DEP_MINIEXTENDR_API_R_VERSION_CFGS").ok();
    let known = env::var("DEP_MINIEXTENDR_API_R_VERSION_CFGS_KNOWN").ok();
    for directive in r_version_cfg_directives(set.as_deref(), known.as_deref()) {
        println!("{directive}");
    }

    // An R package's `lib.rs` sits beside `Cargo.toml`, and
    // `miniextendr_init!` there includes the `wasm_registry.rs` beside it.
    let registry = PathBuf::from(env::var_os("CARGO_MANIFEST_DIR").unwrap_or_default())
        .join("wasm_registry.rs");
    let target_arch = env::var("CARGO_CFG_TARGET_ARCH").unwrap_or_default();
    let directives = wasm_registry_directives(&registry, &target_arch)
        .unwrap_or_else(|message| panic!("{message}"));
    for directive in directives {
        println!("{directive}");
    }

    println!("cargo::rerun-if-env-changed=MINIEXTENDR_LINT");

    let enabled = match lint_enabled("MINIEXTENDR_LINT") {
        Ok(enabled) => enabled,
        Err(message) => {
            println!("{}", warning_directive(&message));
            return;
        }
    };

    if !enabled {
        return;
    }

    let manifest_dir = match env::var("CARGO_MANIFEST_DIR") {
        Ok(dir) => PathBuf::from(dir),
        Err(err) => {
            println!(
                "{}",
                warning_directive(&format!("CARGO_MANIFEST_DIR: {err}"))
            );
            return;
        }
    };

    // Cargo-built binaries link via miniextendr-api's rustc-link-lib. An R
    // package links its static archive separately through configure/Makevars.
    if env::var_os("DEP_MINIEXTENDR_API_BLAS_LAPACK").is_some()
        && env::var_os("CARGO_FEATURE_BLAS_LAPACK").is_none()
        && description::locate(&manifest_dir).is_some()
    {
        println!(
            "cargo::warning={} miniextendr-api/blas-lapack is active without the R package's blas-lapack feature. \
             In src/rust/Cargo.toml, move it from the dependency to [features] blas-lapack = [\"miniextendr-api/blas-lapack\"] \
             and enable that package feature in configure so Makevars links R's LAPACK and BLAS.",
            LintCode::MXL205
        );
    }

    for directive in build_directives(&manifest_dir) {
        println!("{directive}");
    }

    // Note: generate_link_registrations() was removed. Wrapper generation now
    // loads the freshly linked package library. The staticlib build uses
    // codegen-units = 1 so the linker pulls all linkme entries via stub.c anchor.
}

/// The cargo directives that give a crate the R-version cfgs miniextendr-api
/// set (`r_4_5`, `r_4_6`, ...), from the two comma-separated lists its build
/// script passes on: `set`, read from `DEP_MINIEXTENDR_API_R_VERSION_CFGS`,
/// and `known`, from `DEP_MINIEXTENDR_API_R_VERSION_CFGS_KNOWN`.
///
/// A `rustc-check-cfg` line for every known cfg (so `#[cfg(r_4_6)]` is no
/// `unexpected_cfgs` warning on older R), then a `rustc-cfg` line for every
/// set one. The lists come from miniextendr-api's own probe of the R it
/// builds against, so the crate's cfgs agree with miniextendr-api's, wasm32
/// and an unreadable `Rversion.h` (every cfg set) included.
///
/// Cargo passes that metadata only to crates that depend on miniextendr-api
/// directly; without it (`None`) nothing is printed, and `#[cfg(r_4_6)]` is
/// then an `unexpected_cfgs` warning.
pub fn r_version_cfg_directives(set: Option<&str>, known: Option<&str>) -> Vec<String> {
    let known = known.unwrap_or_default().split(',');
    let set = set.unwrap_or_default().split(',');
    known
        .filter(|cfg| !cfg.is_empty())
        .map(|cfg| format!("cargo::rustc-check-cfg=cfg({cfg})"))
        .chain(
            set.filter(|cfg| !cfg.is_empty())
                .map(|cfg| format!("cargo::rustc-cfg={cfg}")),
        )
        .collect()
}

/// The cargo directives that check the `wasm_registry.rs` at `registry` for
/// a build targeting `target_arch` (`CARGO_CFG_TARGET_ARCH`), or the message
/// the build stops with.
///
/// Only a `wasm32` build reads the file, so any other target gets no
/// directives: the host install rewrites the file after linking whenever the
/// wrappers change, and watching it there would recompile the crate on the
/// next install. A `wasm32` build watches it and requires it to exist with a
/// `// generator-version: N` header equal to
/// [`WASM_REGISTRY_GENERATOR_VERSION`].
pub fn wasm_registry_directives(registry: &Path, target_arch: &str) -> Result<Vec<String>, String> {
    if target_arch != "wasm32" {
        return Ok(Vec::new());
    }
    let path = registry.display();
    let content = std::fs::read_to_string(registry).map_err(|err| {
        format!(
            "the wasm32 build requires {path}, which cannot be read: {err}.\n\
             \n\
             wasm_registry.rs, like R/<pkg>-wrappers.R, is written by a host\n\
             install and is not tracked in git. The wasm32 build takes two steps:\n\
             \n\
             1. Host build: `R CMD INSTALL <pkg>` loads the linked library and\n\
             writes src/rust/wasm_registry.rs.\n\
             2. wasm32 build: cross-compile, which reads the file from step 1.\n\
             \n\
             A wasm install from a tarball needs the file in the tarball: a host\n\
             install writes it, then `R CMD build` packs it. The wasm32 library is\n\
             a SIDE_MODULE that host R cannot dyn.load, so the wasm side cannot\n\
             regenerate the file."
        )
    })?;
    let header = content
        .lines()
        .find_map(|line| line.strip_prefix("// generator-version: "))
        .and_then(|version| version.trim().parse::<u32>().ok());
    match header {
        Some(WASM_REGISTRY_GENERATOR_VERSION) => Ok(vec![rerun_directive(registry)]),
        Some(found) => Err(format!(
            "{path} was written by generator-version {found}; this miniextendr-lint \
             expects {WASM_REGISTRY_GENERATOR_VERSION}.\n\
             Either the file is stale: run a host `R CMD INSTALL <pkg>` to regenerate it.\n\
             Or Cargo.lock resolves miniextendr-api and miniextendr-lint to different \
             commits: pin both to the same one."
        )),
        None => Err(format!(
            "{path} has no `// generator-version: N` header. \
             Run a host `R CMD INSTALL <pkg>` to regenerate it."
        )),
    }
}

/// The cargo directives [`build_script`] prints for the crate at `manifest_dir`
/// once the lint is enabled: what to watch, then the warnings.
///
/// Once a build script prints a `rerun-if-*` directive, cargo reruns it only when
/// one of them fires and replays its cached warnings in between, so every source
/// file the lint found is watched on the error path too: a "failed to parse"
/// warning must not outlive the fix (#1738). A `src/` directory holding the crate
/// root is also watched as a whole (cargo scans it recursively), which covers a
/// module file created after the `mod` line naming it. A crate root anywhere
/// else, such as the `lib.rs` next to `Cargo.toml` of every scaffolded R package,
/// is watched file by file only: a recursive watch of the manifest directory
/// would take in `target/`, `vendor/` and `.cargo/` and rerun the script after
/// every build.
///
/// Watch the manifest itself for changes to `[lib] path`, including when the
/// old root still exists. Configure leaves its timestamp alone (#1752).
pub fn build_directives(manifest_dir: &Path) -> Vec<String> {
    let mut directives = Vec::new();

    let root = CrateRoot::resolve(manifest_dir);
    let manifest = manifest_dir.join("Cargo.toml");
    if manifest.is_file() {
        directives.push(rerun_directive(&manifest));
    }

    let src_dir = manifest_dir.join("src");
    if let Ok(root) = &root
        && root.file.starts_with(&src_dir)
    {
        directives.push(rerun_directive(&src_dir));
    }

    // The doc-link rule (MXL204) reads `DESCRIPTION`, so adding a dependency
    // there must rerun it.
    if let Some(description) = description::locate(manifest_dir) {
        directives.push(rerun_directive(&description));
    }

    match run(manifest_dir) {
        Ok(report) => {
            directives.extend(report.files.iter().map(|path| rerun_directive(path)));
            if !report.diagnostics.is_empty() {
                directives.push(warning_directive("miniextendr-lint found issues"));
                directives.extend(
                    report
                        .diagnostics
                        .iter()
                        .map(|diag| warning_directive(&diag.to_string())),
                );
            }
        }
        Err(err) => {
            directives.extend(err.files.iter().map(|path| rerun_directive(path)));
            directives.push(warning_directive(&err.message));
        }
    }

    directives
}

#[derive(Debug, Default)]
/// Result of running the lint over a crate source tree.
pub struct LintReport {
    /// Rust source files that were scanned.
    pub files: Vec<PathBuf>,
    /// Structured diagnostics from all rules.
    pub diagnostics: Vec<Diagnostic>,
    /// Legacy string errors (derived from diagnostics, for backward compatibility).
    pub errors: Vec<String>,
}

/// Returns whether the lint should run based on the given env var.
///
/// Defaults to `true` when the var is unset. Set to 0/false/no/off to disable.
pub fn lint_enabled(env_var: &str) -> Result<bool, String> {
    match env::var(env_var) {
        Ok(value) => {
            let normalized = value.trim().to_ascii_lowercase();
            match normalized.as_str() {
                "0" | "false" | "no" | "off" | "" => Ok(false),
                "1" | "true" | "yes" | "on" => Ok(true),
                _ => Err(format!(
                    "{env_var} has invalid value '{value}'; use 1/0, true/false, yes/no, on/off"
                )),
            }
        }
        Err(env::VarError::NotPresent) => Ok(true),
        Err(err) => Err(format!("{env_var}: {err}")),
    }
}

/// Run the lint against the crate whose `Cargo.toml` sits in `manifest_dir`.
///
/// The module walk starts from `[lib] path` in `Cargo.toml`; without that key,
/// from `src/lib.rs` when `src/` exists, else from `lib.rs` ([`CrateRoot`]).
pub fn run(manifest_dir: impl AsRef<Path>) -> Result<LintReport, IndexError> {
    let index = CrateIndex::build(manifest_dir.as_ref())?;
    let diagnostics = rules::run_all_rules(&index);

    let errors = diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Error)
        .map(|d| d.to_legacy_string())
        .collect();

    Ok(LintReport {
        files: index.files,
        diagnostics,
        errors,
    })
}
