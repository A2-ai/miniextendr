#!/usr/bin/env bash
# Release recipes build from the development manifest and leave all five
# vendoring inputs as they found them, including a previous sealed archive.
set -euo pipefail

mx_root="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
cd "$mx_root"
mx_rust=rpkg/src/rust
mx_paths=("$mx_rust/Cargo.toml" "$mx_rust/Cargo.lock" "$mx_rust/.Cargo.toml.prefreeze" rpkg/inst/vendor.tar.xz rpkg/vendor)
# Keep originals on the same filesystem so moving even a large vendor tree
# is atomic. The fixed path also keeps two release jobs out of one worktree.
# The exported R tarball builder reserves the same directory. R CMD build
# excludes *.Rcheck, so the saved checkout inputs stay out of the tarball.
mx_save="$mx_root/rpkg/.miniextendr-release.Rcheck"
if ! mkdir "$mx_save"; then
    echo "Cannot start a release build. Check the build or saved inputs at $mx_save" >&2
    exit 1
fi

mx_started=false
mx_restore() {
    local status=$? path name
    trap - EXIT
    trap '' HUP INT TERM
    for path in "${mx_paths[@]}"; do
        name=${path##*/}
        if [[ -e "$mx_save/original/$name" || -L "$mx_save/original/$name" || $mx_started == true ]]; then
            if [[ -e "$path" || -L "$path" ]]; then
                if ! mv "$path" "$mx_save/build/$name"; then
                    echo "Cannot move release output $path. Original inputs retained at $mx_save" >&2
                    exit 1
                fi
            fi
            if [[ -e "$mx_save/original/$name" || -L "$mx_save/original/$name" ]]; then
                if ! mv "$mx_save/original/$name" "$path"; then
                    echo "Cannot restore $path. Original inputs retained at $mx_save" >&2
                    exit 1
                fi
            fi
        fi
    done
    # Nothing here is an original input anymore. Move temporary build output
    # out of the checkout even on hosts without a desktop trash utility.
    local discard
    discard="$(mktemp -d "${TMPDIR:-/tmp}/miniextendr-release.XXXXXX")" || exit 1
    mv "$mx_save" "$discard/inputs" || exit 1
    if command -v trash >/dev/null 2>&1; then
        trash "$discard" || echo "Release work files retained at $discard" >&2
    elif command -v gio >/dev/null 2>&1; then
        gio trash "$discard" || echo "Release work files retained at $discard" >&2
    else
        echo "Release work files retained at $discard" >&2
    fi
    exit "$status"
}
trap mx_restore EXIT
trap 'exit 129' HUP
trap 'exit 130' INT
trap 'exit 143' TERM
mkdir "$mx_save/original" "$mx_save/build"

# Read through any symlinks before moving them. Use the unfrozen manifest
# for a checkout that already holds a release build's path replacements.
mx_manifest="$mx_rust/Cargo.toml"
if [[ -f "$mx_rust/.Cargo.toml.prefreeze" ]]; then
    mx_manifest="$mx_rust/.Cargo.toml.prefreeze"
fi
cp -pL "$mx_manifest" "$mx_save/source.toml"
if [[ -f "$mx_rust/Cargo.lock" ]]; then
    cp -pL "$mx_rust/Cargo.lock" "$mx_save/source.lock"
fi
for path in "${mx_paths[@]}"; do
    if [[ -e "$path" || -L "$path" ]]; then
        mv "$path" "$mx_save/original/${path##*/}"
    fi
done
mx_started=true
mv "$mx_save/source.toml" "$mx_rust/Cargo.toml"
if [[ -f "$mx_save/source.lock" ]]; then
    mv "$mx_save/source.lock" "$mx_rust/Cargo.lock"
fi

export CARGO_PROFILE=release
"$@"
