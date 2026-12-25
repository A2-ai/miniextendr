//! Direct R serialization via serde (no JSON intermediate).
//!
//! This module provides efficient type-preserving conversions between Rust types
//! and native R objects using serde's `Serialize` and `Deserialize` traits.
//!
//! Native `IntoR` / `TryFromSexp` also support positional tuples with
//! 1–12 fields, `Option<tuple>`, `Vec<tuple>` and `Vec<Option<tuple>>`
//! without serde. Their representation is a list per tuple, with NULL
//! for a missing tuple; use this adapter when serde's data model is needed.
//!
//! # Features
//!
//! Enable this module with the `serde` feature:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["serde"] }
//! ```
//!
//! # Type Mappings
//!
//! ## Serialization (Rust → R)
//!
//! | Rust Type | R Type |
//! |-----------|--------|
//! | `bool` | `logical(1)` |
//! | `i8/i16/i32`, `u8/u16` | `integer(1)` except `i32::MIN`, which is `numeric(1)` |
//! | `u32/i64/u64` | `integer(1)` when an R integer holds the value, else `numeric(1)` |
//! | `f32/f64` | `numeric(1)` |
//! | `i128/u128` | none: an error ([`Exact`] keeps them) |
//! | `String/&str` | `character(1)` |
//! | `Option<T>::None` | `NULL` (the type's `NA` in a field under an `as_*` helper, below) |
//! | `Vec<primitive>` | atomic vector (smart dispatch) |
//! | `Vec<struct>` | list of lists |
//! | `HashMap<String, T>` | named list |
//! | `struct { fields }` | named list |
//! | `()` / unit struct | NULL |
//! | unit enum variant | character scalar |
//! | data enum variant | tagged list `list(tag = value)` |
//!
//! ## Deserialization (R → Rust)
//!
//! | R Type | Rust Type |
//! |--------|-----------|
//! | `logical(1)` | `bool` |
//! | `integer(1)`, or a double without a fraction | any integer type up to 64 bits that holds the value |
//! | `numeric(1)` | `f64` |
//! | `character(1)` | `String` |
//! | NA values | `Option<T>::None` |
//! | atomic vectors | `Vec<primitive>` or `Box<[primitive]>`, each element read as a scalar is |
//! | lists | `Vec<T>` or struct |
//! | named lists | struct or `HashMap<String, T>` |
//! | NULL | `()` or `Option<T>::None` |
//!
//! A number typed in R without `L` is a double, so an integer the Rust type asks
//! for is read from either storage: `c(1, 2)` fills a `Vec<u64>`. Where serde
//! doesn't say which type it wants (`serde_json::Value`, a
//! `#[serde(flatten)]` struct, an internally tagged or untagged enum), a double
//! is a float, and an integer field in there needs `5L` from R.
//!
//! A list read as a map must not repeat a name, since the map could keep only
//! one of the elements. The error lists every repeated name.
//!
//! # Smart Vec Dispatch
//!
//! When serializing `Vec<T>`, the serializer uses smart dispatch:
//!
//! - `Vec<i32>` → `integer` vector for values in R’s integer range
//! - `Vec<f64>` → `numeric` vector
//! - `Vec<bool>` → `logical` vector
//! - `Vec<String>` → `character` vector
//! - `Vec<struct>` → list of lists
//!
//! A present `i32::MIN` is the exact double `-2147483648`. Mixing it with
//! integers gives a list, as for any mix of scalar R types. In a data frame,
//! the whole affected column widens to double and missing cells are `NA_real_`.
//!
//! An empty `Vec<T>` has no element to dispatch on and becomes `list()`, and a
//! `Vec<Option<T>>` with a `None` a list with a `NULL` hole. A field under
//! [`as_character`], [`as_integer`], [`as_double`] or [`as_logical`]
//! (`#[serde(serialize_with = "miniextendr_api::serde::as_character")]`) is
//! always that atomic vector: `character(0)` when empty, `NA` for `None`.
//!
// Crate paths: `pub mod serde;` in lib.rs has outer docs as well, and rustdoc
// then resolves this file's links from the crate root, not from this module.
//! [`Exact`]: crate::serde::Exact
//! [`as_character`]: crate::serde::as_character
//! [`as_integer`]: crate::serde::as_integer
//! [`as_double`]: crate::serde::as_double
//! [`as_logical`]: crate::serde::as_logical
//!
//! # NA Roundtrip
//!
//! `None` is written as `NULL`: the serializer never sees the type of the
//! absent value. A field under an `as_*` helper (above) writes its type's `NA`
//! instead. Reading takes both: for an `Option<T>`, `NULL` and `NA` are
//! `None`. An `NA` for a bare `T` is an error.
//!
//! ```rust,ignore
//! // Serialization
//! let v: Option<i32> = None;
//! // → NULL
//!
//! // Deserialization: NULL and NA_integer_ are both None
//! let v: Option<i32> = from_r(na_integer_sexp)?;
//! assert!(v.is_none());
//! ```
//!
//! # Exact Roundtrip
//!
//! The mapping above is made for reading in R. [`Exact`]
//! marks an argument or return value that must come back unchanged, 128-bit
//! integers and maps with keys that are not strings included.
//!
//! # Example
//!
//! A function exported to R can use the native adapters to read and return
//! a named list. The Rust struct needs only its serde derives.
//!
//! ```no_run
//! use miniextendr_api::{miniextendr, SEXP};
//! # miniextendr_api::miniextendr_init!(pkg);
//! use miniextendr_api::serde::{RDeserializeNative, RSerializeNative};
//! use serde::{Deserialize, Serialize};
//!
//! #[derive(Serialize, Deserialize)]
//! struct Point { x: f64, y: f64 }
//!
//! #[miniextendr]
//! pub fn shift_point(point: SEXP, dx: f64) -> Result<SEXP, String> {
//!     let mut point = Point::from_r(point)?;
//!     point.x += dx;
//!     point.to_r()
//! }
//! # fn main() {}
//! ```
//!
//! ```r
//! shift_point(list(x = 1, y = 2), 3)  # list(x = 4, y = 2)
//! ```
//! # Remote Derive for External Types
//!
//! When you need to serialize types from external crates that don't implement
//! `Serialize`/`Deserialize`, use serde's [remote derive] pattern.
//!
//! [remote derive]: https://serde.rs/remote-derive.html
//!
//! ## Basic Pattern
//!
//! 1. Define a "shadow" type that mirrors the external type's structure
//! 2. Add `#[serde(remote = "ExternalType")]` to it
//! 3. Use `#[serde(with = "ShadowType")]` on fields containing the external type
//!
//! ```rust,ignore
//! use serde::{Serialize, Deserialize};
//! use miniextendr_api::serde::to_r;
//!
//! // External type you don't control (e.g., from another crate)
//! // pub struct Duration { secs: u64, nanos: u32 }
//!
//! // Define a shadow type for serialization
//! #[derive(Serialize, Deserialize)]
//! #[serde(remote = "std::time::Duration")]
//! struct DurationDef {
//!     #[serde(getter = "std::time::Duration::as_secs")]
//!     secs: u64,
//!     #[serde(getter = "std::time::Duration::subsec_nanos")]
//!     nanos: u32,
//! }
//!
//! // Use the shadow type in your serializable struct
//! #[derive(Serialize)]
//! struct TimingData {
//!     name: String,
//!     #[serde(with = "DurationDef")]
//!     elapsed: std::time::Duration,
//! }
//!
//! #[miniextendr]
//! fn get_timing() -> SEXP {
//!     let data = TimingData {
//!         name: "benchmark".into(),
//!         elapsed: std::time::Duration::new(5, 123_000_000),
//!     };
//!     to_r(&data).unwrap()
//!     // Returns: list(name = "benchmark", elapsed = list(secs = 5, nanos = 123000000))
//! }
//! ```
//!
//! ## Standalone Conversion
//!
//! To convert an external type directly (not as a field), wrap it in a newtype:
//!
//! ```rust,ignore
//! // Newtype wrapper for standalone serialization
//! #[derive(Serialize)]
//! struct DurationR(#[serde(with = "DurationDef")] std::time::Duration);
//!
//! #[miniextendr]
//! fn duration_to_r(secs: f64) -> SEXP {
//!     let dur = std::time::Duration::from_secs_f64(secs);
//!     to_r(&DurationR(dur)).unwrap()
//! }
//! ```
//!
//! ## Implementing IntoR via Remote Derive
//!
//! To make external types work seamlessly with `IntoR`:
//!
//! ```rust,ignore
//! use miniextendr_api::into_r::IntoR;
//!
//! // Wrapper that implements IntoR
//! struct DurationR(std::time::Duration);
//!
//! // Shadow type for serde
//! #[derive(Serialize)]
//! #[serde(remote = "std::time::Duration")]
//! struct DurationDef {
//!     #[serde(getter = "std::time::Duration::as_secs")]
//!     secs: u64,
//!     #[serde(getter = "std::time::Duration::subsec_nanos")]
//!     nanos: u32,
//! }
//!
//! // Helper for serialization
//! #[derive(Serialize)]
//! struct DurationSer<'a>(#[serde(with = "DurationDef")] &'a std::time::Duration);
//!
//! impl IntoR for DurationR {
//!     fn into_sexp(self) -> SEXP {
//!         miniextendr_api::serde::to_r(&DurationSer(&self.0))
//!             .expect("Duration serialization failed")
//!     }
//! }
//!
//! // Now DurationR can be returned from #[miniextendr] functions
//! #[miniextendr]
//! fn make_duration(secs: f64) -> DurationR {
//!     DurationR(std::time::Duration::from_secs_f64(secs))
//! }
//! ```
//!
//! # Comparison with `serde_json` Feature
//!
//! | Feature | `serde_json` | `serde` (Native) |
//! |---------|--------------|------------------|
//! | Intermediate format | JSON string | None |
//! | Type preservation | No (all numbers → f64) | Yes, within R’s integer range |
//! | NA handling | Limited | Full support |
//! | Performance | Extra parse/stringify | Direct conversion |
//! | External tools | JSON interop | R-native only |
//!
//! Use native `serde` when:
//! - You need efficient Rust ↔ R conversion
//! - Type preservation matters (integers vs doubles)
//! - You want NA/NULL handling
//!
//! Use `serde_json` when:
//! - You need JSON string output for files/APIs
//! - You want to share data with non-R systems
//! - You need JSON inspection/manipulation

pub mod columnar;
pub mod dataframe_de;
mod de;
mod error;
pub(crate) mod exact;
#[cfg(feature = "serde_json")]
pub mod json_string;
mod robject;
pub mod rvalue_ser;
mod ser;
#[cfg(test)]
mod tests;
mod traits;

/// A Serialize implementation can declare a length without allocating anything
/// (for example a sequence of zero-sized values). Reject impossible R lengths
/// and follow serde's cautious reservation of at most 1 MiB per buffer. The
/// buffers grow normally as elements arrive.
fn container_capacity<T>(len: usize) -> Result<usize, RSerdeError> {
    if len as u64 > crate::sexp_types::R_XLEN_T_MAX {
        return Err(RSerdeError::Overflow {
            from: "container length",
            to: "R_xlen_t",
        });
    }
    Ok(len.min((1024 * 1024) / size_of::<T>().max(1)))
}

fn container_vec<T>(len: usize) -> Result<Vec<T>, RSerdeError> {
    Ok(Vec::with_capacity(container_capacity::<T>(len)?))
}

/// A vector of length one and a scalar look identical once serialized.
/// Record a nested vector on its immediate sequence while the serializer
/// still knows which it is. Transparent wrappers pass the position through.
#[derive(Default)]
enum Position<'a> {
    #[default]
    Standalone,
    Element(&'a mut bool),
}

impl Position<'_> {
    fn require_list(self) {
        if let Self::Element(needs_list) = self {
            *needs_list = true;
        }
    }
}

// Re-export the serde crate for convenience
pub use ::serde::{Deserialize, Serialize};

pub use crate::condition::SerdeErrorShape;
pub use columnar::{
    DispatchNames, ResultShape, SerdeRowBuilder, SplitShape, TypeSpec, dispatch_to_dataframes,
    hashmap_to_dataframe, iter_to_dataframe, map_to_dataframe, result_to_dataframe,
    vec_to_dataframe, vec_to_dataframe_flatten_enums, vec_to_dataframe_flatten_enums_with_tags,
    vec_to_dataframe_split,
};
#[cfg(feature = "rayon")]
pub use columnar::{par_iter_to_dataframe, par_iter_to_dataframe_growing};
pub use dataframe_de::{
    BorrowedRows, SerdeRows, dataframe_to_results_split, dataframe_to_vec,
    dataframe_to_vec_borrowed, dataframe_to_vec_collated, dataframe_to_vec_split,
    dataframe_to_vec_with_enum_tags, dataframe_to_vec_with_struct_fields, with_dataframe_rows,
};
pub use de::RDeserializer;
pub use error::{RSerdeError, SERDE_ERROR_CLASS};
#[cfg(feature = "serde_json")]
pub use json_string::{AsJson, AsJsonPretty, AsJsonVec, FromJson};
pub use robject::RObject;
pub use rvalue_ser::{
    RValueSerializer, as_character, as_double, as_integer, as_logical, to_rvalue,
};
pub use ser::RSerializer;
pub use traits::{
    AsDeserialize, AsSerialize, Exact, RDeserializeNative, RSerializeNative, from_r, to_r,
};
