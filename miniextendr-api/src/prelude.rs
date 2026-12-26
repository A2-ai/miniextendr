//! Convenience re-exports for common miniextendr items.
//!
//! A single `use miniextendr_api::prelude::*;` brings into scope the most
//! commonly used macros, traits, types, and helpers so user crates can avoid
//! a long list of individual imports.
//!
//! ## Optional feature types
//!
//! When a Cargo feature is enabled (e.g., `uuid`, `regex`, `ndarray`), the
//! prelude includes both the miniextendr adapter types **and** a re-export of
//! the upstream dependency crate itself. This means you do **not** need to add
//! optional crates as direct dependencies in your `Cargo.toml` — enabling the
//! feature on `miniextendr-api` is enough.
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["uuid", "ndarray"] }
//! # No need for: uuid = "1", ndarray = "0.16"
//! ```
//!
//! Access the upstream crate via the prelude:
//!
//! ```ignore
//! use miniextendr_api::prelude::*;
//!
//! // Uuid is re-exported from the uuid crate
//! let id = Uuid::new_v4();
//!
//! // The full crate is also available for advanced usage
//! let parsed = uuid::Uuid::parse_str("...").unwrap();
//! ```
//!
//! # Example
//!
//! ```ignore
//! use miniextendr_api::prelude::*;
//!
//! #[miniextendr]
//! fn add(a: i32, b: i32) -> i32 {
//!     a + b
//! }
//! ```

// region: Proc-macro re-exports
pub use crate::{
    // Derive macros
    AllEqual,
    Altrep,
    AltrepComplex,
    AltrepInteger,
    AltrepList,
    AltrepLogical,
    AltrepRaw,
    AltrepReal,
    AltrepString,
    ExternalPtr,
    MatchArg,
    MatchArgIntoR,
    RFactor,
    as_factor,
    list,
    miniextendr,
    reexport,
    typed_dataframe,
    typed_list,
};
// endregion

// region: Core traits
pub use crate::altrep::RegisterAltrep;
// Round out the ALTREP surface so it matches the DataFrame/serde prelude precedent.
pub use crate::{
    AltComplexData, AltIntegerData, AltListData, AltLogicalData, AltRawData, AltRealData,
    AltStringData, AltrepExtract, AltrepLen, Coerce, IntoR, IntoRAltrep, TryCoerce, TryFromRoot,
    TryFromSexp,
};
// endregion

// region: R's `as.<class>()` methods
//
// Each name is the trait and the hidden macro that `#[miniextendr]` on an impl
// of it calls.
pub use crate::{
    RCoerceArray, RCoerceCharacter, RCoerceComplex, RCoerceDataFrame, RCoerceDataTable,
    RCoerceDate, RCoerceEnvironment, RCoerceError, RCoerceFunction, RCoerceInteger, RCoerceList,
    RCoerceLogical, RCoerceMatrix, RCoerceNumeric, RCoercePOSIXct, RCoerceRaw, RCoerceTibble,
    RCoerceTs, RCoerceVector,
};
// endregion

// region: Types
#[cfg(r_4_6)]
pub use crate::DotState;
pub use crate::coerce::Coerced;
pub use crate::{
    AsResult, BuiltList, Call, CallerCall, Checked, Defunct, Experimental, ExternalPtrMut,
    ExternalPtrRef, IntoList, Invisible, Lax, Lazy, LazyDots, List, ListBuilder, ListMut, Missing,
    NArgs, NamedListBuilder, NamedVec, NamedVector, NonNa, Nullable, OwnedProtect, Preserved,
    Projection, ProtectPool, ProtectScope, Protected, ProtectedStrVec, Quosure, Quoted, RCow,
    RFunction, SliceView, SoftDeprecated, StrVec, StrVecBuilder, Strict, Superseded, Unchecked,
    Visible,
};
// endregion

// region: DataFrame family
//
// The row/group-level data-frame surface: the owned type, its error, the
// conversion trait pair, and the `#[derive(DataFrameRow)]` macro. Group-level
// items (`GroupedDataFrame`, `GroupKey`, `RealKey`, `GroupDeclaration`,
// `group_rows`) stay at the crate root
// — `df.group_by(..)` returns them without the caller naming the types.
pub use crate::{
    BuiltDataFrame, ColumnarFrame, DataFrame, DataFrameError, DataFrameRow, DataFrameShape,
    FromDataFrame, IntoDataFrame, IntoDataFrameSplit,
};
// endregion

// region: Extension-trait `.wrap_*()` verbs
//
// The `As*Ext` family is blanket-impl'd over the `Into*` traits and provides the
// method-style return verbs (`value.wrap_data_frame()`, `.wrap_list()`,
// `.wrap_external_ptr()`, …) that a `#[derive(DataFrameRow)]` / `#[derive(IntoList)]`
// / … type gets for free. They were already re-exported at the crate root but
// not from the prelude, leaving `IntoDataFrame` / `FromDataFrame` (above) exposed
// while their `.wrap_*()` companions were not — this closes that gap so the
// canonical surface is fully discoverable via `use miniextendr_api::prelude::*`.
#[cfg(feature = "vctrs")]
pub use crate::AsVctrsExt;
pub use crate::{
    AsDataFrameExt, AsExternalPtrExt, AsListExt, AsNamedListExt, AsNamedVectorExt, AsRNativeExt,
};
// endregion

// region: R's main thread
pub use crate::{check_user_interrupt, with_r_thread};
// endregion

// region: Error handling and console output
pub use crate::{r_print, r_println, r_warning};
// endregion

// region: R evaluation
//
// `r!` / `r_str!` evaluate R source from Rust; `r_eval_str` is the underlying
// protect-safe parse + eval function they expand to, and `REvalError` the R
// error they return.
pub use crate::expression::{REvalError, r_eval_str};
pub use crate::{r, r_str};
// endregion

// region: Safe R-value surface
//
// `SEXP` is the central newtype; `SexpExt` is the ergonomic extension trait
// that provides the safe higher-level methods, `PairListExt` the pairlist
// (call) accessors. The type vocabulary
// (`SEXPTYPE`, `R_xlen_t`, `RLogical`, `Rboolean`, `Rcomplex`, `RNativeType`,
// …) is **not** re-exported here — those are lower-level types that user
// code should reach for explicitly at the crate root
// (`miniextendr_api::SEXPTYPE`, `miniextendr_api::R_xlen_t`, …) when
// genuinely needed (rare; common in tests and macro-generated code).
// `miniextendr_api::sys::*` is the raw-FFI escape hatch — `extern
// "C-unwind"` symbols and the ALTREP method type aliases only. The prelude
// is for the abstraction surface, not the raw R C API.
pub use crate::{PairListExt, SEXP, SexpExt};
// endregion

// region: Optional feature re-exports

// --- either ---
#[cfg(feature = "either")]
pub use crate::{Either, Left, Right};

#[cfg(feature = "either")]
pub use either;

// region: R session scratch storage
#[cfg(feature = "tempfile")]
pub use crate::{NamedTempFile, TempDir, r_tempdir, r_tempfile, scratch_dir, scratch_file};
#[cfg(feature = "tempfile")]
pub use tempfile;
// endregion

// --- uuid ---
#[cfg(feature = "uuid")]
pub use crate::{RUuidOps, Uuid};
#[cfg(feature = "uuid")]
pub use uuid;

// region: regex
#[cfg(feature = "regex")]
pub use crate::{CaptureGroups, RRegexOps, Regex, RegexSet, regexset_is_match, regexset_matches};
#[cfg(feature = "regex")]
pub use regex;
// endregion

// --- url ---
#[cfg(feature = "url")]
pub use crate::{RUrlOps, Url};
#[cfg(feature = "url")]
pub use url;

// --- time ---
#[cfg(feature = "time")]
pub use crate::{Date, Duration, OffsetDateTime, RDuration};
#[cfg(feature = "time")]
pub use time;

// region: ordered-float
#[cfg(feature = "ordered-float")]
pub use crate::{NotNan, OrderedFloat, ROrderedFloatOps};
#[cfg(feature = "ordered-float")]
pub use ordered_float;
// endregion

// --- num-bigint ---
#[cfg(feature = "num-bigint")]
pub use crate::{BigInt, BigUint, RBigIntOps, RBigUintOps};
#[cfg(feature = "num-bigint")]
pub use num_bigint;

// --- num-rational ---
#[cfg(all(feature = "num-rational", feature = "num-bigint"))]
pub use crate::BigRational;
#[cfg(feature = "num-rational")]
pub use crate::Ratio;
#[cfg(feature = "num-rational")]
pub use num_rational;

// --- rust_decimal ---
#[cfg(feature = "rust_decimal")]
pub use crate::{Decimal, RDecimalOps};
#[cfg(feature = "rust_decimal")]
pub use rust_decimal;

// --- num-complex ---
#[cfg(feature = "num-complex")]
pub use crate::{Complex, RComplexOps};
#[cfg(feature = "num-complex")]
pub use num_complex;

// --- num-traits ---
#[cfg(feature = "num-traits")]
pub use crate::{RFloat, RNum, RSigned};
#[cfg(feature = "num-traits")]
pub use num_traits;

// --- ndarray ---
#[cfg(feature = "ndarray")]
pub use crate::{
    Array1, Array2, Array3, Array4, Array5, Array6, ArrayD, ArrayView1, ArrayView2, ArrayViewD,
    ArrayViewMut1, ArrayViewMut2, ArrayViewMutD, RNdArrayOps,
};
#[cfg(feature = "ndarray")]
pub use ndarray;

// --- nalgebra ---
#[cfg(feature = "nalgebra")]
pub use crate::{DMatrix, DVector, RMatrixOps, RVectorOps, SMatrix, SVector};
#[cfg(feature = "nalgebra")]
pub use nalgebra;

// --- indexmap ---
#[cfg(feature = "indexmap")]
pub use crate::{IndexMap, RIndexMapOps};
#[cfg(feature = "indexmap")]
pub use indexmap;

// region: parallel and async execution
#[cfg(feature = "rayon")]
pub use crate::{RParallelExtend, RParallelIterator};
#[cfg(feature = "rayon")]
pub use rayon;

#[cfg(feature = "tokio")]
pub use crate::{tokio, tokio_bridge};
// endregion

// region: Error reports
#[cfg(feature = "exn")]
pub use crate::{Exn, exn};
#[cfg(feature = "rootcause")]
pub use crate::{Report, rootcause};
// endregion

// region: rand
#[cfg(feature = "rand_distr")]
pub use crate::RDistribution;
#[cfg(feature = "rand")]
pub use crate::{RDistributionOps, RDistributions, RRng, RRngOps};
#[cfg(feature = "rand")]
pub use rand;
#[cfg(feature = "rand_distr")]
pub use rand_distr;
// endregion

// region: serde (direct R serialization)
#[cfg(feature = "serde")]
pub use crate::serde::{
    AsDeserialize, AsSerialize, Exact, RDeserializeNative, RSerializeNative, SerdeErrorShape,
};
// Unconditional: without `serde` the macros are compile errors saying so.
pub use crate::{serde_condition, serde_error_shape};
#[cfg(feature = "serde")]
pub use serde;
// endregion

// --- serde_json ---
#[cfg(feature = "serde_json")]
pub use crate::{JsonOptions, JsonValue, RDeserialize, RSerialize};
#[cfg(feature = "serde_json")]
pub use serde_json;

// --- toml ---
#[cfg(feature = "toml")]
pub use crate::{TomlValue, toml_from_str, toml_to_string};
#[cfg(feature = "toml")]
pub use toml;

// --- bytes ---
#[cfg(feature = "bytes")]
pub use crate::{Bytes, BytesMut, RBuf, RBufMut};
#[cfg(feature = "bytes")]
pub use bytes;

// region: aho-corasick
#[cfg(feature = "aho-corasick")]
pub use crate::{AhoCorasick, aho_compile, aho_find_all_chars};
#[cfg(feature = "aho-corasick")]
pub use aho_corasick;
// endregion

// region: globset
#[cfg(feature = "globset")]
pub use crate::{
    GlobCandidate, GlobOptions, GlobSet, build_globset, globset_is_match, globset_matches,
    globset_matches_candidate,
};
#[cfg(feature = "globset")]
pub use globset;
// endregion

// --- bitflags ---
#[cfg(feature = "bitflags")]
pub use crate::RFlags;
#[cfg(feature = "bitflags")]
pub use bitflags;

// region: bitvec
#[cfg(feature = "bitvec")]
pub use crate::{RBitVec, RBitVecNA};
#[cfg(feature = "bitvec")]
pub use bitvec;
// endregion

// --- borsh ---
#[cfg(feature = "borsh")]
pub use crate::{Borsh, RBorshOps};
#[cfg(feature = "borsh")]
pub use borsh;

// --- raw_conversions ---
#[cfg(feature = "raw_conversions")]
pub use crate::{Pod, Raw, RawSlice, Zeroable};
#[cfg(feature = "raw_conversions")]
pub use bytemuck;

// --- sha2 ---
#[cfg(feature = "sha2")]
pub use crate::{sha256_bytes, sha256_str, sha512_bytes, sha512_str};
#[cfg(feature = "sha2")]
pub use sha2;

// region: zstd
#[cfg(feature = "zstd")]
pub use crate::{
    zstd_compress, zstd_compress_stream, zstd_decompress, zstd_decompress_bounded,
    zstd_decompress_stream,
};
#[cfg(feature = "zstd")]
pub use zstd;
// endregion

// --- tabled ---
#[cfg(feature = "tabled")]
pub use crate::{Table, Tabled, table_to_string};
#[cfg(feature = "tabled")]
pub use tabled;

// --- tinyvec ---
#[cfg(feature = "tinyvec")]
pub use crate::{ArrayVec, TinyVec};
#[cfg(feature = "tinyvec")]
pub use tinyvec;

// --- indicatif ---
#[cfg(feature = "indicatif")]
pub use crate::progress;
#[cfg(feature = "indicatif")]
pub use indicatif;

// --- vctrs ---
#[cfg(feature = "vctrs")]
pub use crate::{IntoVctrs, VctrsClass};
pub use crate::{VctrsBase, VctrsElement, VctrsPayload};
// endregion

// Explicit class-system return markers.
pub use crate::wrap_as::{
    ConvertFrom, ConvertTo, WrapAsEnv, WrapAsR6, WrapAsS3, WrapAsS4, WrapAsS7, WrapAsVctrs,
};

// The parent of an R6 or S7 class.
pub use crate::subclass::RSubclass;
