//! miniextendr-api's integration tests, linked into two test binaries: the
//! files named `dataframe_*`, `serde_*` and `trait_*` are modules of
//! `tests/codegen/main.rs`, every other file a module of this one. The tests of
//! one binary share one embedded R (`r_test_utils`) and one registry of
//! generated entries, as the functions of one R package do. A file that needs
//! a process of its own stays directly in `tests/` and is listed in `SEPARATE`
//! below, with the reason. Code that several binaries include lives in
//! `tests/common/`.
//!
//! On macOS a binary's `__eh_frame` must stay under 16 MB, or the linker
//! warns that it is too large to encode in the compact unwind table. When
//! that warning appears, give another file-name prefix a binary of its own:
//! a directory, a `main.rs`, and an entry in `GROUPS`.

// Generated code names the crate's `__MiniextendrInitMarker` at the root, and
// one binary takes one package init.
miniextendr_api::miniextendr_init!();

#[path = "../common/r_test_utils.rs"]
mod r_test_utils;
#[path = "../common/scripted_altrep.rs"]
mod scripted_altrep;

/// Exercise R's actual save and restore dispatch, not a Rust codec directly.
fn roundtrip(x: &miniextendr_api::OwnedProtect) -> miniextendr_api::OwnedProtect {
    use miniextendr_api::{OwnedProtect, SEXP, expression::RCall};
    // SAFETY: all callers run on R's thread. Drop the byte stream root before
    // protecting the result, with no intervening allocations on R's heap.
    unsafe {
        let bytes = OwnedProtect::new(
            RCall::new("serialize")
                .arg(x.get())
                .arg(SEXP::nil())
                .eval_base()
                .unwrap(),
        );
        let restored = RCall::new("unserialize")
            .arg(bytes.get())
            .eval_base()
            .unwrap();
        drop(bytes);
        OwnedProtect::new(restored)
    }
}

pub mod allocator;
pub mod altrep_arrays;
pub mod altrep_assignment;
pub mod altrep_buffer;
pub mod altrep_clamp;
pub mod altrep_cow_ownership;
pub mod altrep_deque;
pub mod altrep_extract;
pub mod altrep_from_data_matrix;
pub mod altrep_guards;
pub mod altrep_iterator_policy;
pub mod altrep_list_iterator;
pub mod altrep_missing_values;
pub mod altrep_native_logical;
pub mod altrep_optional;
pub mod altrep_region_fill;
pub mod altrep_reload;
pub mod altrep_shared_slices;
pub mod altrep_sparse_iter;
pub mod altrep_storage;
pub mod altrep_string_storage;
pub mod altrep_thread;
pub mod altrep_unsized;
pub mod arrow_lifetimes;
pub mod as_character;
pub mod as_integer;
pub mod as_numeric;
pub mod bytes;
pub mod character_only;
pub mod check_user_interrupt;
pub mod coerce;
pub mod computed_fields;
pub mod connection;
pub mod conversion_coverage;
pub mod converted_shapes;
pub mod either_borrow_preflight;
pub mod environment_handles;
pub mod external_slice;
pub mod externalptr;
pub mod externalptr_class_handle;
pub mod externalptr_init_unwind;
pub mod factor_containers;
pub mod factor_levels;
pub mod fixed_arrays;
pub mod fresh_storage;
pub mod from_r;
pub mod from_r_references;
pub mod from_r_strsxp_vecsxp_walks;
pub mod gc_protect;
pub mod indexmap;
pub mod into_r;
pub mod into_r_result;
pub mod is_na;
pub mod iterator_adapters;
pub mod iterator_reader;
pub mod iterator_states;
pub mod jiff;
pub mod json_object;
pub mod json_whole_numbers;
pub mod language_alloc;
pub mod lbfgsb;
pub mod list;
pub mod list_accumulator;
pub mod list_of_vectors;
pub mod macro_aliases;
pub mod mutable_list_borrows;
pub mod nalgebra_generic;
pub mod named_list_builder;
pub mod native_strings;
pub mod ndarray_all_types;
pub mod ndarray_generic;
pub mod ndarray_string;
pub mod nullable;
pub mod num_bigint;
pub mod numeric_vec_batching;
pub mod optim;
pub mod optional_inputs;
pub mod options;
pub mod ordered_float;
pub mod owned_str;
pub mod owner_projection;
pub mod pairlist_quosure;
pub mod prelude_methods;
pub mod preserved;
pub mod progress_bar;
pub mod protect_pool;
pub mod protected_strvec;
pub mod r_backed_storage;
pub mod r_eval;
pub mod raw_conversions;
pub mod rayon;
pub mod rcall_bound_args;
pub mod refcount_protect;
pub mod regex;
pub mod renv_bindings;
pub mod rmath;
pub mod rooted_cow;
pub mod rooted_lists;
pub mod rooted_native_refs;
pub mod rooted_strings;
pub mod roundtrip_properties;
pub mod rust_decimal;
pub mod session_scratch;
pub mod sexp_attributes;
pub mod sexp_default;
pub mod sidecar_pending_roots;
pub mod snapshot;
pub mod std_collections;
pub mod str_parse;
pub mod strict_containers;
pub mod string_encodings;
pub mod sys_utils;
pub mod time;
pub mod tinyvec;
pub mod tuple_borrow_preflight;
pub mod tuple_into_r;
pub mod tuple_traits;
pub mod unrepresentable_sizes;
pub mod uuid;
pub mod vctrs_attributes;
pub mod vecdeque;
pub mod wrapper_markers;

/// The test binaries made of modules, and the file-name prefixes each takes.
/// `it` takes every file no other binary claims.
const GROUPS: &[(&str, &[&str])] = &[
    ("codegen", &["dataframe_", "serde_", "trait_"]),
    ("it", &[]),
];

/// The files that stay test binaries of their own, and why.
const SEPARATE: &[(&str, &str)] = &[
    (
        "blas_lapack",
        "runs alone under `--features blas-lapack`, which links R's BLAS and LAPACK",
    ),
    ("engine_options", "starts R itself, in interactive mode"),
    (
        "class_references",
        "a package of its own: checks the wrapper writer's verdict on its registry",
    ),
    (
        "log_install",
        "installs a `log` logger of its own, which a process can do once",
    ),
    ("ppsize_limit", "starts R with `--max-ppsize=10000`"),
    ("protect_headroom", "starts R with `--max-ppsize=10000`"),
    (
        "rayon_build_failure",
        "leaves the process without a global rayon pool",
    ),
    (
        "refcount_growth",
        "needs the R thread's `ThreadLocalArena` not yet initialized",
    ),
    (
        "s4_field_methods",
        "a package of its own: checks the wrapper writer's verdict on its registry",
    ),
    (
        "sidecar_class_system",
        "a package of its own: checks the wrapper writer's verdict on its registry",
    ),
    (
        "symbol_joins",
        "a package of its own: checks the wrapper writer's verdict on its registry",
    ),
    (
        "thread_before_init",
        "needs a process in which R never started",
    ),
    (
        "trait_class_systems",
        "a package of its own: checks the wrapper writer's verdict on its registry",
    ),
    (
        "trait_namespace",
        "a package of its own: checks the wrapper writer's verdict on its registry",
    ),
];

/// The binary a test file belongs in.
fn group_of(stem: &str) -> &'static str {
    GROUPS
        .iter()
        .find(|(_, prefixes)| prefixes.iter().any(|prefix| stem.starts_with(prefix)))
        .map_or("it", |(group, _)| group)
}

/// Every test file is a module of the binary its name picks, or listed in
/// `SEPARATE`. A file directly under `tests/` is linked as a binary of its own;
/// a file in a binary's directory without its `pub mod` line is never
/// compiled.
#[test]
fn every_test_file_is_a_module_of_its_binary() {
    let tests = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut problems = Vec::new();
    for entry in std::fs::read_dir(&tests).unwrap() {
        let path = entry.unwrap().path();
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        if let Some(stem) = name.strip_suffix(".rs") {
            if !SEPARATE.iter().any(|(separate, _)| *separate == stem) {
                problems.push(format!(
                    "tests/{name}: a test binary of its own; move it into tests/{}/ and add `pub mod {stem};` to its main.rs",
                    group_of(stem)
                ));
            }
        } else if path.join("main.rs").exists() && !GROUPS.iter().any(|(group, _)| *group == name) {
            problems.push(format!(
                "tests/{name}/main.rs: a test binary missing from GROUPS"
            ));
        }
    }
    for (stem, _) in SEPARATE {
        if !tests.join(format!("{stem}.rs")).exists() {
            problems.push(format!("tests/{stem}.rs: listed in SEPARATE but missing"));
        }
    }
    for (group, _) in GROUPS {
        let dir = tests.join(group);
        let main = std::fs::read_to_string(dir.join("main.rs")).unwrap();
        for entry in std::fs::read_dir(&dir).unwrap() {
            let path = entry.unwrap().path();
            let Some(stem) = path.file_stem().and_then(|stem| stem.to_str()) else {
                continue;
            };
            if path.extension().is_none_or(|ext| ext != "rs") || stem == "main" {
                continue;
            }
            if group_of(stem) != *group {
                problems.push(format!(
                    "tests/{group}/{stem}.rs: belongs in tests/{}/",
                    group_of(stem)
                ));
            } else if !main.lines().any(|line| line == format!("pub mod {stem};")) {
                problems.push(format!(
                    "tests/{group}/{stem}.rs: never compiled; add `pub mod {stem};` to tests/{group}/main.rs"
                ));
            }
        }
    }
    problems.sort();
    assert!(problems.is_empty(), "\n{}\n", problems.join("\n"));
}
