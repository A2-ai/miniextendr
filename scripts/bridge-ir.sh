#!/bin/bash
# RUSTC_WORKSPACE_WRAPPER for the IR-only probe, not the timed builds.
# Replace Cargo's link request. Adding --emit=llvm-ir would emit both.
set -eu
case " $* " in
    *' --crate-type staticlib --emit=dep-info,link '*)
        exec "${@/--emit=dep-info,link/--emit=dep-info,llvm-ir}" -Cno-prepopulate-passes \
            -Zdump-mono-stats="$CARGO_MANIFEST_DIR/../../rust-target/mono" -Zdump-mono-stats-format=json ;;
    *) exec "$@" ;;
esac
