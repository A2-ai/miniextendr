#!/usr/bin/env bash
# Real locked Git dependencies, no registry, network, shared cache or compilation.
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
export TMPDIR="$tmp"
export CARGO_HOME="$tmp/cargo" CARGO_TARGET_DIR="$tmp/target" RUSTC_WRAPPER=""
export GIT_CONFIG_GLOBAL="$tmp/gitconfig" GIT_CONFIG_NOSYSTEM=1 GIT_ALLOW_PROTOCOL=file
export CARGO_NET_GIT_FETCH_WITH_CLI=true
git config --file "$GIT_CONFIG_GLOBAL" user.name "Context fixture"
git config --file "$GIT_CONFIG_GLOBAL" user.email "fixture@example.invalid"
dep="$tmp/upstream"
repo="$tmp/checkout with spaces"
git init -q "$dep"
git init -q "$repo"
cp justfile .gitignore "$repo/"
mkdir "$repo/scripts"
cp scripts/committed-artifacts-check.sh "$repo/scripts/"

crate() {
    local dir=$1 name=$2 url=$3
    mkdir -p "$dir/src"
    touch "$dir/src/lib.rs"
    cat > "$dir/Cargo.toml" <<EOF
[package]
name = "$name"
version = "1.0.0"
edition = "2021"
EOF
    if [[ -n "$url" ]]; then printf 'repository = "%s"\n' "$url" >> "$dir/Cargo.toml"; fi
}

crate "$dep/one" one https://github.com/Owner/Crates.git/
crate "$dep/two" two https://github.com/owner/crates
crate "$dep/shared" shared https://git.example.test/Team/Example.git
crate "$dep/absent" absent ""
crate "$dep/invalid" invalid https://user@example.test/owner/private
crate "$dep/outside" outside https://example.test/../outside
crate "$dep/local" local-only file:///example
echo '// locked revision' > "$dep/one/src/lib.rs"
git -C "$dep" add .
git -C "$dep" commit -qm "Locked dependency sources"

cd "$repo"
bridge=rpkg/src/rust
crate . example ""
crate "$bridge" bridge ""
cat >> Cargo.toml <<EOF
[workspace]
exclude = ["rpkg/src/rust"]
[dependencies]
one = { git = "file://$dep" }
shared = { git = "file://$dep" }
absent = { git = "file://$dep" }
EOF
cat >> "$bridge/Cargo.toml" <<EOF
[workspace]
[dependencies]
two = { git = "file://$dep", optional = true }
shared = { git = "file://$dep" }
invalid = { git = "file://$dep" }
outside = { git = "file://$dep" }
local-only = { git = "file://$dep" }
EOF
# Prime the empty Cargo cache from the local file URL before going offline.
CARGO_NET_OFFLINE=false cargo generate-lockfile --quiet
CARGO_NET_OFFLINE=false cargo generate-lockfile --quiet --manifest-path "$bridge/Cargo.toml"
export CARGO_NET_OFFLINE=true
cp Cargo.lock "$tmp/root.lock"
cp "$bridge/Cargo.lock" "$tmp/bridge.lock"
echo '// upstream revision' > "$dep/one/src/lib.rs"
git -C "$dep" commit -qam "Advance upstream after locking"

# Loading this override would change the locked graph. Neither recipe should.
mkdir -p "$bridge/.cargo"
printf '[patch."file://%s"]\ntwo = { path = "missing" }\n' "$dep" > "$bridge/.cargo/config.toml"
cp "$bridge/.cargo/config.toml" "$tmp/bridge.config"
git add .
git add -f "$bridge/Cargo.toml"
git commit -qm "Two locked workspaces"
just context-repo-urls
[[ ! -e vendor-crates ]]
jq -e '.packages | any(.name == "one")' vendor-repos/workspace.json >/dev/null
jq -e '.packages | any(.name == "two")' vendor-repos/bridge.json >/dev/null
jq -e 'length == 7 and all(.source != null)' vendor-repos/packages.json >/dev/null
jq -e 'map(.name) | sort == ["absent","invalid","local-only","outside"]' \
    vendor-repos/crates-without-repos.json >/dev/null
printf '%s\n' https://git.example.test/Team/Example https://github.com/owner/crates \
    | cmp - vendor-repos/repos.txt
cp vendor-repos/repos.txt "$tmp/urls"
just context-crates
[[ $(cat vendor-crates/.gitignore) == '*' && $(cat vendor-repos/.gitignore) == '*' ]]
for name in one two shared; do
    [[ -f "vendor-crates/$name-1.0.0/Cargo.toml" ]]
done

# Redirect both upstream URLs to local Git. The first is initially missing.
git config --file "$GIT_CONFIG_GLOBAL" "url.file://$tmp/unavailable.insteadOf" https://git.example.test/Team/Example
git config --file "$GIT_CONFIG_GLOBAL" "url.file://$dep.insteadOf" https://github.com/owner/crates
if just context-repos > "$tmp/missing.log" 2>&1; then
    echo "Expected a failed clone to fail the recipe" >&2
    exit 1
fi
clone=vendor-repos/github.com/owner/crates
[[ $(git -C "$clone" rev-parse --is-shallow-repository) == true ]]
grep -qx '// locked revision' vendor-crates/one-1.0.0/src/lib.rs
grep -qx '// upstream revision' "$clone/one/src/lib.rs"
printf 'local notes\n' > "$clone/notes"
git clone -q --local "$dep" "$tmp/unavailable"
just context-repos
[[ -d vendor-repos/git.example.test/Team/Example/.git ]]
grep -qx 'local notes' "$clone/notes"

# A URL beneath a symlink must never redirect output outside vendor-repos.
mv vendor-repos/git.example.test/Team "$tmp/save"
mkdir "$tmp/elsewhere"
ln -s "$tmp/elsewhere" vendor-repos/git.example.test/Team
if just context-repos > "$tmp/linked.log" 2>&1; then
    echo "Expected a linked destination to be rejected" >&2
    exit 1
fi
grep -q 'Refusing nested or linked destination' "$tmp/linked.log"
[[ ! -e "$tmp/elsewhere/Example" ]]
cmp Cargo.lock "$tmp/root.lock"
cmp "$bridge/Cargo.lock" "$tmp/bridge.lock"
cmp "$bridge/.cargo/config.toml" "$tmp/bridge.config"
[[ ! -e .cargo/config.toml && ! -e rpkg/vendor && ! -e rpkg/inst/vendor.tar.xz ]]
[[ -z $(git status --porcelain) ]]
for path in vendor-crates/one-1.0.0/Cargo.toml vendor-repos/repos.txt; do
    git add -f "$path"
    if bash scripts/committed-artifacts-check.sh --staged > "$tmp/artifacts.log" 2>&1; then
        echo "Expected the artifact check to reject $path" >&2
        exit 1
    fi
    grep -qF "$path" "$tmp/artifacts.log"
    git restore --staged "$path"
done

# Stale locks must stop either recipe, preserving both the locks and last index.
for manifest in Cargo.toml "$bridge/Cargo.toml"; do
    cp "$manifest" "$tmp/manifest"
    sed 's/^version = "1.0.0"/version = "2.0.0"/' "$tmp/manifest" > "$manifest"
    for recipe in context-crates context-repo-urls; do
        if just "$recipe" > "$tmp/locked.log" 2>&1; then
            echo "Expected $recipe to fail with a stale lock for $manifest" >&2
            exit 1
        fi
        grep -q -- '--locked' "$tmp/locked.log" || { cat "$tmp/locked.log" >&2; exit 1; }
        cmp Cargo.lock "$tmp/root.lock"
        cmp "$bridge/Cargo.lock" "$tmp/bridge.lock"
        cmp "$tmp/urls" vendor-repos/repos.txt
    done
    mv "$tmp/manifest" "$manifest"
done
# Force-adding a clone to the parent repository stages a gitlink.
git update-index --add --cacheinfo "160000,$(git -C "$clone" rev-parse HEAD),$clone"
git commit -qm "Accidentally commit a reference checkout"
if bash scripts/committed-artifacts-check.sh HEAD~1..HEAD > "$tmp/gitlink.log" 2>&1; then
    echo "Expected the artifact check to reject the cloned repository" >&2
    exit 1
fi
grep -qF "$clone  [HEAD]" "$tmp/gitlink.log"
grep -qF "$clone  [commit" "$tmp/gitlink.log"
echo "Locked dependency context checks passed"
