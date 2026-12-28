//! The package and a dependency both contribute free functions. Check the
//! public collectors and the host-written wasm snapshot, not raw linkme slices.
use miniextendr_api::{miniextendr, registry, wasm_registry_writer};
use registry_fixture as _;
use std::ffi::CStr;

#[miniextendr(noexport)]
pub fn host_value() -> i32 {
    2
}

// A named C symbol suppresses the frame entry. Its name must not collide
// with a private static emitted inside the macro.
#[miniextendr(noexport, c_symbol = "FUNCTION")]
pub fn direct_only(x: i32) -> i32 {
    x
}

#[test]
fn discover_dependency_and_host_routines_once() {
    let mut native = Vec::new();
    for row in registry::call_defs() {
        assert!(row.fun.is_some());
        // SAFETY: the collector returns static C strings without a sentinel.
        let name = unsafe { CStr::from_ptr(row.name) }.to_str().unwrap();
        native.push((name, row.numArgs));
    }
    let wrappers = registry::collect_r_wrappers().join("\n");
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("wasm_registry.rs");
    wasm_registry_writer::write_wasm_registry_to_file(path.to_str().unwrap());
    let source = std::fs::read_to_string(path).unwrap();
    let mut wasm = Vec::new();
    for row in source.split("R_CallMethodDef {").skip(1) {
        let name = row
            .split_once("name: c\"")
            .unwrap()
            .1
            .split('"')
            .next()
            .unwrap();
        let arity = row
            .split_once("numArgs: ")
            .unwrap()
            .1
            .split(',')
            .next()
            .unwrap();
        wasm.push((name, arity.parse::<i32>().unwrap()));
    }
    native.sort_unstable();
    wasm.sort_unstable();
    assert_eq!(native, wasm);

    let mut expected = vec![
        ("C_host_host_value", 1),
        ("C_host__mx_frame_host_value", 1),
        ("C_registry_fixture_dependency_value", 2),
        ("C_registry_fixture__mx_frame_dependency_value", 1),
        ("FUNCTION", 2),
    ];
    let extra = cfg!(feature = "extra-routine");
    if extra {
        expected.extend([
            ("C_registry_fixture_gated_value", 1),
            ("C_registry_fixture__mx_frame_gated_value", 1),
        ]);
    }
    expected.sort_unstable();
    assert_eq!(native, expected);
    for (name, enabled) in [
        ("host_value", true),
        ("direct_only", true),
        ("dependency_value", true),
        ("gated_value", extra),
    ] {
        let header = format!("{name} <- function(");
        assert_eq!(
            wrappers.matches(&header).count(),
            usize::from(enabled),
            "{name}"
        );
    }
}
