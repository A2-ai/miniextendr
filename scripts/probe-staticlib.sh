#!/bin/bash
# Experiment only. Run after RUST_TOOLCHAIN=+nightly just gen-wrappers.
set -euo pipefail
root=$(cd "$(dirname "$0")/.." && pwd)
cd "$root"
src=$root/rpkg/src
features=$(awk '/^CARGO_FEATURES_FLAG / { print $3 }' "$src/Makevars")
export R_HOME
R_HOME=$(R RHOME)
# Match the native Makevars branch so all the dependency artifacts stay fresh.
export RUSTFLAGS="-C link-arg=$src/cli_static_wrappers.o -C link-arg=$src/stub.o"
export RUSTC_WRAPPER=""
# Override only the bridge. Keep the API's built-in registrations together.
units=${1:-1}
if (($#)); then shift; fi
cd "$src/rust"
bash "$root/scripts/with-rpkg-lock.sh" cargo +nightly rustc -vvvv --offline \
    --lib --profile release "$features" --target-dir "$root/rpkg/rust-target" \
    --config "profile.release.package.miniextendr.codegen-units=$units" -- "$@" \
    -Ztime-passes -Zno-link -Zbinary-dep-depinfo -Clinker=/usr/bin/false
