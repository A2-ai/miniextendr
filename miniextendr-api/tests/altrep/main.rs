//! ALTREP registration, storage and R interoperability.
//! See `../it/main.rs` for the module layout and its checker.

miniextendr_api::miniextendr_init!();

#[path = "../common/r_test_utils.rs"]
mod r_test_utils;
#[path = "../common/roundtrip.rs"]
mod roundtrip;
use roundtrip::roundtrip;

pub mod altrep_arrays;
pub mod altrep_assignment;
pub mod altrep_buffer;
pub mod altrep_clamp;
pub mod altrep_collections;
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
pub mod altrep_rows;
pub mod altrep_shared_slices;
pub mod altrep_sparse_iter;
pub mod altrep_storage;
pub mod altrep_string_storage;
pub mod altrep_thread;
pub mod altrep_unsized;
