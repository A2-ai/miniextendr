#!/bin/bash
# Minimal macOS counterexample: each module contributes only a linkme entry.
set -euo pipefail
: "${CARGO_TARGET_DIR:?Set a private absolute target directory for this experiment}"
mkdir -p "$CARGO_TARGET_DIR"
work=$(mktemp -d "$CARGO_TARGET_DIR/linkme-probe.XXXXXX")
echo "$work"
cd "$work"
cat >Cargo.toml <<'TOML'
[workspace]
[package]
name = "bridge"
version = "0.1.0"
edition = "2024"
[lib]
path = "lib.rs"
crate-type = ["staticlib"]
[dependencies]
linkme = "=0.3.36"
TOML
cat >lib.rs <<'RUST'
#[linkme::distributed_slice]
pub static ITEMS: [u32];
#[unsafe(no_mangle)]
pub extern "C" fn count_entries() -> usize { ITEMS.len() }
RUST
for i in {0..31}; do
    echo "mod m$i { #[linkme::distributed_slice(super::ITEMS)] static ITEM: u32 = $i; }" >> lib.rs
done
cat >check.c <<'C'
#include <stdio.h>
extern size_t count_entries(void);
int main(void) { printf("%zu\n", count_entries()); }
C
archive="$CARGO_TARGET_DIR/release/libbridge.a"
for units in 1 16; do
    cargo +nightly build -vvvv --offline --release --lib \
        --config "profile.release.package.bridge.codegen-units=$units" >"build-$units.log" 2>&1
    clang check.c "$archive" -Wl,-dead_strip -o "normal-$units"
    echo "$units units, normal: $(./normal-"$units")/32"
done
clang check.c -Wl,-force_load,"$archive" -Wl,-dead_strip -o forced
echo "16 units, forced: $(./forced)/32"
