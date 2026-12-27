//! Tests that call crate-internal items while R runs. They embed R through
//! the shared `r_test_utils` harness (the same R thread as the `tests/`
//! binaries use), so they live in the lib's test binary instead of `tests/`.
//! Miri cannot call into R, so the R-driven modules are compiled out under it.

#[path = "../tests/common/r_test_utils.rs"]
mod r_test_utils;

pub(crate) use r_test_utils::with_r_thread;

#[cfg(not(miri))]
mod altrep_extract_subset;
#[cfg(not(miri))]
mod condition_roundtrip;
#[cfg(not(miri))]
mod deferred_conditions;
#[cfg(all(not(miri), any(feature = "rootcause", feature = "exn")))]
mod error_reports;
#[cfg(not(miri))]
mod externalptr_foreign;
#[cfg(not(miri))]
mod externalptr_reentry;
#[cfg(not(miri))]
mod match_arg_param;
#[cfg(not(miri))]
mod newtype_check;
#[cfg(all(
    not(miri),
    feature = "regex",
    feature = "globset",
    feature = "aho-corasick"
))]
mod pattern_adapters;
#[cfg(not(miri))]
mod plain_na_optional;
#[cfg(not(miri))]
mod trait_conversion_errors;
#[cfg(not(miri))]
mod trait_native_borrow;
#[cfg(not(miri))]
mod trait_sidecar_receivers;
#[cfg(not(miri))]
mod typed_conditions;
#[cfg(not(miri))]
mod unwind_protect;
