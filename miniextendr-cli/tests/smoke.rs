//! Smoke floor for the `miniextendr` binary: every subcommand's `--help`
//! exits 0, error paths produce a diagnostic (not a panic), and `init
//! package` scaffolds the canonical build system end to end.
//!
//! Runs the binary via `CARGO_BIN_EXE_miniextendr`. CI's
//! `cargo test --workspace --locked` builds default features; the maintainer
//! template workflow test runs only with `--features dev`.

use std::path::PathBuf;
use std::process::{Command, Output};

fn bin() -> Command {
    Command::new(env!("CARGO_BIN_EXE_miniextendr"))
}

fn run(args: &[&str]) -> Output {
    bin().args(args).output().expect("binary runs")
}

/// Default-features subcommands, mirroring `Command` in `src/cli.rs`.
const SUBCOMMANDS: &[&str] = &[
    "init",
    "workflow",
    "status",
    "cargo",
    "vendor",
    "feature",
    "render",
    "rust",
    "lint",
    "clean",
    "completions",
];

#[test]
fn help_exits_zero_and_lists_subcommands() {
    let out = run(&["--help"]);
    assert!(out.status.success(), "--help failed: {out:?}");
    let text = String::from_utf8_lossy(&out.stdout);
    for sub in SUBCOMMANDS {
        assert!(text.contains(sub), "--help does not list `{sub}`");
    }
}

#[test]
fn every_subcommand_help_exits_zero() {
    for sub in SUBCOMMANDS {
        let out = run(&[sub, "--help"]);
        assert!(out.status.success(), "`{sub} --help` failed: {out:?}");
    }
}

#[test]
fn missing_path_is_a_clean_diagnostic() {
    let out = run(&["--path", "/nonexistent-miniextendr-test", "status", "has"]);
    assert!(!out.status.success());
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(
        stderr.contains("Error") && !stderr.contains("panicked"),
        "expected clean diagnostic, got: {stderr}"
    );
}

struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Self {
        let dir = std::env::temp_dir().join(format!(
            "miniextendr-cli-smoke-{name}-{}",
            std::process::id()
        ));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).expect("create scratch dir");
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

#[test]
fn feature_enable_and_list_round_trip_a_cargo_manifest() {
    let scratch = Scratch::new("features");
    let rust_dir = scratch.0.join("src/rust");
    std::fs::create_dir_all(&rust_dir).unwrap();
    let manifest = rust_dir.join("Cargo.toml");
    std::fs::write(
        &manifest,
        "[package]\nname = 'demo'\nversion = '0.1.0'\n[features]\ndefault = []\n",
    )
    .unwrap();

    let path = scratch.0.to_str().unwrap();
    let enable = run(&["--path", path, "feature", "enable", "either"]);
    assert!(enable.status.success(), "{enable:?}");
    let list = run(&["--path", path, "feature", "list", "--json"]);
    assert!(list.status.success(), "{list:?}");
    let features: serde_json::Value = serde_json::from_slice(&list.stdout).unwrap();
    assert_eq!(
        features,
        serde_json::json!({"default": [], "either": ["miniextendr-api/either"]})
    );
    let document: toml::Table = std::fs::read_to_string(manifest).unwrap().parse().unwrap();
    assert_eq!(document["package"]["name"].as_str(), Some("demo"));
}

/// End-to-end (minus configure/compile): `init package` through the real
/// binary produces the canonical two-mode build system.
#[test]
fn init_package_scaffolds_canonical_build_system() {
    let scratch = Scratch::new("init");
    let pkg_dir = scratch.0.join("smoke.pkg");
    let out = run(&["init", "package", &pkg_dir.to_string_lossy()]);
    assert!(out.status.success(), "init package failed: {out:?}");

    let read = |rel: &str| -> String {
        std::fs::read_to_string(pkg_dir.join(rel)).unwrap_or_else(|e| panic!("read {rel}: {e}"))
    };

    // The canonical install-mode latch, not the retired four-mode model.
    let configure_ac = read("configure.ac");
    assert!(configure_ac.contains("inst/vendor.tar.xz"));
    for retired in ["PREPARE_CRAN", "NOT_CRAN", "BUILD_CONTEXT"] {
        assert!(
            !configure_ac.contains(retired),
            "configure.ac contains {retired}"
        );
    }
    assert!(
        !pkg_dir.join("src/rust/cargo-config.toml.in").exists(),
        "retired cargo-config.toml.in scaffolded"
    );

    // The generated DESCRIPTION declares the miniextendr R version floor
    // (#1366). Literal on purpose — this is a binary-only crate, so the
    // integration test cannot import scaffold::R_VERSION_FLOOR; the
    // r_floor_matches_minirextendr_and_rpkg unit test pins the value.
    let desc = read("DESCRIPTION");
    assert!(
        desc.contains("Depends: R (>= 4.4)\n"),
        "scaffolded DESCRIPTION missing the R version floor: {desc}"
    );

    // Build-system surface present.
    for rel in [
        "DESCRIPTION",
        "NAMESPACE",
        "LICENSE",
        "bootstrap.R",
        "cleanup",
        "configure.win",
        "src/Makevars.in",
        "src/Makevars.win",
        "src/win.def.in",
        "src/stub.c",
        "src/r_shim.h",
        "src/rust/Cargo.toml",
        "src/rust/lib.rs",
        "src/rust/build.rs",
        "inst/include/mx_abi.h",
        "tools/config.guess",
        "tools/build-html-reference.R",
        "tools/lock-shape-check.R",
        "tools/vendor-cache.R",
        "tools/dev-bootstrap.R",
        "tools/cargo-native.R",
        "tools/write-wrappers.R",
        ".Rbuildignore",
        ".gitignore",
        "R/smoke.pkg-package.R",
    ] {
        assert!(pkg_dir.join(rel).is_file(), "missing {rel}");
    }

    // Re-running against the same directory refuses politely.
    let again = run(&["init", "package", &pkg_dir.to_string_lossy()]);
    assert!(!again.status.success());
}

/// `dev templates` runs the framework checkout's `just` recipes on the
/// checkout's own source list (#2487). Needs `just`, `diff` and `patch`.
#[cfg(all(unix, feature = "dev"))]
#[test]
fn template_approval_round_trips_and_rejects_a_stale_patch() {
    use std::fs;

    let scratch = Scratch::new("templates");
    let root = &scratch.0;
    let write = |path: &str, data: &str| {
        let path = root.join(path);
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, data).unwrap();
    };
    let templates = |action: &str| {
        let mut cmd = bin();
        cmd.current_dir(root).args(["dev", "templates", action]);
        cmd
    };

    // Outside a checkout, `sources` prints the built-in list and `check` says
    // why it cannot run.
    let sources = templates("sources").output().unwrap();
    assert!(sources.status.success(), "{sources:?}");
    assert_eq!(sources.stdout, include_bytes!("../template-sources.tsv"));
    let outside = templates("check").output().unwrap();
    assert!(!outside.status.success());
    let stderr = String::from_utf8_lossy(&outside.stderr);
    assert!(stderr.contains("framework checkout"), "{stderr}");

    write("Cargo.toml", "[workspace]\n");
    write("justfile", include_str!("../../justfile"));
    write(
        "scripts/template-sources.py",
        include_str!("../../scripts/template-sources.py"),
    );
    fs::create_dir_all(root.join("miniextendr-cli")).unwrap();
    write("rpkg/bootstrap.R", "upstream\n");
    let template = "minirextendr/inst/templates/rpkg/bootstrap.R";
    write(template, "template\n");
    write(
        "minirextendr/inst/templates/monorepo/rpkg/bootstrap.R",
        "upstream\n",
    );

    // Without `just` on PATH, `approve` names the missing tool.
    let no_just = templates("approve")
        .env("PATH", root.join("no-such-dir"))
        .output()
        .unwrap();
    assert!(!no_just.status.success());
    let stderr = String::from_utf8_lossy(&no_just.stderr);
    assert!(stderr.contains("just not found"), "{stderr}");

    let sources = templates("sources").output().unwrap();
    assert!(sources.status.success(), "{sources:?}");
    let mappings = String::from_utf8(sources.stdout).unwrap();
    assert!(
        mappings
            .lines()
            .any(|line| line == "rpkg/bootstrap.R\trpkg/bootstrap.R")
    );

    let approve = templates("approve").output().unwrap();
    assert!(approve.status.success(), "{approve:?}");
    let patch = root.join("patches/templates.patch");
    let approved = fs::read_to_string(&patch).unwrap();
    assert!(approved.contains("--- a/rpkg/bootstrap.R"));
    let check = templates("check").output().unwrap();
    assert!(check.status.success(), "{check:?}");

    // Equal snapshots cannot excuse a patch that fails to apply.
    write(template, "upstream\n");
    fs::write(&patch, approved.replace("-upstream", "-absent")).unwrap();
    assert!(!templates("check").status().unwrap().success());
    let approve = templates("approve").output().unwrap();
    assert!(approve.status.success(), "{approve:?}");
    assert_eq!(fs::metadata(patch).unwrap().len(), 0);
}
