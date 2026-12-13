#!/usr/bin/env bash
# Add the probe only to the fresh mxsmoke scaffold, before the native install
# writes its wasm_registry.rs snapshot (#1808).
set -euo pipefail

rust="$1/src/rust"
cat >> "$rust/Cargo.toml" <<'TOML'

[package.metadata.miniextendr]
conversion_error_class = ["mxsmoke_error_argument", "mxsmoke_error"]
TOML

cat >> "$rust/lib.rs" <<'RUST'

/// Exercise conversion errors raised by a Rust guard.
/// @param mode A string. Only "fast" is accepted.
/// @return The accepted mode.
#[miniextendr]
pub fn guarded_mode(mode: &str) -> String {
    miniextendr_api::unwind_protect::with_r_unwind_protect_or_raise(
        || {
            if mode != "fast" {
                miniextendr_api::arg_error!(param = "mode", "unsupported mode");
            }
            mode.to_string()
        },
        None,
    )
}
RUST
