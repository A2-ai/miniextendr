//! Tests for explicit return-shaping wrappers (`AsList`, `AsExternalPtr`, `AsRNative`).
//!
//! These cover combinations where a type implements multiple conversion traits
//! (ExternalPtr, IntoList, RNativeType) to ensure the wrapper forces the
//! desired representation.

use miniextendr_api::convert::{AsExternalPtr, AsList, AsRNative};
use miniextendr_api::miniextendr;

#[repr(transparent)]
#[derive(
    Copy,
    Clone,
    Debug,
    miniextendr_api::ExternalPtr,
    miniextendr_api::RNativeType,
    miniextendr_api::IntoList,
)]
pub struct Hybrid(pub i32);

#[derive(Debug, miniextendr_api::ExternalPtr, miniextendr_api::IntoList)]
pub struct PtrList(pub i32);

#[repr(transparent)]
#[derive(Copy, Clone, Debug, miniextendr_api::RNativeType, miniextendr_api::IntoList)]
pub struct NativeList(pub i32);

// All traits present
#[miniextendr]
/// @title Prefer list conversion when multiple IntoR paths exist
/// @name convert_pref_tests
/// @rdname convert_pref_tests
/// @description Wraps a type implementing ExternalPtr, IntoList, and RNativeType with `AsList` to force VECSXP.
/// @param x An integer stored in the wrapped value.
/// @examples
/// hybrid_as_list(1L)
pub fn hybrid_as_list(x: i32) -> AsList<Hybrid> {
    AsList(Hybrid(x))
}

#[miniextendr]
/// @title Prefer external pointer conversion when multiple IntoR paths exist
/// @rdname convert_pref_tests
/// @description Uses `AsExternalPtr` to force EXTPTRSXP even though list/native are available.
/// @examples
/// hybrid_as_ptr(1L)
pub fn hybrid_as_ptr(x: i32) -> AsExternalPtr<Hybrid> {
    AsExternalPtr(Hybrid(x))
}

#[miniextendr]
/// @title Prefer native scalar conversion when multiple IntoR paths exist
/// @rdname convert_pref_tests
/// @description Uses `AsRNative` to force a length-1 integer vector.
/// @examples
/// hybrid_as_native(1L)
pub fn hybrid_as_native(x: i32) -> AsRNative<Hybrid> {
    AsRNative(Hybrid(x))
}

// ExternalPtr + IntoList
#[miniextendr]
/// @title Prefer list when both ExternalPtr and IntoList exist
/// @rdname convert_pref_tests
/// @description `AsList` wins over the automatic ExternalPtr `IntoR` impl.
/// @examples
/// ptr_list_as_list(2L)
pub fn ptr_list_as_list(x: i32) -> AsList<PtrList> {
    AsList(PtrList(x))
}

#[miniextendr]
/// @title Prefer external pointer when both ExternalPtr and IntoList exist
/// @rdname convert_pref_tests
/// @description `AsExternalPtr` wins over list conversion.
/// @examples
/// ptr_list_as_ptr(2L)
pub fn ptr_list_as_ptr(x: i32) -> AsExternalPtr<PtrList> {
    AsExternalPtr(PtrList(x))
}

// RNativeType + IntoList
#[miniextendr]
/// @title Prefer list when both RNativeType and IntoList exist
/// @rdname convert_pref_tests
/// @description Forces VECSXP even though a native vector would be possible.
/// @examples
/// native_list_as_list(3L)
pub fn native_list_as_list(x: i32) -> AsList<NativeList> {
    AsList(NativeList(x))
}

#[miniextendr]
/// @title Prefer native vector when both RNativeType and IntoList exist
/// @rdname convert_pref_tests
/// @description Forces an integer vector via `AsRNative`.
/// @examples
/// native_list_as_native(3L)
pub fn native_list_as_native(x: i32) -> AsRNative<NativeList> {
    AsRNative(NativeList(x))
}

// Attribute-form prefer= fixtures — use #[miniextendr(prefer = "...")] with a plain T return type.
// These must produce the same R values as the explicit wrapper forms above.

#[miniextendr(prefer = "list")]
/// @title Prefer list via attribute
/// @rdname convert_pref_tests
/// @description Tests that `prefer = "list"` wraps identically to an explicit `AsList` return type.
/// @examples
/// attr_prefer_list(1L)
pub fn attr_prefer_list(x: i32) -> Hybrid {
    Hybrid(x)
}

#[miniextendr(prefer = "externalptr")]
/// @title Prefer externalptr via attribute
/// @rdname convert_pref_tests
/// @description Tests that `prefer = "externalptr"` wraps identically to an explicit `AsExternalPtr` return type.
/// @examples
/// attr_prefer_externalptr(1L)
pub fn attr_prefer_externalptr(x: i32) -> Hybrid {
    Hybrid(x)
}

#[miniextendr(prefer = "native")]
/// @title Prefer native via attribute
/// @rdname convert_pref_tests
/// @description Tests that `prefer = "native"` wraps identically to an explicit `AsRNative` return type.
/// @examples
/// attr_prefer_native(1L)
pub fn attr_prefer_native(x: i32) -> Hybrid {
    Hybrid(x)
}

// Struct-level prefer = "native" (#1283): the attribute on the STRUCT
// (not the fn) selects the type's default IntoR = AsRNative routing.
#[miniextendr(prefer = "native")]
#[repr(transparent)]
#[derive(Copy, Clone, Debug, miniextendr_api::RNativeType)]
pub struct StructPreferNative(
    // The layout-based RNativeType conversion consumes this field through the
    // generated implementation, which dead-code analysis cannot observe.
    #[allow(dead_code)] pub i32,
);

#[miniextendr]
/// @title Struct-level prefer = "native" returns the native R type
/// @rdname convert_pref_tests
/// @description Regression fixture for #1283: a struct carrying
///   `#[miniextendr(prefer = "native")]` returned bare from a fn converts
///   via `AsRNative` to a length-1 integer vector.
/// @examples
/// struct_prefer_native(3L)
pub fn struct_prefer_native(x: i32) -> StructPreferNative {
    let value = StructPreferNative(x);
    // Read the inner field: unlike the IntoList-deriving siblings above, the
    // RNativeType derive only emits consts and pointer casts, so without this
    // read rustc's dead_code lint flags field `0` as never read (lib test).
    debug_assert_eq!(value.0, x);
    value
}

// A Hybrid defaults to an external pointer. Each preference below must
// select the payload writer without changing how None and Err are returned.
#[miniextendr(prefer = "list")]
/// @rdname convert_pref_tests
pub fn pref_optional_list(x: i32) -> Option<Hybrid> {
    (x >= 0).then_some(Hybrid(x))
}

#[miniextendr(prefer = "native")]
/// @rdname convert_pref_tests
pub fn pref_checked_native(x: i32) -> Result<Hybrid, &'static str> {
    if x < 0 {
        Err("negative input")
    } else {
        Ok(Hybrid(x))
    }
}

#[miniextendr(prefer = "externalptr")]
/// @rdname convert_pref_tests
pub fn pref_optional_ptr(x: i32) -> Option<StructPreferNative> {
    (x >= 0).then_some(StructPreferNative(x))
}

// region: Data frame return preference

#[derive(miniextendr_api::DataFrameRow, miniextendr_api::IntoList)]
pub struct PrefRow {
    id: i32,
    label: String,
}

#[miniextendr(prefer = "dataframe")]
/// @title Return rows as a data.frame
/// @rdname convert_pref_tests
/// @description Returns rows as a `data.frame` without making
///   that the row type's default representation. A build failure surfaces in R as an error.
/// @examples
/// pref_rows_as_data_frame()
pub fn pref_rows_as_data_frame() -> Vec<PrefRow> {
    vec![
        PrefRow {
            id: 1,
            label: "a".to_string(),
        },
        PrefRow {
            id: 2,
            label: "b".to_string(),
        },
    ]
}
// endregion

/// Read the value behind a `Hybrid` pointer.
/// @param ptr Pointer from `hybrid_as_ptr()`.
#[miniextendr]
pub fn hybrid_ptr_value(ptr: &Hybrid) -> i32 {
    ptr.0
}
