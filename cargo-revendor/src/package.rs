//! Package local crates via `cargo package`
//!
//! `cargo package` resolves workspace inheritance (version.workspace = true),
//! producing standalone Cargo.toml files that work outside the workspace.
//!
//! By default `cargo package` also writes a Cargo.lock into the package, which
//! it resolves as if the crate came from crates.io. For a crate that depends on
//! an unpublished local sibling that resolution fails ("no matching package
//! named ..."), and a `[patch]` table cannot help, because packaging drops it.
//! A vendored crate needs no lockfile of its own, so the package is built with
//! `--exclude-lockfile` (Cargo 1.87 and later), which skips that resolution.

use crate::metadata::LocalPackage;
use anyhow::{Context, Result, bail};
use std::path::{Path, PathBuf};
use std::process::Command;

/// Package each local crate, returning (name, crate_archive_path) pairs
///
/// `local_pkgs` — crates to actually package
/// `all_local_pkgs` — ALL local crates, so a path dependency on any of them
/// gets the `version` key `cargo package` requires
pub fn package_local_crates(
    local_pkgs: &[LocalPackage],
    all_local_pkgs: &[LocalPackage],
    staging_dir: &Path,
    allow_dirty: bool,
    v: crate::Verbosity,
) -> Result<Vec<(String, PathBuf)>> {
    let mut results = Vec::new();

    // Build a set of all local package names for path dep detection
    let local_names: std::collections::HashSet<&str> =
        all_local_pkgs.iter().map(|p| p.name.as_str()).collect();

    for pkg in local_pkgs {
        if v.info() {
            eprintln!("  Packaging {} v{} ...", pkg.name, pkg.version);
        }

        let target_dir = staging_dir.join("package-target");

        // Snapshot the crate manifest, rewritten below. The guards restore
        // their files on drop (scope exits at the end of this iteration, or
        // earlier via `?` / panic unwind).
        let _inner_guard = crate::manifest_guard::ManifestGuard::snapshot(&pkg.manifest_path)?;
        // Cargo package loads the workspace and can rewrite an existing
        // source-workspace lockfile. Restore that file too.
        let ws_lock = crate::find_workspace_root(&pkg.path)?.join("Cargo.lock");
        let _ws_lock_guard = ws_lock
            .is_file()
            .then(|| crate::manifest_guard::ManifestGuard::snapshot(&ws_lock))
            .transpose()?;

        // Temporarily rewrite Cargo.toml to add version = "*" to path-only deps
        // (cargo package rejects path deps without a version)
        let manifest_content = std::fs::read_to_string(&pkg.manifest_path)?;
        let patched = add_versions_to_path_deps(&manifest_content, &local_names);
        if patched != manifest_content {
            std::fs::write(&pkg.manifest_path, &patched)?;
            if v.debug() {
                eprintln!("    Patched Cargo.toml: added version = \"*\" to path deps");
            }
        }

        // Let Cargo discover the manifest from the crate directory. Passing a
        // canonical Windows manifest path can give Cargo and its Git file walk
        // different spellings of the same root (verbatim vs ordinary drive path).
        let mut cmd = Command::new("cargo");
        cmd.current_dir(&pkg.path)
            .args(["package", "--no-verify", "--exclude-lockfile"])
            .arg("--target-dir")
            .arg(&target_dir)
            .env_remove("CARGO_TARGET_DIR");

        if allow_dirty {
            cmd.arg("--allow-dirty");
        }

        let output = cmd
            .output()
            .with_context(|| format!("failed to run cargo package for {}", pkg.name))?;

        // Guards (_inner_guard, _ws_lock_guard) restore their files on drop —
        // no explicit restore needed. Drops run at end of this iteration.

        if !output.status.success() {
            bail!(
                "cargo package failed for {} ({}, {}):\n{}",
                pkg.name,
                pkg.manifest_path.display(),
                output.status,
                String::from_utf8_lossy(&output.stderr).trim()
            );
        }

        // The archive cargo just wrote (other crates share the directory)
        let crate_file = target_dir
            .join("package")
            .join(format!("{}-{}.crate", pkg.name, pkg.version));
        if !crate_file.is_file() {
            bail!(
                "cargo package succeeded for {} but wrote no {}",
                pkg.name,
                crate_file.display()
            );
        }

        if v.info() {
            eprintln!("  Packaged: {}", crate_file.display());
        }

        results.push((pkg.name.clone(), crate_file));
    }

    Ok(results)
}

/// Add `version = "*"` to path-only dependencies so `cargo package` accepts them.
///
/// Transforms `helper = { path = "../helper" }` into
/// `helper = { version = "*", path = "../helper" }`.
/// Only modifies deps whose name matches a known local package.
fn add_versions_to_path_deps(
    manifest_content: &str,
    local_names: &std::collections::HashSet<&str>,
) -> String {
    let mut doc: toml_edit::DocumentMut = match manifest_content.parse() {
        Ok(d) => d,
        Err(_) => return manifest_content.to_string(),
    };

    let mut changed = false;

    for section in &["dependencies", "build-dependencies", "dev-dependencies"] {
        if let Some(table) = doc.get_mut(section).and_then(|v| v.as_table_mut()) {
            for (alias, dep) in table.iter_mut() {
                if local_names.contains(crate::vendor::dependency_package_name(alias.get(), dep))
                    && ensure_version(dep)
                {
                    changed = true;
                }
            }
        }
    }

    if changed {
        doc.to_string()
    } else {
        manifest_content.to_string()
    }
}

/// Ensure a dependency entry has a `version` field. Returns true if modified.
fn ensure_version(dep: &mut toml_edit::Item) -> bool {
    match dep {
        // path-only inline table: { path = "../foo" } → { version = "*", path = "../foo" }
        toml_edit::Item::Value(toml_edit::Value::InlineTable(table))
            if table.contains_key("path") && !table.contains_key("version") =>
        {
            table.insert("version", toml_edit::Value::from("*"));
            true
        }
        // path-only table section: [dependencies.foo] path = "../foo"
        toml_edit::Item::Table(table)
            if table.contains_key("path") && !table.contains_key("version") =>
        {
            table.insert("version", toml_edit::value("*"));
            true
        }
        _ => false,
    }
}

#[cfg(test)]
mod tests;
