use super::*;

#[test]
fn packaging_reports_cargos_error_even_in_quiet_mode() -> Result<()> {
    let dir = tempfile::tempdir()?;
    let path = dir.path().join("broken");
    std::fs::create_dir_all(path.join("src"))?;
    std::fs::write(path.join("src/lib.rs"), "")?;
    let manifest_path = path.join("Cargo.toml");
    // Valid on disk, but the archive omits the only target.
    let manifest = r#"[package]
name = "broken"
version = "0.1.0"
edition = "2024"
include = ["Cargo.toml"]
"#;
    std::fs::write(&manifest_path, manifest)?;
    let packages = [LocalPackage {
        name: "broken".into(),
        version: "0.1.0".into(),
        path,
        manifest_path: manifest_path.clone(),
    }];
    let err = package_local_crates(&packages, &packages, dir.path(), true, crate::Verbosity(0))
        .expect_err("a failed package must never return the source directory");
    let message = format!("{err:#}");
    assert!(
        message.contains("cargo package failed for broken"),
        "{message}"
    );
    assert!(
        message.contains(&manifest_path.display().to_string()),
        "{message}"
    );
    assert!(message.contains("no targets specified"), "{message}");
    assert_eq!(std::fs::read_to_string(manifest_path)?, manifest);
    Ok(())
}

#[test]
fn packaging_preserves_existing_source_lockfile() {
    let dir = tempfile::tempdir().unwrap();
    let mut packages = Vec::new();
    for name in ["core", "unused-helper"] {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.join("src")).unwrap();
        std::fs::write(path.join("src/lib.rs"), "pub fn hello() {}\n").unwrap();
        let manifest_path = path.join("Cargo.toml");
        std::fs::write(
            &manifest_path,
            format!("[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n"),
        )
        .unwrap();
        packages.push(LocalPackage {
            name: name.into(),
            version: "0.1.0".into(),
            path,
            manifest_path,
        });
    }
    let output = Command::new("cargo")
        .args(["generate-lockfile", "--offline", "--manifest-path"])
        .arg(&packages[0].manifest_path)
        .output()
        .unwrap();
    assert!(
        output.status.success(),
        "{}",
        String::from_utf8_lossy(&output.stderr)
    );
    let lock = packages[0].path.join("Cargo.lock");
    let before = std::fs::read(&lock).unwrap();
    let staging = dir.path().join("staging");
    std::fs::create_dir(&staging).unwrap();
    let archives = package_local_crates(
        &packages[..1],
        &packages,
        &staging,
        true,
        crate::Verbosity(0),
    )
    .unwrap();
    assert!(
        archives[0].1.is_file(),
        "expected cargo package to produce an archive"
    );
    assert_eq!(std::fs::read(&lock).unwrap(), before);
}

#[test]
fn packaging_archives_a_crate_with_an_unpublished_local_dependency() {
    let dir = tempfile::tempdir().unwrap();
    let mut packages = Vec::new();
    for (name, deps) in [("core", ""), ("app", "core = { path = \"../core\" }\n")] {
        let path = dir.path().join(name);
        std::fs::create_dir_all(path.join("src")).unwrap();
        std::fs::write(path.join("src/lib.rs"), "pub fn hello() {}\n").unwrap();
        let manifest_path = path.join("Cargo.toml");
        std::fs::write(
            &manifest_path,
            format!(
                "[package]\nname = \"{name}\"\nversion = \"0.1.0\"\nedition = \"2024\"\n\n[dependencies]\n{deps}"
            ),
        )
        .unwrap();
        packages.push(LocalPackage {
            name: name.into(),
            version: "0.1.0".into(),
            path,
            manifest_path,
        });
    }
    let manifest_before = std::fs::read(&packages[1].manifest_path).unwrap();
    let staging = dir.path().join("staging");
    std::fs::create_dir(&staging).unwrap();
    let archives = package_local_crates(
        &packages[1..],
        &packages,
        &staging,
        true,
        crate::Verbosity(0),
    )
    .unwrap();
    assert!(archives[0].1.is_file());
    assert_eq!(
        std::fs::read(&packages[1].manifest_path).unwrap(),
        manifest_before
    );
}

#[test]
fn packaging_adds_versions_to_renamed_local_dependencies() {
    let manifest = r#"[dependencies]
core_library = { package = "core", path = "../core" }
[build-dependencies.build_core]
package = "core"
path = "../core"
"#;
    let names = std::collections::HashSet::from(["core"]);
    let rewritten: toml_edit::DocumentMut =
        add_versions_to_path_deps(manifest, &names).parse().unwrap();
    assert_eq!(
        rewritten["dependencies"]["core_library"]["version"].as_str(),
        Some("*")
    );
    assert_eq!(
        rewritten["build-dependencies"]["build_core"]["version"].as_str(),
        Some("*")
    );
    assert_eq!(
        rewritten["dependencies"]["core_library"]["package"].as_str(),
        Some("core")
    );
}
