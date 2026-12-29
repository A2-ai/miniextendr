//! Build script for miniextendr-api
//!
//! Sets appropriate stack size linker flags for R-compatible binaries, links
//! against libR, and emits the R-version cfgs (`r_4_5`, `r_4_6`) of the R it
//! builds against, passing them on to dependent crates' build scripts. The link flags affect tests, examples, and cdylib crates
//! that depend on miniextendr-api.

#![warn(clippy::unwrap_used, clippy::expect_used)]

use std::env;
use std::process::Command;

fn main() -> Result<(), String> {
    // Set stack size flags for R compatibility (R expects larger stacks)
    set_stack_size_flags();

    // Always link to R. This keeps tests/binaries consistent and avoids
    // feature-gated link failures.
    let r_home = link_to_r()?;

    emit_r_version_cfgs(r_home.as_deref())?;

    // Cargo resolves this feature on the dependency even when the R package
    // has no forwarding feature. Its build script checks the two together.
    if env::var_os("CARGO_FEATURE_BLAS_LAPACK").is_some() {
        println!("cargo::metadata=blas_lapack=1");
    }

    // Only the package Makevars sets this, after configure selects the native
    // Darwin two-link recipe. A user's opt-in must not change unrelated builds.
    println!("cargo::rustc-check-cfg=cfg(mx_split_writers)");
    println!("cargo::rerun-if-env-changed=MX_DARWIN_WRITER_LINK");
    if env::var("CARGO_CFG_TARGET_OS").as_deref() == Ok("macos")
        && env::var("MX_DARWIN_WRITER_LINK").as_deref() == Ok("1")
    {
        println!("cargo::rustc-cfg=mx_split_writers");
    }

    // Ensure rebuild on feature changes
    println!("cargo::rerun-if-env-changed=CARGO_FEATURE_NONAPI");
    Ok(())
}

fn set_stack_size_flags() {
    // R requires larger stacks than Rust's default 2 MiB:
    // - Unix: typically 8 MiB
    // - Windows: 64 MiB since R 4.2
    //
    // We set 8 MiB as a reasonable default that works on all platforms.
    // Users needing Windows R's full 64 MiB can override via .cargo/config.toml.
    const STACK_SIZE: usize = 8 * 1024 * 1024; // 8 MiB

    let target_os = std::env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let target_env = std::env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    match (target_os.as_str(), target_env.as_str()) {
        // Windows MSVC: /STACK:size
        ("windows", "msvc") => {
            println!("cargo::rustc-link-arg=/STACK:{STACK_SIZE}");
        }
        // Windows GNU (MinGW): --stack,size
        ("windows", "gnu") => {
            println!("cargo::rustc-link-arg=-Wl,--stack,{STACK_SIZE}");
        }
        // macOS: -stack_size (requires hex value)
        ("macos", _) => {
            println!("cargo::rustc-link-arg=-Wl,-stack_size,{STACK_SIZE:x}");
        }
        // Linux and other Unix: -z stack-size
        ("linux", _) | ("freebsd", _) | ("netbsd", _) | ("openbsd", _) => {
            println!("cargo::rustc-link-arg=-Wl,-z,stack-size={STACK_SIZE}");
        }
        // Unknown platform - skip
        _ => {}
    }
}

/// The R versions that have a cfg: `r_4_5` on R 4.5 and later, `r_4_6` on
/// R 4.6 and later (cumulative). Code that needs an entry point R added in
/// that version gates on it and keeps a fallback beside it (#1905): a
/// package is compiled against the R it installs into, and referencing an
/// entry point the R lacks fails at load, while one R lists as non-API
/// makes `R CMD check` NOTE. Add a version here when code needs it.
const R_VERSION_CFGS: &[(u32, u32)] = &[(4, 5), (4, 6)];

/// Emit `cargo::rustc-cfg=r_<major>_<minor>` for every version in
/// [`R_VERSION_CFGS`] at or below the R in `r_home`, read from its
/// `include/Rversion.h`.
///
/// Without a readable header (a wasm32 target, which resolves no R here, or
/// CI's lint job, whose `R_HOME` is an empty directory) every cfg is set:
/// those builds compile against the newest API. A package's explicit floor
/// check limits both this crate and its dependents to the requested API.
///
/// The cfgs set and every known one also go to the build scripts of the
/// crates that depend on this one (`links` metadata, read as
/// `DEP_MINIEXTENDR_API_R_VERSION_CFGS` / `_KNOWN`), where
/// `miniextendr_lint::build_script()` sets the same cfgs: a package's
/// `#[cfg(r_4_6)]` then agrees with this crate's.
fn emit_r_version_cfgs(r_home: Option<&str>) -> Result<(), String> {
    let known: Vec<String> = R_VERSION_CFGS
        .iter()
        .map(|(major, minor)| format!("r_{major}_{minor}"))
        .collect();
    for cfg in &known {
        println!("cargo::rustc-check-cfg=cfg({cfg})");
    }
    let header = r_home.map(|home| std::path::Path::new(home).join("include/Rversion.h"));
    if let Some(header) = &header {
        println!("cargo::rerun-if-changed={}", header.display());
    }
    let mut version = header
        .and_then(|h| std::fs::read_to_string(h).ok())
        .and_then(|text| {
            let define = |name: &str| {
                text.lines().find_map(|line| {
                    let rest = line.trim().strip_prefix("#define")?.trim_start();
                    let value = rest.strip_prefix(name)?;
                    value
                        .starts_with(char::is_whitespace)
                        .then(|| value.trim().trim_matches('"').to_string())
                })
            };
            let major: u32 = define("R_MAJOR")?.parse().ok()?;
            let minor: u32 = define("R_MINOR")?.split('.').next()?.parse().ok()?;
            Some((major, minor))
        });

    // cargo_check(r_floor = TRUE) requests both the feature and the version.
    // The feature makes Cargo reject an older dependency that would ignore
    // the variable. Enabling the feature alone must preserve native paths.
    if cfg!(feature = "check-r-floor") {
        println!("cargo::rerun-if-env-changed=MINIEXTENDR_CHECK_R_FLOOR");
        if let Some(value) = env::var_os("MINIEXTENDR_CHECK_R_FLOOR") {
            let floor = value
                .to_str()
                .and_then(|v| v.split_once('.'))
                .and_then(|(major, minor)| major.parse().ok().zip(minor.parse().ok()))
                .ok_or("MINIEXTENDR_CHECK_R_FLOOR must be an R major.minor version")?;
            if let Some((major, minor)) = version.filter(|v| *v < floor) {
                return Err(format!(
                    "R {major}.{minor} is older than the package's R floor {}.{}",
                    floor.0, floor.1
                ));
            }
            version = Some(floor);
        }
    }

    let set: Vec<&str> = R_VERSION_CFGS
        .iter()
        .zip(&known)
        .filter(|&(&version_cfg, _)| version.is_none_or(|v| v >= version_cfg))
        .map(|(_, cfg)| cfg.as_str())
        .collect();
    for cfg in &set {
        println!("cargo::rustc-cfg={cfg}");
    }
    println!("cargo::metadata=r_version_cfgs={}", set.join(","));
    println!("cargo::metadata=r_version_cfgs_known={}", known.join(","));
    Ok(())
}

/// Resolve `R_HOME` and link libR; returns `R_HOME`, or `None` on a wasm32
/// target, which resolves no R.
fn link_to_r() -> Result<Option<String>, String> {
    // Skip libR resolution on wasm32 targets (webR / wasm32-unknown-emscripten
    // and friends). cargo check never links and the toolchain doesn't ship a
    // host R, so the rest of this function is pure overhead/breakage there.
    // Must use the env var, not `cfg!(target_arch = "wasm32")`: the cfg refers
    // to the build script binary's host arch, not the requested cross-compile
    // target. See issue #482.
    if env::var("CARGO_CFG_TARGET_ARCH").as_deref() == Ok("wasm32") {
        return Ok(None);
    }

    // Resolve R home directory.
    let r_home = if let Ok(val) = env::var("R_HOME") {
        val
    } else {
        let output = Command::new("R").args(["RHOME"]).output().map_err(|err| {
            format!("Failed to run `R RHOME`: {err}. Set R_HOME or put R on PATH.")
        })?;

        if !output.status.success() {
            let stderr = String::from_utf8_lossy(&output.stderr);
            return Err(format!(
                "`R RHOME` failed ({}): {}. Set R_HOME or check the R installation.",
                output.status,
                stderr.trim_end()
            ));
        }

        let r_home = String::from_utf8(output.stdout)
            .map_err(|err| format!("`R RHOME` returned invalid UTF-8: {err}"))?
            .trim()
            .to_string();

        if r_home.is_empty() {
            return Err("`R RHOME` returned empty output. Set R_HOME explicitly.".into());
        }

        r_home
    };

    // Verify R_HOME directory exists
    if !std::path::Path::new(&r_home).is_dir() {
        return Err(format!("R_HOME directory does not exist: {r_home}"));
    }

    println!("cargo:rerun-if-env-changed=R_HOME");

    // Link to libR.
    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    let r_libdir = r_libdir(&r_home, &target_os);
    println!("cargo:rustc-link-search=native={}", r_libdir);
    println!("cargo:rustc-link-lib=R");

    // Mirror `R CMD LINK` behavior: add a runtime search path for libR so this
    // crate's own test/bin/example binaries find it. No-op for the R-package
    // staticlib build (staticlibs don't link) and skipped on Windows (no rpath).
    if target_os != "windows" {
        println!("cargo:rustc-link-arg=-Wl,-rpath,{}", r_libdir);
    }

    if env::var_os("CARGO_FEATURE_BLAS_LAPACK").is_some() {
        link_blas_lapack(&r_home, &target_os, &r_libdir)?;
    }

    Ok(Some(r_home))
}

/// Links R's own LAPACK and BLAS for cargo-built targets (`blas-lapack`).
///
/// An R package gets these libraries from `PKG_LIBS = $(LAPACK_LIBS)
/// $(BLAS_LIBS) $(FLIBS)` in its Makevars: R does the final link, and a
/// staticlib drops the dylib directives emitted here, which makes them inert
/// for the package build. They matter for cargo-built test binaries, CLIs
/// and other dependents' targets that call `sys::dgemm_` / `sys::dgesv_`:
/// `rustc-link-search` / `rustc-link-lib` propagate to every target that
/// links this crate.
///
/// The flags come from `R CMD config LAPACK_LIBS` and `BLAS_LIBS`, in R's
/// order. `FLIBS` is not linked: R's BLAS/LAPACK are shared libraries that
/// record their own Fortran runtime dependency (on CRAN macOS by absolute
/// path to R's bundled `libgfortran.5.dylib`), and nothing here is Fortran.
/// `FLIBS` would add `-L/opt/gfortran/...` and `-lgfortran`, which fail to
/// resolve on machines without the Fortran toolchain.
fn link_blas_lapack(r_home: &str, target_os: &str, r_libdir: &str) -> Result<(), String> {
    // R's front end. CI's lint job points R_HOME at an empty directory
    // (clippy never links), so without the front end there is nothing to
    // query, exactly as the -lR above then names a missing library.
    let r_bin = if cfg!(windows) { "bin/R.exe" } else { "bin/R" };
    let r = std::path::Path::new(r_home).join(r_bin);
    if !r.is_file() {
        return Ok(());
    }
    // libR's directory already has a search path and an rpath; R's own
    // libRblas / libRlapack usually live there too.
    let mut seen_dirs = vec![r_libdir.to_string()];
    for var in ["LAPACK_LIBS", "BLAS_LIBS"] {
        let output = Command::new(&r)
            .args(["CMD", "config", var])
            .output()
            .map_err(|err| format!("failed to run `R CMD config {var}`: {err}"))?;
        if !output.status.success() {
            return Err(format!(
                "`R CMD config {var}` failed ({}): {}",
                output.status,
                String::from_utf8_lossy(&output.stderr).trim_end()
            ));
        }
        let flags = String::from_utf8(output.stdout)
            .map_err(|err| format!("`R CMD config {var}` returned invalid UTF-8: {err}"))?;
        emit_link_flags(&flags, target_os, &mut seen_dirs);
    }
    Ok(())
}

/// Turns linker flags from `R CMD config` into cargo directives.
///
/// `-L<dir>` (skipped when the directory is missing) and `-l<name>` become
/// `rustc-link-search` / `rustc-link-lib`, and `-framework <name>` a
/// framework link; these propagate to dependents. Anything else is passed
/// as `rustc-link-arg`, which reaches this crate's own targets only. Each
/// new library directory also gets an rpath for this crate's own binaries.
fn emit_link_flags(flags: &str, target_os: &str, seen_dirs: &mut Vec<String>) {
    let mut tokens = split_flags(flags).into_iter();
    while let Some(token) = tokens.next() {
        if let Some(dir) = token.strip_prefix("-L") {
            if std::path::Path::new(dir).is_dir() && !seen_dirs.iter().any(|d| d == dir) {
                seen_dirs.push(dir.to_string());
                println!("cargo:rustc-link-search=native={dir}");
                if target_os != "windows" {
                    println!("cargo:rustc-link-arg=-Wl,-rpath,{dir}");
                }
            }
        } else if let Some(lib) = token.strip_prefix("-l") {
            println!("cargo:rustc-link-lib={lib}");
        } else if token == "-framework" {
            if let Some(framework) = tokens.next() {
                println!("cargo:rustc-link-lib=framework={framework}");
            }
        } else {
            println!("cargo:rustc-link-arg={token}");
        }
    }
}

/// Splits a flag string on whitespace, honouring double quotes (Windows R
/// reports `-L"C:/Program Files/R/R-4.6.1/bin/x64"`).
fn split_flags(flags: &str) -> Vec<String> {
    let mut tokens = Vec::new();
    let mut current = String::new();
    let mut quoted = false;
    let mut in_token = false;
    for ch in flags.chars() {
        match ch {
            '"' => {
                quoted = !quoted;
                in_token = true;
            }
            c if c.is_whitespace() && !quoted => {
                if in_token {
                    tokens.push(std::mem::take(&mut current));
                    in_token = false;
                }
            }
            c => {
                current.push(c);
                in_token = true;
            }
        }
    }
    if in_token {
        tokens.push(current);
    }
    tokens
}

/// Determines the directory containing R's shared library.
///
/// On Windows, R.dll lives in `bin/x64/` (or `bin/` for single-arch installs).
/// On Unix, libR.so lives in `lib/`.
/// Uses `R_ARCH` if set, otherwise probes the filesystem under `r_home`.
fn r_libdir(r_home: &str, target_os: &str) -> String {
    let r_arch = env::var("R_ARCH").unwrap_or_default();

    if target_os == "windows" {
        // Try R_ARCH first (e.g. "/x64")
        if !r_arch.is_empty() {
            return format!("{}/bin{}", r_home, r_arch);
        }
        // Probe for R.dll: bin/x64 (multi-arch) then bin/ (single-arch)
        let bin_x64 = format!("{}/bin/x64", r_home);
        if std::path::Path::new(&bin_x64).join("R.dll").exists() {
            return bin_x64;
        }
        format!("{}/bin", r_home)
    } else {
        format!("{}/lib{}", r_home, r_arch)
    }
}
