//! Rust ↔ R conversions, standard collections and iterator adapters.
//! See `../it/main.rs` for the module layout and its checker.

miniextendr_api::miniextendr_init!();

#[path = "../common/r_test_utils.rs"]
mod r_test_utils;

pub mod from_r;
pub mod from_r_references;
pub mod from_r_strsxp_vecsxp_walks;
pub mod into_r;
pub mod into_r_result;
pub mod iterator_adapters;
pub mod iterator_reader;
pub mod iterator_states;
pub mod std_collections;
