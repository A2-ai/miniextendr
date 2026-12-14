#!/usr/bin/env bash
# A local framework with a tag and a newer commit. No registry or network.
set -euo pipefail

tmp=$(mktemp -d)
cleanup() {
    if command -v trash >/dev/null 2>&1; then
        trash "$tmp"
    elif command -v gio >/dev/null 2>&1; then
        gio trash "$tmp"
    else
        echo "Test files retained at $tmp" >&2
    fi
}
trap cleanup EXIT
export CARGO_HOME="$tmp/cargo"
repo="$tmp/framework"
out="$tmp/release copy"
git init -q "$repo"
cp justfile "$repo/"
cd "$repo"
git config user.name "Release fixture"
git config user.email "fixture@example.invalid"

for crate in api macros lint; do
    mkdir -p "$crate/src"
    touch "$crate/src/lib.rs"
    cat > "$crate/Cargo.toml" <<EOF
[package]
name = "miniextendr-$crate"
version = "1.0.0"
edition = "2021"
EOF
done
cat >> api/Cargo.toml <<'EOF'
[dependencies]
miniextendr-macros = { path = "../macros" }
EOF
rust=rpkg/src/rust
mkdir -p "$rust/src"
touch "$rust/src/lib.rs"
cat > "$rust/Cargo.toml" <<EOF
[package]
name = "example"
version = "1.0.0"
edition = "2021"
[dependencies]
miniextendr-api = { git = "file://$repo" }
[build-dependencies]
miniextendr-lint = { git = "file://$repo" }
EOF
git add api lint macros rpkg
git commit -qm "Initial framework"
cargo generate-lockfile --manifest-path "$rust/Cargo.toml"
git add "$rust/Cargo.lock"
git commit -qm "Release with a stale lock"
git tag -a v1.0.0 -m "Annotated release"
rev=$(git rev-parse HEAD)
git commit -q --allow-empty -m "Later commit"
echo "dirty manifest" >> "$rust/Cargo.toml"
echo "dirty lock" >> "$rust/Cargo.lock"
git diff > "$tmp/before"
just standalone-rpkg v1.0.0 "$out"
git diff | cmp "$tmp/before" -
if just standalone-rpkg HEAD "$out"; then
    echo "Export overwrote an existing directory" >&2
    exit 1
fi

cd "$out/src/rust"
check_sources() {
    [[ $(grep -Fc "source = \"git+file://$repo?rev=$rev#$rev\"" Cargo.lock) == 3 ]]
    cargo tree --locked --offline
}
check_sources
mv Cargo.lock Cargo.lock.first
cargo generate-lockfile
check_sources
echo "Standalone rpkg retained the tag after lock regeneration"
