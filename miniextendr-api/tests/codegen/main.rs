//! miniextendr-api's integration tests of generated code: the files named
//! `dataframe_*`, `serde_*` and `trait_*`, each a module of this test binary.
//! `../it/main.rs` describes the layout.

// `dataframe_column_spellings` spells `::alloc::...` paths.
extern crate alloc;

// Generated code names the crate's `__MiniextendrInitMarker` at the root, and
// one binary takes one package init.
miniextendr_api::miniextendr_init!();

// Each module declares `mod r_test_utils;`. Declared through `#[path]`, a
// module is read as a `mod.rs` file, so that declaration loads
// `r_test_utils.rs` in this directory, which hands every module this
// binary's one R thread.
#[path = "../r_test_utils.rs"]
mod shared_r_test_utils;

#[path = "dataframe_borrowed_parallel.rs"]
pub mod dataframe_borrowed_parallel;
#[path = "dataframe_column_spellings.rs"]
pub mod dataframe_column_spellings;
#[path = "dataframe_de.rs"]
pub mod dataframe_de;
#[path = "dataframe_de_borrowed.rs"]
pub mod dataframe_de_borrowed;
#[path = "dataframe_enum_split.rs"]
pub mod dataframe_enum_split;
#[path = "dataframe_group.rs"]
pub mod dataframe_group;
#[path = "dataframe_remote.rs"]
pub mod dataframe_remote;
#[path = "dataframe_static_names.rs"]
pub mod dataframe_static_names;
#[path = "serde_as_serialize.rs"]
pub mod serde_as_serialize;
#[path = "serde_columnar.rs"]
pub mod serde_columnar;
#[path = "serde_error_shape_declared.rs"]
pub mod serde_error_shape_declared;
#[path = "serde_exact.rs"]
pub mod serde_exact;
#[path = "serde_nested_vec.rs"]
pub mod serde_nested_vec;
#[path = "serde_nested_vec_all_types.rs"]
pub mod serde_nested_vec_all_types;
#[path = "serde_option_na.rs"]
pub mod serde_option_na;
#[path = "serde_streaming.rs"]
pub mod serde_streaming;
#[path = "serde_wide_integers.rs"]
pub mod serde_wide_integers;
#[path = "trait_default_methods.rs"]
pub mod trait_default_methods;
#[path = "trait_metadata.rs"]
pub mod trait_metadata;
#[path = "trait_reexports.rs"]
pub mod trait_reexports;
#[path = "trait_sidecar_roots.rs"]
pub mod trait_sidecar_roots;
#[path = "trait_signature_compatibility.rs"]
pub mod trait_signature_compatibility;
#[path = "trait_view_owner.rs"]
pub mod trait_view_owner;
