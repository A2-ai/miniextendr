# https://just.systems
#
# Quick reference:
#   Setup (Windows-only):
#     just install-deps-windows - Install Windows system tooling via Scoop (rv, etc.)
#
#   Rust:
#     just check              - Run cargo check
#     just check-features     - Check feature combinations compile
#     just test               - Run cargo tests
#     just clippy             - Run lints
#     just fmt                - Format Rust code
#     just lint               - Run miniextendr-lint on rpkg
#     just cargo-lock-restore - Undo rpkg/src/rust/Cargo.lock drift from local builds
#
#   rpkg (example R package):
#     just configure          - Configure R package build (dev mode, no vendoring)
#     just configure-fast     - Skip configure when Makevars/.cargo/config.toml are up to date
#     just vendor             - Vendor deps for CRAN release prep
#     just devtools-test      - Run R package tests (skips the gctorture stress blocks)
#     just devtools-test-stress - Run R package tests with the gctorture stress blocks
#     just devtools-document  - Run roxygen2 (NAMESPACE + man pages)
#     just gen-wrappers       - Refresh source wrappers in a temporary library
#     just build-rpkg         - Refresh wrappers and docs, then install
#     just build-rpkg-fast    - Same local build, skip R byte compilation
#     just rcmdinstall        - Install when NAMESPACE is current
#
#   minirextendr (helper R package):
#     just minirextendr-document  - Generate documentation
#     just minirextendr-test      - Run tests
#     just minirextendr-check     - Run R CMD check
#     just minirextendr-install   - Install package
#
#   Cross-package trait ABI tests:
#     just cross-document     - Regenerate docs for both packages
#     just cross-install      - Build + install both packages
#     just cross-test         - Run tests for both packages
#     just cross-clean        - Clean both packages
#
#   Showcase package (examples/pigworld):
#     just showcase-build     - Regenerate wrappers and docs, then install
#     just showcase-test      - Run its tests
#     just showcase-check     - Build its tarball and run R CMD check on that
#     just showcase-upgrade   - Bring its scaffold files in line with the templates
#     just showcase-clean     - Remove its build output
#
#   Templates:
#     just templates-check    - Verify templates haven't drifted
#     just templates-approve  - Accept template changes
#
#   Benchmarks:
#     just bench              - Run all Rust benchmarks
#     just bench-core         - Core benchmarks (high-signal, default features)
#     just bench-features     - Feature-gated benchmarks (connections, rayon, etc.)
#     just bench-full         - Full suite (core + feature matrix)
#     just bench-r            - Run R-side benchmarks (requires rpkg installed)
#     just bench-save         - Save structured baseline (text + CSV + metadata)
#     just bench-compare      - Show top benchmarks from a baseline
#     just bench-drift        - Check for regressions between last 2 baselines
#     just bench-info         - List saved baselines with metadata
#     just bench-compile      - Macro compile-time perf (synthetic crates)
#     just bench-lint         - Lint scan performance
#     just bench-check        - Check benchmark crate compiles
#
#   Documentation site:
#     just site-docs           - Regenerate site/content/manual/ from docs/
#     just site-build          - Build Zola site (run site-docs first for doc changes)
#     just site-serve          - Local preview server (run site-docs first for doc changes)
#     just tutorial-check      - Compare the tutorial's snippets with examples/pigworld
#     just docs-examples-check - Compile-check the marked Rust examples in docs/ and skills
#     just llm-docs            - Regenerate LLM-ready Rust API docs
#     just llm-docs-audit DEP  - Compare selected optional dependencies with their adapters
#     just llm-docs-check      - Test the renderer and regenerate the LLM docs
#     just type-matrix         - Build the color-coded type matrix (JSON, HTML, SVG, PDF)
#     just bump-version <v>    - Bump version across all Cargo.toml + DESCRIPTION files
#
#   Issue cache:
#     just issues-refresh      - Refresh local ISSUES/ indexes and open-issue bodies
#
#   Lines of code:
#     just loc                 - Library vs tests vs fixtures (needs tokei)
#     just loc-compare         - The same next to extendr and savvy (clones both)
#     just inline-tests-check  - Fail on unit tests outside tests.rs files
#
#   Vendor sync:
#     just vendor-sync-check  - Verify vendored crates match workspace
#     just vendor-sync-diff   - Show diff between workspace and vendor
#     just lock-shape-check   - Verify Cargo.lock is in tarball-shape (git sources, no checksums)
#     just clean-vendor-leak  - Remove a leaked inst/vendor.tar.xz that would flip configure into tarball mode
#     just committed-artifacts-check [range] - Fail on committed vendor tarballs, build output or files over 5 MiB
#
set shell := ["bash", "-euo", "pipefail", "-c"]
set windows-shell := ["bash", "-euo", "pipefail", "-c"]

# On Windows (Git Bash / MSYS2), cargo and R may not be in /bin/bash's PATH.
# Export CARGO_HOME/bin so recipes can find cargo/rustc.
export PATH := if os() == "windows" {
    env("CARGO_HOME", env("USERPROFILE", "") / ".cargo") / "bin" + ":" + env("PATH", "")
} else {
    env("PATH", "")
}

# Directory for devtools::check output (preserved for investigation)
check_output_dir := justfile_directory() / "rpkg-check-output"

[default]
default:
    @just --list

clean:
    Rscript scripts/check-clean-manifest.R
    just configure
    just cargo-clean
    cd rpkg && ./cleanup
    cd tests/cross-package && just clean
    just showcase-clean

# NOTE: The `tmp="$(mktemp -d)" && (cd "$tmp" && cargo ...)` pattern is used
# throughout this file to run cargo from a neutral directory, preventing it
# from picking up the wrong .cargo/config.toml. These temp dirs are empty
# (just used as cwd) and cleaned by the OS periodically - not a significant leak.
[doc("Clean build artifacts")]
cargo-clean *cargo_flags:
    cargo clean -p miniextendr-api {{cargo_flags}}
    cargo clean -p miniextendr-macros {{cargo_flags}}
    cargo clean -p miniextendr-bench {{cargo_flags}}
    cargo clean -p miniextendr-lint {{cargo_flags}}
    cargo clean -p miniextendr-engine {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/consumer.pkg/rust-target" cargo clean --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/producer.pkg/rust-target" cargo clean --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/rpkg/rust-target" cargo clean --manifest-path="$root/rpkg/src/rust/Cargo.toml" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})

# Read both locked graphs from a neutral directory, as above. The bridge's
# generated [patch] entries replace its locked Git sources with local paths
# and would require rewriting Cargo.lock. Never configure a build to use these.
[doc("Copy locked workspace and rpkg crate sources to vendor-crates/ for browsing")]
[script("bash")]
context-crates:
    set -euo pipefail
    root="$PWD"
    dest="$root/vendor-crates"
    mkdir -p "$dest"
    if [[ ! -e "$dest/.gitignore" ]]; then printf '%s\n' '*' > "$dest/.gitignore"; fi
    tmp=$(mktemp -d)
    cd "$tmp"
    cargo vendor --quiet --locked --versioned-dirs --no-delete \
        --manifest-path "$root/Cargo.toml" --sync "$root/rpkg/src/rust/Cargo.toml" "$dest" >/dev/null
    echo "Wrote locked crate sources to $dest/"

# List the dependency repositories without cloning them (requires jq)
[script("bash")]
context-repo-urls:
    set -euo pipefail
    command -v jq >/dev/null || { echo "Install jq to index dependency repositories." >&2; exit 1; }
    root="$PWD"
    dest="$root/vendor-repos"
    mkdir -p "$dest"
    if [[ ! -e "$dest/.gitignore" ]]; then printf '%s\n' '*' > "$dest/.gitignore"; fi
    tmp=$(mktemp -d)
    cd "$tmp"
    for pair in workspace:Cargo.toml bridge:rpkg/src/rust/Cargo.toml; do
        cargo metadata --format-version=1 --locked --all-features \
            --manifest-path "$root/${pair#*:}" > "${pair%:*}.json"
    done
    # Manifest URLs are third-party input. Only use plain HTTPS paths as
    # clone destinations. Exclude credentials, query strings and dot segments.
    jq -s '
        def repo:
          (. // "") | sub("/+$"; "")
          | if test("^https://github\\.com/"; "i") then ascii_downcase else . end
          | sub("\\.git$"; "")
          | if test("\\Ahttps://[a-zA-Z0-9][a-zA-Z0-9.-]*(/[a-zA-Z0-9_-][a-zA-Z0-9_.-]*)+\\z")
            then . else null end;
        [.[].packages[] | select(.source != null) | .clone_url = (.repository | repo)] | unique_by(.id)
    ' workspace.json bridge.json > packages.json
    jq -r '[.[].clone_url | select(. != null)] | unique[]' packages.json > repos.txt
    jq '[.[] | select(.clone_url == null) | {name, version, source, manifest_path}]' \
        packages.json > crates-without-repos.json
    mv workspace.json bridge.json packages.json repos.txt crates-without-repos.json "$dest/"
    echo "Wrote upstream URLs to $dest/repos.txt"

# Fetch source context plus shallow upstream clones for browsing (large download)
[script("bash")]
context-repos: context-repo-urls context-crates
    set -euo pipefail
    clone_repo() {
        local repo=$1 dir=vendor-repos part
        local -a parts
        IFS=/ read -ra parts <<< "${repo#https://}"
        for part in "${parts[@]}"; do
            # A second URL can be nested under an earlier clone. Never
            # write into its checkout or traverse a symlink it supplied.
            if [[ -e "$dir/.git" || -L "$dir/$part" ]]; then
                echo "Refusing nested or linked destination for $repo" >&2
                return 1
            fi
            dir="$dir/$part"
        done
        if [[ -e "$dir/.git" ]]; then return 0; fi
        mkdir -p "${dir%/*}" || return 1
        GIT_TERMINAL_PROMPT=0 git clone --depth=1 --single-branch -- "$repo" "$dir" </dev/null
    }
    status=0
    while IFS= read -r repo; do
        clone_repo "$repo" || status=1
    done < vendor-repos/repos.txt
    exit "$status"

# Exercise the dependency context recipes using only local Git fixtures
test-dependency-context:
    bash tests/dependency-context.sh

# Check feature combinations compile (F2: feature interaction testing)
# Tests important feature combos that might interact but are only tested independently.
[script("bash")]
check-features:
    set -euo pipefail
    manifest="miniextendr-api/Cargo.toml"
    combos=(
        # serde interacts with many types
        "serde,ndarray"
        "serde,nalgebra"
        "serde,indexmap"
        "serde_json,ndarray"
        # rayon + type features
        "rayon,vctrs"
        "rayon,ndarray"
        "rayon,serde"
        # No DataFusion to supply Tokio features through dependency unification.
        "tokio"
        "tokio-full"
        # connections + strict mode
        "connections,strict-default"
        # numeric ecosystem
        "num-bigint,num-complex,num-rational,num-traits,ordered-float,rust_decimal"
        # string/pattern features together
        "regex,aho-corasick,url,uuid"
        # serialization combos
        "serde,serde_json,borsh,toml"
        # collection combos
        "indexmap,tinyvec,bitvec,bitflags"
        # defaults combos
        "strict-default,coerce-default,r6-default"
        "strict-default,s7-default"
        # diagnostic features
        "growth-debug,macro-coverage"
        # newer integrations
        "jiff"
        "blake3,md5,sha2"
        "globset,zstd"
        "arrow"
        # Check both sides of the SQL boundary in separate Cargo invocations.
        # The full-integrations combo below covers just the SQL opt-in.
        "datafusion"
        "datafusion-default"
        # all features together — derived from the Cargo.toml aggregate so
        # the list can't drift again (includes arrow/datafusion/log)
        "full-integrations,connections,nonapi"
    )
    total=${#combos[@]}
    passed=0
    for combo in "${combos[@]}"; do
        echo "--- Checking: $combo ---"
        if cargo check --manifest-path="$manifest" --features "$combo" 2>&1; then
            # NOT ((passed++)): under set -e that aborts the recipe when
            # passed is 0 — post-increment returns the old value's status.
            passed=$((passed + 1))
        else
            echo "FAILED: $combo"
            exit 1
        fi
    done
    echo ""
    echo "=== All $passed/$total feature combinations passed ==="

# Update Cargo.lock files across every tracked manifest.
# rpkg's lock must stay in tarball-shape: framework crates carry
# `source = "git+url#<sha>"`, no `path+...` sources. We KEEP the dev
# [patch."git+url"] override active so cargo resolves against the local
# workspace (a cross-crate feature/dep rename resolves against the working
# tree, not git@main — #883), then `cargo revendor --stamp-lock` rewrites the
# resulting local (no-`source`) framework entries back to the canonical
# git+url#sha shape. No move-aside / bare-git dance.
# Checksums are NOT stripped: cargo-revendor writes valid `.cargo-checksum.json`
# files matching the registry checksums, so the lock retains `checksum = "..."`.
alias cargo-update := update
[script("bash")]
update *cargo_flags:
    set -euo pipefail
    cargo update {{cargo_flags}}
    cargo update --manifest-path=cargo-revendor/Cargo.toml {{cargo_flags}}
    cargo update --manifest-path=tests/cross-package/shared-traits/Cargo.toml {{cargo_flags}}
    cargo update --manifest-path=tests/cross-package/consumer.pkg/src/rust/Cargo.toml {{cargo_flags}}
    cargo update --manifest-path=tests/cross-package/producer.pkg/src/rust/Cargo.toml {{cargo_flags}}
    # pigworld's lock names the framework crates without a source, as a build in
    # this repository leaves them, so the same override is all it needs.
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo update --manifest-path="$root/examples/pigworld/src/rust/Cargo.toml" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})
    rust_dir="{{justfile_directory()}}/rpkg/src/rust"
    # Run from rust_dir so cargo's CWD-relative config discovery picks up
    # rust_dir/.cargo/config.toml's [patch] (resolve against the local
    # workspace, not git@main). Then stamp the canonical git+url#sha back.
    ( cd "$rust_dir" && cargo update {{cargo_flags}} )
    cargo revendor --manifest-path "$rust_dir/Cargo.toml" --stamp-lock -v
    just lock-shape-check

# Explicitly reset rpkg's worktree lockfile to the Git index. This discards
# unstaged lock edits; ordinary development recipes never invoke it.
# Those recipes use with-rpkg-lock.sh to restore their exact starting bytes,
# including staged/unstaged differences, on success and failure.
[doc("Reset rpkg's lockfile to the Git index, discarding unstaged lock edits")]
cargo-lock-restore:
    git restore --worktree -- rpkg/src/rust/Cargo.lock

# Exercise lock preservation with fake commands; no cargo/R compilation.
test-lock-preservation:
    bash tests/lock-preservation.sh

# Exercise renamed exports with a tiny R package and a private library.
test-gen-wrappers:
    Rscript tests/gen-wrappers.R

# Verify quiet logs, test counts and failure propagation without compiling Rust.
test-reports:
    bash tests/test-reports.sh

# Check all crates
alias cargo-check := check
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
check *cargo_flags:
    set -euo pipefail
    cargo check --benches --tests --examples --workspace {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/consumer.pkg/rust-target" cargo check --benches --tests --examples --workspace --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/producer.pkg/rust-target" cargo check --benches --tests --examples --workspace --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && (cd "$root/rpkg/src/rust" && CARGO_TARGET_DIR="$root/rpkg/rust-target" cargo check --benches --tests --examples --workspace --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/examples/pigworld/rust-target" cargo check --workspace --manifest-path="$root/examples/pigworld/src/rust/Cargo.toml" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})
    cargo check --benches --tests --examples --manifest-path cargo-revendor/Cargo.toml {{cargo_flags}}

# Build all crates
alias cargo-build := build
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
build *cargo_flags:
    set -euo pipefail
    cargo build --benches --tests --examples --workspace {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/consumer.pkg/rust-target" cargo build --benches --tests --examples --workspace --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/producer.pkg/rust-target" cargo build --benches --tests --examples --workspace --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && (cd "$root/rpkg/src/rust" && CARGO_TARGET_DIR="$root/rpkg/rust-target" cargo build --benches --tests --examples --workspace --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})

# Audit panicking Option/Result access in library, binary and build-script code.
# Extra Cargo arguments select features for the root workspace.
[doc("Audit unwrap_used and expect_used in the framework and cargo-revendor")]
clippy-unwraps *cargo_flags:
    cargo clippy --workspace --lib --bins --locked {{cargo_flags}} -- -W clippy::unwrap_used -W clippy::expect_used
    cargo clippy --manifest-path cargo-revendor/Cargo.toml --bins --locked -- -W clippy::unwrap_used -W clippy::expect_used

# Run the three root workspace Clippy configurations from CI
[script("bash")]
clippy-ci:
    set -euo pipefail
    features=$(awk '$1 == "INTEGRATION_FEATURES:" {print $2; exit}' .github/workflows/ci.yml)
    : "${features:?missing INTEGRATION_FEATURES in ci.yml}"
    cargo clippy --workspace --all-targets --locked -- -D warnings
    for codegen in full-codegen full-codegen-s7; do
        cargo clippy --workspace --all-targets --locked --features "$codegen,$features" -- -D warnings
    done

# Run clippy on all crates
alias cargo-clippy := clippy
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
clippy *cargo_flags:
    set -euo pipefail
    cargo clippy --benches --tests --examples --workspace {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/consumer.pkg/rust-target" cargo clippy --benches --tests --examples --workspace --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/producer.pkg/rust-target" cargo clippy --benches --tests --examples --workspace --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    just clippy-rpkg {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/examples/pigworld/rust-target" cargo clippy --workspace --manifest-path="$root/examples/pigworld/src/rust/Cargo.toml" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})
    cargo clippy --benches --tests --examples --manifest-path cargo-revendor/Cargo.toml {{cargo_flags}}

# Run clippy on rpkg's standalone Rust workspace. Explicit patch overrides keep
# this independent of configure-generated .cargo/config.toml. The interpreter
# restores the original lockfile even when clippy fails.
[doc("Run clippy on rpkg's standalone Rust workspace")]
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
clippy-rpkg *cargo_flags:
    set -euo pipefail
    root="{{justfile_directory()}}"
    cd "$root/rpkg/src/rust"
    CARGO_TARGET_DIR="$root/rpkg/rust-target" cargo clippy --all-targets --workspace \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" \
        {{cargo_flags}}

# Same explicit patch overrides as `clippy-rpkg`, so this needs neither
# configure nor a generated .cargo/config.toml. The interpreter restores the
# original lockfile the overrides rewrite. `just test` runs this as its
# rpkg leg and CI's rust-tests job calls it directly (#1474), so the two cannot
# drift. No `--locked`: the path overrides change the lock on purpose.
# Run the `#[cfg(test)]` modules of rpkg/src/rust (standalone workspace) with local framework patches
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
test-rpkg *cargo_flags:
    set -euo pipefail
    root="{{justfile_directory()}}"
    cd "$root/rpkg/src/rust"
    set -- {{cargo_flags}}
    # The unoptimized fixture binary exceeds Apple's 24-bit compact-unwind
    # offset limit (#2464). Optimize just the fixture crate for this test link.
    if [[ "$OSTYPE" == darwin* ]]; then
        set -- --config profile.test.package.miniextendr.opt-level=1 "$@"
    fi
    CARGO_TARGET_DIR="$root/rpkg/rust-target" cargo test --workspace --no-fail-fast \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" \
        "$@"

# Run miniextendr-lint on rpkg (checks #[miniextendr] consistency)
# The lint runs as a build script; this command triggers it via cargo check.
# Lint output appears as cargo warnings.
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
lint:
    set -euo pipefail
    root="$(pwd)"
    cd "$root/rpkg/src/rust"
    output=$(cargo check 2>&1) || {
        echo "$output"
        echo ""
        echo "::error::cargo check failed (see output above)"
        exit 1
    }
    lint_issues=$(echo "$output" | grep -E "warning.*miniextendr.*\[MXL|warning.*miniextendr-lint" || true)
    if [[ -n "$lint_issues" ]]; then
        echo "$lint_issues"
        echo ""
        echo "miniextendr-lint found issues (see above)"
    else
        echo "miniextendr-lint: no issues found"
    fi

# Check documentation builds
alias cargo-doc-check := doc-check
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
doc-check *cargo_flags: configure-all
    set -euo pipefail
    cargo doc --no-deps --document-private-items --workspace {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/consumer.pkg/rust-target" cargo doc --no-deps --document-private-items --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/producer.pkg/rust-target" cargo doc --no-deps --document-private-items --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/rpkg/rust-target" cargo doc --no-deps --document-private-items --manifest-path="$root/rpkg/src/rust/Cargo.toml" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})
    cargo doc --no-deps --document-private-items --manifest-path cargo-revendor/Cargo.toml {{cargo_flags}}

# Build and open documentation
alias cargo-doc := doc
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
doc *cargo_flags: configure-all
    set -euo pipefail
    cargo doc --document-private-items --workspace {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/consumer.pkg/rust-target" cargo doc --document-private-items --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/producer.pkg/rust-target" cargo doc --document-private-items --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && CARGO_TARGET_DIR="$root/rpkg/rust-target" cargo doc --document-private-items --manifest-path="$root/rpkg/src/rust/Cargo.toml" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})
    cargo doc --document-private-items --manifest-path cargo-revendor/Cargo.toml {{cargo_flags}}
    if command -v open >/dev/null 2>&1; then \
      open rpkg/rust-target/doc/rpkg/index.html >/dev/null 2>&1 || \
        echo "doc: unable to open generated docs (skipping)"; \
    else \
      echo "doc: open not found; docs at rpkg/rust-target/doc/rpkg/index.html"; \
    fi

# Single-page HTML reference manual of rpkg from man/*.Rd (base R, seconds; run devtools-document first if man/ is stale)
doc-r out="rpkg/rust-target/doc/r":
    Rscript rpkg/tools/build-html-reference.R "{{out}}"

# One documentation tree for the site: nightly rustdoc for the workspace crates and the rpkg bridge crate with a crate index page, then the R manual registered on that index (needs `rustup toolchain install nightly`, rsync, R >= 4.4)
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
doc-all out="site/public/rustdoc": configure-all
    set -euo pipefail
    root="$(pwd)"
    out="{{out}}"; case "$out" in /*) ;; *) out="$root/$out" ;; esac
    flags="-Zunstable-options --enable-index-page --generate-link-to-definition --generate-macro-expansion"
    # Both passes must write into one doc/ tree for the crate index to cover every crate, so the
    # workspace's target directory (wherever cargo resolves it) is reused for the rpkg crate.
    target="$(cargo metadata --format-version 1 --no-deps | sed -n 's/.*"target_directory":"\([^"]*\)".*/\1/p')"
    # rustdoc merges later crates into a crate index it wrote itself and refuses one it did not, so start clean.
    # Cargo passes its own -o, so the output location is steered with CARGO_TARGET_DIR and copied into $out.
    rm -f "$target/doc/index.html"
    RUSTDOCFLAGS="$flags" cargo +nightly doc --workspace --no-deps --document-private-items
    tmp="$(mktemp -d)"
    (cd "$tmp" && RUSTDOCFLAGS="$flags" CARGO_TARGET_DIR="$target" cargo +nightly doc --no-deps --document-private-items --manifest-path="$root/rpkg/src/rust/Cargo.toml" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"")
    mkdir -p "$out"
    rsync -a --delete --exclude=/r/ "$target/doc/" "$out/"
    Rscript rpkg/tools/build-html-reference.R "$out/r"
    echo "doc-all: $out/index.html"

# Check formatting
alias cargo-fmt-check := fmt-check
fmt-check *cargo_flags:
    cargo fmt --all {{cargo_flags}} -- --check
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo fmt --all --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}} -- --check)
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo fmt --all --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}} -- --check)
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo fmt --all --manifest-path="$root/rpkg/src/rust/Cargo.toml" {{cargo_flags}} -- --check)
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo fmt --all --manifest-path="$root/examples/pigworld/src/rust/Cargo.toml" {{cargo_flags}} -- --check)
    cargo fmt --all --manifest-path cargo-revendor/Cargo.toml {{cargo_flags}} -- --check

# Format all code
alias cargo-fmt := fmt
fmt *cargo_flags:
    cargo fmt --all {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo fmt --all --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo fmt --all --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo fmt --all --manifest-path="$root/rpkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo fmt --all --manifest-path="$root/examples/pigworld/src/rust/Cargo.toml" {{cargo_flags}})
    cargo fmt --all --manifest-path cargo-revendor/Cargo.toml {{cargo_flags}}

# Check lane selection, shard settings and failure propagation without a build.
test-lanes:
    bash tests/test-lanes.sh

# Local test lanes. The exhaustive lane includes the multi-hour GC sweep.
[doc("Check repository invariants and focused scaffolding tests without a native build")]
test-fast:
    @bash scripts/test-report.sh fast bash scripts/test-lane.sh fast

[doc("Run the Rust and native R suites, including minirextendr")]
test-standard:
    @bash scripts/test-report.sh standard bash scripts/test-lane.sh standard

[doc("Add all six stress shards, cross-package tests, Docker webR and the full GC sweep")]
test-exhaustive:
    @bash scripts/test-report.sh exhaustive bash scripts/test-lane.sh exhaustive

# Test miniextendr-api only (e.g. just test-api --test it -- filter)
[positional-arguments]
test-api *cargo_flags:
    cargo test --locked --no-fail-fast -p miniextendr-api "$@"

# Test linked registration across crates, with and without the optional routine
test-registration:
    cargo test --locked -p registry-fixture --test host
    cargo test --locked -p registry-fixture --test host --features extra-routine

# Run proc-macro unit tests only (use just test-ui for compiler snapshots)
[positional-arguments]
test-macros *cargo_flags:
    cargo test --locked -p miniextendr-macros --lib "$@"

# Run tests: every cargo leg plus the trybuild UI suites; failures are summarized at the end
#
# Legs: root workspace (UI suites skipped there, see `test-ui`), the ndarray,
# connections and blas-lapack feature suites, consumer.pkg, producer.pkg,
# rpkg/src/rust (under the path overrides), then `just test-ui`. Every leg runs even when an earlier one
# fails (like CI's `--no-fail-fast` across suites), so one red run shows the
# full failure surface instead of the first casualty; the recipe exits non-zero
# if any leg failed. The rpkg leg rewrites rpkg/src/rust/Cargo.lock under the
# path overrides, so the restore runs in an EXIT trap. (Both used to be trailing
# `&&`-chained lines that a failing leg skipped: the lock stayed dirty and the
# UI snapshots went unchecked locally while CI ran them.)
alias cargo-test := test
[script("bash", "scripts/test-report.sh", "Rust", "bash", "scripts/with-rpkg-lock.sh", "bash")]
test *args:
    set -uo pipefail
    cargo_flags=""
    test_args=""
    sep=0
    for arg in {{args}}; do
        if [ "$arg" = "--" ]; then sep=1; continue; fi
        if [ "$sep" = "0" ]; then cargo_flags="$cargo_flags $arg"; else test_args="$test_args $arg"; fi
    done
    root="$(pwd)"

    nfail=0
    npass=0
    failed=""
    leg() {
        local name="$1"; shift
        local status=0
        echo "==> just test: $name"
        "$@" || status=$?
        if [ "$status" -eq 0 ]; then
            npass=$((npass + 1))
            echo "<== just test: $name ok"
        else
            echo "<== just test: $name FAILED (exit $status)"
            nfail=$((nfail + 1))
            failed="$failed $name"
        fi
    }
    leg_root() {
        MINIEXTENDR_SKIP_UI=1 cargo test --workspace --no-fail-fast $cargo_flags -- --no-capture $test_args
    }
    leg_ndarray() {
        cargo test -p miniextendr-api --features ndarray --no-fail-fast --test it $cargo_flags -- ndarray_generic:: ndarray_all_types:: ndarray_string:: --no-capture $test_args
    }
    # The custom-connection suites need the opt-in `connections` feature; the
    # lib and `it` binaries' other tests already ran in the root leg.
    leg_connections() {
        cargo test -p miniextendr-api --features connections --no-fail-fast --lib --test it $cargo_flags -- connection:: --no-capture $test_args
    }
    # Feature-gated like the ndarray suites. The miniextendr-bench binary is a
    # dependent of miniextendr-api: it checks that the build script's
    # BLAS/LAPACK link directives reach other crates' targets.
    leg_blas_lapack() {
        cargo test -p miniextendr-api --features blas-lapack --no-fail-fast --test blas_lapack $cargo_flags -- --no-capture $test_args &&
        cargo test -p miniextendr-bench --features blas-lapack --no-fail-fast --test blas_lapack_link $cargo_flags
    }
    leg_cross() {
        local pkg="$1" tmp
        tmp="$(mktemp -d)"
        (cd "$tmp" && CARGO_TARGET_DIR="$root/tests/cross-package/$pkg/rust-target" cargo test --manifest-path="$root/tests/cross-package/$pkg/src/rust/Cargo.toml" --workspace --no-fail-fast $cargo_flags -- --no-capture $test_args)
    }
    leg_rpkg() {
        # Shared with CI's rust-tests job (#1474); see the `test-rpkg` recipe.
        just test-rpkg $cargo_flags -- --no-capture $test_args
    }
    leg_ui() {
        just test-ui
    }

    leg "root workspace" leg_root
    leg "ndarray" leg_ndarray
    leg "connections" leg_connections
    leg "blas-lapack" leg_blas_lapack
    leg "consumer.pkg" leg_cross consumer.pkg
    leg "producer.pkg" leg_cross producer.pkg
    leg "rpkg/src/rust" leg_rpkg
    leg "test-ui" leg_ui

    echo
    echo "legs FAIL $nfail | PASS $npass" > "$MX_TEST_COUNTS"
    if [ "$nfail" -eq 0 ]; then
        echo "just test: all legs passed"
    else
        echo "just test: $nfail leg(s) FAILED:$failed"
        exit 1
    fi

# Run the trybuild UI snapshot tests deterministically across contributor toolchains.
#
# Toolchains with the `rust-src` component installed render stdlib source spans
# (e.g. `$crate::panicking::panic_fmt(...)`) into trybuild `.stderr` output;
# CI's `dtolnay/rust-toolchain@stable` minimal profile has no `rust-src` and
# renders bare `= note:` fallbacks. The committed `.stderr` baselines are the CI
# (no-rust-src) flavor, so a rust-src-equipped local toolchain reports false
# snapshot mismatches (issue #1239). When rust-src is detected this recipe reruns
# the UI suite under a version-named minimal-profile toolchain (a separate rustup
# toolchain from `stable` even at the same version, hence no rust-src) so results
# match CI. Never regenerate the snapshots (`TRYBUILD=overwrite`) under a rust-src
# toolchain — CI is authoritative. See CLAUDE.md "UI test snapshots".
[doc("Run the trybuild UI snapshot tests as CI renders them")]
[script("bash")]
test-ui *cargo_flags:
    set -euo pipefail
    run_ui() {
        local tc="$1"
        env ${tc:+RUSTUP_TOOLCHAIN="$tc"} cargo test -p miniextendr-macros --test ui --locked {{cargo_flags}}
        # `ui_vctrs` is behind the non-default `vctrs` feature, so it needs its
        # own invocation (#1336). Kept separate from `--test ui` so the vctrs
        # feature never leaks into the feature-less `ui` snapshot rendering.
        env ${tc:+RUSTUP_TOOLCHAIN="$tc"} cargo test -p miniextendr-macros --test ui_vctrs --features vctrs --locked {{cargo_flags}}
    }
    if rustup component list --installed 2>/dev/null | grep -q '^rust-src'; then
        ver="$(rustc --version | awk '{print $2}')"
        echo "test-ui: rust-src present on the active toolchain — trybuild would render stdlib spans CI's minimal stable does not (#1239)."
        echo "test-ui: isolating the UI suite under version-named minimal-profile toolchain '${ver}'."
        if ! rustup toolchain list 2>/dev/null | grep -q "^${ver}-"; then
            if ! rustup toolchain install "${ver}" --profile minimal --no-self-update; then
                echo "!! test-ui: could not install toolchain '${ver}' (offline?)."
                echo "!! UI snapshots will NOT match CI on a rust-src toolchain; the trybuild suite did not run."
                echo "!! To run it later: rustup toolchain install ${ver} --profile minimal && just test-ui"
                exit 1
            fi
        fi
        if rustup component list --toolchain "${ver}" --installed 2>/dev/null | grep -q '^rust-src'; then
            echo "!! test-ui: toolchain '${ver}' unexpectedly carries rust-src; cannot isolate. The trybuild suite did not run."
            exit 1
        fi
        run_ui "${ver}"
    else
        echo "test-ui: no rust-src on the active toolchain (matches CI); running the trybuild UI suite in place."
        run_ui ""
    fi

# Run benchmarks (miniextendr-bench)
alias cargo-bench := bench
bench *cargo_flags:
    cargo bench --manifest-path=miniextendr-bench/Cargo.toml {{cargo_flags}}

# Save structured benchmark baseline (raw text + CSV + metadata)
bench-save *cargo_flags:
    bash tests/perf/bench_baseline.sh save -- {{cargo_flags}}

# Show top benchmarks from most recent baseline
bench-compare *csv_file:
    bash tests/perf/bench_baseline.sh compare {{csv_file}}

# Check for performance regressions between last 2 baselines
bench-drift *flags:
    bash tests/perf/bench_baseline.sh drift {{flags}}

# List saved benchmark baselines with metadata
bench-info:
    bash tests/perf/bench_baseline.sh info

# Check benchmark crate
bench-check *cargo_flags:
    cargo check --manifest-path=miniextendr-bench/Cargo.toml --benches --tests --examples {{cargo_flags}}

# Run macro compile-time benchmark (synthetic crates, measures cold/warm/incremental)
bench-compile *flags:
    bash tests/perf/macro_compile_bench.sh {{flags}}

# Time installed S3 field access and report allocations and collections.
bench-fields:
    Rscript tests/perf/field-reads.R

# Measure the installed showcase on Linux or macOS. Build with just showcase-build first.
bench-pigworld:
    RAYON_NUM_THREADS=4 Rscript tests/perf/pigworld.R

# Time scaffolded bridge builds and verify every R wrapper (see --help)
[positional-arguments]
bench-exports *flags:
    python3 tests/perf/bench-exports.py "$@"

# Run lint scan benchmark
bench-lint *cargo_flags:
    cargo bench --manifest-path=miniextendr-lint/Cargo.toml --bench lint_scan {{cargo_flags}}

# Run core benchmarks (default features, high-signal targets)
bench-core *cargo_flags:
    cargo bench --manifest-path=miniextendr-bench/Cargo.toml --bench ffi_calls --bench into_r --bench from_r --bench translate --bench strings --bench externalptr --bench unwind_protect {{cargo_flags}}

# Run feature-gated benchmarks (connections, rayon, serde, either)
bench-features *cargo_flags:
    cargo bench --manifest-path=miniextendr-bench/Cargo.toml --features connections,rayon,serde,either {{cargo_flags}}

# Run full benchmark suite (core + feature matrix)
bench-full *cargo_flags:
    cargo bench --manifest-path=miniextendr-bench/Cargo.toml {{cargo_flags}}
    cargo bench --manifest-path=miniextendr-bench/Cargo.toml --features connections,rayon,serde,either --bench connections --bench rayon --bench refcount_protect --bench native_borrow {{cargo_flags}}

# Run R-side benchmarks (requires rpkg installed)
[script("bash")]
bench-r:
    set -euo pipefail
    for f in rpkg/tests/testthat/bench-*.R; do
      echo "=== Running $f ==="
      Rscript "$f"
      echo ""
    done

# Show dependency tree
alias cargo-tree := tree
tree *cargo_flags:
    cargo tree --workspace {{cargo_flags}}
    cargo tree --manifest-path=miniextendr-bench/Cargo.toml {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo tree --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo tree --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo tree --manifest-path="$root/rpkg/src/rust/Cargo.toml" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" {{cargo_flags}})

# Expand macros for rpkg (requires cargo-expand)
alias cargo-expand := expand
expand *cargo_flags:
    cargo expand --lib -p miniextendr-api {{cargo_flags}}
    cargo expand --lib -p miniextendr-macros {{cargo_flags}}
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo expand --lib --manifest-path="$root/tests/cross-package/consumer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    root="$(pwd)" && tmp="$(mktemp -d)" && (cd "$tmp" && cargo expand --lib --manifest-path="$root/tests/cross-package/producer.pkg/src/rust/Cargo.toml" {{cargo_flags}})
    just expand-rpkg {{cargo_flags}}

# Expand rpkg against this checkout, including feature-gated derive fixtures.
# Match clippy-rpkg's Git-source overrides; restore the exact pre-run lockfile
# so inspecting generated code preserves unstaged dependency changes too.
[doc("Expand rpkg's macros against this checkout, including feature-gated fixtures")]
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
expand-rpkg *cargo_flags:
    set -euo pipefail
    root="{{justfile_directory()}}"
    cd "$root/rpkg/src/rust"
    CARGO_TARGET_DIR="$root/rpkg/rust-target" cargo expand --lib \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-api.path=\"$root/miniextendr-api\"" \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-macros.path=\"$root/miniextendr-macros\"" \
        --config "patch.'https://github.com/A2-ai/miniextendr'.miniextendr-lint.path=\"$root/miniextendr-lint\"" \
        {{cargo_flags}}

# Generates build configuration files (Makevars, cargo config, etc.) using
# the unified install-mode detection in configure.ac:
#   - source mode (default): cargo resolves miniextendr deps from monorepo
#     siblings via [patch] in .cargo/config.toml. No vendor/.
#   - tarball mode: kicks in automatically when inst/vendor.tar.xz exists
#     (i.e. inside R CMD INSTALL <built-tarball>). Configure unpacks the
#     tarball and writes a vendored source-replacement config.
#
# configure's own Rscript calls (tools/detect-features.R, the cli include path)
# run in rpkg/, where the root .Rprofile does not activate rv. So an R started
# here, in the repo root, runs configure: rv's activate.R exports R_LIBS_USER /
# R_LIBS_SITE = rv's library, and configure inherits them, as under
# `R CMD INSTALL rpkg`.
#
# The bash that runs configure is the recipe shell's own bash, handed to R as
# MX_BASH (a Windows-style path via cygpath when available). Neither a bare
# "bash" nor Sys.which("bash") is safe on Windows: CreateProcess searches
# System32 before PATH and finds the WSL launcher (System32\bash.exe), which
# fails on runners with no distribution installed.
#
# See docs/CRAN_COMPATIBILITY.md for the full table.
[doc("Run rpkg's configure (source mode, or tarball mode when inst/vendor.tar.xz exists)")]
configure:
    cd rpkg && \
    if command -v autoconf >/dev/null 2>&1; then autoconf; else echo "autoconf not found; using existing configure"; fi
    MX_BASH="$(command -v bash)" && \
    if command -v cygpath >/dev/null 2>&1; then MX_BASH="$(cygpath -m "$MX_BASH")"; fi && \
    export MX_BASH && \
    Rscript -e 'setwd("rpkg"); quit(status = system2(Sys.getenv("MX_BASH"), "./configure"))'

# Checks that rpkg/src/Makevars and rpkg/src/rust/.cargo/config.toml both
# exist and are newer than their source inputs (configure.ac, Makevars.in,
# cargo-config.toml.in). If so, skips the ~1 s configure round-trip; otherwise
# falls back to the full `just configure` recipe.
#
# Used by high-iteration dev recipes (devtools-document, devtools-test,
# devtools-load) to avoid re-running configure on every invocation.
#
# CAVEATS (mtime-based, not content-based):
#   - Changes to tools/detect-features.R will NOT bust the cache.
#   - Changes to environment variables (CARGO_FEATURES, CARGO_HOME, etc.)
#     will NOT bust the cache.
#   - Changes to monorepo sibling crates will NOT bust the cache.
#   - For a guaranteed fresh configure, run `just configure` directly or
#     touch rpkg/configure.ac to force the stale check to fail.
[doc("Skip configure when build outputs are already up to date")]
configure-fast:
    if [ -f rpkg/src/Makevars ] && \
       [ -f rpkg/src/rust/.cargo/config.toml ] && \
       [ rpkg/src/Makevars -nt rpkg/configure.ac ] && \
       [ rpkg/src/Makevars -nt rpkg/src/Makevars.in ] && \
       [ rpkg/src/rust/.cargo/config.toml -nt rpkg/src/rust/cargo-config.toml.in ]; then \
        echo "configure-fast: up to date — skipping (touch rpkg/configure.ac to force)"; \
    else \
        just configure; \
    fi

# Vendor dependencies into inst/vendor.tar.xz for CRAN release preparation.
# Requires cargo-revendor: `just revendor-install`.
#
# Only needed when producing a build-tarball intended for offline install
# (i.e. before `R CMD build .` for a CRAN submission). Day-to-day dev
# (R CMD INSTALL ., devtools::install/test/load) never calls this recipe.
#
# Steps:
#   1. Run cargo-revendor. With [patch."git+url"] active (written by
#      `just configure` in dev-monorepo mode), cargo-revendor resolves the
#      dependency graph against the LOCAL workspace checkout — so a cross-crate
#      feature/dep rename touching both a framework crate and rpkg resolves
#      against the working tree, not git@main (#883). cargo-revendor then stamps
#      the canonical `git+https://...#<commit>` source back into Cargo.lock
#      (the shape cargo's source-replacement mechanism needs at offline install
#      time), and recomputes `.cargo-checksum.json` with real SHA-256s after
#      CRAN-trim, so the committed Cargo.lock keeps its registry checksums.
#   2. Compress vendor/ to inst/vendor.tar.xz.
#
# This recipe assumes `just configure` already ran (the normal `just configure
# && just vendor` flow), so .cargo/config.toml carries the [patch] override.
# There is no longer any bare-git pre-resolution dance: removing the [patch]
# before resolving was exactly the step that made cross-surface rename PRs
# fail to resolve against git@main and forced the #710 admin-merge (#883).
#
# --force re-runs the full vendor even when cargo-revendor's cache thinks the
# output is current. Cheap insurance against a stale committed tarball when
# the workspace crates have edits that don't bump Cargo.lock.
#
# Vendor rpkg's dependencies into rpkg/inst/vendor.tar.xz (CRAN release prep)
[script("bash")]
vendor:
    set -euo pipefail
    # cargo-revendor auto-reads [patch."git+url"] from .cargo/config.toml
    # (written by `configure` in dev-monorepo mode) to resolve AND copy
    # miniextendr-{api,lint,macros} from this workspace checkout instead of
    # fetching the git URL. PRs that edit a workspace crate alongside rpkg get
    # their edits reflected in vendor/ and inst/vendor.tar.xz, so
    # `vendor-sync-check` passes and the offline tarball ships the PR's code.
    # `--source-root` is no longer needed here (kept as CLI flag for back-compat).
    #
    # `--strip-all` matches minirextendr's vendor_crates_io() (#1714): it drops
    # test/bench/example/bin targets and dev-dependencies from each vendored
    # crate, keeping any tests/ / benches/ / examples/ that library source
    # include_str!()s or #[path]s into.
    #
    # `--json` writes a machine-readable summary (incl. `local_crates`) to
    # STDOUT, which we capture; `-v` progress still streams to STDERR (the
    # terminal). They coexist. We grep `local_crates` rather than shell out to
    # `jq` so the assertion has no extra dependency on CI runners.
    revendor_json="$(cargo revendor \
      --manifest-path rpkg/src/rust/Cargo.toml \
      --output rpkg/vendor \
      --compress rpkg/inst/vendor.tar.xz \
      --strip-all \
      --blank-md \
      --source-marker \
      --force \
      --json \
      -v)"
    # Defense-in-depth (#876): every framework crate MUST have been vendored
    # from the LOCAL workspace, not fetched from git@main. If configure ran in
    # tarball mode (inst/vendor.tar.xz already present) it wrote a [source]
    # replacement but NO [patch."git+url"] override, so cargo-revendor finds
    # "0 local packages" and silently ships git@main — dropping any in-PR edits
    # to a framework crate (the #865 latch-leak failure mode). Catch it here, at
    # the point of damage, instead of hours later in CI.
    leaked=""
    for crate in miniextendr-api miniextendr-lint miniextendr-macros; do
      # `local_crates` is a pretty-printed JSON array, one "name" per line.
      if ! grep -qE "\"$crate\"" <<<"$revendor_json"; then
        leaked="$leaked $crate"
      fi
    done
    if [[ -n "$leaked" ]]; then
      echo "" >&2
      echo "ERROR: framework crate(s)$leaked were vendored from git, not the local workspace." >&2
      echo "" >&2
      echo "cargo-revendor reported these crates as NOT local — they came from the" >&2
      echo "git URL pinned in Cargo.lock (git@main), so any in-PR edits to them were" >&2
      echo "silently dropped from rpkg/inst/vendor.tar.xz (#865 latch leak)." >&2
      echo "" >&2
      echo "Almost always: configure ran in tarball mode (rpkg/inst/vendor.tar.xz" >&2
      echo "was present) so it wrote a [source] replacement but no [patch] override." >&2
      echo "" >&2
      echo "Fix:  just clean-vendor-leak && just configure && just vendor" >&2
      echo "" >&2
      echo "See CLAUDE.md \"The install-mode latch\" and #876." >&2
      exit 1
    fi
    # A tarball install maps every vendored source through the archive's
    # vendor/.cargo-config.toml and configure stops without it (#1555). Extract
    # that one member: a `tar -t | grep -q` pipeline can SIGPIPE into a false
    # failure under pipefail (#551).
    if ! tar -xJOf rpkg/inst/vendor.tar.xz vendor/.cargo-config.toml >/dev/null 2>&1; then
      echo "ERROR: rpkg/inst/vendor.tar.xz has no vendor/.cargo-config.toml, so an" >&2
      echo "install from the built tarball would stop in configure (#1555)." >&2
      exit 1
    fi
    echo ""
    echo "Vendored framework crates from local workspace: miniextendr-{api,lint,macros}"
    echo "Created rpkg/inst/vendor.tar.xz — DELETE THIS BEFORE RESUMING DEV ITERATION"
    echo "(run 'just clean-vendor-leak' or 'unlink(\"rpkg/inst/vendor.tar.xz\")' in R)"

# inst/vendor.tar.xz is the single signal that flips configure into tarball mode.
# A leftover tarball makes subsequent dev installs silently use stale vendored
# sources instead of workspace edits. Run this if you're seeing
# "tarball install — vendor/ already populated" during dev iteration and you
# didn't intend to stay in tarball mode.
[doc("Remove a leaked rpkg/inst/vendor.tar.xz")]
[script("bash")]
clean-vendor-leak:
    set -euo pipefail
    if [ -f rpkg/inst/vendor.tar.xz ]; then
        rm -f rpkg/inst/vendor.tar.xz
        echo "Removed rpkg/inst/vendor.tar.xz (tarball-mode leak)."
    else
        echo "No tarball leak to clean."
    fi
    # `cargo revendor --freeze` leaves the pre-freeze manifest next to Cargo.toml
    # (#1509); rpkg has no path-dependency sibling, so this only fires when a
    # freeze actually rewrote the manifest.
    if [ -f rpkg/src/rust/.Cargo.toml.prefreeze ]; then
        mv rpkg/src/rust/.Cargo.toml.prefreeze rpkg/src/rust/Cargo.toml
        echo "Restored rpkg/src/rust/Cargo.toml from its pre-freeze snapshot."
    fi

# Internal: abort if rpkg/inst/vendor.tar.xz is present.
# Used as a dep by dev-consume recipes (rcmdinstall, devtools-test,
# devtools-load, devtools-install) that would silently do the wrong thing
# in tarball mode. NOT wired to producer recipes (r-cmd-build, r-cmd-check,
# devtools-build) which build with their own temporary vendoring state.
# See CLAUDE.md "The install-mode latch" for context.
[private]
[script("bash")]
_assert-no-vendor-leak:
    set -euo pipefail
    if [ -f rpkg/inst/vendor.tar.xz ]; then
        printf '%s\n' \
          "error: rpkg/inst/vendor.tar.xz is present in the source tree." \
          "" \
          "This usually means a previous build/smoke leaked it. configure" \
          "now flips into tarball mode and may ignore source edits /" \
          "monorepo [patch.\"git+url\"] propagation, making dev iteration unreliable." \
          "" \
          "Fix:  just clean-vendor-leak" \
          "" \
          "Or:   rm rpkg/inst/vendor.tar.xz && just configure" \
          "" \
          "See CLAUDE.md \"The install-mode latch\" for context." \
          >&2
        exit 1
    fi

# Verify committed Cargo.lock, vendor/, and vendor.tar.xz agree (#157).
# Runs in CI/pre-release to guarantee the offline build artifact is fresh.
vendor-verify:
    cargo run --manifest-path cargo-revendor/Cargo.toml --quiet -- \
      --verify \
      --manifest-path rpkg/src/rust/Cargo.toml \
      --output rpkg/vendor \
      --compress rpkg/inst/vendor.tar.xz \
      -v

# Regression test: bootstrap.R never vendors. Every pkgbuild frontend runs it,
# so it may stage only path dependencies outside the package; rpkg has none, so
# the source tree and the tarball R CMD build seals from it stay vendor-free.
# See tests/bootstrap-never-vendors.sh.
#
# Also runs the #876 loud-fail regression: `just vendor` must exit non-zero when
# a framework crate would be vendored from git instead of the local workspace.
# See tests/vendor-loud-fail.sh.
#
# And the #883 cross-surface regression: a PR that adds a framework feature and
# references it from rpkg in the same commit must vendor without admin-merge —
# the framework crate resolves against the local workspace, not git@main.
# See tests/vendor-cross-surface-rename.sh.
#
# And the #1555 tarball-configure fixture: an archive from `cargo revendor
# --freeze --compress` carries vendor/.cargo-config.toml, and configure reuses
# it so Git dependencies pinned by rev, branch or tag resolve offline.
# See rpkg/dev/tarball-cargo-config.sh.
[doc("Run the bootstrap and vendoring regression tests")]
test-bootstrap-vendor:
    bash tests/bootstrap-never-vendors.sh
    bash tests/vendor-loud-fail.sh
    bash tests/vendor-cross-surface-rename.sh
    bash rpkg/dev/tarball-cargo-config.sh

# Full-suite gctorture2 sweep over rpkg's testthat suite (slow — nightly CI).
#
# Catches the long-tail use-after-free class the fast per-function
# gctorture(TRUE) sweep misses: any SEXP reachable through Rust state but not
# rooted in R's protect mechanism. The strict-glibc R-release runner aborts on
# these; other runtimes silently corrupt and "pass". See docs/GCTORTURE_TESTING.md.
#
# Installs rpkg into a throwaway library (the harness does `library(miniextendr)`
# — devtools::load_all is unsafe under gctorture per the doc's pitfall #1), then
# runs scripts/gctorture-full-sweep.R at step=100. The FULL suite at step=100
# needs ~11 hours (measured in CI, 2026-08) — set MINIEXTENDR_GCTORTURE_SHARD=k/n
# or a bigger STEP for local bisects. Wired as a sharded scheduled job, not a
# PR gate (.github/workflows/gctorture-nightly.yml).
#
# Override step with the STEP arg (step=10 for a faster bisect, step=1 = full
# gctorture(TRUE)). Exits non-zero and lists the offending test files on failure.
#
# Full-suite gctorture2 sweep over rpkg tests (slow; nightly CI)
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
gctorture-full STEP="100": _assert-no-vendor-leak configure
    set -euo pipefail
    libdir="$(mktemp -d)"
    # The source-mode `R CMD INSTALL` below drifts rpkg/src/rust/Cargo.lock; restore
    # it (and clean the temp lib) on every exit path, incl. a failed sweep. (#1052)
    trap 'rm -rf "$libdir"' EXIT
    R CMD INSTALL --library="$libdir" rpkg
    # Hand the throwaway library to the sweep via env var — the script prepends
    # it to .libPaths() INSIDE the session. An R_LIBS_USER override here never
    # survives startup: locally the repo .Rprofile (rv activation) replaces
    # .libPaths() wholesale, and in CI overriding R_LIBS_USER hides the
    # runner's dependency library (setup-r-dependencies installs there),
    # breaking loadNamespace with "there is no package called 'R6'".
    # MINIEXTENDR_STRESS=true: the sweep covers the whole suite, including the
    # opt-in gctorture blocks (rpkg/tests/testthat/helper-gc-stress.R).
    # NOT_CRAN=true: test_dir() does not assume "not on CRAN" the way
    # test_local() does, so without it every skip_on_cran() test (the stress
    # blocks among them) skips locally. CI's r-lib setup exports it already.
    export MINIEXTENDR_STRESS=true NOT_CRAN=true
    MINIEXTENDR_GCTORTURE_LIB="$libdir" Rscript scripts/gctorture-full-sweep.R rpkg/tests/testthat {{STEP}}

# Deliberate lock updates go through `just update` / `just vendor` (they re-stamp
# tarball-shape); the R-side dev recipes below only DRIFT rpkg/src/rust/Cargo.lock
# as a source-mode build side effect. Their script interpreter snapshots and
# restores the exact starting lockfile, even after failure (#1992).
# The R test recipes run through scripts/r-test.R: every test runs, then the
# recipe exits 1 if any failed. FILTER is positional: `just devtools-test cfg-gates`.
# Load and test rpkg with devtools
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
devtools-test FILTER="": _assert-no-vendor-leak devtools-document
    set -euo pipefail
    bash scripts/test-report.sh rpkg Rscript scripts/r-test.R rpkg "{{FILTER}}"

# The plain suite skips the gctorture-heavy blocks (~32 of ~34 min); they run
# only when MINIEXTENDR_STRESS is true (rpkg/tests/testthat/helper-gc-stress.R).
# Run this when a change adds a path holding SEXPs across allocations. FILTER
# is positional: `just devtools-test-stress gc-stress-fixtures`.
# Load and test rpkg with devtools, including the gctorture stress blocks
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
devtools-test-stress FILTER="": _assert-no-vendor-leak devtools-document
    set -euo pipefail
    export MINIEXTENDR_STRESS=true
    bash scripts/test-report.sh rpkg Rscript scripts/r-test.R rpkg "{{FILTER}}"

# Test this worktree's installed rpkg with GC stress, without rebuilding it
[script("bash")]
[positional-arguments]
test-installed-stress FILTER="":
    set -euo pipefail
    lib=$(Rscript -e 'cat(.libPaths()[1L])')
    if [[ "$lib" != "$PWD"/rv/library/* || ! -f "$lib/miniextendr/DESCRIPTION" ]]; then
        echo "Install miniextendr in this worktree with just build-rpkg first" >&2
        exit 1
    fi
    export MINIEXTENDR_STRESS=true
    bash scripts/test-report.sh rpkg Rscript scripts/r-test.R rpkg "$1" "$lib"

# Load rpkg with devtools::load_all
alias devtools-load_all := devtools-load
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
devtools-load: _assert-no-vendor-leak devtools-document
    set -euo pipefail
    Rscript -e 'devtools::load_all("rpkg")'

# Install rpkg with devtools::install, in place. build = FALSE keeps configure in
# rpkg/, where it finds the workspace siblings; a built tarball installs from a
# temporary copy that resolves the framework crates from git instead.
[doc("Install rpkg in place with devtools::install")]
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
devtools-install: _assert-no-vendor-leak devtools-document
    set -euo pipefail
    Rscript -e 'devtools::install("rpkg", build = FALSE)'

# Install R dependencies used by the repo (devtools, roxygen2, testthat, R6, S7, vctrs, etc.)
install_deps:
    Rscript -e 'install.packages(c("devtools","roxygen2","rcmdcheck","pkgbuild","processx","testthat","R6","S7","vctrs"), repos = "https://cloud.r-project.org")'

# cargo-limit: provides `cargo lcheck`/`lclippy`/`ltest`/`lbuild` that surface the first
# few errors/warnings without dumping thousands of lines of "noise" into the terminal.
# Prefer these aliases in CLI one-offs; CI still runs full `cargo clippy ... -D warnings`.
# cargo-revendor: required by `just configure` in dev-monorepo mode to sync
# workspace crates into rpkg/vendor/ (otherwise cargo metadata fails on the
# frozen path = "../../vendor/..." deps in rpkg/src/rust/Cargo.toml).
# tokei: line counter behind `just loc`.
[doc("Install the Rust dev tools used for day-to-day iteration")]
dev-tools-install: revendor-install
    cargo install cargo-limit
    cargo install tokei

# Symlinks rv's cached deps from ~/.cache/rv (warm from main, same rproject.toml)
# into THIS checkout's own rv/library in seconds — no recompile/download — so
# parallel worktrees never race on a shared install and main's library stays
# untouched. Caveat: `rv sync` replaces the library with exactly the lockfile, so
# it prunes miniextendr/minirextendr (dependencies_only) — re-install after any
# resync. Never `ln -s rv/library` to main. See CLAUDE.md → "Agent worktrees".
# Bootstrap a fresh worktree's R library from rv's shared cache (run before configure/install)
worktree-sync:
    RV_LINK_MODE=symlink rv sync

# Install Windows system tooling via Scoop (https://scoop.sh). Currently installs
# `rv` (https://github.com/a2-ai/rv), the R version manager used on this repo.
[windows]
install-deps-windows:
    powershell.exe -NoProfile -Command "scoop install rv"

# Install minirextendr dependencies (for scaffolding helper package)
minirextendr-install-deps:
    Rscript -e 'install.packages(c("cli","curl","desc","fs","gh","glue","rappdirs","rlang","rprojroot","usethis","withr","devtools","roxygen2","testthat"), repos = "https://cloud.r-project.org")'

# Build rpkg with devtools::build
# Depends on `vendor` for the same reason as r-cmd-build — devtools::build
# wraps R CMD build, and the resulting tarball is meaningful only with
# inst/vendor.tar.xz inside.
# The release interpreter preserves the initial manifest, lock and vendor state.
[script("bash", "scripts/with-rpkg-release.sh", "bash")]
devtools-build:
    set -euo pipefail
    just gen-wrappers devtools-document
    just vendor
    Rscript -e 'devtools::build("rpkg")'

# Check rpkg with devtools::check: the unvendored built-tarball path.
# devtools::check builds the tarball with pkgbuild::build, which runs
# bootstrap.R, and bootstrap.R never vendors. A leaked inst/vendor.tar.xz would
# ship in that tarball and turn the check into a tarball-mode build of stale
# vendored crates, so _assert-no-vendor-leak refuses to run with one present.
# error_on = "error" matches CI behavior (ignore warnings/notes)
# check_dir preserves output for investigation (not auto-cleaned)
[doc("Check rpkg with devtools::check (the unvendored built-tarball path)")]
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
devtools-check: gen-wrappers devtools-document
    set -euo pipefail
    Rscript -e 'devtools::check("rpkg", error_on = "error", check_dir = "{{check_output_dir}}")'

# Follow minirextendr_build() (#1578): pkgbuild runs R CMD INSTALL with
# --no-R --no-test-load into a temporary library. Make can link the SHLIB
# and run its wrapper writers without loading a stale NAMESPACE (#1553).
[doc("Regenerate rpkg wrappers and wasm registry without installing the package")]
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
gen-wrappers: _assert-no-vendor-leak
    set -euo pipefail
    just configure
    # force=TRUE skips pkgbuild's mtime check. Invalidate Make's stamp too,
    # leaving the previous wrappers intact if compilation fails.
    stamp=rpkg/rust-target/.miniextendr-wrappers
    if [[ -f "$stamp" ]]; then mv "$stamp" "$(mktemp)"; fi
    # The final install can reuse these objects, so keep its normal C flags.
    PKG_BUILD_EXTRA_FLAGS=false Rscript -e 'pkgbuild::compile_dll("rpkg", force = TRUE)'
    if [[ ! -f "$stamp" || ! -s rpkg/R/miniextendr-wrappers.R ]]; then
        echo "error: rpkg did not regenerate R/miniextendr-wrappers.R" >&2
        exit 1
    fi
    if ! awk '$2 == "content-hash:" && length($3) == 16 && $3 != "0000000000000000" { ok = 1 }
              END { exit !ok }' rpkg/src/rust/wasm_registry.rs; then
        echo "error: rpkg/src/rust/wasm_registry.rs is missing or a stub" >&2
        exit 1
    fi

# Only reuse a DLL generated in this dependency chain. Standalone
# devtools-document still needs pkgload to check for Rust changes.
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
_document-built-rpkg: gen-wrappers
    set -euo pipefail
    Rscript - <<'RS'
    workflow <- new.env()
    sys.source("minirextendr/R/workflow.R", envir = workflow)
    withr::with_envvar(devtools::r_env_vars(), {
      roxygen2::roxygenise("rpkg", load_code = workflow$load_compiled_package)
    })
    RS

# Update exports before R CMD INSTALL test-loads the package.
[doc("Regenerate rpkg wrappers, document, then install with the updated NAMESPACE")]
build-rpkg: _document-built-rpkg r-cmd-install

# Keep wrapper generation, documentation and load checks. Uncompiled R calls
# can be slower, so reinstall with build-rpkg before benchmarking.
[doc("Install rpkg for local testing without byte-compiling its R code")]
build-rpkg-fast: _document-built-rpkg (r-cmd-install "--no-byte-compile")

# Regenerate rpkg's NAMESPACE + man/ with roxygen2 (after gen-wrappers for Rust changes)
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
devtools-document:
    set -euo pipefail
    just configure-fast
    Rscript -e 'devtools::document("rpkg")'

# This includes: rpkg, minirextendr, and cross-package test packages
[doc("Document rpkg, minirextendr and the cross-package test packages")]
document-all: devtools-document minirextendr-document
    cd tests/cross-package && just document-all

# This includes: rpkg and cross-package test packages (minirextendr has no configure step)
[doc("Configure rpkg and the cross-package test packages")]
configure-all: configure cross-configure

# The install resolves through the [patch] override, which drifts Cargo.lock;
# restore the exact starting lock afterwards.
alias rcmdinstall := r-cmd-install
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
r-cmd-install *args: _assert-no-vendor-leak
    set -euo pipefail
    just configure
    R CMD INSTALL {{args}} rpkg

# Build R package tarball
# Generate and document in source mode before sealing inst/vendor.tar.xz.
# Both the wrappers and wasm registry are gitignored, so they must reach the
# tarball from disk. Host R cannot load a wasm SIDE_MODULE to recreate them.
# The same order applies to devtools-build and r-cmd-check. It leaves the
# installed package alone and packages the exports from the new wrappers.
#
# The release interpreter supplies the source-mode tree, then restores the
# exact starting manifest, lock, pre-freeze snapshot, archive and vendor
# directory on exit. The tarball keeps the vendored inputs for offline installs.
# `--log` writes rpkg-00build.log in the repository root.
alias rcmdbuild := r-cmd-build
[script("bash", "scripts/with-rpkg-release.sh", "bash")]
r-cmd-build *args:
    set -euo pipefail
    just gen-wrappers devtools-document
    just vendor
    R CMD build {{args}} --no-manual --log rpkg

# Run R CMD check on rpkg
# See r-cmd-build for the generation and vendoring order.
# R CMD check copies the tarball to a temp dir where monorepo [patch] paths
# are unavailable — configure detects this and uses vendored sources instead.
#
# Cleanup: same reason as r-cmd-build — see comment there.
alias rcmdcheck := r-cmd-check
[script("bash", "scripts/with-rpkg-release.sh", "bash")]
r-cmd-check *args:
    set -euo pipefail
    just gen-wrappers devtools-document
    just vendor
    ERROR_ON="warning"
    CHECK_DIR=""
    for arg in {{args}}; do
      case "$arg" in
        ERROR_ON=*) ERROR_ON="${arg#ERROR_ON=}" ;;
        CHECK_DIR=*) CHECK_DIR="${arg#CHECK_DIR=}" ;;
        *) echo "Ignoring unknown arg '$arg'" ;;
      esac
    done
    CHECK_DIR_ARG="NULL"
    if [ -n "$CHECK_DIR" ]; then
      case "$CHECK_DIR" in
        /*) CHECK_DIR_ARG="'$CHECK_DIR'" ;;
        *)  CHECK_DIR_ARG="'$(pwd)/$CHECK_DIR'" ;;
      esac
    fi
    Rscript -e "rcmdcheck::rcmdcheck('rpkg', args = c('--as-cran','--no-manual'), error_on = '${ERROR_ON}', check_dir = ${CHECK_DIR_ARG})"

# Builds tarball with --compression=none and extracts to rpkg_build/ for inspection.
# Useful for verifying what gets included in CRAN submissions.
[doc("Build an uncompressed rpkg tarball and extract it to rpkg_build/ for inspection")]
[script("bash")]
test-r-build: configure
    set -euo pipefail
    # MSYS2 tar interprets D: as remote host; --force-local treats all as local
    TAR_FORCE_LOCAL=""
    case "$(uname -s)" in MSYS*|MINGW*|CYGWIN*) TAR_FORCE_LOCAL="--force-local";; esac
    # Extract package info from DESCRIPTION
    pkg=$(Rscript -e 'd <- read.dcf("rpkg/DESCRIPTION")[1,]; cat(d[["Package"]])')
    ver=$(Rscript -e 'd <- read.dcf("rpkg/DESCRIPTION")[1,]; cat(d[["Version"]])')
    # Build tarball
    R CMD build --compression=none rpkg
    # Determine tarball name (.tar or .tar.gz)
    tarball="$(pwd)/${pkg}_${ver}.tar"
    [[ -f "$tarball" ]] || tarball="${tarball}.gz"
    # Extract for inspection
    out_dir="rpkg_build/${pkg}_${ver}"
    mkdir -p "$out_dir"
    (cd "$out_dir" && tar $TAR_FORCE_LOCAL -xf "$tarball" --strip-components=1)
    echo "Extracted to: $out_dir"

# ============================================================================
# minirextendr R package development
# ============================================================================

# Generate documentation for minirextendr R package
minirextendr-document:
    Rscript -e 'devtools::document("minirextendr")'

# Run tests for minirextendr R package
[script("bash")]
minirextendr-test FILTER="":
    export MINIEXTENDR_LOCAL_PATH="$(pwd)"
    bash scripts/test-report.sh minirextendr Rscript scripts/r-test.R minirextendr "{{FILTER}}"

# Check minirextendr R package with devtools::check
minirextendr-check:
    MINIEXTENDR_LOCAL_PATH="$(pwd)" Rscript -e 'devtools::check("minirextendr", error_on = "error")'

# Install minirextendr R package with devtools::install
minirextendr-install:
    Rscript -e 'devtools::install("minirextendr")'

# Load minirextendr with devtools::load_all (for interactive development)
minirextendr-load:
    Rscript -e 'devtools::load_all("minirextendr")'

# Build minirextendr R package tarball
minirextendr-build:
    R CMD build --no-manual minirextendr

# Run R CMD check on minirextendr package
[script("bash")]
minirextendr-rcmdcheck:
    export MINIEXTENDR_LOCAL_PATH="$(pwd)"
    Rscript -e "rcmdcheck::rcmdcheck('minirextendr', args = c('--no-manual'), error_on = 'warning')"

# Test the CLI scaffold first, then the R scaffold and its installed exports
# (#757, #775), vendoring, existing Rust projects and native headers.
# MINIEXTENDR_RUN_E2E enables these tests on CI (#805). The standalone
# vendoring test fetches miniextendr main over the network. The native
# header tests need bindgen and Countr.
#
# The r-roundtrip-e2e job runs weekly, on dispatch or with the run-e2e label.
[script("bash")]
minirextendr-roundtrip: cli-scaffold-test
    export MINIEXTENDR_LOCAL_PATH="$(pwd)"
    export MINIEXTENDR_RUN_E2E=1
    bash scripts/test-report.sh minirextendr Rscript scripts/r-test.R minirextendr 'templates|scaffold-smoke|monorepo-existing|use-native'

# Full development cycle for minirextendr: document, test, check
minirextendr-dev: minirextendr-document minirextendr-test minirextendr-check

# ============================================================================
# Cross-package trait dispatch testing (tests/cross-package)
# ============================================================================

[group("cross-package")]
cross-document:
    cd tests/cross-package && just document-all

[group("cross-package")]
cross-configure:
    cd tests/cross-package && just configure-all

alias cross-build := cross-install
[group("cross-package")]
cross-install:
    cd tests/cross-package && just install-all

[group("cross-package")]
cross-test:
    cd tests/cross-package && just test-all

[group("cross-package")]
cross-clean:
    cd tests/cross-package && just clean

[group("cross-package")]
cross-dev:
    cd tests/cross-package && just dev

# ============================================================================
# Showcase package (examples/pigworld)
# ============================================================================
#
# The package of the site's Full Project Tutorial. Its recipes call the
# minirextendr functions the tutorial teaches, from this checkout's sources.
# Its committed Cargo.lock has no `source` for the framework crates, which is
# what a build in this repository writes, so these recipes leave it unchanged.

[doc("Regenerate pigworld's wrappers, NAMESPACE and help pages, then install it")]
[group("showcase")]
showcase-build:
    Rscript -e 'devtools::load_all("minirextendr", quiet = TRUE); miniextendr_build("examples/pigworld")'

[doc("Build pigworld and run its tests")]
[group("showcase")]
showcase-test: showcase-build
    @bash scripts/test-report.sh pigworld Rscript scripts/r-test.R examples/pigworld

# The check directory is inside this checkout, so configure in the unpacked
# tarball finds the framework crates here instead of fetching them.
[doc("Build pigworld's tarball and run R CMD check --as-cran on it")]
[group("showcase")]
showcase-check: showcase-build
    Rscript -e 'devtools::check("examples/pigworld", document = FALSE, manual = FALSE, error_on = "note", check_dir = "{{check_output_dir}}")'

# The package started as a minirextendr scaffold, and this is what a package
# author runs to update one. Commit first: it refuses to overwrite scaffold
# files with uncommitted changes.
[doc("Bring pigworld's scaffold files in line with the templates")]
[group("showcase")]
showcase-upgrade:
    Rscript -e 'devtools::load_all("minirextendr", quiet = TRUE); upgrade_miniextendr_package("examples/pigworld", configure_ac = TRUE)'

[doc("Remove pigworld's build output")]
[group("showcase")]
showcase-clean:
    cd examples/pigworld && ./cleanup

# ============================================================================
# Templates / drift check
# ============================================================================
#
# Pattern:
# - upstream snapshot   : built from sources within this repo (see templates-sources)
# - inst/templates/**   : your edited copies
# - patches/templates.patch : the *approved* delta
#
# Workflow:
#   just templates-check         # fails if inst/templates drift beyond approved patch
#   just templates-approve       # accept current delta as approved (regen patch)

local_root  := "minirextendr/inst/templates"
patch_file  := "patches/templates.patch"

# Discover shared package files and tools from the two scaffold layouts.
[script("bash")]
templates-sources:
    exec python3 scripts/template-sources.py

# Update both layouts from the package sources and their approved differences.
templates-sync: (_templates-render "sync")

# Internal helper: populate an upstream snapshot into DEST.
# The snapshot is a tree laid out to match inst/templates.
[script("bash")]
_templates-upstream-populate dest:
    set -euo pipefail

    dest="{{dest}}"
    mkdir -p "$dest"

    manifest="$(just --quiet templates-sources)"

    add() {
      local rel="$1" src="$2" dst="$dest/$rel"
      if [[ "$rel" == */ ]]; then
        mkdir -p "$dst"
        rsync -a "$src" "$dst"
      else
        mkdir -p "$(dirname "$dst")"
        cp -a "$src" "$dst"
      fi
    }

    while IFS=$'\t' read -r rel src; do
      [[ -z "${rel:-}" ]] && continue

      rel="$(printf '%s' "$rel" | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//')"
      src="$(printf '%s' "$src" | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//')"

      [[ -z "$rel" ]] && continue
      [[ "$rel" == \#* ]] && continue

      if [[ -z "$src" ]]; then
        echo "_templates-upstream-populate: missing source path for rel='$rel'" >&2
        exit 2
      fi
      if [[ ! -e "$src" ]]; then
        echo "_templates-upstream-populate: source not found: $src (for rel='$rel')" >&2
        exit 2
      fi

      # Disallow absolute paths to keep this repo-portable
      if [[ "$src" = /* ]]; then
        echo "_templates-upstream-populate: absolute paths are not allowed (got: $src)" >&2
        exit 2
      fi

      add "$rel" "$src"
    done <<<"$manifest"

# Audit the end-user Claude skill set (minirextendr/inst/claude/skills/)
# against a freshly scaffolded package: cited paths must exist in the scaffold
# layout; cited symbols must exist in this repo's sources. Installs
# minirextendr into a temp library (pure R, no compile), scaffolds a throwaway
# package, then runs scripts/skill-freshness-audit.sh --user-layout on it.
# Requires minirextendr's Imports (cli, fs, usethis) plus cargo on PATH.
[doc("Audit the end-user Claude skills against a freshly scaffolded package")]
[script("bash")]
user-skills-check:
    set -euo pipefail
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT
    mkdir -p "$tmp/lib"
    R CMD INSTALL --no-multiarch --library="$tmp/lib" minirextendr >/dev/null 2>&1
    # Prepend the temp lib INSIDE the R session, not via R_LIBS: rv's
    # .Rprofile activation replaces .libPaths() wholesale (activate.R uses
    # `.libPaths(rv_lib, include.site = FALSE)`), which silently dropped an
    # R_LIBS entry in any rv-activated checkout — the recipe then failed with
    # "there is no package called 'minirextendr'". The prepend runs after
    # .Rprofile, so it works both locally (rv lib supplies cli/fs/usethis)
    # and in CI (no rv activation; default libs supply them).
    Rscript -e ".libPaths(c('$tmp/lib', .libPaths())); minirextendr::create_miniextendr_package(file.path('$tmp', 'skillcheck.pkg'), open = FALSE)"
    bash scripts/skill-freshness-audit.sh --user-layout "$tmp/skillcheck.pkg"

# Accept the current delta as approved by regenerating patches/templates.patch
# (Builds an upstream snapshot from templates-sources before diffing.)
[doc("Approve the rpkg -> templates delta by regenerating patches/templates.patch")]
[script("bash")]
templates-approve:
    set -euo pipefail

    patch_dir="$(dirname "{{patch_file}}")"
    mkdir -p "$patch_dir"
    tmp="$(mktemp -d "$patch_dir/.templates-XXXXXXXX")"
    trap 'rm -rf "$tmp"' EXIT
    mkdir -p "$tmp/a" "$tmp/b"

    just _templates-upstream-populate "$tmp/a"

    # Populate b/ with template versions of same files (not entire template dir)
    manifest="$(just --quiet templates-sources)"
    while IFS=$'\t' read -r rel src; do
      [[ -z "${rel:-}" ]] && continue
      rel="$(printf '%s' "$rel" | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//')"
      [[ -z "$rel" ]] && continue
      [[ "$rel" == \#* ]] && continue

      template_file="{{local_root}}/$rel"
      if [[ "$src" == rpkg/tools/*.R && ! -f "$template_file" ]]; then
        echo "Missing shared helper: $template_file. Run just templates-sync." >&2
        exit 1
      fi
      if [[ -e "$template_file" ]]; then
        mkdir -p "$(dirname "$tmp/b/$rel")"
        cp -a "$template_file" "$tmp/b/$rel"
      fi
    done <<<"$manifest"

    # diff exits 1 when differences exist; that's expected here.
    # -U2 = 2 context lines (default is 3)
    (
      cd "$tmp"
      diff -ruN -U2 a b || [[ $? -eq 1 ]]
    ) > "$tmp/delta"
    printf '%s\n' "$manifest" > "$tmp/sources"
    cmp -s "$tmp/sources" miniextendr-cli/template-sources.tsv || mv "$tmp/sources" miniextendr-cli/template-sources.tsv
    mv "$tmp/delta" "{{patch_file}}"
    echo "Wrote {{patch_file}}"

# Verify: upstream snapshot + approved patch == inst/templates
# - exits nonzero on drift
# - exits nonzero if the patch no longer applies cleanly
templates-check: (_templates-render "check")

[script("bash")]
_templates-render mode:
    set -euo pipefail

    test -f "{{patch_file}}"
    manifest="$(just --quiet templates-sources)"
    tmp="$(mktemp -d)"
    trap 'rm -rf "$tmp"' EXIT

    just _templates-upstream-populate "$tmp"

    # Apply approved delta (no-op if patch is empty)
    if [[ -s "{{patch_file}}" ]]; then
      patch -d "$tmp" -p1 --forward --batch < "{{patch_file}}" >/dev/null
    fi

    # Compare only files defined in templates-sources (not entire templates dir)
    tmp2="$(mktemp -d)"
    trap 'rm -rf "$tmp" "$tmp2"' EXIT

    while IFS=$'\t' read -r rel src; do
      [[ -z "${rel:-}" ]] && continue
      rel="$(printf '%s' "$rel" | sed -e 's/^[[:space:]]*//' -e 's/[[:space:]]*$//')"
      [[ -z "$rel" ]] && continue
      [[ "$rel" == \#* ]] && continue

      template_file="{{local_root}}/$rel"
      if [[ "{{mode}}" == sync ]]; then
        if [[ -f "$tmp/$rel" ]] && ! cmp -s "$tmp/$rel" "$template_file"; then
          mkdir -p "$(dirname "$template_file")"
          cp -p "$tmp/$rel" "$template_file"
        fi
      elif [[ -e "$template_file" ]]; then
        mkdir -p "$(dirname "$tmp2/$rel")"
        cp -a "$template_file" "$tmp2/$rel"
      fi
    done <<<"$manifest"

    # Keep the CLI's outside-checkout listing available without discovery tools.
    if [[ "{{mode}}" == sync ]]; then
      printf '%s\n' "$manifest" > "$tmp2/sources"
      cmp -s "$tmp2/sources" miniextendr-cli/template-sources.tsv || cp "$tmp2/sources" miniextendr-cli/template-sources.tsv
    else
      diff -ruN "$tmp" "$tmp2"
      diff -u miniextendr-cli/template-sources.tsv <(printf '%s\n' "$manifest")
    fi

# Check the CLAUDE.md <-> AGENTS.md sibling invariant (exits nonzero on violation)
agents-md-check:
    bash scripts/agents-md-check.sh

# Unit tests live in tests.rs files (`#[cfg(test)] mod tests;`), never inline,
# so path tools (tokei, rg, review diffs) tell them from library code. CI's
# Sync Checks runs this.
[doc("Fail on unit tests outside tests.rs files")]
inline-tests-check:
    python3 scripts/inline-tests-check.py

# Scans the R scripts and R Markdown files git tracks with attachment (from
# rv's library, so it runs from the repo root). Add a reported package with
# `rv add <pkg>`.
# Fail when a tracked R file uses a package rv.lock lacks (exits nonzero on a miss)
r-deps-check:
    Rscript scripts/r-deps-check.R

# Build artifacts: vendor tarballs, vendor/, target/, R CMD output and rpkg's
# generated files. Checks HEAD and, given a range such as origin/main..HEAD,
# every commit in it. CI's Generated Files Check runs this on each PR and push.
# Fail on committed build artifacts or files over 5 MiB (exits nonzero on a hit)
committed-artifacts-check range="":
    bash scripts/committed-artifacts-check.sh {{range}}

# Refresh the local, untracked GitHub issue cache. Pass an alternate output
# directory when refreshing the main checkout from an agent worktree.
[doc("Refresh the local, untracked GitHub issue cache")]
issues-refresh output_dir="ISSUES":
    bash scripts/refresh-issues-cache.sh "{{output_dir}}"

# Lines of code by kind: library, tests, test fixtures, benches, templates,
# tooling. Counts git-tracked files with tokei; the path rules per repository
# live in scripts/loc.py (PROFILES), and #[cfg(test)] items inside library
# code count as tests.
[doc("Count lines of code, split into library code, tests and the rest")]
loc:
    python3 scripts/loc.py

# The same count for miniextendr next to extendr and savvy, each cloned
# (shallow, default branch) into a temporary directory, so it needs network
# access. A file no rule in its repository's profile covers stops the report:
# add a rule to PROFILES.
[doc("Compare lines of code with extendr and savvy")]
loc-compare:
    python3 scripts/loc.py --compare

# Merge driver for regenerated files (scripts/merge-driver-regen.sh). The
# root .gitattributes routes rpkg/src/rust/Cargo.lock to `merge=mx-regen`;
# this recipe defines the driver in the repository config and, in the shared
# info/attributes, also routes the paths that the tracked attributes mark
# `-merge` (rpkg's NAMESPACE, man pages and configure,
# patches/templates.patch, and the NAMESPACE, R wrappers, man pages and
# configure of the cross-package test packages and of examples/pigworld).
# rpkg's R/*-wrappers.R is gitignored, so it never merges and is not routed.
# The tracked `-merge` stays for clones without the driver and for scaffolded
# packages, which inherit rpkg/.gitattributes. Both the config and
# info/attributes are shared by every worktree of this clone. Re-running
# replaces the managed block. It changes no rerere setting; it warns when
# rerere.enabled is true (#1896).
# Install the mx-regen merge driver for regenerated files (this clone and its worktrees)
[script("bash")]
merge-drivers-install:
    set -euo pipefail
    git config merge.mx-regen.name "keep the current side of a regenerated file (just regenerate-merged)"
    git config merge.mx-regen.driver "bash scripts/merge-driver-regen.sh %O %A %B %L %P %S %X %Y"
    attributes="$(git rev-parse --git-path info/attributes)"
    mkdir -p "$(dirname "$attributes")"
    touch "$attributes"
    kept="$(sed '/^# mx-regen: begin/,/^# mx-regen: end/d' "$attributes")"
    {
      if [ -n "$kept" ]; then printf '%s\n' "$kept"; fi
      echo "# mx-regen: begin (written by just merge-drivers-install)"
      echo "rpkg/NAMESPACE merge=mx-regen"
      echo "rpkg/man/*.Rd merge=mx-regen"
      echo "rpkg/configure merge=mx-regen"
      echo "patches/templates.patch merge=mx-regen"
      for pkg in tests/cross-package/producer.pkg tests/cross-package/consumer.pkg examples/pigworld; do
        echo "$pkg/NAMESPACE merge=mx-regen"
        echo "$pkg/R/*-wrappers.R merge=mx-regen"
        echo "$pkg/man/*.Rd merge=mx-regen"
        echo "$pkg/configure merge=mx-regen"
      done
      echo "# mx-regen: end"
    } > "$attributes"
    echo "mx-regen merge driver installed (git config + $attributes)."
    echo "After a merge or rebase that used it, run: just regenerate-merged"
    if [ "$(git config --bool rerere.enabled || true)" = true ]; then
      {
        echo "warning: rerere.enabled is true for this repository."
        echo "  A Cargo.lock conflict the driver can't resolve stops with markers; rerere records"
        echo "  your hand resolution and replays it when the same conflict comes back in a later"
        echo "  rebase, unreviewed (staged without stopping under rerere.autoupdate)."
        echo "  Git has no per-path switch. To turn it off for this clone and its worktrees:"
        echo "    git config --local rerere.enabled false"
      } >&2
    fi

# Rebuild the files the mx-regen merge driver kept unmerged. Reads the
# per-worktree list $(git rev-parse --git-dir)/mx-regenerate and clears it
# only when every regeneration step succeeded. The Cargo.lock re-stamp runs
# last because the rpkg install recipes restore the lock from the index.
# Regenerate the files listed by the mx-regen merge driver, then clear the list
[script("bash")]
regenerate-merged:
    set -euo pipefail
    list="$(git rev-parse --git-dir)/mx-regenerate"
    if [ ! -s "$list" ]; then
      echo "regenerate-merged: nothing to regenerate ($list is empty or absent)"
      exit 0
    fi
    rpkg_docs=0 configure=0 templates=0 lock=0 cross_docs=0 cross_configure=() showcase=0 unknown=()
    while IFS= read -r path; do
      case "$path" in
        rpkg/NAMESPACE | rpkg/man/*) rpkg_docs=1 ;;
        rpkg/configure) configure=1 ;;
        patches/templates.patch) templates=1 ;;
        tests/cross-package/*.pkg/NAMESPACE | tests/cross-package/*.pkg/R/*-wrappers.R | tests/cross-package/*.pkg/man/*.Rd) cross_docs=1 ;;
        tests/cross-package/*.pkg/configure) cross_configure+=("${path%/configure}") ;;
        examples/pigworld/NAMESPACE | examples/pigworld/R/*-wrappers.R | examples/pigworld/man/*.Rd | examples/pigworld/configure) showcase=1 ;;
        rpkg/src/rust/Cargo.lock) lock=1 ;;
        *) unknown+=("$path") ;;
      esac
    done < <(sort -u "$list")
    if [ "${#unknown[@]}" -gt 0 ]; then
      printf 'regenerate-merged: no regeneration step for: %s\n' "${unknown[@]}" >&2
      exit 1
    fi
    echo "regenerate-merged: regenerating:"
    sort -u "$list" | sed 's/^/  /'
    if [ "$rpkg_docs" = 1 ]; then
      # `just configure` also runs autoconf, which covers rpkg/configure.
      just gen-wrappers devtools-document
    elif [ "$configure" = 1 ]; then
      (cd rpkg && autoconf)
    fi
    if [ "$templates" = 1 ]; then
      just templates-approve
      just templates-check
    fi
    if [ "$cross_docs" = 1 ]; then
      # Both recipes run autoconf in each package, which covers configure.
      just cross-install
      just cross-document
    elif [ "${#cross_configure[@]}" -gt 0 ]; then
      for dir in "${cross_configure[@]}"; do
        (cd "$dir" && autoconf)
      done
    fi
    if [ "$showcase" = 1 ]; then
      just showcase-build
    fi
    if [ "$lock" = 1 ]; then
      just configure
      cargo revendor --manifest-path rpkg/src/rust/Cargo.toml --stamp-lock -v
      just lock-shape-check
    fi
    rm -f "$list"
    echo "regenerate-merged: done. Review, git add and commit:"
    git status --short

# Test the mx-regen merge driver and merge-drivers-install in scratch repositories
test-merge-drivers:
    bash tests/merge-driver-regen.sh

# Test the webR smoke's rerun-once-on-a-Rosetta-trap helper (no Docker needed)
test-webr-smoke-retry:
    bash tests/webr-smoke-retry-test.sh

# ==============================================================================
# Vendor sync check (ensure vendored crates match workspace)
# ==============================================================================
# After `just vendor`, rpkg/vendor/ should contain synced copies of workspace
# crates (miniextendr-api, miniextendr-macros, etc.) alongside external deps.
#
# This check verifies the vendored copies haven't drifted from the workspace.
# Run `just vendor` to refresh if this check fails.

# Check that vendored miniextendr crates match workspace sources
[script("bash")]
vendor-sync-check:
    set -euo pipefail

    vendor_dir="rpkg/vendor"
    drift_found=0

    if [[ ! -d "$vendor_dir" ]]; then
      echo "WARNING: $vendor_dir not present (run 'just configure' first) — nothing to check."
      exit 0
    fi

    for crate in miniextendr-api miniextendr-macros miniextendr-lint; do
      # Accept both flat (vendor/<name>/) and versioned (vendor/<name>-<version>/) layouts
      crate_dir=""
      if [[ -d "$vendor_dir/$crate" ]]; then
        crate_dir="$vendor_dir/$crate"
      else
        versioned=$(find "$vendor_dir" -maxdepth 1 -type d -name "${crate}-[0-9]*" | head -1)
        if [[ -n "$versioned" ]]; then
          crate_dir="$versioned"
        fi
      fi

      if [[ -z "$crate_dir" ]]; then
        echo "MISSING: $vendor_dir/$crate (or versioned) not found"
        drift_found=1
        continue
      fi

      # Compare src directories (the actual code)
      if ! diff -rq "$crate/src" "$crate_dir/src" >/dev/null 2>&1; then
        echo "DRIFT: $crate/src differs from $crate_dir/src"
        drift_found=1
      fi
    done

    if [[ $drift_found -eq 1 ]]; then
      echo ""
      echo "Vendored crates are missing or have drifted from workspace sources."
      echo "Run 'just vendor' to refresh vendored copies."
      exit 1
    else
      echo "Vendor sync check passed: all miniextendr crates match."
    fi

# Verify lint crate compiles against the current miniextendr-macros parser
lint-sync-check:
    cargo check --manifest-path=miniextendr-lint/Cargo.toml

# List help written in Rust that is missing from the generated wrappers; optionally save the report.
roxygen-inventory report="":
    Rscript --vanilla scripts/test-roxygen-inventory.R
    Rscript --vanilla scripts/roxygen-inventory.R {{if report == "" { "" } else { quote(report) }}}

# Verify the committed NAMESPACE / man are in sync with #[miniextendr] Rust source,
# and that the host wrapper-gen pass produces non-stub generated files.
#
# `R/miniextendr-wrappers.R` and `src/rust/wasm_registry.rs` are NOT tracked
# (gitignored, regenerated every install) so there is no committed copy to drift
# — we instead assert the install produced them non-empty / non-stub. NAMESPACE
# and man/ are still committed (and derive from the freshly-regenerated wrappers.R),
# so those are git-diffed. Catches the failure mode where a Rust-side edit ships
# without the corresponding regenerated NAMESPACE / man/ (see #602).
[doc("Check that the committed NAMESPACE and man/ match the Rust source")]
[script("bash", "scripts/with-rpkg-lock.sh", "bash")]
wrappers-sync-check: _assert-no-vendor-leak
    set -euo pipefail
    install_log="$(mktemp)"
    trap 'rm -f "$install_log"' EXIT

    # Capture the libs-only install for the macro warning check below.
    if ! just gen-wrappers >"$install_log" 2>&1; then
      cat "$install_log" >&2
      exit 1
    fi

    # Regression guard (2026-07-12 audit): the impl-method roxygen-tag deprecation
    # nudge (`miniextendr: @<tag> on impl block ...`, emitted by
    # miniextendr-macros/src/roxygen.rs) must not reappear from an rpkg fixture.
    # Scoped to our macro's unique prefix so upstream cargo/rustc future-incompat
    # noise (e.g. proc-macro-error2) can't flake this gate.
    # Cold-build gate: the nudge is a rustc deprecation warning emitted only when
    # the rpkg crate recompiles — a warm cargo cache skips rustc, but introducing a
    # tag IS a source change forcing recompile, and CI's rust-cache never restores the
    # rpkg crate itself (it prunes workspace members before saving).
    if grep -n 'miniextendr: @' "$install_log" >&2; then
      echo "" >&2
      echo "ERROR: impl-method roxygen-tag deprecation nudge fired during R CMD INSTALL (above)." >&2
      echo "Move each flagged @tag off the impl block onto its method (see rpkg/src/rust/impl_dots_tests.rs)." >&2
      exit 1
    fi

    # NAMESPACE / man derive from the freshly-regenerated wrappers.R — regenerate
    # and verify the committed copies match.
    Rscript -e 'devtools::document("rpkg")' >/dev/null

    Rscript scripts/check-roxygen.R

    if ! git diff --exit-code -- rpkg/NAMESPACE rpkg/man; then
      echo ""
      echo "Committed NAMESPACE / man drift from #[miniextendr] Rust source."
      echo "Run 'just gen-wrappers devtools-document' and commit the regenerated NAMESPACE + man/."
      exit 1
    fi

    # A nonempty snapshot can still lose entire archive members if the API
    # spans multiple codegen units. Check all three durable range readers (#1554, #2843).
    for class in Range_i32 Range_i64 Range_f64; do
      if ! grep -Fq "::__mx_altrep_reg_builtin_${class}," rpkg/src/rust/wasm_registry.rs; then
        echo "Missing native ALTREP registration for $class. Check miniextendr-api codegen-units." >&2
        exit 1
      fi
    done

    if grep -F '::__mx_altrep_reg_builtin_' rpkg/src/rust/wasm_registry.rs | grep -vF '::__mx_altrep_reg_builtin_Range_'; then
      echo "A built-in value class registered eagerly instead of on first use (#2843)." >&2
      exit 1
    fi

    echo "Wrappers sync check passed."

# Show diff between workspace and vendored crates
[script("bash")]
vendor-sync-diff:
    set -euo pipefail

    vendor_dir="rpkg/vendor"

    for crate in miniextendr-api miniextendr-macros miniextendr-lint; do
      # Accept both flat (vendor/<name>/) and versioned (vendor/<name>-<version>/) layouts
      crate_dir=""
      if [[ -d "$vendor_dir/$crate" ]]; then
        crate_dir="$vendor_dir/$crate"
      else
        versioned=$(find "$vendor_dir" -maxdepth 1 -type d -name "${crate}-[0-9]*" | head -1)
        if [[ -n "$versioned" ]]; then
          crate_dir="$versioned"
        fi
      fi

      if [[ -n "$crate_dir" ]]; then
        echo "=== $crate ==="
        diff -ruN "$crate/src" "$crate_dir/src" || true
        echo ""
      fi
    done

# Check that rpkg/src/rust/Cargo.lock is in tarball-shape.
#
# Tarball-shape (post-#408):
#   - miniextendr-{api,lint,macros} have source = "git+https://github.com/A2-ai/miniextendr#<sha>"
#     (not path+, not missing entirely).
#   - no [[patch.unused]] blocks (signals a wider [patch.crates-io] than
#     the manifest needs; produces spurious commit-time diff).
#
# checksum = "..." lines are ALLOWED (cargo-revendor writes valid
# .cargo-checksum.json files whose `package` field matches them).
[script("bash")]
lock-shape-check:
    set -euo pipefail
    lock=rpkg/src/rust/Cargo.lock
    if [ ! -f "$lock" ]; then
        echo "lock-shape-check: $lock not found — skipping"
        exit 0
    fi
    bad=0
    for crate in miniextendr-api miniextendr-lint miniextendr-macros; do
        if ! grep -A 3 "^name = \"$crate\"$" "$lock" \
                | grep -q '^source = "git+https://github\.com/A2-ai/miniextendr'; then
            echo "lock-shape-check: $lock — $crate missing canonical git+url source" >&2
            bad=1
        fi
    done
    if grep -qE '^\[\[patch\.unused\]\]' "$lock"; then
        echo "lock-shape-check: $lock has [[patch.unused]] blocks (narrow [patch.crates-io])" >&2
        bad=1
    fi
    if [ $bad -eq 1 ]; then
        echo "  Run: just cargo-lock-restore    # discard unstaged edits, restore from index" >&2
        echo "    or just vendor                # regenerate canonical shape" >&2
        exit 1
    fi
    echo "lock-shape-check: OK"

# ============================================================================
# mx CLI (miniextendr-cli)
# ============================================================================

# Build the miniextendr CLI binary (with dev commands)
cli-build *cargo_flags:
    cargo build -p miniextendr-cli --features dev {{cargo_flags}}

# Exercise the compiled CLI's embedded templates in the weekly / run-e2e job (#1359).
[doc("Create, build and load a package with the freshly built miniextendr CLI")]
cli-scaffold-test: (cli-build "--locked" "--target-dir" "target")
    MINIEXTENDR_CLI="{{justfile_directory()}}/target/debug/miniextendr{{ if os() == "windows" { ".exe" } else { "" } }}" \
    MINIEXTENDR_RUN_E2E=1 just minirextendr-test '^cli-scaffold$'

# Install the miniextendr CLI binary (with dev commands)
cli-install *cargo_flags:
    cargo install --path miniextendr-cli --features dev {{cargo_flags}}

# ============================================================================
# cargo-revendor (standalone workspace, not part of miniextendr workspace)
# ============================================================================

# Install cargo-revendor
revendor-install:
    cargo install --path cargo-revendor

# Build cargo-revendor (without installing)
revendor-build *cargo_flags:
    cargo build --manifest-path cargo-revendor/Cargo.toml {{cargo_flags}}

# Clean build cargo-revendor with timing analysis
revendor-timings:
    #!/usr/bin/env bash
    set -euo pipefail
    echo "Cleaning..."
    cargo clean --manifest-path cargo-revendor/Cargo.toml
    echo "Building with --timings..."
    cargo build --manifest-path cargo-revendor/Cargo.toml --timings
    target="$(cargo metadata --manifest-path cargo-revendor/Cargo.toml --format-version 1 --no-deps | python3 -c 'import json, sys; print(json.load(sys.stdin)["target_directory"])')"
    echo ""
    python3 -c "
    import re, json, sys
    html = open(sys.argv[1]).read()
    m = re.search(r'UNIT_DATA\s*=\s*(\[.+?\]);\s', html, re.DOTALL)
    if not m:
        print('Could not parse timing data')
        exit()
    data = json.loads(m.group(1))
    data.sort(key=lambda x: x.get('duration', 0), reverse=True)
    total = sum(d.get('duration', 0) for d in data)
    print(f'Compile units: {len(data)}')
    print(f'Total CPU time: {total:.1f}s')
    print()
    print(f'{\"TIME\":>6}  CRATE')
    print('-' * 50)
    for d in data[:15]:
        print(f'  {d.get(\"duration\", 0):5.1f}s  {d.get(\"name\", \"?\")} {d.get(\"version\", \"\")}')
    " "$target/cargo-timings/cargo-timing.html"

# Run cargo-revendor tests (offline only)
revendor-test:
    cargo test --manifest-path cargo-revendor/Cargo.toml

# Run cargo-revendor tests (including network tests)
revendor-test-all:
    cargo test --manifest-path cargo-revendor/Cargo.toml -- --include-ignored --test-threads=1

# ── Native R package bindgen corpus ─────────────────────────────────────────

# Run bindgen corpus test (C-only mode, ~69 packages)
bindgen-corpus:
    bash dev/run_bindgen_corpus.sh

# Run bindgen corpus test (C + C++ mode, ~308 packages)
bindgen-corpus-v3:
    bash dev/run_bindgen_corpus_v3.sh

# Add all CRAN corpus packages (with inst/include) to rv, excluding Rcpp/cpp11 ecosystem
bindgen-corpus-add-packages:
    #!/usr/bin/env bash
    set -euo pipefail
    PKGS=$(awk -F',' 'NR==1{for(i=1;i<=NF;i++){gsub(/"/,"",$i);if($i=="excluded_rcpp_ecosystem")col=i}} NR>1{gsub(/"/,"",$col);gsub(/"/,"",$1);if($col=="FALSE")print $1}' dev/cran_native_packages_full.csv | tr '\n' ' ')
    echo "Adding $(echo $PKGS | wc -w | tr -d ' ') packages to rv..."
    rv add --no-sync $PKGS
    echo "Run 'rv sync' to install them."

# Remove all CRAN corpus packages from rv (keeps core dev deps)
bindgen-corpus-remove-packages:
    #!/usr/bin/env bash
    set -euo pipefail
    PKGS=$(awk -F',' 'NR==1{for(i=1;i<=NF;i++){gsub(/"/,"",$i);if($i=="excluded_rcpp_ecosystem")col=i}} NR>1{gsub(/"/,"",$col);gsub(/"/,"",$1);if($col=="FALSE")print $1}' dev/cran_native_packages_full.csv | tr '\n' ' ')
    echo "Removing $(echo $PKGS | wc -w | tr -d ' ') corpus packages from rv..."
    rv remove --no-sync $PKGS
    echo "Run 'rv sync' to clean the library."

# ── Documentation site ──────────────────────────────────────────────────────

# Regenerate the LLM-ready Rust API corpus from rustdoc JSON into
# rust-llm-docs/generated/ (gitignored, regenerated on demand).
[doc("Regenerate the LLM-ready Rust API corpus in rust-llm-docs/generated/")]
llm-docs toolchain="nightly":
    bash rust-llm-docs/generate-miniextendr-docs.sh "{{toolchain}}"

[doc("Document and compare selected optional dependencies with miniextendr-api")]
[positional-arguments]
llm-docs-audit +dependencies:
    docs="{{justfile_directory()}}/rust-llm-docs" && . "$docs/rustdoc-json.sh" && python3 "$docs/rustdoc_audit.py" "$@"

# Test the renderer, then regenerate the corpus. The regeneration fails on any
# rustdoc item kind the renderer does not cover (rustdoc_megadoc.py).
[doc("Test the LLM docs renderer, then regenerate the corpus")]
[script("bash")]
llm-docs-check toolchain="nightly":
    set -euo pipefail
    python3 -m unittest discover -s rust-llm-docs -p 'test_*.py'
    just llm-docs "{{toolchain}}"

# Every type miniextendr defines or converts, color-coded by how it behaves
# (argument / return / Option-Vec / coerce / serde / ALTREP / class, macro
# awareness, docs and test coverage). Writes type-matrix.{json,html,pdf} and
# type-matrix-<page>.svg to rust-llm-docs/generated/ (gitignored). Needs typst.
[doc("Build the type matrix (JSON, HTML, SVG, PDF) in rust-llm-docs/generated/")]
type-matrix toolchain="nightly":
    bash rust-llm-docs/generate-type-matrix.sh "{{toolchain}}"

# Regenerate site/content/manual/ from docs/.
# Run before site-build or site-serve when previewing doc changes locally.
# CI runs docs-to-site.sh automatically before each deploy.
site-docs:
    bash scripts/docs-to-site.sh

# Build Zola site (output in site/public/). Run `just site-docs` first if docs or plans changed.
site-build:
    cd site && zola build

# Local preview server (http://127.0.0.1:1111). Run `just site-docs` first if docs or plans changed.
site-serve:
    cd site && zola serve

# Regenerate the manual and verify Zola's link checker is clean. Gates CI
# (the Docs Link Check job) — run this after any docs/*.md heading or link
# edit. `site/config.toml` sets `internal_level = "error"` (a broken internal
# anchor fails the build) and `external_level = "warn"` (external URLs are
# warn-only — CI runners get bot-blocked by some hosts, so external liveness
# is a quarterly-audit concern, not enforced here).
[doc("Regenerate the manual, check the tutorial's snippets and Zola's links")]
site-check: site-docs tutorial-check
    cd site && zola check

# The full-project tutorial quotes examples/pigworld line for line. A block
# names its file in a comment before the fence; see scripts/tutorial-check.py.
# Compare the full-project tutorial's snippets with examples/pigworld (exits nonzero on a difference)
tutorial-check:
    python3 scripts/tutorial-check.py

# `cargo check` the Rust blocks marked `<!-- docs-examples-check -->` in
# docs/*.md and the end-user skills (or in the given files), against this
# checkout's miniextendr-api. Needs R, like any miniextendr-api build. Gates CI
# (the Docs Examples Check job). See scripts/docs-examples-check.sh.
# Fail when a marked example does not compile (exits nonzero)
docs-examples-check *files:
    bash scripts/docs-examples-check.sh {{files}}

# Export the committed package without inheriting the development checkout's
# patches or requiring the release commit to contain its own hash (#1079).
[doc("Export standalone rpkg sources pinned to a published tag or commit")]
[positional-arguments]
[script("bash")]
standalone-rpkg revision destination:
    set -euo pipefail
    rev=$(git rev-parse --verify --end-of-options "$1^{commit}")
    dest=$2
    mkdir -- "$dest"
    git archive "$rev:rpkg" | tar -xf - -C "$dest"
    (
        cd "$dest/src/rust"
        # Pin the two direct dependencies. Cargo resolves macros through api.
        awk -v rev="$rev" '
            /^miniextendr-(api|lint) *= *\{ *git = "[^"]+" *\}$/ {
                sub(/ *\}$/, ", rev = \"" rev "\" }")
            }
            { print }
        ' Cargo.toml > Cargo.toml.pinned
        if [[ $(grep -Fc "rev = \"$rev\"" Cargo.toml.pinned) != 2 ]]; then
            echo "Expected two bare framework Git dependencies in rpkg/src/rust/Cargo.toml" >&2
            exit 1
        fi
        mv Cargo.toml.pinned Cargo.toml
        cargo update --workspace
        if [[ $(grep -Fc "?rev=$rev#$rev\"" Cargo.lock) != 3 ]]; then
            echo "Expected api, macros and lint from $rev in the standalone lock" >&2
            exit 1
        fi
    )
    echo "Exported $dest at $rev"

test-standalone-rpkg:
    bash tests/standalone-rpkg.sh

# Bump version across all Cargo.toml and DESCRIPTION files.
bump-version version:
    bash scripts/bump-version.sh {{version}}

# ── Local webR/wasm dev container ────────────────────────────────────────────
#
# `Dockerfile.webr` inherits the webR base via ghcr.io/a2-ai/webr-mirror
# (digest-pinned, identical bytes to upstream — see .github/workflows/mirror-webr.yml)
# and layers `just`, `autoconf`, dev tools. See the Dockerfile header for
# what's already in the base. Use this when reproducing webR/wasm32 build
# issues locally.

docker_webr_image := "miniextendr-webr-dev:latest"

# Build the local webR dev image. Re-run when Dockerfile.webr changes.
docker-webr-build *args:
    docker build -f Dockerfile.webr {{args}} -t {{docker_webr_image}} .

# Drop into an interactive shell in the webR dev container with this repo
# bind-mounted at /work. From inside, run `just configure / rcmdinstall /
# devtools-test` etc. as if on Linux. The container is amd64-only (webR
# upstream); on Apple Silicon Docker runs it under Rosetta, which is slower and
# can kill node with SIGTRAP (docs/WEBR.md, "Rosetta: node traps on Apple
# Silicon").
docker-webr-shell:
    docker run --rm -it \
        -v "{{justfile_directory()}}:/work" \
        -w /work \
        {{docker_webr_image}} bash

# Non-interactive: run an arbitrary command inside the container with the
# repo mounted. e.g. `just docker-webr-run "cargo check --target wasm32-unknown-emscripten -p miniextendr-api"`.
[doc("Run a command inside the webR container with the repo mounted")]
docker-webr-run *cmd:
    docker run --rm \
        -v "{{justfile_directory()}}:/work" \
        -w /work \
        {{docker_webr_image}} bash -c "{{cmd}}"

# Smoke-test the wasm32 build path inside the container. Checks
# `miniextendr-api` (no git deps, so works directly). For an rpkg-side
# wasm32 check, drop into a shell with `just docker-webr-shell` and run
# `bash ./rpkg/configure && cd rpkg/src/rust && cargo check --target
# wasm32-unknown-emscripten` — `configure` writes the right `[patch."git+url"]`
# overrides into `.cargo/config.toml` for the workspace siblings.
[doc("Smoke-test the wasm32 build of miniextendr-api inside the webR container")]
docker-webr-test: docker-webr-build
    just docker_webr_image={{docker_webr_image}} docker-webr-run "cargo check --target wasm32-unknown-emscripten -p miniextendr-api"

# Run the webR/wasm32 smoke test for rpkg.
# Builds rpkg as a wasm32 side-module inside the dev container and loads it
# in a webR Node session via the canonical runner
# tests/webr-node-smoke/smoke.mjs, plus an informational testthat pass
# (#1255; counts reported, test failures never gate — disable with
# SMOKE_TESTTHAT=0; restrict the test files with SMOKE_TESTTHAT_FILTER=<regex>,
# #1784).
docker-webr-smoke *args: docker-webr-build
    WEBR_IMAGE={{docker_webr_image}} bash tests/webr-smoke.sh {{args}}

# ── arm64-native webR dev container (#788) ───────────────────────────────────
#
# Validated on Apple Silicon in #1254 (image build and full smoke). See the
# validation checklist in docs/WEBR.md.
#
# `Dockerfile.webr-arm64` builds natively on an arm64 host (Apple Silicon) from
# prebuilt parts — emscripten/emsdk:5.0.7-arm64 (matches the wasm R's emcc ABI)
# + native arm64 Rust/R, with the portable wasm sysroot COPY'd out of the amd64
# mirror. No qemu, no source emcc/flang/R→wasm build. Contrast docker-webr-*
# above, which runs the amd64 image under Rosetta.

docker_webr_arm64_image := "miniextendr-webr-dev-arm64:latest"

# Build the arm64-native webR dev image. Re-run when Dockerfile.webr-arm64
# changes. Must run on an arm64 host (the emsdk base + native toolchain are
# arm64); the donor stage is pinned `--platform=linux/amd64` for the FS copy.
[doc("Build the arm64-native webR dev image")]
docker-webr-arm64-build *args:
    docker build -f Dockerfile.webr-arm64 {{args}} -t {{docker_webr_arm64_image}} .

# Interactive shell in the arm64 dev container, repo bind-mounted at /work.
docker-webr-arm64-shell: docker-webr-arm64-build
    docker run --rm -it \
        -v "{{justfile_directory()}}:/work" \
        -w /work \
        {{docker_webr_arm64_image}} bash

[doc("Run a command inside the arm64 webR container with the repo mounted")]
docker-webr-arm64-run *cmd: docker-webr-arm64-build
    docker run --rm \
        -v "{{justfile_directory()}}:/work" \
        -w /work \
        {{docker_webr_arm64_image}} bash -c "{{cmd}}"

# arm64-native end-to-end smoke. Same three-phase flow as docker-webr-smoke but
# against the arm64 image (WEBR_ARM64=1 selects the native-R orchestration +
# arm64 image inside tests/webr-smoke.sh).
[doc("Run the arm64-native end-to-end webR smoke")]
docker-webr-arm64-smoke *args: docker-webr-arm64-build
    WEBR_ARM64=1 WEBR_IMAGE={{docker_webr_arm64_image}} bash tests/webr-smoke.sh {{args}}
