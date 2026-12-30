//! miniextendr-api's integration tests of generated code: the files named
//! `dataframe_*`, `serde_*` and `trait_*`, each a module of this test binary.
//! `../it/main.rs` describes the layout and holds the test that keeps it.

// `dataframe_column_spellings` spells `::alloc::...` paths.
extern crate alloc;

// Generated code names the crate's `__MiniextendrInitMarker` at the root, and
// one binary takes one package init.
miniextendr_api::miniextendr_init!();

#[path = "../common/r_test_utils.rs"]
mod r_test_utils;
#[path = "../common/scripted_altrep.rs"]
mod scripted_altrep;

pub mod dataframe_borrowed_parallel;
pub mod dataframe_column_spellings;
pub mod dataframe_companion;
pub mod dataframe_de;
pub mod dataframe_de_borrowed;
pub mod dataframe_enum_split;
pub mod dataframe_group;
pub mod dataframe_reader_gaps;
pub mod dataframe_remote;
pub mod dataframe_static_names;
pub mod dataframe_wide_integers;
pub mod serde_as_serialize;
pub mod serde_columnar;
pub mod serde_duplicate_names;
pub mod serde_error_shape_declared;
pub mod serde_exact;
pub mod serde_frame_lifetimes;
pub mod serde_nested_vec;
pub mod serde_nested_vec_all_types;
pub mod serde_option_na;
pub mod serde_streaming;
pub mod serde_whole_doubles;
pub mod serde_wide_integers;
pub mod trait_default_methods;
pub mod trait_metadata;
pub mod trait_reexports;
pub mod trait_sidecar_roots;
pub mod trait_signature_compatibility;
pub mod trait_view_owner;
