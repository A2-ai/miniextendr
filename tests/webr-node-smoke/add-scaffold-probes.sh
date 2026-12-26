#!/usr/bin/env bash
# Add probes only to the fresh mxsmoke scaffold, before the native install
# writes its wasm_registry.rs snapshot (#1808, #1310).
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

/// Build an integer vector with the scaffold's built-in ALTREP class.
#[miniextendr]
pub fn probe_int_altrep() -> miniextendr_api::Altrep<Vec<i32>> {
    miniextendr_api::Altrep(vec![11, 22, 33])
}

/// Build a compact range whose reader must be registered by this package.
#[miniextendr]
pub fn probe_range_altrep() -> miniextendr_api::Altrep<std::ops::Range<i32>> {
    miniextendr_api::Altrep(11..14)
}

/// Test whether an ALTREP vector belongs to one of this package's probes.
/// @param x An ALTREP vector.
#[miniextendr]
pub fn is_mxsmoke_int_altrep(x: miniextendr_api::AltrepSexp) -> bool {
    use miniextendr_api::altrep::RegisterAltrep;
    let vector = Vec::<i32>::get_or_init_class();
    let range = std::ops::Range::<i32>::get_or_init_class();
    // SAFETY: the wrapper runs on R's main thread and keeps x live for the call.
    unsafe { vector.inherits(x.as_sexp()) || range.inherits(x.as_sexp()) }
}
RUST
