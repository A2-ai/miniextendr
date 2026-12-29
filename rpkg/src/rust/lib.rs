#![allow(rustdoc::private_intra_doc_links)]
//! rpkg: Example R package demonstrating miniextendr features.
//!
//! This crate is organized into focused modules for different test categories.
//!
//! # Core Functionality
//!
//! - [`panic_tests`]: Panic, drop, and R error handling tests
//! - [`unwind_protect_tests`]: `with_r_unwind_protect` mechanism tests
//! - [`thread_tests`]: RThreadBuilder and thread safety tests
//! - [`interrupt_tests`]: R interrupt checking tests
//!
//! # Type Conversions
//!
//! - [`conversion_tests`]: Scalar and slice conversion tests
//! - [`conversions`]: Additional conversion utilities
//! - [`coerce_tests`]: Coerce, TryCoerce, RNativeType trait tests
//! - [`convert_pref_tests`]: Conversion preference tests
//! - [`adapter_traits_tests`]: Adapter trait implementations
//! - [`nullable_argument_tests`]: `Nullable<T>` arguments read as `Option<T>` (#2294)
//!
//! # Class Systems
//!
//! - [`r6_tests`]: R6 class system tests (including active bindings)
//! - [`r6_default_tests`]: R6 default parameter tests
//! - [`r6_noexport_field_tests`]: warning-free docs for noexported R6 active bindings
//! - [`s3_tests`]: S3 class system tests
//! - [`s4_tests`]: S4 class system tests
//! - [`s7_tests`]: S7 class system tests
//! - [`class_system_matrix`]: Cross-class-system compatibility matrix
//! - [`constructor_tests`]: inferred constructors, classes without one, the decision across impl blocks
//! - [`trait_class_env_tests`]: class environments only a trait impl's statics and consts fill (#2289)
//! - [`receiver_tests`]: Receiver-style impl block tests
//! - [`env_method_lookup_tests`]: `obj$name` on an env class whose traits share member names (#1677)
//!
//! # R Interface
//!
//! - [`dots_tests`]: R dots (`...`) handling tests
//! - [`duration_tests`]: `std::time::Duration` as a `difftime`
//! - [`dots_position_tests`]: a `&Dots` parameter at any position (formals after `...`)
//! - [`default_tests`]: Default parameter value tests
//! - [`binding_hygiene_tests`]: Parameters named like generated wrapper and trait-shim bindings (#1677)
//! - [`receiver_formals_tests`]: Parameters named like receivers, and methods on other packages' generics (#1677)
//! - [`formal_name_tests`]: Parameters with a declared R formal such as `row.names` (#1842)
//! - [`externalptr_tests`]: ExternalPtr functionality tests
//! - [`externalptr_identity_tests`]: ExternalPtr identity preservation tests
//! - [`visibility_tests`]: R return value visibility tests
//! - [`identical_tests`]: R identical() comparison tests
//! - [`factor_tests`]: R factor handling tests
//! - [`rng_tests`]: R random number generator tests
//! - [`rng_seed_tests`]: `rng(seed = ..)`, the `stats::simulate()` seed contract (#2198)
//! - [`rmath_tests`]: `Rmath.h` distribution routines (`sys::Rf_pnorm5`, ...) and draws through `.Call`
//! - [`lbfgsb_tests`]: R's L-BFGS-B optimiser (`sys::lbfgsb`) with Rust callbacks through `.Call`
//! - `blas_lapack_tests`: R's BLAS/LAPACK (`linalg`, `sys::dgemm_`, `sys::dgesv_`) through `.Call` (feature: `blas-lapack`)
//!
//! # Trait ABI
//!
//! - [`trait_abi_tests`]: Cross-package trait dispatch tests
//! - [`trait_marker_tests`]: Reading-marker parameters on trait methods, through the View
//! - [`trait_impl_module_tests`]: Trait impls in another module than their type, through the View
//! - [`shared_trait_test`]: Shared trait implementation tests
//!
//! # Feature-Gated Modules
//!
//! These modules require specific Cargo features to be enabled:
//!
//! - `rayon_tests`: Parallel iteration tests (feature: `rayon`)
//! - `serde_error_tests`: serde-classed Result errors + `serde_error(..)` options (feature: `serde`)
//! - `serde_error_shape_tests`: `serde_error_shape!`, `serde_error(shape = ..)` + the `as_*` boundary options (feature: `serde`)
//! - `serde_exact_tests`: `serde::Exact` arguments and return values (feature: `serde`)
//! - `serde_r_tests`: Serde R serialization tests (feature: `serde`)
//! - `saved_value_tests`: serde types come back after `readRDS()` (#2186) (feature: `serde`)
//! - `registered_snapshot_tests`: saved std and explicitly implemented pointer types (#2243) (feature: `serde`)
//! - `ndarray_tests`: N-dimensional array tests (feature: `ndarray`)
//! - `vctrs_tests`: vctrs compatibility tests (feature: `vctrs`)
//! - `vctrs_class_example`: vctrs class implementation example (feature: `vctrs`)
//! - `vctrs_payload_tests`: vctrs classes that read their base from the Rust type (feature: `vctrs`)
//! - `connection_tests`: R connection handling tests (feature: `connections`)
//!
//! # Adapter Tests (Feature-Gated)
//!
//! Each adapter has its own feature flag:
//!
//! - `uuid_adapter_tests`: UUID type adapter (feature: `uuid`)
//! - `regex_adapter_tests`: Regex type adapter (feature: `regex`)
//! - `time_adapter_tests`: Time/date type adapter (feature: `time`)
//! - `ordered_float_adapter_tests`: OrderedFloat adapter (feature: `ordered-float`)
//! - `bigint_adapter_tests`: BigInt type adapter (feature: `num-bigint`)
//! - `num_rational_adapter_tests`: Exact fractions (feature: `num-rational`)
//! - `decimal_adapter_tests`: Decimal type adapter (feature: `rust_decimal`)
//! - `indexmap_adapter_tests`: IndexMap type adapter (feature: `indexmap`)
//! - `bytes_adapter_tests`: Bytes/BytesMut adapter (feature: `bytes`)
//! - `bitflags_adapter_tests`: Bitflags adapter (feature: `bitflags`)
//! - `bitvec_adapter_tests`: BitVec adapter (feature: `bitvec`)
//! - `tinyvec_adapter_tests`: TinyVec/ArrayVec adapter (feature: `tinyvec`)
//! - `sha2_adapter_tests`: SHA-2 hashing adapter (feature: `sha2`)
//! - `url_adapter_tests`: URL parsing adapter (feature: `url`)
//! - `aho_corasick_adapter_tests`: Aho-Corasick string search adapter (feature: `aho-corasick`)
//! - `toml_adapter_tests`: TOML parsing adapter (feature: `toml`)
//! - `tabled_adapter_tests`: Table formatting adapter (feature: `tabled`)
//! - `nalgebra_adapter_tests`: Linear algebra adapter (feature: `nalgebra`)
//! - `either_adapter_tests`: Either type adapter (feature: `either`)
//! - `either_borrow_tests`: native-borrow checks that follow an `Either`'s converted arm (feature: `either`)
//! - `match_arg_either_tests`: `match_arg` / `choices` on `Either<T, R>` and, with `several_ok`, `Either<Vec<T>, R>` (feature: `either`)
//! - `optional_input_tests`: `Option<DataFrame>` / `Option<Either<L, R>>` parameters, `NULL` as `None` (feature: `either`)
//! - `serde_json_adapter_tests`: JSON serialization adapter (feature: `serde_json`)
//!
//! # Miscellaneous
//!
//! - [`misc_tests`]: Miscellaneous test functions

use miniextendr_api::Altrep;
use miniextendr_api::miniextendr;
use miniextendr_api::prelude::SEXP;
use miniextendr_api::{IntoR, IsNA};

// Package initialization — generates R_init_miniextendr() entry point.
// Replaces the previous entrypoint.c with a pure-Rust implementation.
miniextendr_api::miniextendr_init!();

// Re-export the serde crate from miniextendr-api so test modules can derive
// Serialize/Deserialize without a direct serde dependency.
// Use `#[serde(crate = "crate::serde")]` on derived types.
#[cfg(feature = "serde")]
pub use miniextendr_api::serde_crate as serde;

// Satellite-architecture experiment: bridge a miniextendr-free serde crate to R.
#[cfg(feature = "satellite")]
mod satellite_bridge;

mod raw_ffi;

// Native R package FFI bindings (generated by bindgen)
mod native;

// Test module for native R package integration.
// Excluded from `cargo test` — cli_progress_num__extern is a dynamic
// R_GetCCallable symbol only present when `cli` is loaded inside R.
#[cfg(not(test))]
mod native_cli_test;

// Test modules
mod adapter_traits_tests;
#[cfg(feature = "aho-corasick")]
mod aho_corasick_adapter_tests;
mod alias_fixtures;
mod all_equal_tests;
mod altrep_collection_tests;
mod altrep_condition_tests;
mod altrep_container_tests;
mod altrep_iterator_tests;
mod altrep_manual_fixture;
mod altrep_no_lowlevel_fixture;
mod altrep_ownership_tests;
mod altrep_sexp_tests;
mod altrep_shared_slice_tests;
mod altrep_short_source_tests;
mod altrep_sidecar_tests;
mod altrep_slice_tests;
mod argument_error_tests;
mod argument_message_tests;
#[cfg(feature = "arrow")]
mod arrow_adapter_tests;
#[cfg(feature = "arrow")]
mod arrow_na_tests;
#[cfg(feature = "arrow")]
mod arrow_source_tests;
mod as_character_tests;
mod backtrace_tests;
#[cfg(feature = "num-bigint")]
mod bigint_adapter_tests;
mod binding_hygiene_tests;
#[cfg(feature = "bitflags")]
mod bitflags_adapter_tests;
#[cfg(feature = "bitvec")]
mod bitvec_adapter_tests;
#[cfg(feature = "blake3")]
mod blake3_adapter_tests;
#[cfg(feature = "blas-lapack")]
mod blas_lapack_tests;
mod borrowed_list_tests;
#[cfg(feature = "borsh")]
mod borsh_adapter_tests;
mod box_slice_tests;
mod built_list_tests;
#[cfg(feature = "bytes")]
mod bytes_adapter_tests;
mod call_attribution_demo;
mod callless_condition_tests;
mod cfg_gate_tests;
mod class_order_tests;
mod class_parent_tests;
mod class_system_matrix;
mod classed_result_tests;
mod coerce_input_tests;
mod coerce_tests;
mod coerced_source_tests;
mod collect_tests;
#[cfg(feature = "serde")]
mod columnar_flatten_enum_tests;
#[cfg(feature = "serde")]
mod columnar_flatten_tests;
#[cfg(feature = "serde")]
mod columnar_option_none_tests;
mod condition_class_system_tests;
mod condition_demo;
mod condition_sidecar_tests;
mod condition_tests;
#[cfg(feature = "connections")]
mod connection_state_tests;
#[cfg(feature = "connections")]
mod connection_tests;
mod console_output_tests;
mod constructor_tests;
mod conversion_tests;
mod conversions;
mod convert_pref_tests;
mod converted_reference_tests;
mod dataframe_borrowed_rows_tests;
mod dataframe_bounds_test;
#[cfg(all(feature = "jiff", feature = "time"))]
mod dataframe_datetime_tests;
mod dataframe_derive_alignment_tests;
mod dataframe_enum_payload_matrix;
mod dataframe_examples;
mod dataframe_group_tests;
mod dataframe_list_column_tests;
mod dataframe_option_scalar_tests;
#[cfg(feature = "rayon")]
mod dataframe_rayon_tests;
mod dataframe_reader_enum_roundtrip_test;
mod dataframe_reader_roundtrip_test;
mod dataframe_shared_column_tests;
mod dataframe_struct_factor_test;
mod dataframe_struct_flatten_test;
#[cfg(feature = "datafusion")]
mod datafusion_tests;
#[cfg(feature = "rust_decimal")]
mod decimal_adapter_tests;
mod default_tests;
mod deferred_condition_tests;
mod display_fromstr_tests;
mod doc_attr_tests;
mod dots_policy_tests;
mod dots_position_tests;
mod dots_tests;
mod duration_tests;
#[cfg(feature = "either")]
mod either_adapter_tests;
#[cfg(feature = "either")]
mod either_borrow_tests;
mod element_trait_tests;
mod encoding_tests;
mod env_method_lookup_tests;
mod error_in_r_tests;
mod explicit_wrap_tests;
mod export_control_tests;
mod expression_tests;
mod externalptr_any_tests;
mod externalptr_identity_tests;
mod externalptr_self_tests;
mod externalptr_tests;
mod externalslice_tests;
mod factor_tests;
mod fast_fixtures;
mod feature_default_fixtures;
mod ffi_guard_tests;
mod fixed_array_tests;
mod foreign_callback_tests;
mod formal_name_tests;
mod frame_wrapper_tests;
mod gc_protect_tests;
mod gc_stress_fixtures;
mod get_option_tests;
mod given_call_condition_tests;
mod glob_import_tests;
#[cfg(feature = "globset")]
mod globset_adapter_tests;
#[cfg(feature = "growth-debug")]
mod growth_debug_tests;
mod identical_tests;
mod impl_dots_tests;
mod impl_topic_tests;
mod impl_trait_tests;
#[cfg(feature = "indexmap")]
mod indexmap_adapter_tests;
#[cfg(feature = "indicatif")]
mod indicatif_adapter_tests;
mod integer_factor_tests;
mod interrupt_tests;
mod into_r_as_tests;
mod into_r_error_tests;
#[cfg(feature = "jiff")]
mod jiff_adapter_tests;
#[cfg(feature = "jiff")]
mod jiff_trait_tests;
#[cfg(feature = "serde_json")]
mod json_bridge_tests;
#[cfg(feature = "serde_json")]
mod json_string_tests;
mod lazy_dots_tests;
mod lazy_tests;
mod lbfgsb_tests;
#[allow(deprecated)] // Intentional: tests #[deprecated] integration
mod lifecycle_tests;
mod limits_tests;
mod list_newtype_vec_tests;
mod list_pairlist_tests;
#[cfg(feature = "log")]
mod log_tests;
mod macro_equivalence;
mod match_arg_aliases_tests;
#[cfg(feature = "either")]
mod match_arg_either_tests;
mod match_arg_foreign_tests;
mod match_arg_impl_tests;
mod match_arg_omitted_tests;
mod match_arg_option_tests;
mod match_arg_tests;
#[cfg(feature = "md5")]
mod md5_adapter_tests;
mod method_call_tests;
mod method_parameter_tests;
mod misc_tests;
mod missing_default_tests;
mod missing_tests;
mod multi_para_doc_demo;
#[cfg(feature = "nalgebra")]
mod nalgebra_adapter_tests;
#[cfg(feature = "nalgebra")]
mod nalgebra_static_tests;
mod native_borrow_bench_fixtures;
mod native_sexp_altrep_fixture;
#[cfg(feature = "ndarray")]
mod ndarray_tests;
mod newtype_check_tests;
mod none_error_name_tests;
mod nullable_argument_tests;
#[cfg(feature = "num-complex")]
mod num_complex_adapter_tests;
#[cfg(feature = "num-rational")]
mod num_rational_adapter_tests;
#[cfg(feature = "num-traits")]
mod num_traits_adapter_tests;
mod option_self_tests;
mod optional_container_return_tests;
#[cfg(feature = "either")]
mod optional_input_tests;
#[cfg(feature = "ordered-float")]
mod ordered_float_adapter_tests;
mod own_page_docs;
mod owned_str_tests;
mod owner_projection_tests;
mod panic_location_tests;
mod panic_telemetry_tests;
mod panic_tests;
#[cfg(feature = "rayon")]
mod par_collect_tests;
mod param_check_tests;
mod pipe_builder_tests;
mod plain_na_argument_tests;
mod precondition_bench_fixtures;
mod precondition_marker_tests;
#[cfg(feature = "connections")]
mod progress_bar_tests;
mod property_condition_tests;
mod protect_headroom_fixtures;
mod protect_pool_tests;
mod quoted_method_tests;
mod quoted_tests;
mod r6_default_tests;
mod r6_noexport_field_tests;
mod r6_tests;
#[cfg(all(feature = "nalgebra", feature = "ndarray"))]
mod r_backed_tests;
mod r_coerce_form_tests;
mod r_coerce_target_tests;
mod r_coerce_tests;
mod r_wrapper_attrs;
#[cfg(feature = "rand")]
mod rand_adapter_tests;
mod rarray3d_tests;
mod rarray_tests;
mod raw_ident_tests;
#[cfg(feature = "raw_conversions")]
mod raw_value_tests;
#[cfg(feature = "rayon")]
mod rayon_tests;
mod rdata_fallback_tests;
mod rdata_list_methods_tests;
mod rdata_null_if_none_tests;
mod rdata_read_only_tests;
mod rdata_sidecar_tests;
mod receiver_formals_tests;
mod receiver_tests;
mod reexport_tests;
mod refcount_protect_tests;
#[cfg(feature = "regex")]
mod regex_adapter_tests;
#[cfg(feature = "serde")]
mod registered_snapshot_tests;
mod renamed_class_tests;
mod return_conversion_tests;
mod rfunction_tests;
mod rmath_tests;
mod rng_seed_tests;
mod rng_tests;
mod root_pool_tests;
mod rooted_view_tests;
mod roxygen_carry_tests;
mod roxygen_no_page_links_tests;
mod roxygen_prose_links_tests;
mod roxygen_rustdoc_links_tests;
mod rvector_tests;
mod s3_call_tests;
mod s3_methods_on_s7_tests;
mod s3_nonsyntactic_tests;
mod s3_print_tests;
mod s3_replacement_tests;
mod s3_subscript_tests;
mod s3_tests;
mod s4_helpers_tests;
mod s4_tests;
mod s7_conversion_marker_tests;
mod s7_dispatch_tests;
mod s7_nonsyntactic_tests;
mod s7_tests;
#[cfg(feature = "serde")]
mod saved_value_tests;
mod scalar_option_return_tests;
mod scatter_complex_raw_test;
#[cfg(feature = "serde")]
mod serde_error_shape_tests;
#[cfg(feature = "serde")]
mod serde_error_tests;
#[cfg(feature = "serde")]
mod serde_exact_tests;
#[cfg(feature = "serde_json")]
mod serde_json_adapter_tests;
#[cfg(feature = "serde")]
mod serde_r_tests;
#[cfg(feature = "serde")]
mod serialize_attr_tests;
#[cfg(feature = "sha2")]
mod sha2_adapter_tests;
mod shadowed_formal_tests;
mod shadowed_std_names_tests;
mod shared_param_docs;
mod shared_trait_test;
mod split_impl_tests;
mod stem_page_docs;
mod str_parse_tests;
mod streaming_altrep_tests;
mod strict_container_tests;
mod strict_lax_marker_tests;
#[cfg(feature = "tabled")]
mod tabled_adapter_tests;
#[cfg(feature = "rayon")]
mod thread_control;
mod thread_tests;
#[cfg(feature = "time")]
mod time_adapter_tests;
#[cfg(feature = "tinyvec")]
mod tinyvec_adapter_tests;
#[cfg(feature = "tokio")]
mod tokio_tests;
#[cfg(feature = "toml")]
mod toml_adapter_tests;
mod trait_abi_tests;
mod trait_class_env_tests;
mod trait_impl_module_tests;
mod trait_marker_tests;
mod trait_method_options_tests;
mod trait_r6_collision;
mod trait_r_condition_tests;
mod trait_ref_args_tests;
mod type_mismatch_tests;
mod typed_dataframe_tests;
mod unified_dataframe_tests;
mod unwind_protect_tests;
#[cfg(feature = "url")]
mod url_adapter_tests;
#[cfg(feature = "uuid")]
mod uuid_adapter_tests;
mod value_trait_tests;
mod vec_externalptr_tests;
mod visibility_tests;
mod wide_integer_tests;
mod worker_pump_tests;
mod zero_copy_tests;
#[cfg(feature = "zstd")]
mod zstd_adapter_tests;

// region: proc-macro ALTREP test
// This tests the family derives (#[derive(AltrepInteger)], ...) for custom
// ALTREP classes; `altrep_slice_tests.rs` tests #[derive(Altrep)] on slices.
//
// The direct registration pattern requires:
// 1. A data type with #[derive(Altrep<Family>)] + #[altrep(class = "...")]
// 2. High-level data trait impls (AltrepLen, AltIntegerData, etc.)
//    — or write them by hand and use #[altrep(manual)] to skip auto-generation.
// 3. The impl_alt*_from_data! registration macro is emitted automatically by the
//    derive — you do NOT need to call it yourself.
// No wrapper struct needed — the data type registers directly.

use miniextendr_api::altrep_data::{AltIntegerData, AltrepLen};
// endregion

// region: ConstantInt: An ALTREP integer that always returns the same value

/// Data type that stores a constant value and length.
/// Uses the direct registration pattern — no wrapper struct needed.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(class = "ConstantInt", manual, serialize)]
pub struct ConstantIntData {
    value: i32,
    len: usize,
}

// Implement high-level data traits
impl AltrepLen for ConstantIntData {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltIntegerData for ConstantIntData {
    fn elt(&self, _i: usize) -> i32 {
        self.value
    }

    fn no_na(&self) -> Option<bool> {
        Some(!self.value.is_na())
    }

    fn sum(&self, _na_rm: bool) -> Option<i64> {
        if self.value.is_na() {
            // All elements are NA
            if _na_rm {
                Some(0) // sum of empty set after removing NAs
            } else {
                None // NA propagates
            }
        } else {
            Some(self.value as i64 * self.len as i64)
        }
    }
}

// Serialization support: save as [value, len], reconstruct on load
impl miniextendr_api::altrep_data::AltrepSerialize for ConstantIntData {
    fn serialized_state(&self) -> miniextendr_api::SEXP {
        vec![self.value, self.len as i32].into_sexp()
    }
    fn unserialize(state: miniextendr_api::SEXP) -> Option<Self> {
        let v: Vec<i32> = miniextendr_api::TryFromSexp::try_from_sexp(state).ok()?;
        if v.len() != 2 {
            return None;
        }
        Some(ConstantIntData {
            value: v[0],
            len: v[1] as usize,
        })
    }
}

/// Create a constant-value integer ALTREP vector (10 elements, all 42).
/// @rdname constant_altrep
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn constant_int() -> ConstantIntData {
    ConstantIntData { value: 42, len: 10 }
}

// endregion

// region: Additional ALTREP examples - using direct registration pattern
//
// The ALTREP API requires:
// 1. A data type with #[derive(Altrep<Family>)] + #[altrep(class = "...")]
// 2. High-level data trait impls (AltrepLen, Alt*Data) — either auto-generated
//    by the derive, or hand-written with #[altrep(manual)].
// 3. The impl_alt*_from_data! registration is emitted automatically by the derive
//    in both field-based and manual modes. You do NOT need to call it yourself.
//    Use #[altrep(no_lowlevel)] only if you want to suppress it entirely and
//    provide the lowest-level Altrep/AltVec impls yourself.

use miniextendr_api::altrep_data::{
    AltListData, AltLogicalData, AltRawData, AltRealData, AltStringData, Logical,
};
// endregion

// region: ConstantReal: All elements are PI

#[derive(miniextendr_api::AltrepReal)]
#[altrep(class = "ConstantReal", manual)]
pub struct ConstantRealData {
    value: f64,
    len: usize,
}

impl AltrepLen for ConstantRealData {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltRealData for ConstantRealData {
    fn elt(&self, _i: usize) -> f64 {
        self.value
    }
    fn no_na(&self) -> Option<bool> {
        Some(!self.value.is_nan())
    }
}

/// Create a constant-value real ALTREP vector (10 elements, all pi).
/// @rdname constant_altrep
/// @return An ALTREP real vector.
/// @export
#[miniextendr]
pub fn constant_real() -> ConstantRealData {
    ConstantRealData {
        value: std::f64::consts::PI,
        len: 10,
    }
}
// endregion

// region: ArithSeq: Arithmetic sequence (like R's seq())

#[derive(miniextendr_api::AltrepReal)]
#[altrep(class = "ArithSeq", manual)]
pub struct ArithSeqData {
    start: f64,
    step: f64,
    len: usize,
}

impl AltrepLen for ArithSeqData {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltRealData for ArithSeqData {
    fn elt(&self, i: usize) -> f64 {
        self.start + (i as f64) * self.step
    }
    fn no_na(&self) -> Option<bool> {
        Some(self.len == 0 || self.step.is_finite())
    }
}

/// Create a real-valued arithmetic sequence ALTREP (like R's `seq()`).
/// @param from Starting value. Matches base R's `seq(from, by, length.out=)`.
/// @param step Step between elements (`by` in base R's `seq()`).
/// @param length_out Number of elements (`length.out` in base R's `seq()`).
/// @return An ALTREP real vector.
/// @export
#[miniextendr]
pub fn arith_seq(from: f64, step: f64, length_out: i32) -> SEXP {
    assert!(from.is_finite(), "from must be finite");
    let len = usize::try_from(length_out).expect("length_out must be non-negative");
    let data = ArithSeqData {
        start: from,
        step,
        len,
    };
    data.into_sexp()
}

// endregion

// region: LazyIntSeq: Integer arithmetic sequence with lazy materialization
// This demonstrates the Dataptr lazy materialization pattern:
// - Elements are computed on-demand via Elt/Get_region
// - Full buffer is only allocated when Dataptr is called
// - Dataptr_or_null returns NULL until materialized

/// Data type for lazy integer sequence with materialization support
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(class = "LazyIntSeq", manual, dataptr, serialize)]
pub struct LazyIntSeqData {
    start: i32,
    step: i32,
    len: usize,
    /// Lazily-allocated buffer for materialization
    materialized: Option<Vec<i32>>,
}

impl AltrepLen for LazyIntSeqData {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltIntegerData for LazyIntSeqData {
    fn elt(&self, i: usize) -> i32 {
        if let Some(values) = &self.materialized {
            return values[i];
        }
        // Both constructors bound i by u32::MAX. Widen before multiplying
        // so an intermediate product cannot saturate an in-range result.
        let value = i64::from(self.start) + i as i64 * i64::from(self.step);
        value.clamp(i64::from(i32::MIN), i64::from(i32::MAX)) as i32
    }

    fn no_na(&self) -> Option<bool> {
        if self.materialized.is_some() {
            return None;
        }
        Some(self.len == 0 || (!self.start.is_na() && !self.elt(self.len - 1).is_na()))
    }

    fn is_sorted(&self) -> Option<miniextendr_api::altrep_data::Sortedness> {
        use miniextendr_api::altrep_data::Sortedness;
        if self.materialized.is_some() {
            return None;
        }
        if self.step < 0 {
            Some(Sortedness::Decreasing)
        } else if self.start.is_na() && self.len != 0 {
            Some(Sortedness::IncreasingNaFirst)
        } else {
            Some(Sortedness::Increasing)
        }
    }

    fn sum(&self, _na_rm: bool) -> Option<i64> {
        if self.len == 0 {
            return Some(0);
        }
        if self.no_na() != Some(true) {
            return None;
        }
        let n = self.len as i64;
        let first = i64::from(self.start);
        let last = first + (n - 1) * i64::from(self.step);
        if last > i64::from(i32::MAX) {
            // Saturation breaks the arithmetic progression. Let R sum the elements.
            return None;
        }
        Some(n.checked_mul(first + last)? / 2)
    }

    fn min(&self, _na_rm: bool) -> Option<i32> {
        if self.len == 0 || self.no_na() != Some(true) {
            return None;
        }
        Some(self.start.min(self.elt(self.len - 1)))
    }

    fn max(&self, _na_rm: bool) -> Option<i32> {
        if self.len == 0 || self.no_na() != Some(true) {
            return None;
        }
        Some(self.start.max(self.elt(self.len - 1)))
    }
}

/// Implement AltrepDataptr for lazy materialization
impl miniextendr_api::altrep_data::AltrepDataptr<i32> for LazyIntSeqData {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        // Materialize on first access
        if self.materialized.is_none() {
            eprintln!("[Rust] LazyIntSeq: Materializing {} elements...", self.len);
            let data: Vec<i32> = (0..self.len).map(|i| self.elt(i)).collect();
            self.materialized = Some(data);
            eprintln!("[Rust] LazyIntSeq: Materialization complete!");
        }
        self.materialized.as_mut().map(|v| v.as_mut_ptr())
    }

    fn dataptr_or_null(&self) -> Option<*const i32> {
        // Only return pointer if already materialized
        // This allows R to use Elt/Get_region for unmaterialized data
        self.materialized.as_ref().map(|v| v.as_ptr())
    }
}

// Implement serialization support
impl miniextendr_api::altrep_data::AltrepSerialize for LazyIntSeqData {
    fn serialized_state(&self) -> SEXP {
        if self.materialized.is_some() {
            // R may have written into the buffer. C NULL serializes its current values.
            return SEXP::null();
        }
        if let Ok(len) = i32::try_from(self.len) {
            return vec![self.start, self.step, len].into_sexp();
        }
        (self.start, self.step, self.len).into_sexp()
    }

    fn unserialize(state: SEXP) -> Option<Self> {
        use miniextendr_api::{SexpExt, TryFromSexp};
        let (start, step, len) = if state.type_of() == miniextendr_api::SEXPTYPE::INTSXP {
            let [start, step, len] = <[i32; 3]>::try_from_sexp(state).ok()?;
            (start, step, usize::try_from(len).ok()?)
        } else {
            <(i32, i32, usize)>::try_from_sexp(state).ok()?
        };
        // At most the inclusive span of two i32 endpoints. A short-vector
        // R build additionally requires the length to fit its signed index.
        if len as u64 > u64::from(u32::MAX) + 1 || isize::try_from(len).is_err() {
            return None;
        }
        Some(LazyIntSeqData {
            start,
            step,
            len,
            materialized: None,
        })
    }
}

/// Create a lazy integer sequence ALTREP (like R's `seq()`).
///
/// Elements are computed on demand; materialization is deferred until
/// R needs the full data pointer.
/// @rdname altrep_constructors
/// @param from First value of `lazy_int_seq()` or `altrep_compact_int()`,
///   as in `seq(from, by = step, length.out = length_out)`.
/// @param to End value (inclusive).
/// @param by Step size.
/// @return An ALTREP integer vector.
#[miniextendr]
pub fn lazy_int_seq(from: i32, to: i32, by: i32) -> SEXP {
    let len = if by == 0 {
        1
    } else if (by > 0 && from > to) || (by < 0 && from < to) {
        0
    } else {
        let steps = from.abs_diff(to) / by.unsigned_abs();
        let count = i64::from(steps) + 1;
        let len = isize::try_from(count).expect("sequence exceeds R's maximum vector length");
        len as usize
    };
    let data = LazyIntSeqData {
        start: from,
        step: by,
        len,
        materialized: None,
    };
    data.into_sexp()
}

/// Check if a lazy integer sequence ALTREP has been materialized.
///
/// Takes raw SEXP (extern "C-unwind") because auto-materialization in
/// `TryFromSexp` for SEXP would trigger materialization before we can inspect it.
/// @rdname altrep_constructors
/// @param x An ALTREP integer vector created by `lazy_int_seq`.
/// @return Logical scalar: TRUE if materialized, FALSE otherwise.
#[miniextendr(noexport)]
#[unsafe(no_mangle)]
#[allow(non_snake_case)]
pub extern "C-unwind" fn C_lazy_int_seq_is_materialized(x: SEXP) -> SEXP {
    use miniextendr_api::altrep_data1_as;
    use miniextendr_api::prelude::SexpExt;

    let result = if !x.is_altrep() {
        false
    } else {
        match unsafe { altrep_data1_as::<LazyIntSeqData>(x) } {
            Some(data) => data.borrow().materialized.is_some(),
            None => false,
        }
    };
    result.into_sexp()
}
// endregion

// region: ALTREP helper functions

/// Create a compact integer ALTREP from a lazy arithmetic sequence with printing on materialization.
/// @rdname altrep_constructors
/// @param step Step between elements (`by` in base R's `seq()`).
/// @param length_out Number of elements (`length.out` in base R's `seq()`).
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn altrep_compact_int(from: i32, step: i32, length_out: i32) -> LazyIntSeqData {
    if length_out < 0 {
        panic!("altrep_compact_int: length_out must be >= 0");
    }
    let len = if length_out == 0 {
        0
    } else {
        length_out as usize
    };
    LazyIntSeqData {
        start: from,
        step,
        len,
        materialized: None,
    }
}

/// Create an ALTREP real vector from a double vector.
/// @rdname altrep_constructors
/// @param x Input to the `altrep_from_*()` constructor: a double vector for
///   `altrep_from_doubles()`, a character vector for `altrep_from_strings()`,
///   a logical vector for `altrep_from_logicals()`, a raw vector for
///   `altrep_from_raw()`, an integer vector for `altrep_from_integers()`, or
///   an R list (VECSXP) for `altrep_from_list()`. The character and logical
///   constructors preserve `NA` values.
/// @return An ALTREP real vector.
/// @export
#[miniextendr]
pub fn altrep_from_doubles(x: Vec<f64>) -> InferredVecRealData {
    InferredVecRealData { data: x }
}

/// Create an ALTREP string vector from a character vector (NA-preserving).
/// @rdname altrep_constructors
/// @return An ALTREP string vector.
/// @export
#[miniextendr]
pub fn altrep_from_strings(x: Vec<Option<String>>) -> StringVecData {
    StringVecData { data: x }
}

/// Create an ALTREP logical vector from a logical vector (NA-preserving).
/// @rdname altrep_constructors
/// @return An ALTREP logical vector.
/// @export
#[miniextendr]
pub fn altrep_from_logicals(x: Vec<Logical>) -> LogicalVecData {
    LogicalVecData { data: x }
}

/// Create an ALTREP raw vector from raw bytes.
/// @rdname altrep_constructors
/// @return An ALTREP raw vector.
/// @export
#[miniextendr]
pub fn altrep_from_raw(x: &[u8]) -> SimpleVecRawData {
    SimpleVecRawData { data: x.to_vec() }
}

/// Create an ALTREP integer vector from an integer vector.
/// @rdname altrep_constructors
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn altrep_from_integers(x: Vec<i32>) -> SimpleVecIntData {
    SimpleVecIntData { data: x }
}

/// Create an ALTREP list from an R list, preserving the original SEXP.
/// @rdname altrep_constructors
/// @return An ALTREP list.
/// @export
#[miniextendr]
pub fn altrep_from_list(x: SEXP) -> ListData {
    use miniextendr_api::prelude::SexpExt;
    use miniextendr_api::sys::R_PreserveObject;

    if !x.is_list() {
        panic!("altrep_from_list: expected a list (VECSXP)");
    }

    if !x.is_nil() {
        unsafe { R_PreserveObject(x) };
    }

    let len = x.len();
    ListData { list: x, len }
}
// endregion

// region: ALTREP Convenience Helpers Examples

/// Example: Small data - regular copy is fine
///
/// @export
#[miniextendr]
pub fn small_vec_copy() -> Vec<i32> {
    vec![1, 2, 3, 4, 5] // Uses IntoR, copies to R
}

/// Example: Large data - ALTREP avoids copy
///
/// @export
#[miniextendr]
pub fn large_vec_altrep() -> SEXP {
    use miniextendr_api::IntoRAltrep;
    let data = vec![0; 100_000];
    data.into_sexp_altrep() // Zero-copy via IntoRAltrep
}

/// Example: Lazy computation - compute on demand
///
/// @param n Length of the sequence.
/// @export
#[miniextendr]
pub fn lazy_squares(n: i32) -> SEXP {
    use miniextendr_api::IntoRAltrep;
    if n < 0 {
        panic!("lazy_squares: n must be >= 0");
    }
    (0..n)
        .map(|i| i * i)
        .collect::<Vec<i32>>()
        .into_sexp_altrep()
}

/// Return a boxed integer slice to R as ALTREP.
///
/// @param n Length of the vector.
/// @export
#[miniextendr(prefer = "lazy")]
pub fn boxed_data_altrep(n: i32) -> Box<[i32]> {
    if n < 0 {
        panic!("boxed_data_altrep: n must be >= 0");
    }
    (0..n).collect()
}
// endregion

// region: Benchmark Functions - Direct Comparison

/// Create a vector of given size using regular copy (IntoR)
///
/// @param n Length of the vector.
/// @export
#[miniextendr]
pub fn bench_vec_copy(n: i32) -> SEXP {
    if n < 0 {
        panic!("n must be >= 0");
    }
    // This benchmark must always copy, even with the package threshold.
    vec![0; usize::try_from(n).unwrap()].into_sexp()
}

/// Create a vector of given size using ALTREP zero-copy
///
/// @param n Length of the vector.
/// @export
#[miniextendr]
pub fn bench_vec_altrep(n: i32) -> SEXP {
    use miniextendr_api::IntoRAltrep;
    if n < 0 {
        panic!("n must be >= 0");
    }
    vec![0; usize::try_from(n).unwrap()].into_sexp_altrep() // Zero-copy
}
// endregion

// region: ConstantLogical: All TRUE or all FALSE

// NEW PATTERN: single struct, no wrapper needed.
// `#[derive(AltrepLogical)]` generates everything: TypedExternal, AltrepClass,
// RegisterAltrep, IntoR, linkme entry, Ref/Mut accessor types.
#[derive(miniextendr_api::AltrepLogical)]
#[altrep(len = "len", elt = "value", dataptr, class = "ConstantLogical")]
pub struct ConstantLogicalData {
    value: Logical,
    len: usize,
    materialized: Option<Vec<i32>>,
}

impl miniextendr_api::altrep_data::AltrepDataptr<i32> for ConstantLogicalData {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        if self.materialized.is_none() {
            let value = self.value.to_r_int();
            let data = vec![value; self.len];
            self.materialized = Some(data);
        }
        self.materialized.as_mut().map(|v| v.as_mut_ptr())
    }

    fn dataptr_or_null(&self) -> Option<*const i32> {
        self.materialized.as_ref().map(|v| v.as_ptr())
    }
}

/// Create a constant-value logical ALTREP vector.
/// @rdname constant_altrep
/// @param value Integer encoding of the logical value (0 = FALSE, NA_integer_ = NA, other = TRUE).
/// @param n Number of elements.
/// @return An ALTREP logical vector.
/// @export
#[miniextendr]
pub fn constant_logical(value: Option<i32>, n: i32) -> SEXP {
    let logical_value = match value {
        None => Logical::Na,
        Some(0) => Logical::False,
        Some(_) => Logical::True,
    };
    let data = ConstantLogicalData {
        value: logical_value,
        len: n as usize,
        materialized: None,
    };
    data.into_sexp()
}
// endregion

// region: LogicalVec: Vec<Logical> wrapper (preserves NA)

#[derive(miniextendr_api::AltrepLogical)]
#[altrep(class = "LogicalVec", manual, serialize)]
pub struct LogicalVecData {
    data: Vec<Logical>,
}

impl AltrepLen for LogicalVecData {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltLogicalData for LogicalVecData {
    fn elt(&self, i: usize) -> Logical {
        self.data[i]
    }

    fn no_na(&self) -> Option<bool> {
        Some(!self.data.iter().any(|v| matches!(v, Logical::Na)))
    }

    fn sum(&self, na_rm: bool) -> Option<i64> {
        let mut total = 0i64;
        for v in &self.data {
            match v {
                Logical::True => total += 1,
                Logical::False => {}
                Logical::Na => {
                    if !na_rm {
                        return None;
                    }
                }
            }
        }
        Some(total)
    }
}

// Implement serialization support for LogicalVecData
impl miniextendr_api::altrep_data::AltrepSerialize for LogicalVecData {
    fn serialized_state(&self) -> SEXP {
        // Serialize as a regular logical vector
        // NA_LOGICAL in R is the same as NA_INTEGER = i32::MIN
        const NA_LOGICAL: i32 = i32::MIN;
        unsafe {
            use miniextendr_api::SEXPTYPE;
            use miniextendr_api::prelude::SexpExt;
            use miniextendr_api::sys::Rf_allocVector;
            let n = self.data.len();
            let state = Rf_allocVector(SEXPTYPE::LGLSXP, n as isize);
            for (i, v) in self.data.iter().enumerate() {
                let raw = match v {
                    Logical::True => 1,
                    Logical::False => 0,
                    Logical::Na => NA_LOGICAL,
                };
                state.set_logical_elt(i as isize, raw);
            }
            state
        }
    }

    fn unserialize(state: SEXP) -> Option<Self> {
        {
            use miniextendr_api::prelude::SexpExt;
            let n = state.len();
            let mut data = Vec::with_capacity(n);
            for i in 0..n {
                let raw = state.logical_elt(i as isize);
                let v = if raw.is_na() {
                    Logical::Na
                } else if raw != 0 {
                    Logical::True
                } else {
                    Logical::False
                };
                data.push(v);
            }
            Some(LogicalVecData { data })
        }
    }
}

// endregion

// region: LazyString: Lazily-generated strings

#[derive(miniextendr_api::AltrepString)]
#[altrep(class = "LazyString", manual)]
pub struct LazyStringData {
    pub prefix: String,
    pub len: usize,
}

impl AltrepLen for LazyStringData {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltStringData for LazyStringData {
    fn elt(&self, _i: usize) -> Option<&str> {
        // Note: For a real implementation you'd want to cache generated strings
        // Since we can't return a reference to a newly created String, return None
        // which triggers R's default behavior (NA)
        None
    }
    fn no_na(&self) -> Option<bool> {
        Some(false)
    } // We return None which is like NA
}

/// Create a lazy string ALTREP that computes elements on demand.
/// @rdname lazy_string_altrep
/// @param prefix String prefix for generated elements.
/// @param n Number of strings for `lazy_string()` or total number of bytes
///   for `repeating_raw()`, not the number of pattern repetitions.
/// @return An ALTREP string vector.
/// @export
#[miniextendr]
pub fn lazy_string(prefix: &str, n: i32) -> SEXP {
    let data = LazyStringData {
        prefix: prefix.to_string(),
        len: n as usize,
    };
    data.into_sexp()
}
// endregion

// region: RepeatingRaw: Repeating byte pattern

#[derive(miniextendr_api::AltrepRaw)]
#[altrep(class = "RepeatingRaw", manual)]
pub struct RepeatingRawData {
    pattern: Vec<u8>,
    total_len: usize,
}

impl AltrepLen for RepeatingRawData {
    fn altrep_len(&self) -> usize {
        self.total_len
    }
}

impl AltRawData for RepeatingRawData {
    fn elt(&self, i: usize) -> u8 {
        if self.pattern.is_empty() {
            0
        } else {
            self.pattern[i % self.pattern.len()]
        }
    }
}

/// Create a repeating raw byte pattern ALTREP vector.
/// @rdname lazy_string_altrep
/// @param pattern A raw vector containing the byte pattern to repeat.
/// @return An ALTREP raw vector.
/// @export
#[miniextendr]
pub fn repeating_raw(pattern: &[u8], n: i32) -> SEXP {
    let data = RepeatingRawData {
        pattern: pattern.to_vec(),
        total_len: n as usize,
    };
    data.into_sexp()
}

// endregion

// region: UnitCircle: Complex numbers on the unit circle (e^(i*theta))
// This demonstrates ALTREP for complex vectors

use miniextendr_api::Rcomplex;
use miniextendr_api::altrep_data::AltComplexData;

#[derive(miniextendr_api::AltrepComplex)]
#[altrep(class = "UnitCircle", manual)]
pub struct UnitCircleData {
    /// Number of points on the unit circle
    n: usize,
}

impl AltrepLen for UnitCircleData {
    fn altrep_len(&self) -> usize {
        self.n
    }
}

impl AltComplexData for UnitCircleData {
    fn elt(&self, i: usize) -> Rcomplex {
        // Generate e^(i * 2π * k/n) = cos(2πk/n) + i*sin(2πk/n)
        let theta = 2.0 * std::f64::consts::PI * (i as f64) / (self.n as f64);
        Rcomplex {
            r: theta.cos(),
            i: theta.sin(),
        }
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [Rcomplex]) -> usize {
        let end = (start + len).min(self.n);
        for (buf_i, i) in (start..end).enumerate() {
            buf[buf_i] = self.elt(i);
        }
        end - start
    }
}

/// Create a complex ALTREP of `n` points on the unit circle (`exp(i*2*pi*k/n)`).
/// @rdname altrep_special
/// @param n Number of points on the unit circle for `unit_circle()`. For
///   `boxed_ints()` and `leaked_ints()`, the integers run from 1 through `n`.
/// @return An ALTREP complex vector.
/// @export
#[miniextendr]
pub fn unit_circle(n: i32) -> SEXP {
    let data = UnitCircleData { n: n as usize };
    data.into_sexp()
}

// endregion

// region: IntegerSequenceList: List where each element is an integer vector 1:i
// This demonstrates ALTREP for list vectors (VECSXP)

#[derive(miniextendr_api::AltrepList)]
#[altrep(class = "IntegerSequenceList", manual)]
pub struct IntegerSequenceListData {
    /// Number of elements in the list
    n: usize,
}

impl AltrepLen for IntegerSequenceListData {
    fn altrep_len(&self) -> usize {
        self.n
    }
}

impl AltListData for IntegerSequenceListData {
    fn elt(&self, i: usize) -> SEXP {
        // Each element is an integer vector from 1 to (i+1)
        // Element 1: c(1L)
        // Element 2: c(1L, 2L)
        // Element 3: c(1L, 2L, 3L)
        // etc.
        let seq: Vec<i32> = (1..=((i + 1) as i32)).collect();
        seq.into_sexp()
    }
}

/// Create a list ALTREP where each element is an integer sequence.
///
/// @param n Number of elements in the list.
/// @return A list where element i contains the vector 1:i.
/// @examples
/// lst <- integer_sequence_list(3L)
/// lst[[1]]  # c(1L)
/// lst[[2]]  # c(1L, 2L)
/// lst[[3]]  # c(1L, 2L, 3L)
/// @export
#[miniextendr]
pub fn integer_sequence_list(n: i32) -> SEXP {
    let data = IntegerSequenceListData { n: n as usize };
    data.into_sexp()
}
// endregion

// region: SimpleVecInt: Vec<i32> wrapper (simplest example)

#[derive(miniextendr_api::AltrepInteger)]
#[altrep(class = "SimpleVecInt", manual, dataptr, serialize)]
pub struct SimpleVecIntData {
    data: Vec<i32>,
}

impl AltrepLen for SimpleVecIntData {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltIntegerData for SimpleVecIntData {
    fn elt(&self, i: usize) -> i32 {
        self.data[i]
    }
    fn as_slice(&self) -> Option<&[i32]> {
        Some(&self.data)
    }
}

impl miniextendr_api::altrep_data::AltrepDataptr<i32> for SimpleVecIntData {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        Some(self.data.as_mut_ptr())
    }
    fn dataptr_or_null(&self) -> Option<*const i32> {
        Some(self.data.as_ptr())
    }
}

impl miniextendr_api::altrep_data::AltrepSerialize for SimpleVecIntData {
    fn serialized_state(&self) -> miniextendr_api::SEXP {
        <Vec<i32> as miniextendr_api::altrep_data::AltrepSerialize>::serialized_state(&self.data)
    }
    fn unserialize(state: miniextendr_api::SEXP) -> Option<Self> {
        <Vec<i32> as miniextendr_api::altrep_data::AltrepSerialize>::unserialize(state)
            .map(|data| Self { data })
    }
}

// endregion

// region: SimpleVecString: Vec<Option<String>> wrapper (preserves NA)

#[derive(miniextendr_api::AltrepString)]
#[altrep(class = "SimpleVecString", manual, dataptr, serialize)]
pub struct StringVecData {
    data: Vec<Option<String>>,
}

impl AltrepLen for StringVecData {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltStringData for StringVecData {
    fn elt(&self, i: usize) -> Option<&str> {
        self.data[i].as_deref()
    }

    fn no_na(&self) -> Option<bool> {
        Some(!self.data.iter().any(|v| v.is_none()))
    }
}

impl miniextendr_api::altrep_data::AltrepSerialize for StringVecData {
    fn serialized_state(&self) -> miniextendr_api::SEXP {
        <Vec<Option<String>> as miniextendr_api::altrep_data::AltrepSerialize>::serialized_state(
            &self.data,
        )
    }
    fn unserialize(state: miniextendr_api::SEXP) -> Option<Self> {
        <Vec<Option<String>> as miniextendr_api::altrep_data::AltrepSerialize>::unserialize(state)
            .map(|data| Self { data })
    }
}

// endregion

// region: SimpleVecRaw: Vec<u8> wrapper

#[derive(miniextendr_api::AltrepRaw)]
#[altrep(class = "SimpleVecRaw", manual, dataptr, serialize)]
pub struct SimpleVecRawData {
    data: Vec<u8>,
}

impl AltrepLen for SimpleVecRawData {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltRawData for SimpleVecRawData {
    fn elt(&self, i: usize) -> u8 {
        self.data[i]
    }
    fn as_slice(&self) -> Option<&[u8]> {
        Some(&self.data)
    }
}

impl miniextendr_api::altrep_data::AltrepDataptr<u8> for SimpleVecRawData {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut u8> {
        Some(self.data.as_mut_ptr())
    }
    fn dataptr_or_null(&self) -> Option<*const u8> {
        Some(self.data.as_ptr())
    }
}

impl miniextendr_api::altrep_data::AltrepSerialize for SimpleVecRawData {
    fn serialized_state(&self) -> miniextendr_api::SEXP {
        <Vec<u8> as miniextendr_api::altrep_data::AltrepSerialize>::serialized_state(&self.data)
    }
    fn unserialize(state: miniextendr_api::SEXP) -> Option<Self> {
        <Vec<u8> as miniextendr_api::altrep_data::AltrepSerialize>::unserialize(state)
            .map(|data| Self { data })
    }
}

// endregion

// region: InferredVecReal: Vec<f64> wrapper with base type inferred from inner type

/// ALTREP class wrapper for inferred real vector.
#[derive(miniextendr_api::AltrepReal)]
#[altrep(class = "InferredVecReal", manual, dataptr, serialize)]
pub struct InferredVecRealData {
    data: Vec<f64>,
}

impl AltrepLen for InferredVecRealData {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltRealData for InferredVecRealData {
    fn elt(&self, i: usize) -> f64 {
        self.data[i]
    }
    fn as_slice(&self) -> Option<&[f64]> {
        Some(&self.data)
    }
}

impl miniextendr_api::altrep_data::AltrepDataptr<f64> for InferredVecRealData {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut f64> {
        Some(self.data.as_mut_ptr())
    }
    fn dataptr_or_null(&self) -> Option<*const f64> {
        Some(self.data.as_ptr())
    }
}

impl miniextendr_api::altrep_data::AltrepSerialize for InferredVecRealData {
    fn serialized_state(&self) -> miniextendr_api::SEXP {
        <Vec<f64> as miniextendr_api::altrep_data::AltrepSerialize>::serialized_state(&self.data)
    }
    fn unserialize(state: miniextendr_api::SEXP) -> Option<Self> {
        <Vec<f64> as miniextendr_api::altrep_data::AltrepSerialize>::unserialize(state)
            .map(|data| Self { data })
    }
}

// endregion

// region: BoxedInts: Box<[i32]> wrapper (owned slice example)

/// ALTREP class wrapper for boxed integer slice.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(class = "BoxedInts", manual, dataptr, serialize)]
pub struct BoxedIntsData {
    data: Box<[i32]>,
}

impl AltrepLen for BoxedIntsData {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltIntegerData for BoxedIntsData {
    fn elt(&self, i: usize) -> i32 {
        self.data[i]
    }
    fn as_slice(&self) -> Option<&[i32]> {
        Some(&self.data)
    }
}

impl miniextendr_api::altrep_data::AltrepDataptr<i32> for BoxedIntsData {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        Some(self.data.as_mut_ptr())
    }
    fn dataptr_or_null(&self) -> Option<*const i32> {
        Some(self.data.as_ptr())
    }
}

impl miniextendr_api::altrep_data::AltrepSerialize for BoxedIntsData {
    fn serialized_state(&self) -> miniextendr_api::SEXP {
        <Box<[i32]> as miniextendr_api::altrep_data::AltrepSerialize>::serialized_state(&self.data)
    }
    fn unserialize(state: miniextendr_api::SEXP) -> Option<Self> {
        <Box<[i32]> as miniextendr_api::altrep_data::AltrepSerialize>::unserialize(state)
            .map(|data| Self { data })
    }
}

/// Create an ALTREP integer vector backed by a boxed slice (`Box<[i32]>`).
/// @rdname altrep_special
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn boxed_ints(n: i32) -> SEXP {
    let data: Box<[i32]> = (1..=n).collect::<Vec<_>>().into_boxed_slice();
    BoxedIntsData { data }.into_sexp()
}
// endregion

// region: StaticInts: &'static [i32] wrapper (static slice example)

/// Static data that lives for the entire program lifetime
///
/// Data to showcase functionality
static STATIC_INTS: [i32; 5] = [10, 20, 30, 40, 50];

/// ALTREP class wrapper for static integer slice.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(class = "StaticInts", manual, dataptr)]
pub struct StaticIntsData {
    data: &'static [i32],
}

impl AltrepLen for StaticIntsData {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltIntegerData for StaticIntsData {
    fn elt(&self, i: usize) -> i32 {
        self.data[i]
    }
    fn as_slice(&self) -> Option<&[i32]> {
        Some(self.data)
    }
}

impl miniextendr_api::altrep_data::AltrepDataptr<i32> for StaticIntsData {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        // Static data is read-only — no mutable pointer available
        None
    }
    fn dataptr_or_null(&self) -> Option<*const i32> {
        Some(self.data.as_ptr())
    }
}

/// Create an ALTREP integer vector backed by a static slice (`&'static [i32]`).
/// @rdname altrep_special
/// @return An ALTREP integer vector with values 10, 20, 30, 40, 50.
/// @export
#[miniextendr]
pub fn static_ints() -> SEXP {
    StaticIntsData {
        data: &STATIC_INTS[..],
    }
    .into_sexp()
}

/// Create an ALTREP integer vector from a leaked Box (demonstrates Box::leak for 'static lifetime).
/// @rdname altrep_special
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn leaked_ints(n: i32) -> SEXP {
    // Create data and leak it to get 'static lifetime
    let data: Vec<i32> = (1..=n).collect();
    let leaked: &'static [i32] = Box::leak(data.into_boxed_slice());
    StaticIntsData { data: leaked }.into_sexp()
}

// endregion

// region: StaticStrings: &'static [&'static str] wrapper

/// Static string data
///
/// Data to showcase functionality
static STATIC_STRINGS: [&str; 4] = ["alpha", "beta", "gamma", "delta"];

/// ALTREP class wrapper for static string slice.
#[derive(miniextendr_api::AltrepString)]
#[altrep(class = "StaticStrings", manual, dataptr)]
pub struct StaticStringsData {
    data: &'static [&'static str],
}

impl AltrepLen for StaticStringsData {
    fn altrep_len(&self) -> usize {
        self.data.len()
    }
}

impl AltStringData for StaticStringsData {
    fn elt(&self, i: usize) -> Option<&str> {
        Some(self.data[i])
    }

    fn no_na(&self) -> Option<bool> {
        Some(true) // Static string slices never contain NA
    }
}

/// Create an ALTREP string vector backed by a static string slice.
/// @rdname altrep_special
/// @return An ALTREP string vector with 4 static entries.
/// @export
#[miniextendr]
pub fn static_strings() -> SEXP {
    StaticStringsData {
        data: &STATIC_STRINGS[..],
    }
    .into_sexp()
}

// endregion

// region: ListData: list-backed ALTREP (stores original list SEXP)

#[derive(miniextendr_api::AltrepList)]
#[altrep(class = "ListData", manual)]
pub struct ListData {
    list: SEXP,
    len: usize,
}

impl Drop for ListData {
    fn drop(&mut self) {
        unsafe {
            if self.list != miniextendr_api::SEXP::nil() {
                miniextendr_api::sys::R_ReleaseObject(self.list);
            }
        }
    }
}

impl AltrepLen for ListData {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltListData for ListData {
    fn elt(&self, i: usize) -> SEXP {
        use miniextendr_api::prelude::SexpExt;
        self.list.vector_elt(i as miniextendr_api::R_xlen_t)
    }
}

// endregion

// region: Builtin ALTREP test fixtures
//
// These demonstrate ALTREP support using the `Altrep<T>` marker type.
// The marker type opts into ALTREP representation for standard types
// that would otherwise be eagerly copied to R.
//
// Without `Altrep<T>`:
//   fn foo() -> Vec<i32>  // Copies all data to R immediately
//
// With `Altrep<T>`:
//   fn foo() -> Altrep<Vec<i32>>  // Data stays in Rust, accessed on-demand

/// Create an integer ALTREP from a collected range iterator.
/// @rdname altrep_iterators
/// @param from Start of range (inclusive).
/// @param to End of range (exclusive).
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn iter_int_range(from: i32, to: i32) -> Altrep<Vec<i32>> {
    Altrep((from..to).collect())
}

/// Create a real ALTREP of squared values (0, 1, 4, 9, ...) via iterator collect.
/// @rdname altrep_iterators
/// @param n Number of elements.
/// @return An ALTREP real vector.
/// @export
#[miniextendr]
pub fn iter_real_squares(n: i32) -> Altrep<Vec<f64>> {
    let len = n.max(0) as usize;
    Altrep((0..len).map(|i| (i * i) as f64).collect())
}

/// Create an alternating TRUE/FALSE logical ALTREP via iterator collect.
/// @rdname altrep_iterators
/// @param n Number of elements.
/// @return An ALTREP logical vector.
/// @export
#[miniextendr]
pub fn iter_logical_alternating(n: i32) -> Altrep<Vec<bool>> {
    let len = n.max(0) as usize;
    Altrep((0..len).map(|i| i % 2 == 0).collect())
}

/// Create a raw bytes ALTREP via iterator collect (cycling 0..255).
/// @rdname altrep_iterators
/// @param n Number of elements.
/// @return An ALTREP raw vector.
/// @export
#[miniextendr]
pub fn iter_raw_bytes(n: i32) -> Altrep<Vec<u8>> {
    let len = n.max(0) as usize;
    Altrep((0..len).map(|i| (i % 256) as u8).collect())
}

/// Create a string ALTREP via iterator collect ("item_0", "item_1", ...).
/// @rdname altrep_iterators
/// @param n Number of elements.
/// @return An ALTREP string vector.
/// @export
#[miniextendr]
pub fn iter_string_items(n: i32) -> Altrep<Vec<String>> {
    let len = n.max(0) as usize;
    Altrep((0..len).map(|i| format!("item_{}", i)).collect())
}

// Note: iter_complex_spiral removed - Vec<Rcomplex> doesn't have builtin ALTREP support
// Use unit_circle() for complex ALTREP testing instead

/// Create an integer ALTREP from u16-range values coerced to i32 via iterator collect.
/// @rdname altrep_iterators
/// @param n Number of elements.
/// @return An ALTREP integer vector (0, 100, 200, ...).
/// @export
#[miniextendr]
pub fn iter_int_from_u16(n: i32) -> Altrep<Vec<i32>> {
    let len = n.max(0) as usize;
    Altrep((0..len).map(|i| (i * 100) as i32).collect())
}

/// Create a real ALTREP from f32-precision values coerced to f64 via iterator collect.
/// @rdname altrep_iterators
/// @param n Number of elements.
/// @return An ALTREP real vector (0.0, 1.5, 3.0, ...).
/// @export
#[miniextendr]
pub fn iter_real_from_f32(n: i32) -> Altrep<Vec<f64>> {
    let len = n.max(0) as usize;
    Altrep((0..len).map(|i| i as f64 * 1.5).collect())
}

/// Create a `Vec<i32>` ALTREP integer vector.
/// @rdname altrep_vec
/// @param n Number of elements.
/// @return An ALTREP integer vector (1..=n).
/// @export
#[miniextendr]
pub fn vec_int_altrep(n: i32) -> Altrep<Vec<i32>> {
    let len = n.max(0) as usize;
    Altrep((1..=len as i32).collect())
}

/// Create a `Vec<f64>` ALTREP real vector.
/// @rdname altrep_vec
/// @param n Number of elements.
/// @return An ALTREP real vector (0.5, 1.0, 1.5, ...).
/// @export
#[miniextendr]
pub fn vec_real_altrep(n: i32) -> Altrep<Vec<f64>> {
    let len = n.max(0) as usize;
    Altrep((1..=len).map(|i| i as f64 * 0.5).collect())
}

/// Wrap a double vector, bit for bit, in the built-in `Vec<f64>` ALTREP class,
/// so R's `anyNA()` / `sum()` / `min()` / `max()` go through its `no_na` /
/// `sum` / `min` / `max` methods.
/// @param x A double vector.
#[miniextendr(noexport)]
pub fn vec_real_altrep_from(x: Vec<f64>) -> Altrep<Vec<f64>> {
    Altrep(x)
}

/// Create a `Vec<Rcomplex>` ALTREP complex vector.
/// @rdname altrep_vec
/// @param n Number of elements.
/// @return An ALTREP complex vector (k + -k*i for k in 0..n).
/// @export
#[miniextendr]
pub fn vec_complex_altrep(n: i32) -> Altrep<Vec<Rcomplex>> {
    let len = n.max(0) as usize;
    Altrep(
        (0..len)
            .map(|i| Rcomplex {
                r: i as f64,
                i: -(i as f64),
            })
            .collect(),
    )
}

/// A fixed-size integer array as ALTREP: R reads the `[i32; 3]` itself.
#[miniextendr(noexport)]
pub fn array_int_altrep() -> Altrep<[i32; 3]> {
    Altrep([1, 2, 3])
}

/// A fixed-size string array as ALTREP.
#[miniextendr(noexport)]
pub fn array_string_altrep() -> Altrep<[String; 2]> {
    Altrep([String::from("one"), String::from("two")])
}

/// A boxed unsized marker: R gets the boxed slice without a copy.
#[miniextendr(noexport)]
pub fn boxed_slice_marker_altrep() -> Box<Altrep<[f64]>> {
    Box::new(Altrep([0.5, 1.5, 2.5]))
}

/// Create a Box<\[f64\]> ALTREP real vector.
/// @rdname altrep_vec
/// @param n Number of elements.
/// @return An ALTREP real vector backed by a boxed slice.
/// @export
#[miniextendr]
pub fn boxed_reals(n: i32) -> Altrep<Box<[f64]>> {
    let len = n.max(0) as usize;
    let data: Box<[f64]> = (1..=len)
        .map(|i| i as f64 * 1.5)
        .collect::<Vec<_>>()
        .into_boxed_slice();
    Altrep(data)
}

/// Create a Box<\[bool\]> ALTREP logical vector.
/// @rdname altrep_vec
/// @param n Number of elements.
/// @return An ALTREP logical vector (alternating TRUE/FALSE) backed by a boxed slice.
/// @export
#[miniextendr]
pub fn boxed_logicals(n: i32) -> Altrep<Box<[bool]>> {
    let len = n.max(0) as usize;
    let data: Box<[bool]> = (0..len)
        .map(|i| i % 2 == 0)
        .collect::<Vec<_>>()
        .into_boxed_slice();
    Altrep(data)
}

/// Create a Box<\[u8\]> ALTREP raw vector.
/// @rdname altrep_vec
/// @param n Number of elements.
/// @return An ALTREP raw vector backed by a boxed slice.
/// @export
#[miniextendr]
pub fn boxed_raw(n: i32) -> Altrep<Box<[u8]>> {
    let len = n.max(0) as usize;
    let data: Box<[u8]> = (0..len)
        .map(|i| (i % 256) as u8)
        .collect::<Vec<_>>()
        .into_boxed_slice();
    Altrep(data)
}

/// Create a Box<\[String\]> ALTREP string vector.
/// @rdname altrep_vec
/// @param n Number of elements.
/// @return An ALTREP string vector backed by a boxed slice.
/// @export
#[miniextendr]
pub fn boxed_strings(n: i32) -> Altrep<Box<[String]>> {
    let len = n.max(0) as usize;
    let data: Box<[String]> = (0..len)
        .map(|i| format!("boxed_{}", i))
        .collect::<Vec<_>>()
        .into_boxed_slice();
    Altrep(data)
}

/// Create a Box<\[Rcomplex\]> ALTREP complex vector.
/// @rdname altrep_vec
/// @param n Number of elements.
/// @return An ALTREP complex vector backed by a boxed slice.
/// @export
#[miniextendr]
pub fn boxed_complex(n: i32) -> Altrep<Box<[Rcomplex]>> {
    let len = n.max(0) as usize;
    let data: Box<[Rcomplex]> = (0..len)
        .map(|i| Rcomplex {
            r: i as f64 + 0.25,
            i: i as f64 + 0.75,
        })
        .collect::<Vec<_>>()
        .into_boxed_slice();
    Altrep(data)
}

/// Create a `Range<i32>` ALTREP integer vector.
/// @rdname altrep_vec
/// @param from Start of range (inclusive).
/// @param to End of range (exclusive).
/// @return An ALTREP integer vector backed by a Rust range.
/// @export
#[miniextendr]
pub fn range_int_altrep(from: i32, to: i32) -> Altrep<std::ops::Range<i32>> {
    Altrep(from..to)
}

/// Create a `Range<i64>` ALTREP real vector (i64 stored as f64 bit patterns).
/// @rdname altrep_vec
/// @param from Start of range (inclusive).
/// @param to End of range (exclusive).
/// @return An ALTREP real vector backed by a Rust i64 range.
/// @export
#[miniextendr]
pub fn range_i64_altrep(from: i64, to: i64) -> Altrep<std::ops::Range<i64>> {
    Altrep(from..to)
}

/// Create a `Range<f64>` ALTREP real vector.
/// @rdname altrep_vec
/// @param from Start of range (inclusive).
/// @param to End of range (exclusive).
/// @return An ALTREP real vector backed by a Rust f64 range.
/// @export
#[miniextendr]
pub fn range_real_altrep(from: f64, to: f64) -> Altrep<std::ops::Range<f64>> {
    Altrep(from..to)
}

// endregion

// region: Sparse iterator ALTREP test fixtures
//
// These demonstrate the sparse iterator ALTREP types that use Iterator::nth()
// to skip elements efficiently. Unlike the prefix-caching variants, sparse
// iterators only cache accessed elements and skip intermediate ones.

use miniextendr_api::altrep_data::{
    SparseIterIntData, SparseIterLogicalData, SparseIterRawData, SparseIterRealData,
};

/// Type alias for boxed iterator producing i32
type BoxedIntIter = Box<dyn Iterator<Item = i32>>;

/// Wrapper for sparse integer iterator ALTREP
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(class = "SparseIntIter", manual)]
pub struct SparseIntIterData {
    inner: SparseIterIntData<BoxedIntIter>,
}

impl AltrepLen for SparseIntIterData {
    fn altrep_len(&self) -> usize {
        self.inner.altrep_len()
    }
}

impl miniextendr_api::altrep_data::AltIntegerData for SparseIntIterData {
    fn elt(&self, i: usize) -> i32 {
        self.inner.elt(i)
    }

    fn as_slice(&self) -> Option<&[i32]> {
        None // Sparse storage cannot provide contiguous slice
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [i32]) -> usize {
        self.inner.get_region(start, len, buf)
    }
}

/// Create a sparse integer iterator ALTREP that skips elements.
///
/// Elements are computed on-demand using Iterator::nth(). Once an element
/// is skipped (a higher index is accessed first), it cannot be retrieved
/// and will return NA.
///
/// @rdname sparse_altrep
/// @param from Inclusive start of `sparse_iter_int()` or first value of
///   `sparse_iter_real()`, as in `seq(from, by = step, length.out = length_out)`.
/// @param to End value (exclusive).
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn sparse_iter_int(from: i32, to: i32) -> SEXP {
    let len = (to - from).max(0) as usize;
    let start = from;
    let iter: BoxedIntIter = Box::new((0..len as i32).map(move |i| start + i));
    let data = SparseIntIterData {
        inner: SparseIterIntData::from_iter(iter, len),
    };
    data.into_sexp()
}

/// Create a sparse integer iterator ALTREP that generates squares (0, 1, 4, 9, ...).
/// @rdname sparse_altrep
/// @param n Number of elements.
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn sparse_iter_int_squares(n: i32) -> SEXP {
    let len = n.max(0) as usize;
    let iter: BoxedIntIter = Box::new((0..len as i32).map(|i| i * i));
    let data = SparseIntIterData {
        inner: SparseIterIntData::from_iter(iter, len),
    };
    data.into_sexp()
}

/// Create a sparse integer iterator ALTREP whose source ends early.
///
/// The source yields `1..=produced` but the vector declares `len` elements,
/// so the elements past the source's end read as NA.
/// @rdname sparse_altrep
/// @param produced Number of values the source yields before it ends.
/// @param len Declared vector length.
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn sparse_iter_int_short(produced: i32, len: i32) -> SEXP {
    let iter: BoxedIntIter = Box::new(1..=produced);
    let data = SparseIntIterData {
        inner: SparseIterIntData::from_iter(iter, usize::try_from(len).unwrap_or(0)),
    };
    data.into_sexp()
}

/// Create a sparse integer iterator ALTREP over a source that is not fused.
///
/// The source yields `1..=produced`, then ends once, then yields 100, 101, ...
/// forever. The vector treats the first end as final, so it never reads the
/// values after it.
/// @rdname sparse_altrep
/// @param produced Number of values the source yields before it ends.
/// @param len Declared vector length.
/// @return An ALTREP integer vector.
/// @export
#[miniextendr]
pub fn sparse_iter_int_resuming(produced: i32, len: i32) -> SEXP {
    let mut next = 1;
    let mut ended = false;
    let iter: BoxedIntIter = Box::new(std::iter::from_fn(move || {
        if next > produced && !ended {
            ended = true;
            next = 100;
            return None;
        }
        next += 1;
        Some(next - 1)
    }));
    let data = SparseIntIterData {
        inner: SparseIterIntData::from_iter(iter, usize::try_from(len).unwrap_or(0)),
    };
    data.into_sexp()
}

/// Type alias for boxed iterator producing f64
type BoxedRealIter = Box<dyn Iterator<Item = f64>>;

/// Wrapper for sparse real iterator ALTREP
#[derive(miniextendr_api::AltrepReal)]
#[altrep(class = "SparseRealIter", manual)]
pub struct SparseRealIterData {
    inner: SparseIterRealData<BoxedRealIter>,
}

impl AltrepLen for SparseRealIterData {
    fn altrep_len(&self) -> usize {
        self.inner.altrep_len()
    }
}

impl miniextendr_api::altrep_data::AltRealData for SparseRealIterData {
    fn elt(&self, i: usize) -> f64 {
        self.inner.elt(i)
    }

    fn as_slice(&self) -> Option<&[f64]> {
        None
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [f64]) -> usize {
        self.inner.get_region(start, len, buf)
    }
}

/// Create a sparse real iterator ALTREP with arithmetic progression.
/// @rdname sparse_altrep
/// @param step Step between consecutive elements (`by` in base R's `seq()`).
/// @param length_out Number of elements (`length.out` in base R's `seq()`).
/// @return An ALTREP real vector.
/// @export
#[miniextendr]
pub fn sparse_iter_real(from: f64, step: f64, length_out: i32) -> SEXP {
    assert!(from.is_finite(), "from must be finite");
    let len = usize::try_from(length_out).expect("length_out must be non-negative");
    let iter: BoxedRealIter = Box::new((0..len).map(move |i| from + (i as f64) * step));
    let data = SparseRealIterData {
        inner: SparseIterRealData::from_iter(iter, len),
    };
    data.into_sexp()
}

/// Type alias for boxed iterator producing bool
type BoxedLogicalIter = Box<dyn Iterator<Item = bool>>;

/// Wrapper for sparse logical iterator ALTREP
#[derive(miniextendr_api::AltrepLogical)]
#[altrep(class = "SparseLogicalIter", manual)]
pub struct SparseLogicalIterData {
    inner: SparseIterLogicalData<BoxedLogicalIter>,
}

impl AltrepLen for SparseLogicalIterData {
    fn altrep_len(&self) -> usize {
        self.inner.altrep_len()
    }
}

impl miniextendr_api::altrep_data::AltLogicalData for SparseLogicalIterData {
    fn elt(&self, i: usize) -> miniextendr_api::altrep_data::Logical {
        self.inner.elt(i)
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [i32]) -> usize {
        self.inner.get_region(start, len, buf)
    }
}

/// Create a sparse logical iterator ALTREP (alternating TRUE/FALSE).
/// @rdname sparse_altrep
/// @param n Number of elements.
/// @return An ALTREP logical vector.
/// @export
#[miniextendr]
pub fn sparse_iter_logical(n: i32) -> SEXP {
    let len = n.max(0) as usize;
    let iter: BoxedLogicalIter = Box::new((0..len).map(|i| i % 2 == 0));
    let data = SparseLogicalIterData {
        inner: SparseIterLogicalData::from_iter(iter, len),
    };
    data.into_sexp()
}

/// Type alias for boxed iterator producing u8
type BoxedRawIter = Box<dyn Iterator<Item = u8>>;

/// Wrapper for sparse raw iterator ALTREP
#[derive(miniextendr_api::AltrepRaw)]
#[altrep(class = "SparseRawIter", manual)]
pub struct SparseRawIterData {
    inner: SparseIterRawData<BoxedRawIter>,
}

impl AltrepLen for SparseRawIterData {
    fn altrep_len(&self) -> usize {
        self.inner.altrep_len()
    }
}

impl miniextendr_api::altrep_data::AltRawData for SparseRawIterData {
    fn elt(&self, i: usize) -> u8 {
        self.inner.elt(i)
    }

    fn as_slice(&self) -> Option<&[u8]> {
        None
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [u8]) -> usize {
        self.inner.get_region(start, len, buf)
    }
}

/// Create a sparse raw iterator ALTREP (cycling bytes 0..255).
/// @rdname sparse_altrep
/// @param n Number of elements.
/// @return An ALTREP raw vector.
/// @export
#[miniextendr]
pub fn sparse_iter_raw(n: i32) -> SEXP {
    let len = n.max(0) as usize;
    let iter: BoxedRawIter = Box::new((0..len).map(|i| (i % 256) as u8));
    let data = SparseRawIterData {
        inner: SparseIterRawData::from_iter(iter, len),
    };
    data.into_sexp()
}

// endregion

// region: vctrs classes

#[cfg(feature = "vctrs")]
mod vctrs_class_example;
#[cfg(feature = "vctrs")]
mod vctrs_derive_example;
#[cfg(feature = "vctrs")]
mod vctrs_payload_tests;
#[cfg(feature = "vctrs")]
mod vctrs_tests;

// endregion

// region: Feature detection

/// Returns a vector of enabled feature names for this build.
///
/// This function is useful for R tests to skip tests when features are not enabled.
///
/// @name miniextendr_enabled_features
/// @return A character vector of enabled feature names.
/// @examples
/// miniextendr_enabled_features()
/// @export
#[miniextendr]
pub fn miniextendr_enabled_features() -> Vec<&'static str> {
    let mut features = Vec::new();

    // Core features
    if cfg!(feature = "nonapi") {
        features.push("nonapi");
    }

    // Codegen selectors + diagnostics (denylisted in tools/detect-features.R;
    // only the scheduled feature-legs CI job builds with these on)
    if cfg!(feature = "strict-default") {
        features.push("strict-default");
    }
    if cfg!(feature = "coerce-default") {
        features.push("coerce-default");
    }
    if cfg!(feature = "no-preconditions-default") {
        features.push("no-preconditions-default");
    }
    if cfg!(feature = "r6-default") {
        features.push("r6-default");
    }
    if cfg!(feature = "s7-default") {
        features.push("s7-default");
    }
    if cfg!(feature = "growth-debug") {
        features.push("growth-debug");
    }
    if cfg!(feature = "macro-coverage") {
        features.push("macro-coverage");
    }

    // Optional crate features
    if cfg!(feature = "uuid") {
        features.push("uuid");
    }
    if cfg!(feature = "time") {
        features.push("time");
    }
    if cfg!(feature = "jiff") {
        features.push("jiff");
    }
    if cfg!(feature = "regex") {
        features.push("regex");
    }
    if cfg!(feature = "indexmap") {
        features.push("indexmap");
    }
    if cfg!(feature = "serde") {
        features.push("serde");
    }
    if cfg!(feature = "serde_json") {
        features.push("serde_json");
    }
    if cfg!(feature = "satellite") {
        features.push("satellite");
    }
    if cfg!(feature = "num-bigint") {
        features.push("num-bigint");
    }
    if cfg!(feature = "num-rational") {
        features.push("num-rational");
    }
    if cfg!(feature = "rust_decimal") {
        features.push("rust_decimal");
    }
    if cfg!(feature = "ordered-float") {
        features.push("ordered-float");
    }
    if cfg!(feature = "num-traits") {
        features.push("num-traits");
    }
    if cfg!(feature = "rand") {
        features.push("rand");
    }
    if cfg!(feature = "rand_distr") {
        features.push("rand_distr");
    }
    if cfg!(feature = "rayon") {
        features.push("rayon");
    }
    if cfg!(feature = "tokio") {
        features.push("tokio");
    }
    if cfg!(feature = "ndarray") {
        features.push("ndarray");
    }
    if cfg!(feature = "nalgebra") {
        features.push("nalgebra");
    }
    if cfg!(feature = "either") {
        features.push("either");
    }
    if cfg!(feature = "bytes") {
        features.push("bytes");
    }
    if cfg!(feature = "bitvec") {
        features.push("bitvec");
    }
    if cfg!(feature = "bitflags") {
        features.push("bitflags");
    }
    if cfg!(feature = "num-complex") {
        features.push("num-complex");
    }
    if cfg!(feature = "sha2") {
        features.push("sha2");
    }
    if cfg!(feature = "blake3") {
        features.push("blake3");
    }
    if cfg!(feature = "blas-lapack") {
        features.push("blas-lapack");
    }
    if cfg!(feature = "md5") {
        features.push("md5");
    }
    if cfg!(feature = "globset") {
        features.push("globset");
    }
    if cfg!(feature = "zstd") {
        features.push("zstd");
    }
    if cfg!(feature = "arrow") {
        features.push("arrow");
    }
    if cfg!(feature = "datafusion") {
        features.push("datafusion");
    }
    if cfg!(feature = "tabled") {
        features.push("tabled");
    }
    if cfg!(feature = "toml") {
        features.push("toml");
    }
    if cfg!(feature = "url") {
        features.push("url");
    }
    if cfg!(feature = "aho-corasick") {
        features.push("aho-corasick");
    }
    if cfg!(feature = "tinyvec") {
        features.push("tinyvec");
    }
    if cfg!(feature = "raw_conversions") {
        features.push("raw_conversions");
    }
    if cfg!(feature = "vctrs") {
        features.push("vctrs");
    }
    if cfg!(feature = "borsh") {
        features.push("borsh");
    }
    if cfg!(feature = "arrow") {
        features.push("arrow");
    }
    if cfg!(feature = "datafusion") {
        features.push("datafusion");
    }
    if cfg!(feature = "log") {
        features.push("log");
    }
    if cfg!(feature = "indicatif") {
        features.push("indicatif");
    }
    if cfg!(feature = "connections") {
        features.push("connections");
    }

    // Class systems (always available, not feature-gated)
    features.push("s7");

    features
}

// endregion
mod dataframe_collections_test;
