//! Integration with the Apache Arrow columnar format.
//!
//! This module provides zero-copy (where possible) conversions between R
//! vectors/data.frames and Arrow arrays/RecordBatch.
//!
//! # Zero-Copy Conversions (R → Arrow)
//!
//! | R Type | Arrow Type | Method |
//! |--------|-----------|--------|
//! | `numeric` (REALSXP) | `Float64Array` | Zero-copy via shared buffer |
//! | `integer` (INTSXP) | `Int32Array` | Zero-copy via shared buffer |
//! | `raw` (RAWSXP) | `UInt8Array` | Zero-copy via shared buffer |
//!
//! # Copy Conversions
//!
//! | R Type | Arrow Type | Notes |
//! |--------|-----------|-------|
//! | `logical` (LGLSXP) | `BooleanArray` | R uses i32 per element, Arrow uses bit-packed |
//! | `character` (STRSXP) | `StringArray` | Different string representations |
//! | `factor` | `StringDictionaryArray` | Levels become the dictionary |
//! | `Date` | `Date32Array` | A fractional day takes the floor, as R prints it |
//! | `POSIXct` | `TimestampMicrosecondArray` | Read by `posixct_to_timestamp()`, rounded to the microsecond |
//! | `difftime` | `DurationMicrosecondArray` | Read by `difftime_to_duration()` in its `units`, rounded to the microsecond |
//! | `integer64` (bit64) | `ArrayRef` holding an `Int64Array` | The int64 values, not the doubles that hold their bits |
//! | `data.frame` | `RecordBatch` | Column-wise conversion |
//!
//! An `ArrayRef` and the columns of a `RecordBatch` pick the array from the
//! vector's class first. A class not listed here is ignored.
//!
//! An integer-backed `Date`, `POSIXct` or `difftime` reads like a double one. An
//! infinite date, time or duration, or one outside Arrow's range, is an error
//! that lists the positions.
//!
//! # Arrow → R
//!
//! The columns of a `RecordBatch` and an `ArrayRef` convert by their Arrow type.
//! [`RecordBatches`] returns many batches, or all that a Parquet, Arrow IPC or
//! CSV reader gives, as one data frame, by the same table:
//!
//! | Arrow type | R |
//! |------------|---|
//! | `Boolean`, `Null` | logical (`Null`: all `NA`) |
//! | `Int8`, `Int16`, `Int32`, `UInt16` | integer |
//! | `UInt8` | raw (a null becomes `00`) |
//! | `Float16`, `Float32`, `Float64` | double |
//! | `Int64`, `UInt32`, `UInt64`, decimals | double (rounded when it needs more than 53 bits) |
//! | `Utf8`, `LargeUtf8`, `Utf8View` | character |
//! | `Dictionary` with string values and any integer key | factor |
//! | `Binary`, `LargeBinary`, `BinaryView`, `FixedSizeBinary` | list of raw vectors, `NULL` for a null |
//! | `Date32`, `Date64` | `Date` |
//! | `Timestamp` | `POSIXct`, the time zone as `tzone` |
//! | `Time32`, `Time64`, `Duration` | `difftime` in seconds |
//! | `List`, `LargeList`, `FixedSizeList` | list of converted vectors, `NULL` for a null |
//! | `Struct` | nested data frame, a null struct as `NA` in every field |
//!
//! Any other type is an error that names every such column and its Arrow type.
//!
//! # NA Handling
//!
//! R's NA values (`NA_integer_`, `NA_real_`, `NA_character_`) are converted to
//! Arrow's null bitmap. For zero-copy primitives, the NA sentinel values remain
//! in the data buffer — Arrow ignores them because the null bitmap marks those
//! positions as null.
//!
//! # Features
//!
//! Enable with `features = ["arrow"]`:
//!
//! ```toml
//! [dependencies]
//! miniextendr-api = { version = "0.1", features = ["arrow"] }
//! ```

use std::mem::MaybeUninit;
use std::ops::Deref;
use std::slice;
use std::sync::Arc;

pub use arrow_array::{
    self, Array, ArrayRef, BooleanArray, Date32Array, DictionaryArray, DurationMicrosecondArray,
    Float64Array, Int32Array, RecordBatch, StringArray, TimestampMicrosecondArray,
    TimestampMillisecondArray, TimestampNanosecondArray, TimestampSecondArray, UInt8Array,
    types::{Date32Type, Float64Type, Int32Type, TimestampSecondType, UInt8Type},
};
pub use arrow_buffer;
pub use arrow_schema::{self, DataType, Field, Schema};

use arrow_array::types::{self, ArrowPrimitiveType};
use arrow_array::{
    Int64Array, RecordBatchIterator, RecordBatchReader, StructArray,
    builder::PrimitiveBuilder,
    cast::AsArray,
    downcast_dictionary_array,
    ffi_stream::{ArrowArrayStreamReader, FFI_ArrowArrayStream},
};
use arrow_buffer::{ArrowNativeType, NullBuffer};
use arrow_schema::{ArrowError, SchemaRef, TimeUnit};

use crate::condition::RError;
use crate::difftime::DifftimeInput;
use crate::from_r::{SexpError, SexpTypeError, TryFromSexp};
use crate::into_r::IntoR;
use crate::sys;
use crate::{IsNA, Preserved, R_xlen_t, RNativeType, SEXP, SEXPTYPE, SexpExt};

// region: RSourced trait — R buffer provenance for Arrow types

/// Trait for Arrow types that may be backed by R memory.
///
/// Types implementing this trait carry optional provenance information:
/// the original R SEXP whose data buffer backs the Arrow array. When
/// converting back to R, this enables zero-copy return of the original
/// vector instead of allocating and copying.
pub trait RSourced {
    /// The original R SEXP if this value was read from R.
    ///
    /// The value roots it, so it stays valid for as long as `self` lives.
    fn r_source(&self) -> Option<SEXP>;

    /// Whether nulls came from R sentinel values (NA_integer_, NA_real_).
    ///
    /// When true, the R vector's data buffer already contains the correct
    /// sentinel values and can be returned as-is. When false, Arrow
    /// operations may have added/changed nulls — the null bitmap must
    /// be materialized back as R sentinels before returning.
    fn nulls_from_sentinels(&self) -> bool;
}

// endregion

// region: RPrimitive<T> — R-backed primitive Arrow array

/// A primitive Arrow array that may be backed by R memory.
///
/// `RPrimitive<T>` wraps a [`PrimitiveArray<T>`](arrow_array::PrimitiveArray) and optionally carries the
/// source R SEXP. When the array came from R (via `TryFromSexp`), converting
/// back to R is zero-copy — the original SEXP is returned directly.
///
/// All Arrow APIs work transparently via `Deref<Target = PrimitiveArray<T>>`.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::optionals::arrow_impl::{RPrimitive, Float64Type};
///
/// #[miniextendr]
/// pub fn passthrough(x: RPrimitive<Float64Type>) -> RPrimitive<Float64Type> {
///     x  // zero-copy round-trip: R REALSXP → Arrow → same REALSXP
/// }
///
/// #[miniextendr]
/// pub fn doubled(x: RPrimitive<Float64Type>) -> RPrimitive<Float64Type> {
///     let result: Float64Array = x.iter().map(|v| v.map(|f| f * 2.0)).collect();
///     RPrimitive::from_arrow(result)  // no R source → copies on IntoR
/// }
/// ```
pub struct RPrimitive<T: ArrowPrimitiveType> {
    array: arrow_array::PrimitiveArray<T>,
    /// Rooted here as well as by the array's buffer: an empty vector, and an
    /// ALTREP vector read element by element, have no buffer over R memory.
    source: Option<Preserved>,
    sentinel_nulls: bool,
}

impl<T: ArrowPrimitiveType> RPrimitive<T> {
    /// Wrap a computed Arrow array (no R source). IntoR will copy.
    pub fn from_arrow(array: arrow_array::PrimitiveArray<T>) -> Self {
        Self {
            array,
            source: None,
            sentinel_nulls: false,
        }
    }

    /// Wrap an Arrow array with a known R source SEXP.
    ///
    /// # Safety
    ///
    /// The caller must ensure `sexp` is a valid R vector whose data buffer
    /// backs `array` (i.e., the array was created via `sexp_to_arrow_buffer`).
    pub unsafe fn from_r(array: arrow_array::PrimitiveArray<T>, sexp: SEXP) -> Self {
        Self {
            array,
            source: Some(Preserved::new(sexp)),
            sentinel_nulls: true,
        }
    }

    /// Get the inner Arrow array, discarding provenance.
    pub fn into_inner(self) -> arrow_array::PrimitiveArray<T> {
        self.array
    }
}

impl<T: ArrowPrimitiveType> RSourced for RPrimitive<T> {
    fn r_source(&self) -> Option<SEXP> {
        self.source.as_ref().map(Preserved::as_sexp)
    }
    fn nulls_from_sentinels(&self) -> bool {
        self.sentinel_nulls
    }
}

impl<T: ArrowPrimitiveType> Deref for RPrimitive<T> {
    type Target = arrow_array::PrimitiveArray<T>;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.array
    }
}

impl<T: ArrowPrimitiveType> AsRef<arrow_array::PrimitiveArray<T>> for RPrimitive<T> {
    #[inline]
    fn as_ref(&self) -> &arrow_array::PrimitiveArray<T> {
        &self.array
    }
}

impl<T: ArrowPrimitiveType> AsRef<dyn Array + 'static> for RPrimitive<T> {
    #[inline]
    fn as_ref(&self) -> &(dyn Array + 'static) {
        &self.array
    }
}

impl<T: ArrowPrimitiveType> std::fmt::Debug for RPrimitive<T> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RPrimitive")
            .field("array", &self.array)
            .field("r_backed", &self.source.is_some())
            .finish()
    }
}

// endregion

// region: RStringArray — R-backed string Arrow array

/// A string Arrow array that may be backed by an R STRSXP.
///
/// R's STRSXP and Arrow's StringArray have incompatible memory layouts,
/// so R→Arrow always copies string data. However, for unmodified round-trips,
/// the original STRSXP is returned on IntoR without rebuilding it.
pub struct RStringArray {
    array: StringArray,
    /// The only root on the vector: the array holds copies of its strings.
    source: Option<Preserved>,
}

impl RStringArray {
    /// Wrap a computed StringArray (no R source).
    pub fn from_arrow(array: StringArray) -> Self {
        Self {
            array,
            source: None,
        }
    }

    /// Wrap a StringArray with a known R source STRSXP.
    ///
    /// # Safety
    ///
    /// The caller must ensure `sexp` is a valid STRSXP that was the source
    /// for the StringArray's data (i.e., the array was built from this STRSXP).
    pub unsafe fn from_r(array: StringArray, sexp: SEXP) -> Self {
        Self {
            array,
            source: Some(Preserved::new(sexp)),
        }
    }

    /// Get the inner StringArray, discarding provenance.
    pub fn into_inner(self) -> StringArray {
        self.array
    }
}

impl RSourced for RStringArray {
    fn r_source(&self) -> Option<SEXP> {
        self.source.as_ref().map(Preserved::as_sexp)
    }
    fn nulls_from_sentinels(&self) -> bool {
        // String arrays are always copies from R, so this flag is about
        // whether the *source STRSXP* can be returned as-is.
        self.source.is_some()
    }
}

impl Deref for RStringArray {
    type Target = StringArray;
    #[inline]
    fn deref(&self) -> &Self::Target {
        &self.array
    }
}

impl AsRef<StringArray> for RStringArray {
    #[inline]
    fn as_ref(&self) -> &StringArray {
        &self.array
    }
}

impl AsRef<dyn Array + 'static> for RStringArray {
    #[inline]
    fn as_ref(&self) -> &(dyn Array + 'static) {
        &self.array
    }
}

impl std::fmt::Debug for RStringArray {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RStringArray")
            .field("array", &self.array)
            .field("r_backed", &self.source.is_some())
            .finish()
    }
}

// endregion

// Note: RRecordBatch removed — the individual array IntoR impls recover an
// R-backed column's source vector themselves (see `r_backed_buffers`).
// RecordBatch.into_sexp() → arrow_chunks_to_sexp() → natives_to_sexp().

// endregion

mod r_backed_buffers;
use r_backed_buffers::{
    BufferKey, forget_r_backed_buffer, r_backed_buffer_sexp, remember_r_backed_buffer,
};

// region: RPreservedSexp — GC guard for Arrow Allocation trait

/// GC guard that keeps an R SEXP alive for as long as an Arrow Buffer exists.
///
/// Uses `R_PreserveObject`/`R_ReleaseObject` rather than a Rust-side protect
/// pool, so the root outlives any `.Call` frame. Arrow buffers are
/// `Send + Sync` and may be dropped on a thread other than R's main thread.
/// An off-thread drop hands the root back to R's main thread for release.
///
/// `key` is the buffer's `r_backed_buffers` entry (data address, byte
/// length), which the guard gives up again when it drops. ALTREP and empty
/// vectors have no unique data address and are never registered.
struct RPreservedSexp {
    sexp: SEXP,
    key: Option<BufferKey>,
}

impl std::panic::RefUnwindSafe for RPreservedSexp {}

// Allocation is automatically implemented via blanket impl:
//   impl<T: Send + Sync + RefUnwindSafe> Allocation for T

impl Drop for RPreservedSexp {
    fn drop(&mut self) {
        if let Some(key) = self.key {
            forget_r_backed_buffer(key);
        }
        // SAFETY: the buffer guard owns one preserve entry until its last drop.
        unsafe { crate::unwind_protect::release_preserved(self.sexp) };
    }
}

// endregion

// region: R-backed buffer recovery (zero-copy Arrow → R)

/// Zero-copy recovery of the source R vector behind an Arrow primitive array.
/// Returns `None` (→ caller copies) unless both hold:
///
/// - The values buffer is one [`sexp_to_arrow_buffer`] made over a whole
///   standard R vector of the same type: its data address and the byte length
///   of the array's elements must be an exact `r_backed_buffers` entry. A
///   slice of such a buffer (DataFusion's contiguous-run filter output, #867)
///   starts or ends elsewhere and misses, and a buffer over an ALTREP vector
///   was never registered.
/// - Every null slot already holds R's missing value (`is_na`), so the source
///   vector says what the array says. A kernel can keep an R-backed values
///   buffer and swap only the null mask: arrow-select's `nullif` does exactly
///   that. Handing back the source then would lose those nulls. The scan
///   runs only for a registered array that has nulls; one read from R with
///   NAs builds its nulls from those NAs, so it stays zero-copy.
///
/// Reads no R memory. Main thread only, since the result goes to R.
fn try_recover_r_backed_array<A>(
    array: &arrow_array::PrimitiveArray<A>,
    is_na: impl Fn(&A::Native) -> bool,
) -> Option<SEXP>
where
    A: ArrowPrimitiveType,
    A::Native: RNativeType,
{
    let sexp = r_backed_buffer_sexp::<A::Native>(array.values().inner(), array.len())?;
    let nulls_hold_na = array.null_count() == 0
        || (0..array.len()).all(|i| array.is_valid(i) || is_na(&array.value(i)));
    nulls_hold_na.then_some(sexp)
}

// region: Zero-copy buffer helpers

/// Create an Arrow Buffer backed by R vector memory (zero-copy).
///
/// The returned Buffer holds a GC guard (via `R_PreserveObject`) that keeps
/// the R SEXP alive. When all references to the Buffer are dropped, the
/// guard releases the R object for GC.
///
/// Returns `None` if the SEXP's data pointer is null (e.g., ALTREP types
/// that return null from `DATAPTR_RO` when they cannot expose a contiguous
/// buffer, such as Arrow arrays with null bitmasks after deserialization).
///
/// # Safety
///
/// - `sexp` must be a valid R vector with contiguous data of type `T`
/// - Must be called on R's main thread (for `R_PreserveObject`)
unsafe fn sexp_to_arrow_buffer<T: RNativeType>(sexp: SEXP) -> Option<arrow_buffer::Buffer> {
    // Root the source until the guard preserves it: `alloc_r_backed_buffer`
    // passes a fresh, unprotected vector, and both `DATAPTR_RO` (ALTREP
    // materialization) and the first `R_PreserveObject` under R_HASH_PRECIOUS
    // (which allocates its hash table before rooting the object) can run the GC.
    let _source = unsafe { crate::OwnedProtect::new(sexp) };
    let len = sexp.len();
    let ptr = if len == 0 {
        // Arrow checks scalar alignment even on empty buffers. R's empty
        // vector sentinel may be unaligned, and has no bytes to expose.
        std::ptr::NonNull::<T>::dangling().cast::<u8>()
    } else {
        let data = unsafe { sys::DATAPTR_RO(sexp) };
        std::ptr::NonNull::new(data.cast::<u8>().cast_mut())?
    };

    let byte_len = len * std::mem::size_of::<T>();

    // Preserve the R object so it won't be GC'd while Arrow holds a reference,
    // and record a standard vector's buffer as R memory for the way back (see
    // `r_backed_buffers` for why ALTREP vectors are left out).
    unsafe { sys::R_PreserveObject(sexp) };
    let key = (len != 0 && !sexp.is_altrep()).then_some((ptr.as_ptr() as usize, byte_len));
    if let Some(key) = key {
        remember_r_backed_buffer(key, sexp);
    }
    let guard = Arc::new(RPreservedSexp { sexp, key });

    // SAFETY: R vectors have contiguous memory. The guard keeps the SEXP alive.
    Some(unsafe { arrow_buffer::Buffer::from_custom_allocation(ptr, byte_len, guard) })
}

/// Allocate an Arrow Buffer backed by a new R vector.
///
/// The returned buffer points into a freshly allocated R vector (REALSXP,
/// INTSXP, or RAWSXP depending on `T`). When this buffer is later used in
/// an Arrow array and that array is converted back to R via `IntoR`, the
/// buffer registry (`r_backed_buffers`) finds the original R vector —
/// zero-copy round-trip for the Rust→Arrow→R direction. Every element starts
/// as `NA` (`0` for raw).
///
/// Returns `(buffer, sexp)`. The buffer keeps the vector alive, including
/// when empty. An empty buffer has no unique address to register, so a
/// round trip may return a different empty vector.
///
/// # Safety
///
/// Must be called on R's main thread.
///
/// # Errors
///
/// Returns an error before allocation if the length exceeds R's vector
/// limit or the storage would exceed Rust's maximum allocation size.
/// An actual allocation failure in `Rf_allocVector` follows R's normal
/// unwind path and preserves the original R error.
///
/// # Example
///
/// ```ignore
/// let (buffer, _sexp) = unsafe { alloc_r_backed_buffer::<f64>(1000)? };
/// let values = arrow_buffer::ScalarBuffer::<f64>::from(buffer);
/// let array = Float64Array::new(values, None);
/// // array.into_sexp() returns the original REALSXP.
/// ```
pub unsafe fn alloc_r_backed_buffer<T: RNativeType>(
    len: usize,
) -> Result<(arrow_buffer::Buffer, SEXP), RError> {
    if len as u64 > crate::sexp_types::R_XLEN_T_MAX || std::alloc::Layout::array::<T>(len).is_err()
    {
        return Err(RError::new(
            "Arrow buffer length exceeds the maximum vector size",
        ));
    }
    let sexp = unsafe { sys::Rf_allocVector(T::SEXP_TYPE, R_xlen_t::try_from(len)?) };
    // Arrow reads a buffer as initialized memory and the fresh payload is not,
    // so every element starts as `NA`. Nothing here allocates before
    // `sexp_to_arrow_buffer` roots the vector.
    let ptr = unsafe { T::dataptr_mut(sexp) };
    for i in 0..len {
        unsafe { ptr.add(i).write(T::R_NA) };
    }
    let buffer = unsafe { sexp_to_arrow_buffer::<T>(sexp) }
        .ok_or_else(|| RError::new("R vector has no contiguous data for the Arrow buffer"))?;
    Ok((buffer, sexp))
}

// endregion

// region: NA bitmap construction

use crate::altrep_traits::{NA_INTEGER, NA_REAL};

/// Build an Arrow null bitmap from native R NA sentinels.
///
/// Returns `None` when all elements are valid. Real NaNs stay valid;
/// only R's NA payload becomes null. Raw values have no `IsNA` impl.
fn build_null_buffer<T: IsNA>(slice: &[T]) -> Option<arrow_buffer::NullBuffer> {
    if !slice.iter().any(IsNA::is_na) {
        return None;
    }
    let mut builder = arrow_buffer::BooleanBufferBuilder::new(slice.len());
    for value in slice {
        builder.append(!value.is_na());
    }
    Some(arrow_buffer::NullBuffer::new(builder.finish()))
}

// endregion

// region: TryFromSexp — zero-copy primitives (R → Arrow)

impl TryFromSexp for Float64Array {
    const R_EXPECTATION: Option<&'static str> = Some("double");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // Derive the expected tag from the element type instead of hardwiring it,
        // so it can't drift from the `sexp_to_arrow_buffer::<f64>` / `f64::elt`
        // calls below that read the same buffer (#882, follow-up to #881).
        let actual = sexp.type_of();
        if actual != <f64 as RNativeType>::SEXP_TYPE {
            return Err(SexpTypeError {
                expected: <f64 as RNativeType>::SEXP_TYPE,
                actual,
            }
            .into());
        }
        let len = sexp.len();
        if len == 0 {
            return Ok(Float64Array::from(Vec::<f64>::new()));
        }

        // Try zero-copy: wrap R's data buffer directly
        if let Some(buffer) = unsafe { sexp_to_arrow_buffer::<f64>(sexp) } {
            let scalar_buffer = arrow_buffer::ScalarBuffer::<f64>::from(buffer);

            // Scan for NAs to build null bitmap (data stays untouched)
            let slice: &[f64] = unsafe { sexp.as_slice() };
            let null_buffer = build_null_buffer(slice);

            return Ok(Float64Array::new(scalar_buffer, null_buffer));
        }

        // Fallback: DATAPTR_RO returned null (e.g., ALTREP Arrow array with nulls).
        // Read element-by-element via elt() which works for all SEXP types.
        let values: Vec<Option<f64>> = (0..len)
            .map(|i| {
                let v = f64::elt(sexp, i as R_xlen_t);
                if v.is_na() { None } else { Some(v) }
            })
            .collect();
        Ok(Float64Array::from(values))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

impl TryFromSexp for Int32Array {
    const R_EXPECTATION: Option<&'static str> = Some("integer");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // Tag derived from the element type (`i32`) — see Float64Array above (#882).
        let actual = sexp.type_of();
        if actual != <i32 as RNativeType>::SEXP_TYPE {
            return Err(SexpTypeError {
                expected: <i32 as RNativeType>::SEXP_TYPE,
                actual,
            }
            .into());
        }
        let len = sexp.len();
        if len == 0 {
            return Ok(Int32Array::from(Vec::<i32>::new()));
        }

        // Try zero-copy: wrap R's data buffer directly
        if let Some(buffer) = unsafe { sexp_to_arrow_buffer::<i32>(sexp) } {
            let scalar_buffer = arrow_buffer::ScalarBuffer::<i32>::from(buffer);

            let slice: &[i32] = unsafe { sexp.as_slice() };
            let null_buffer = build_null_buffer(slice);

            return Ok(Int32Array::new(scalar_buffer, null_buffer));
        }

        // Fallback: DATAPTR_RO returned null (e.g., ALTREP Arrow array with nulls).
        // Read element-by-element via elt() which works for all SEXP types.
        let values: Vec<Option<i32>> = (0..len)
            .map(|i| {
                let v = i32::elt(sexp, i as R_xlen_t);
                if v.is_na() { None } else { Some(v) }
            })
            .collect();
        Ok(Int32Array::from(values))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

impl TryFromSexp for UInt8Array {
    const R_EXPECTATION: Option<&'static str> = Some("raw");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // Tag derived from the element type (`u8`) — see Float64Array above (#882).
        let actual = sexp.type_of();
        if actual != <u8 as RNativeType>::SEXP_TYPE {
            return Err(SexpTypeError {
                expected: <u8 as RNativeType>::SEXP_TYPE,
                actual,
            }
            .into());
        }
        let len = sexp.len();
        if len == 0 {
            return Ok(UInt8Array::from(Vec::<u8>::new()));
        }

        // Zero-copy, no NA concept for raw vectors
        if let Some(buffer) = unsafe { sexp_to_arrow_buffer::<u8>(sexp) } {
            let scalar_buffer = arrow_buffer::ScalarBuffer::<u8>::from(buffer);
            return Ok(UInt8Array::new(scalar_buffer, None));
        }

        // Fallback: DATAPTR_RO returned null. Read element-by-element via elt().
        let values: Vec<u8> = (0..len).map(|i| u8::elt(sexp, i as R_xlen_t)).collect();
        Ok(UInt8Array::from(values))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

// endregion

// region: TryFromSexp — copy conversions (BooleanArray, StringArray)

impl TryFromSexp for BooleanArray {
    const R_EXPECTATION: Option<&'static str> = Some("logical");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        // Literal is the source of truth here (#882): Arrow's BooleanArray is
        // bit-packed and built element-by-element via `logical_elt`, so there is
        // no `RLogical`-typed buffer path alongside this guard to desync from.
        let actual = sexp.type_of();
        if actual != SEXPTYPE::LGLSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::LGLSXP,
                actual,
            }
            .into());
        }
        let slice: &[crate::RLogical] = unsafe { sexp.as_slice() };
        let mut builder = arrow_array::builder::BooleanBuilder::with_capacity(slice.len());

        for &val in slice {
            if val.is_na() {
                builder.append_null();
            } else {
                builder.append_value(val.to_i32() != 0);
            }
        }

        Ok(builder.finish())
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

impl TryFromSexp for StringArray {
    const R_EXPECTATION: Option<&'static str> = Some("character");
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::STRSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::STRSXP,
                actual,
            }
            .into());
        }
        let len = sexp.len();
        let mut builder = arrow_array::builder::StringBuilder::with_capacity(len, len * 8);

        let mut errors = crate::from_r::BatchedErrors::default();
        for i in 0..len {
            let charsxp = sexp.string_elt(i as R_xlen_t);
            if charsxp.is_na_string() {
                builder.append_null();
            } else {
                match unsafe { crate::from_r::try_charsxp_to_str(charsxp) } {
                    Ok(s) => builder.append_value(s),
                    Err(e) => errors.push(i, || e.r_reason(false)),
                }
            }
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }

        Ok(builder.finish())
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

// endregion

// region: TryFromSexp — Factor, Date, POSIXct (R class-aware conversions)

/// Type alias for dictionary-encoded string arrays (Arrow equivalent of R factors).
pub type StringDictionaryArray = DictionaryArray<Int32Type>;

/// Check if an R SEXP has a specific class (checks "class" attribute).
///
/// Check if an R SEXP is a factor (INTSXP with "levels" attribute).
fn is_factor(sexp: SEXP) -> bool {
    sexp.type_of() == SEXPTYPE::INTSXP && sexp.inherits_class(c"factor")
}

/// Check if an R SEXP is a Date (REALSXP or INTSXP with class "Date").
fn is_date(sexp: SEXP) -> bool {
    matches!(sexp.type_of(), SEXPTYPE::REALSXP | SEXPTYPE::INTSXP) && sexp.inherits_class(c"Date")
}

/// Check if an R SEXP is POSIXct (REALSXP or INTSXP with class "POSIXct").
fn is_posixct(sexp: SEXP) -> bool {
    matches!(sexp.type_of(), SEXPTYPE::REALSXP | SEXPTYPE::INTSXP)
        && sexp.inherits_class(c"POSIXct")
}

/// Check if an R SEXP is a difftime (REALSXP or INTSXP with class "difftime").
fn is_difftime(sexp: SEXP) -> bool {
    matches!(sexp.type_of(), SEXPTYPE::REALSXP | SEXPTYPE::INTSXP)
        && sexp.inherits_class(c"difftime")
}

/// Check if an R SEXP is a bit64 `integer64`: int64 bits in a REALSXP.
fn is_integer64(sexp: SEXP) -> bool {
    sexp.type_of() == SEXPTYPE::REALSXP && sexp.inherits_class(c"integer64")
}

/// Convert R factor to Arrow `DictionaryArray<Int32Type>` with string values.
///
/// R factors are INTSXP with 1-based indices into a "levels" character vector.
/// Arrow DictionaryArray uses 0-based indices, so we subtract 1.
/// NA in factor (NA_integer_) → null in the dictionary keys.
impl TryFromSexp for StringDictionaryArray {
    const R_EXPECTATION: Option<&'static str> = Some("a factor");
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if !is_factor(sexp) {
            return Err(SexpError::InvalidValue(
                "expected R factor (integer with levels attribute)".into(),
            ));
        }

        // SAFETY: a conversion runs on R's main thread. Reading the levels or
        // the codes can run ALTREP code that replaces the levels, so take the
        // ones the factor has now. The array copies them.
        let levels_sexp = unsafe { crate::OwnedProtect::new(sexp.get_levels()) };
        if levels_sexp.type_of() != SEXPTYPE::STRSXP {
            return Err(SexpError::InvalidValue(
                "factor missing levels attribute".into(),
            ));
        }

        // Build the dictionary (levels)
        let n_levels = levels_sexp.len();
        let mut dict_builder =
            arrow_array::builder::StringBuilder::with_capacity(n_levels, n_levels * 8);
        let mut errors = crate::from_r::BatchedErrors::default();
        for i in 0..n_levels {
            let charsxp = levels_sexp.string_elt(i as R_xlen_t);
            match unsafe { crate::from_r::try_charsxp_to_str(charsxp) } {
                Ok(s) => dict_builder.append_value(s),
                Err(e) => errors.push(i, || format!("level {}", e.r_reason(false))),
            }
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }
        let dictionary = dict_builder.finish();

        // Build the keys (1-based → 0-based, NA → null)
        let slice: &[i32] = unsafe { sexp.as_slice() };
        let mut keys_builder = arrow_array::builder::Int32Builder::with_capacity(slice.len());
        for &v in slice {
            if v.is_na() {
                keys_builder.append_null();
            } else {
                keys_builder.append_value(v - 1); // R is 1-based, Arrow is 0-based
            }
        }
        let keys = keys_builder.finish();

        DictionaryArray::try_new(keys, Arc::new(dictionary))
            .map_err(|e| SexpError::InvalidValue(e.to_string()))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

/// Convert R Date to Arrow Date32Array.
///
/// R counts days since 1970-01-01 in a double, or in an integer
/// (`structure(18000L, class = "Date")`, data.table's `IDate`). Arrow Date32 is
/// i32 from the same epoch. A fractional day takes the floor, the day R prints.
/// `NA` and `NaN` are null; an infinite date and one outside Date32's range are
/// refused, with their positions.
impl TryFromSexp for Date32Array {
    const R_EXPECTATION: Option<&'static str> = Some("a vector of class 'Date'");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if !is_date(sexp) {
            return Err(SexpError::InvalidValue(
                "expected R Date object (numeric with class 'Date')".into(),
            ));
        }
        if sexp.type_of() == SEXPTYPE::INTSXP {
            return Ok(Int32Array::try_from_sexp(sexp)?.reinterpret_cast());
        }

        let slice: &[f64] = unsafe { sexp.as_slice() };
        let mut builder = arrow_array::builder::Date32Builder::with_capacity(slice.len());
        let mut errors = crate::from_r::BatchedErrors::default();
        for (i, &v) in slice.iter().enumerate() {
            let day = v.floor();
            // `ISNAN`, not `R_IsNA`: R treats a NaN date as missing too
            // (`is.na(as.Date(NaN))`).
            if v.is_nan() {
                builder.append_null();
            } else if (f64::from(i32::MIN)..=f64::from(i32::MAX)).contains(&day) {
                // A whole number in i32's range, so the cast is exact.
                #[allow(clippy::cast_possible_truncation)]
                builder.append_value(day as i32);
            } else {
                errors.push(i, || {
                    if v.is_infinite() {
                        "infinite date".into()
                    } else {
                        "date outside the range of Arrow's Date32".into()
                    }
                });
            }
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }

        Ok(builder.finish())
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

/// Convert R POSIXct to an Arrow `Timestamp(Microsecond)` array.
///
/// R counts seconds since the Unix epoch in a double, fractions included, or in
/// an integer. Each time is rounded to the nearest microsecond; a double holds
/// today's times to about a quarter of one. The first string of the `tzone`
/// attribute becomes the array's time zone, unless it is empty. `NA` and `NaN`
/// are null; an infinite time and one whose microseconds don't fit an i64
/// (beyond year 294247) are refused, with their positions.
pub fn posixct_to_timestamp(sexp: SEXP) -> Result<TimestampMicrosecondArray, SexpError> {
    if !is_posixct(sexp) {
        return Err(SexpError::InvalidValue(
            "expected R POSIXct object (numeric with class 'POSIXct')".into(),
        ));
    }

    // Extract timezone if present
    // SAFETY: a conversion runs on R's main thread. Reading the length of an
    // ALTREP attribute can run code that replaces it.
    let tzone_sexp =
        unsafe { crate::OwnedProtect::new(sexp.get_attr(crate::cached_class::tzone_symbol())) };
    let tz: Option<Arc<str>> = if tzone_sexp.type_of() == SEXPTYPE::STRSXP && tzone_sexp.len() > 0 {
        let charsxp = tzone_sexp.string_elt(0);
        let s = unsafe { crate::from_r::try_charsxp_to_str(charsxp) }?;
        if s.is_empty() {
            None
        } else {
            Some(Arc::from(s))
        }
    } else {
        None
    };

    let mut arr: TimestampMicrosecondArray = if sexp.type_of() == SEXPTYPE::INTSXP {
        Int32Array::try_from_sexp(sexp)?.unary(|secs| i64::from(secs) * 1_000_000)
    } else {
        seconds_to_micros(unsafe { sexp.as_slice() }, 1.0, "time", "timestamp")?
    };

    if let Some(tz) = tz {
        arr = arr.with_timezone(tz);
    }
    Ok(arr)
}

/// Convert an R `difftime` to an Arrow `Duration(Microsecond)` array.
///
/// The numbers count the unit of the `units` attribute, in a double or an
/// integer. Each duration is rounded to the nearest microsecond. `NA` and `NaN`
/// are null; an infinite duration and one whose microseconds don't fit an i64
/// (about 292,000 years) are refused, with their positions, and so is a unit
/// that `difftime` doesn't have.
pub fn difftime_to_duration(sexp: SEXP) -> Result<DurationMicrosecondArray, SexpError> {
    if !is_difftime(sexp) {
        return Err(SexpError::InvalidValue(
            "expected R difftime object (numeric with class 'difftime')".into(),
        ));
    }
    let input = DifftimeInput::new(sexp)?;
    seconds_to_micros(
        unsafe { input.values().as_slice() },
        input.seconds_per_unit,
        "duration",
        "duration",
    )
}

/// The whole microseconds in each of `values`, which count units of
/// `seconds_per_unit` seconds. An error calls a value a `what` and the Arrow
/// type a microsecond `array`.
fn seconds_to_micros<T: ArrowPrimitiveType<Native = i64>>(
    values: &[f64],
    seconds_per_unit: f64,
    what: &str,
    array: &str,
) -> Result<arrow_array::PrimitiveArray<T>, SexpError> {
    let mut builder = PrimitiveBuilder::<T>::with_capacity(values.len());
    let mut errors = crate::from_r::BatchedErrors::default();
    for (i, &v) in values.iter().enumerate() {
        // `ISNAN`, not `R_IsNA`: a NaN time is missing in R too.
        if v.is_nan() {
            builder.append_null();
            continue;
        }
        // Whole seconds and fraction apart: `seconds * 1e6` is itself rounded,
        // which gives some of today's times a neighbouring microsecond.
        // The cast saturates, so an infinite or too large time overflows
        // the multiplication.
        let seconds = v * seconds_per_unit;
        let whole = seconds.trunc();
        #[allow(clippy::cast_possible_truncation)]
        let micros = (whole as i64)
            .checked_mul(1_000_000)
            .and_then(|us| us.checked_add(((seconds - whole) * 1e6).round() as i64));
        match micros {
            Some(us) => builder.append_value(us),
            None => errors.push(i, || {
                if v.is_infinite() {
                    format!("infinite {what}")
                } else {
                    format!("{what} outside the range of an Arrow microsecond {array}")
                }
            }),
        }
    }
    if errors.is_empty() {
        Ok(builder.finish())
    } else {
        Err(errors.into_element_error())
    }
}

// endregion

// region: IntoR — Factor, Date, POSIXct

/// Convert Arrow `DictionaryArray<Int32Type>` to R factor.
///
/// A dictionary whose values are not strings is an error.
impl IntoR for StringDictionaryArray {
    type Error = RError;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(dictionaries_to_factor(
            self.data_type(),
            slice::from_ref(&self),
        )?)
    }
}

/// Convert dictionary arrays with string values to one R factor.
///
/// The levels are the distinct strings of all dictionaries, in the order they
/// come, used or not. A null dictionary value makes its rows `NA`, and a
/// repeated one (Arrow allows it, `levels()` does not) shares the level of its
/// first occurrence.
fn dictionaries_to_factor(
    data_type: &DataType,
    chunks: &[impl Array],
) -> Result<SEXP, ArrowToRError> {
    if !matches!(
        data_type,
        DataType::Dictionary(_, values)
            if matches!(**values, DataType::Utf8 | DataType::LargeUtf8 | DataType::Utf8View)
    ) {
        return Err(ArrowToRError::unsupported(data_type));
    }

    let mut levels: Vec<&str> = Vec::new();
    let mut codes_by_level = std::collections::HashMap::new();
    // The 1-based code each slot of the current dictionary gets.
    let mut slot_codes: Vec<i32> = Vec::new();
    let mut dictionary: Option<&ArrayRef> = None;

    unsafe {
        let scope = crate::gc_protect::ProtectScope::new();
        let (codes, mut slots) =
            crate::into_r::alloc_r_vector::<i32>(chunks.iter().map(Array::len).sum());
        scope.protect_raw(codes);
        for chunk in chunks {
            let chunk: &dyn Array = chunk;
            downcast_dictionary_array!(
                chunk => {
                    let values = chunk.values();
                    // The batches of one reader usually share their dictionary.
                    if !dictionary.is_some_and(|last| Arc::ptr_eq(last, values)) {
                        let strings: Box<dyn Iterator<Item = Option<&str>>> =
                            match values.data_type() {
                                DataType::Utf8 => Box::new(values.as_string::<i32>().iter()),
                                DataType::LargeUtf8 => Box::new(values.as_string::<i64>().iter()),
                                _ => Box::new(values.as_string_view().iter()),
                            };
                        levels.reserve(values.len());
                        codes_by_level.reserve(values.len());
                        slot_codes.clear();
                        slot_codes.extend(strings.map(|string| {
                            string.map_or(NA_INTEGER, |s| {
                                *codes_by_level.entry(s).or_insert_with(|| {
                                    levels.push(s);
                                    i32::try_from(levels.len())
                                        .expect("more levels than a factor can have")
                                })
                            })
                        }));
                        dictionary = Some(values);
                    }
                    let keys = chunk.keys();
                    let slots_of_keys = keys.values().iter().map(|key| key.as_usize());
                    fill_slots(&mut slots, slots_of_keys, keys.nulls(), |slot| slot_codes[slot]);
                },
                _ => unreachable!("the data type is a dictionary"),
            );
        }
        let levels_sexp = scope.alloc_character(levels.len()).into_raw();
        for (i, level) in levels.iter().enumerate() {
            levels_sexp.set_string_elt(i as R_xlen_t, SEXP::charsxp(level));
        }
        codes.set_levels(levels_sexp);
        codes.set_class(crate::factor::factor_class_sexp());
        Ok(codes)
    }
}

/// Convert Arrow Date32Array to R Date.
impl IntoR for Date32Array {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        // Date32 value is i32 days; widening to f64 is lossless.
        dates_to_sexp::<Date32Type>(slice::from_ref(&self), f64::from)
    }
}

/// Convert an Arrow timestamp array to R POSIXct. The array's time zone becomes
/// the `tzone` attribute.
macro_rules! impl_timestamp_into_r {
    ($($array:ident: $timestamp:ident),+ $(,)?) => {$(
        impl IntoR for $array {
            type Error = std::convert::Infallible;

            fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
                Ok(self.into_sexp())
            }

            fn into_sexp(self) -> SEXP {
                timestamps_to_sexp::<types::$timestamp>(slice::from_ref(&self), self.timezone())
            }
        }
    )+};
}

impl_timestamp_into_r!(
    TimestampSecondArray: TimestampSecondType,
    TimestampMillisecondArray: TimestampMillisecondType,
    TimestampMicrosecondArray: TimestampMicrosecondType,
    TimestampNanosecondArray: TimestampNanosecondType,
);

// endregion

// region: TryFromSexp — RecordBatch from data.frame

impl TryFromSexp for RecordBatch {
    const R_EXPECTATION: Option<&'static str> = Some("a list of equal-length columns");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let actual = sexp.type_of();
        if actual != SEXPTYPE::VECSXP {
            return Err(SexpTypeError {
                expected: SEXPTYPE::VECSXP,
                actual,
            }
            .into());
        }

        let ncol = sexp.len();

        // Get column names
        // SAFETY: a conversion runs on R's main thread. Reading ALTREP names
        // can run code that replaces them.
        let names_sexp = unsafe { crate::OwnedProtect::new(sexp.get_names()) };
        let names: Vec<String> = if names_sexp.type_of() == SEXPTYPE::STRSXP {
            crate::from_r::map_strsxp_with(*names_sexp, |charsxp, _| {
                unsafe { crate::from_r::try_charsxp_to_str(charsxp) }
                    .map(str::to_string)
                    .map_err(|e| SexpError::InvalidValue(format!("name {}", e.r_reason(false))))
            })?
        } else {
            (0..ncol).map(|i| format!("V{}", i + 1)).collect()
        };

        let mut fields = Vec::with_capacity(ncol);
        let mut columns: Vec<ArrayRef> = Vec::with_capacity(ncol);

        // Every refused column is reported, with the rows refused in any of them.
        let mut refused: Vec<String> = Vec::new();
        let mut rows: Vec<usize> = Vec::new();
        for (i, name) in names.iter().enumerate() {
            // SAFETY: as for the names. An ALTREP list need not keep a column it
            // has returned, and a column's callbacks can take it off the list.
            // An array that shares the column's memory roots it itself.
            let col_sexp = unsafe { crate::OwnedProtect::new(sexp.vector_elt(i as R_xlen_t)) };
            match ArrayRef::try_from_sexp(*col_sexp) {
                Ok(array) => {
                    let nullable = array.logical_null_count() > 0;
                    fields.push(Field::new(name, array.data_type().clone(), nullable));
                    columns.push(array);
                }
                Err(e) => {
                    refused.push(format!("column '{name}': {}", e.r_reason(false)));
                    rows.extend_from_slice(&e.element_indices());
                }
            }
        }
        if !refused.is_empty() {
            let error = SexpError::InvalidValue(refused.join("; "));
            if rows.is_empty() {
                return Err(error);
            }
            rows.sort_unstable();
            rows.dedup();
            return Err(SexpError::Elements {
                error: Box::new(error),
                index: rows,
            });
        }

        // Validate that all columns have the same length before calling
        // RecordBatch::try_new, which would otherwise emit a generic error.
        if let Some(first) = columns.first() {
            let nrow = first.len();
            for (i, col) in columns.iter().enumerate().skip(1) {
                if col.len() != nrow {
                    return Err(SexpError::InvalidValue(format!(
                        "column '{}' has length {} but column '{}' has length {}",
                        names[i],
                        col.len(),
                        names[0],
                        nrow,
                    )));
                }
            }
        }

        let schema = Arc::new(Schema::new(fields));
        RecordBatch::try_new(schema, columns).map_err(|e| SexpError::InvalidValue(e.to_string()))
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

// endregion

// region: TryFromSexp — ArrayRef dynamic dispatch

/// Picks the array from the vector's class, then from its R type: the values
/// of a factor, a `Date`, a `POSIXct`, a `difftime` and a bit64 `integer64` mean something
/// their storage type alone doesn't say. Any other class is ignored. The
/// columns of a [`RecordBatch`] convert the same way.
impl TryFromSexp for ArrayRef {
    const R_EXPECTATION: Option<&'static str> =
        Some("a double, integer, logical, character or raw vector");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        if sexp.is_object() {
            if is_factor(sexp) {
                return Ok(Arc::new(StringDictionaryArray::try_from_sexp(sexp)?));
            }
            if is_date(sexp) {
                return Ok(Arc::new(Date32Array::try_from_sexp(sexp)?));
            }
            if is_posixct(sexp) {
                return Ok(Arc::new(posixct_to_timestamp(sexp)?));
            }
            if is_difftime(sexp) {
                return Ok(Arc::new(difftime_to_duration(sexp)?));
            }
            if is_integer64(sexp) {
                // Each double holds the bits of an int64, the smallest one for NA.
                let slice: &[f64] = unsafe { sexp.as_slice() };
                let values: Int64Array = slice
                    .iter()
                    .map(|v| v.to_bits().cast_signed())
                    .map(|v| (v != i64::MIN).then_some(v))
                    .collect();
                return Ok(Arc::new(values));
            }
        }
        match sexp.type_of() {
            SEXPTYPE::REALSXP => Ok(Arc::new(Float64Array::try_from_sexp(sexp)?)),
            SEXPTYPE::INTSXP => Ok(Arc::new(Int32Array::try_from_sexp(sexp)?)),
            SEXPTYPE::LGLSXP => Ok(Arc::new(BooleanArray::try_from_sexp(sexp)?)),
            SEXPTYPE::STRSXP => Ok(Arc::new(StringArray::try_from_sexp(sexp)?)),
            SEXPTYPE::RAWSXP => Ok(Arc::new(UInt8Array::try_from_sexp(sexp)?)),
            other => Err(SexpError::InvalidValue(format!(
                "unsupported R type for Arrow conversion: {other:?}"
            ))),
        }
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

// endregion

// region: IntoR — Arrow arrays to R vectors

/// Convert an array whose values R stores as they are. An array over a whole R
/// vector, whose null slots already hold R's missing value, returns that
/// vector. Any other array is copied.
macro_rules! impl_native_into_r {
    ($($array:ident: $primitive:ident, $is_na:expr);+ $(;)?) => {$(
        impl IntoR for $array {
            type Error = std::convert::Infallible;

            fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
                Ok(self.into_sexp())
            }

            fn into_sexp(self) -> SEXP {
                natives_to_sexp::<$primitive>(slice::from_ref(&self), $is_na)
            }
        }
    )+};
}

impl_native_into_r!(
    Float64Array: Float64Type, f64::is_na;
    Int32Array: Int32Type, i32::is_na;
    // Raw vectors have no NA: a null slot is 0.
    UInt8Array: UInt8Type, |v| *v == 0;
);

impl IntoR for BooleanArray {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        booleans_to_sexp(slice::from_ref(&self))
    }
}

impl IntoR for StringArray {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        strings_to_sexp(self.len(), self.iter())
    }
}

// endregion

// region: TryFromSexp + IntoR — R-backed types (RPrimitive, RStringArray, RRecordBatch)

// RPrimitive<Float64Type>

impl TryFromSexp for RPrimitive<Float64Type> {
    const R_EXPECTATION: Option<&'static str> = <Float64Array as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let array = Float64Array::try_from_sexp(sexp)?;
        Ok(unsafe { RPrimitive::from_r(array, sexp) })
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

// RPrimitive IntoR: use stored R source directly when available,
// otherwise fall back to inner array's IntoR (which recovers a registered
// R-backed buffer's vector).
macro_rules! impl_rprimitive_into_r {
    ($prim_type:ty) => {
        impl IntoR for RPrimitive<$prim_type> {
            type Error = std::convert::Infallible;

            fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
                Ok(self.into_sexp())
            }

            fn into_sexp(self) -> SEXP {
                if let Some(source) = self.source {
                    return source.into_sexp();
                }
                self.array.into_sexp()
            }
        }
    };
}

impl_rprimitive_into_r!(Float64Type);
impl_rprimitive_into_r!(Int32Type);
impl_rprimitive_into_r!(UInt8Type);

// RPrimitive TryFromSexp

impl TryFromSexp for RPrimitive<Int32Type> {
    const R_EXPECTATION: Option<&'static str> = <Int32Array as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let array = Int32Array::try_from_sexp(sexp)?;
        Ok(unsafe { RPrimitive::from_r(array, sexp) })
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

impl TryFromSexp for RPrimitive<UInt8Type> {
    const R_EXPECTATION: Option<&'static str> = <UInt8Array as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let array = UInt8Array::try_from_sexp(sexp)?;
        Ok(unsafe { RPrimitive::from_r(array, sexp) })
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

// RStringArray

impl TryFromSexp for RStringArray {
    const R_EXPECTATION: Option<&'static str> = <StringArray as TryFromSexp>::R_EXPECTATION;
    type Error = SexpError;
    const CHARACTER_ONLY: bool = true;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
        let array = StringArray::try_from_sexp(sexp)?;
        Ok(unsafe { RStringArray::from_r(array, sexp) })
    }

    unsafe fn try_from_sexp_unchecked(sexp: SEXP) -> Result<Self, Self::Error> {
        Self::try_from_sexp(sexp)
    }
}

impl IntoR for RStringArray {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        if let Some(source) = self.source {
            return source.into_sexp();
        }
        self.array.into_sexp()
    }
}

// Note: RRecordBatch removed — RecordBatch.into_sexp() already calls
// arrow_chunks_to_sexp() per column, which recovers an R-backed buffer's
// vector as the individual array IntoR impls do. No wrapper needed.

// endregion

// region: IntoR — RecordBatch to data.frame

/// Why an Arrow array has no R equivalent.
enum ArrowToRError {
    /// The array's or its columns' types R has no conversion for, each with the
    /// column holding it: `when`, `s$when` for a struct's field, or empty for
    /// the array itself.
    UnsupportedTypes(Vec<(String, DataType)>),
    /// More rows than a data frame's compact row names can count.
    TooManyRows,
}

impl ArrowToRError {
    fn unsupported(data_type: &DataType) -> Self {
        Self::UnsupportedTypes(vec![(String::new(), data_type.clone())])
    }
}

impl From<ArrowToRError> for RError {
    fn from(e: ArrowToRError) -> Self {
        match e {
            ArrowToRError::UnsupportedTypes(types) => {
                let types: Vec<String> = types
                    .into_iter()
                    .map(|(column, data_type)| {
                        if column.is_empty() {
                            format!("Arrow type {data_type}")
                        } else {
                            format!("column '{column}' of Arrow type {data_type}")
                        }
                    })
                    .collect();
                RError::new(format!("no R conversion for {}", types.join(", ")))
            }
            ArrowToRError::TooManyRows => RError::new("data frame nrow exceeds i32::MAX"),
        }
    }
}

// A column arrives as the chunks its batches hold: one for a `RecordBatch` or a
// lone array, any number for `RecordBatches`. The functions below allocate the
// R vector once, at the length of all chunks, and fill it chunk by chunk.

/// Write the values of one chunk to the first of `slots`, a null one as R's
/// `NA`, and leave the slots after them.
fn fill_slots<V, R: RNativeType>(
    slots: &mut &mut [MaybeUninit<R>],
    values: impl ExactSizeIterator<Item = V>,
    nulls: Option<&NullBuffer>,
    to_r: impl Fn(V) -> R,
) {
    let filled = slots
        .split_off_mut(..values.len())
        .expect("room for each chunk");
    match nulls {
        Some(nulls) if nulls.null_count() > 0 => {
            for ((slot, value), valid) in filled.iter_mut().zip(values).zip(nulls) {
                slot.write(if valid { to_r(value) } else { R::R_NA });
            }
        }
        _ => {
            for (slot, value) in filled.iter_mut().zip(values) {
                slot.write(to_r(value));
            }
        }
    }
}

/// Copy primitive arrays into a fresh, unprotected R vector.
fn primitives_to_sexp<T: ArrowPrimitiveType, R: RNativeType>(
    chunks: &[impl Array],
    to_r: impl Fn(T::Native) -> R,
) -> SEXP {
    let len = chunks.iter().map(Array::len).sum();
    let (sexp, mut slots) = unsafe { crate::into_r::alloc_r_vector::<R>(len) };
    for chunk in chunks {
        let array = (chunk as &dyn Array).as_primitive::<T>();
        let values = array.values().iter().copied();
        fill_slots(&mut slots, values, array.nulls(), &to_r);
    }
    sexp
}

/// Convert primitive arrays whose values R stores as they are. A single array
/// over a whole R vector returns that vector, see [`try_recover_r_backed_array`].
fn natives_to_sexp<T: ArrowPrimitiveType<Native: RNativeType>>(
    chunks: &[impl Array],
    is_na: impl Fn(&T::Native) -> bool,
) -> SEXP {
    if let [chunk] = chunks
        && let Some(sexp) =
            try_recover_r_backed_array((chunk as &dyn Array).as_primitive::<T>(), is_na)
    {
        return sexp;
    }
    primitives_to_sexp::<T, _>(chunks, |v| v)
}

/// Convert boolean arrays to a fresh, unprotected logical vector.
fn booleans_to_sexp(chunks: &[impl Array]) -> SEXP {
    let len = chunks.iter().map(Array::len).sum();
    let (sexp, mut slots) = unsafe { crate::into_r::alloc_r_vector::<crate::RLogical>(len) };
    for chunk in chunks {
        let array = (chunk as &dyn Array).as_boolean();
        let values = array.values().iter();
        fill_slots(&mut slots, values, array.nulls(), crate::RLogical::from);
    }
    sexp
}

/// Convert dates, `to_days` giving the days since the epoch, to an R `Date`.
fn dates_to_sexp<T: ArrowPrimitiveType>(
    chunks: &[impl Array],
    to_days: impl Fn(T::Native) -> f64,
) -> SEXP {
    let sexp = primitives_to_sexp::<T, _>(chunks, to_days);
    let _root = unsafe { crate::OwnedProtect::new(sexp) };
    sexp.set_class(crate::cached_class::date_class_sexp());
    sexp
}

/// Copy counts of a time unit into a fresh, unprotected double vector of
/// seconds.
fn seconds_to_sexp<T: ArrowPrimitiveType>(chunks: &[impl Array], unit: TimeUnit) -> SEXP
where
    i64: From<T::Native>,
{
    let per_second: i64 = match unit {
        TimeUnit::Second => 1,
        TimeUnit::Millisecond => 1_000,
        TimeUnit::Microsecond => 1_000_000,
        TimeUnit::Nanosecond => 1_000_000_000,
    };
    // Whole seconds and fraction apart: today's time in nanoseconds has more
    // digits than a double, so `v as f64 / 1e9` would round twice.
    primitives_to_sexp::<T, _>(chunks, |v| {
        let v = i64::from(v);
        (v / per_second) as f64 + (v % per_second) as f64 / per_second as f64
    })
}

/// Convert timestamps to an R `POSIXct`, `timezone` as its `tzone`.
fn timestamps_to_sexp<T: types::ArrowTimestampType>(
    chunks: &[impl Array],
    timezone: Option<&str>,
) -> SEXP {
    let sexp = seconds_to_sexp::<T>(chunks, T::UNIT);
    let _root = unsafe { crate::OwnedProtect::new(sexp) };
    match timezone {
        Some(timezone) => crate::cached_class::set_posixct_tz(sexp, timezone),
        None => sexp.set_class(crate::cached_class::posixct_class_sexp()),
    }
    sexp
}

/// Convert times of day or durations to an R `difftime` in seconds.
fn difftimes_to_sexp<T: ArrowPrimitiveType>(chunks: &[ArrayRef], unit: TimeUnit) -> SEXP
where
    i64: From<T::Native>,
{
    let sexp = seconds_to_sexp::<T>(chunks, unit);
    let _root = unsafe { crate::OwnedProtect::new(sexp) };
    crate::cached_class::set_difftime_secs(sexp);
    sexp
}

/// Convert decimals to double, each value to the nearest double.
fn decimals_to_sexp<T: types::DecimalType>(chunks: &[ArrayRef], scale: i8) -> SEXP
where
    T::Native: std::fmt::Display,
{
    let scale = i32::from(scale);
    // Up to 10^22 a power of ten is exact in a double, as an integer is up to
    // 2^53, so one division rounds once. Other values are read as text.
    let exact_power: Option<f64> = (0..=22)
        .contains(&scale)
        .then(|| format!("1e{scale}").parse().expect("a number literal"));
    primitives_to_sexp::<T, _>(chunks, |v| match (exact_power, v.to_i64()) {
        (Some(power), Some(n)) if n.unsigned_abs() <= 1 << 53 => n as f64 / power,
        _ => format!("{v}e{}", -scale).parse().expect("a number literal"),
    })
}

/// Convert `len` strings to a fresh, unprotected character vector.
fn strings_to_sexp<'a>(len: usize, strings: impl Iterator<Item = Option<&'a str>>) -> SEXP {
    unsafe {
        let scope = crate::gc_protect::ProtectScope::new();
        let sexp = scope.alloc_character(len).into_raw();
        for (i, string) in strings.enumerate() {
            let charsxp = string.map_or_else(SEXP::na_string, SEXP::charsxp);
            sexp.set_string_elt(i as R_xlen_t, charsxp);
        }
        sexp
    }
}

/// Convert each of `len` rows to one element of an R list, a null row to
/// `NULL`.
fn rows_to_sexp<T>(
    len: usize,
    rows: impl Iterator<Item = Option<T>>,
    row_to_sexp: impl Fn(T) -> Result<SEXP, ArrowToRError>,
) -> Result<SEXP, ArrowToRError> {
    unsafe {
        let scope = crate::gc_protect::ProtectScope::new();
        // A new list holds `NULL` in every slot, and roots each row stored in it.
        let list = scope.alloc_vecsxp(len).into_raw();
        for (i, row) in rows.enumerate() {
            if let Some(row) = row {
                list.set_vector_elt(i as R_xlen_t, row_to_sexp(row)?);
            }
        }
        Ok(list)
    }
}

/// Convert `len` rows of lists of type `data_type`, whose items are `item`s, to
/// an R list of converted vectors.
fn lists_to_sexp(
    data_type: &DataType,
    item: &Field,
    len: usize,
    rows: impl Iterator<Item = Option<ArrayRef>>,
) -> Result<SEXP, ArrowToRError> {
    let item = item.data_type();
    // An item type R has no conversion for is an error without any row too.
    if arrow_chunks_to_sexp(item, &[]).is_err() {
        return Err(ArrowToRError::unsupported(data_type));
    }
    rows_to_sexp(len, rows, |row| arrow_chunks_to_sexp(item, &[row]))
}

/// Convert columns to a data frame, collecting every column without an R
/// conversion in one error.
///
/// `columns` gives the chunks of each column, which together hold `nrow` rows.
/// They are dropped as soon as the column is an R vector, so a column nothing
/// else holds gives its memory back before the next one is allocated.
fn columns_to_data_frame(
    fields: &arrow_schema::Fields,
    columns: impl Iterator<Item: AsRef<[ArrayRef]>>,
    nrow: usize,
) -> Result<SEXP, ArrowToRError> {
    // A zero-column batch can carry any usize row count. Validate compact
    // row.names before allocating the frame or converting any columns.
    let nrow = i32::try_from(nrow).map_err(|_| ArrowToRError::TooManyRows)?;
    let ncol = fields.len();
    let mut unsupported = Vec::new();

    unsafe {
        let scope = crate::gc_protect::ProtectScope::new();

        // Create list for columns
        let list = scope.alloc_vecsxp(ncol).into_raw();

        // Create names vector
        let names = scope.alloc_character(ncol).into_raw();

        for (i, (field, chunks)) in fields.iter().zip(columns).enumerate() {
            let name = field.name();
            match arrow_chunks_to_sexp(field.data_type(), chunks.as_ref()) {
                Ok(col_sexp) => list.set_vector_elt(i as R_xlen_t, col_sexp),
                Err(ArrowToRError::UnsupportedTypes(types)) => {
                    unsupported.extend(types.into_iter().map(|(inner, data_type)| {
                        let column = if inner.is_empty() {
                            name.clone()
                        } else {
                            format!("{name}${inner}")
                        };
                        (column, data_type)
                    }));
                }
                Err(e @ ArrowToRError::TooManyRows) => return Err(e),
            }
            names.set_string_elt(i as R_xlen_t, SEXP::charsxp(name));
        }
        if !unsupported.is_empty() {
            return Err(ArrowToRError::UnsupportedTypes(unsupported));
        }

        // Set names attribute
        list.set_names(names);

        // Set class = "data.frame"
        list.set_class(crate::cached_class::data_frame_class_sexp());

        // Set compact row.names: c(NA_integer_, -nrow)
        let (rownames, rn) = crate::into_r::alloc_r_vector::<i32>(2);
        scope.protect_raw(rownames);
        rn[0].write(NA_INTEGER);
        rn[1].write(-nrow);
        list.set_row_names(rownames);

        Ok(list)
    }
}

/// Convert the chunks of one column, arrays of type `data_type`, to one R
/// vector. The module docs hold the table of types.
///
/// The type decides, not the data: no chunks give an empty vector, and a type R
/// has no conversion for is an error in an empty column too.
fn arrow_chunks_to_sexp(data_type: &DataType, chunks: &[ArrayRef]) -> Result<SEXP, ArrowToRError> {
    let len = || chunks.iter().map(Array::len).sum::<usize>();

    Ok(match data_type {
        DataType::Null => BooleanArray::new_null(len()).into_sexp(),
        DataType::Boolean => booleans_to_sexp(chunks),

        DataType::Int8 => primitives_to_sexp::<types::Int8Type, _>(chunks, i32::from),
        DataType::Int16 => primitives_to_sexp::<types::Int16Type, _>(chunks, i32::from),
        DataType::Int32 => natives_to_sexp::<Int32Type>(chunks, i32::is_na),
        DataType::UInt8 => natives_to_sexp::<UInt8Type>(chunks, |v| *v == 0),
        DataType::UInt16 => primitives_to_sexp::<types::UInt16Type, _>(chunks, i32::from),
        DataType::UInt32 => primitives_to_sexp::<types::UInt32Type, _>(chunks, f64::from),
        // R has no 64-bit integer: a value beyond 2^53 is rounded to a double.
        DataType::Int64 => primitives_to_sexp::<types::Int64Type, _>(chunks, |v| v as f64),
        DataType::UInt64 => primitives_to_sexp::<types::UInt64Type, _>(chunks, |v| v as f64),
        DataType::Float16 => primitives_to_sexp::<types::Float16Type, _>(chunks, f64::from),
        DataType::Float32 => primitives_to_sexp::<types::Float32Type, _>(chunks, f64::from),
        DataType::Float64 => natives_to_sexp::<Float64Type>(chunks, f64::is_na),
        DataType::Decimal32(_, scale) => decimals_to_sexp::<types::Decimal32Type>(chunks, *scale),
        DataType::Decimal64(_, scale) => decimals_to_sexp::<types::Decimal64Type>(chunks, *scale),
        DataType::Decimal128(_, scale) => decimals_to_sexp::<types::Decimal128Type>(chunks, *scale),
        DataType::Decimal256(_, scale) => decimals_to_sexp::<types::Decimal256Type>(chunks, *scale),

        DataType::Utf8 => strings_to_sexp(
            len(),
            chunks.iter().flat_map(|chunk| chunk.as_string::<i32>()),
        ),
        DataType::LargeUtf8 => strings_to_sexp(
            len(),
            chunks.iter().flat_map(|chunk| chunk.as_string::<i64>()),
        ),
        DataType::Utf8View => strings_to_sexp(
            len(),
            chunks.iter().flat_map(|chunk| chunk.as_string_view()),
        ),
        DataType::Dictionary(..) => dictionaries_to_factor(data_type, chunks)?,

        DataType::Binary => {
            let rows = chunks.iter().flat_map(|chunk| chunk.as_binary::<i32>());
            rows_to_sexp(len(), rows, |bytes| Ok(bytes.into_sexp()))?
        }
        DataType::LargeBinary => {
            let rows = chunks.iter().flat_map(|chunk| chunk.as_binary::<i64>());
            rows_to_sexp(len(), rows, |bytes| Ok(bytes.into_sexp()))?
        }
        DataType::BinaryView => {
            let rows = chunks.iter().flat_map(|chunk| chunk.as_binary_view());
            rows_to_sexp(len(), rows, |bytes| Ok(bytes.into_sexp()))?
        }
        DataType::FixedSizeBinary(_) => {
            let rows = chunks.iter().flat_map(|chunk| chunk.as_fixed_size_binary());
            rows_to_sexp(len(), rows, |bytes| Ok(bytes.into_sexp()))?
        }

        DataType::Date32 => dates_to_sexp::<Date32Type>(chunks, f64::from),
        // Milliseconds since the epoch, a whole number of days by the spec.
        DataType::Date64 => {
            dates_to_sexp::<types::Date64Type>(chunks, |ms| ms as f64 / 86_400_000.0)
        }
        DataType::Timestamp(unit, timezone) => {
            let timezone = timezone.as_deref();
            match unit {
                TimeUnit::Second => timestamps_to_sexp::<TimestampSecondType>(chunks, timezone),
                TimeUnit::Millisecond => {
                    timestamps_to_sexp::<types::TimestampMillisecondType>(chunks, timezone)
                }
                TimeUnit::Microsecond => {
                    timestamps_to_sexp::<types::TimestampMicrosecondType>(chunks, timezone)
                }
                TimeUnit::Nanosecond => {
                    timestamps_to_sexp::<types::TimestampNanosecondType>(chunks, timezone)
                }
            }
        }
        DataType::Time32(unit @ TimeUnit::Second) => {
            difftimes_to_sexp::<types::Time32SecondType>(chunks, *unit)
        }
        DataType::Time32(unit @ TimeUnit::Millisecond) => {
            difftimes_to_sexp::<types::Time32MillisecondType>(chunks, *unit)
        }
        DataType::Time64(unit @ TimeUnit::Microsecond) => {
            difftimes_to_sexp::<types::Time64MicrosecondType>(chunks, *unit)
        }
        DataType::Time64(unit @ TimeUnit::Nanosecond) => {
            difftimes_to_sexp::<types::Time64NanosecondType>(chunks, *unit)
        }
        DataType::Duration(unit) => match unit {
            TimeUnit::Second => difftimes_to_sexp::<types::DurationSecondType>(chunks, *unit),
            TimeUnit::Millisecond => {
                difftimes_to_sexp::<types::DurationMillisecondType>(chunks, *unit)
            }
            TimeUnit::Microsecond => {
                difftimes_to_sexp::<types::DurationMicrosecondType>(chunks, *unit)
            }
            TimeUnit::Nanosecond => {
                difftimes_to_sexp::<types::DurationNanosecondType>(chunks, *unit)
            }
        },

        DataType::List(item) => {
            let rows = chunks
                .iter()
                .flat_map(|chunk| chunk.as_list::<i32>().iter());
            lists_to_sexp(data_type, item, len(), rows)?
        }
        DataType::LargeList(item) => {
            let rows = chunks
                .iter()
                .flat_map(|chunk| chunk.as_list::<i64>().iter());
            lists_to_sexp(data_type, item, len(), rows)?
        }
        DataType::FixedSizeList(item, _) => {
            let rows = chunks
                .iter()
                .flat_map(|chunk| chunk.as_fixed_size_list().iter());
            lists_to_sexp(data_type, item, len(), rows)?
        }
        DataType::Struct(fields) => {
            // Under a null struct a field's own slot can hold any value.
            let masked = |structs: &StructArray, i: usize| {
                let column = structs.column(i);
                let nulls = structs.nulls().filter(|nulls| nulls.null_count() > 0);
                match (nulls, column.data_type()) {
                    // These types have no null mask of their own.
                    (_, DataType::Null | DataType::Union(..) | DataType::RunEndEncoded(..))
                    | (None, _) => Arc::clone(column),
                    (nulls, _) => {
                        let nulls = NullBuffer::union(nulls, column.nulls());
                        let data = column.to_data().into_builder().nulls(nulls);
                        // SAFETY: the mask covers the same slots, and only adds nulls.
                        arrow_array::make_array(unsafe { data.build_unchecked() })
                    }
                }
            };
            let indices = 0..fields.len();
            // A lone struct array needs no list of chunks for each field.
            if let [chunk] = chunks {
                let columns = indices.map(|i| [masked(chunk.as_struct(), i)]);
                columns_to_data_frame(fields, columns, chunk.len())?
            } else {
                let columns = indices.map(|i| {
                    let chunks = chunks.iter().map(|chunk| masked(chunk.as_struct(), i));
                    chunks.collect::<Vec<_>>()
                });
                columns_to_data_frame(fields, columns, len())?
            }
        }
        _ => return Err(ArrowToRError::unsupported(data_type)),
    })
}

impl IntoR for RecordBatch {
    type Error = RError;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        let (schema, columns, nrow) = self.into_parts();
        let columns = columns.into_iter().map(|column| [column]);
        Ok(columns_to_data_frame(schema.fields(), columns, nrow)?)
    }
}

// endregion

// region: RecordBatches, many batches as one data frame

/// Record batches of one schema that return to R as one data frame.
///
/// A Parquet, Arrow IPC or CSV reader, a query or a simulation gives its result
/// in batches. `RecordBatches` holds them with their schema, so a result
/// without any batch still has its columns: it is a data frame with zero rows
/// and the right column types. `Vec<RecordBatch>` has no conversion to R, since
/// an empty one says nothing about the columns.
///
/// [`try_from_reader`](Self::try_from_reader) takes any [`RecordBatchReader`],
/// the trait that the readers of the `parquet`, `arrow-ipc` and `arrow-csv`
/// crates implement:
///
/// ```ignore
/// use miniextendr_api::{arrow_impl::RecordBatches, condition::RError};
///
/// #[miniextendr]
/// pub fn read_arrow(path: &str) -> Result<RecordBatches, RError> {
///     let file = std::io::BufReader::new(std::fs::File::open(path)?);
///     let reader = arrow_ipc::reader::FileReader::try_new(file, None)?;
///     Ok(RecordBatches::try_from_reader(reader)?)
/// }
/// ```
///
/// # Conversion
///
/// The columns convert as those of a single [`RecordBatch`] do, with the same
/// errors: see the table in the [module docs](self). The dictionaries of a
/// column may differ from batch to batch. They give one factor, whose levels
/// are the distinct strings of all of them in order of appearance.
///
/// All batches are in memory before the conversion starts. Each R vector is
/// allocated once, at its full length, and filled batch by batch, and the Arrow
/// arrays of a column are dropped before the next column is converted.
#[derive(Clone, Debug, PartialEq)]
pub struct RecordBatches {
    schema: SchemaRef,
    batches: Vec<RecordBatch>,
}

impl RecordBatches {
    /// Hold `batches`, each of which must have the columns of `schema`.
    ///
    /// # Errors
    ///
    /// As [`push`](Self::push), for the first batch that differs.
    pub fn try_new(
        schema: SchemaRef,
        batches: impl IntoIterator<Item = RecordBatch>,
    ) -> Result<Self, ArrowError> {
        let mut all = Self {
            schema,
            batches: Vec::new(),
        };
        for batch in batches {
            all.push(batch)?;
        }
        Ok(all)
    }

    /// Read every batch of `reader`.
    ///
    /// # Errors
    ///
    /// The reader's own error, unchanged, if it fails before its end, or the
    /// error of [`push`](Self::push) if a batch does not have the reader's
    /// schema. The batches read until then are dropped.
    pub fn try_from_reader(reader: impl RecordBatchReader) -> Result<Self, ArrowError> {
        let mut all = Self::try_new(reader.schema(), [])?;
        for batch in reader {
            all.push(batch?)?;
        }
        Ok(all)
    }

    /// Add the rows of `batch` after those already held.
    ///
    /// # Errors
    ///
    /// [`ArrowError::SchemaError`] if the columns of `batch` differ from the
    /// schema in number, order, name or type. It gives the position of the
    /// batch, counted from 1, and every column that differs.
    ///
    /// The nullability and metadata of a column are not compared: every R column
    /// can hold `NA`, so a null converts whatever the schema says. The fields
    /// inside a list or struct are part of its type, their nullability and
    /// metadata included.
    pub fn push(&mut self, batch: RecordBatch) -> Result<(), ArrowError> {
        let expected = self.schema.fields();
        let found = batch.schema_ref().fields();
        let mut differences = Vec::new();
        for i in 0..expected.len().max(found.len()) {
            match (expected.get(i), found.get(i)) {
                (Some(expected), Some(found)) if expected.name() != found.name() => {
                    differences.push(format!(
                        "column {} is '{}', not '{}'",
                        i + 1,
                        found.name(),
                        expected.name()
                    ));
                }
                (Some(expected), Some(found)) if expected.data_type() != found.data_type() => {
                    differences.push(format!(
                        "column '{}' has type {}, not {}",
                        found.name(),
                        found.data_type(),
                        expected.data_type()
                    ));
                }
                (Some(_), Some(_)) => {}
                (Some(expected), None) => {
                    differences.push(format!("column '{}' is missing", expected.name()));
                }
                (None, Some(found)) => {
                    differences.push(format!("column '{}' is not in the schema", found.name()));
                }
                (None, None) => unreachable!("one of the schemas has a column here"),
            }
        }
        if !differences.is_empty() {
            return Err(ArrowError::SchemaError(format!(
                "batch {} does not match the schema: {}",
                self.batches.len() + 1,
                differences.join("; ")
            )));
        }
        self.batches.push(batch);
        Ok(())
    }

    /// The schema the batches were given with. Every batch has its column names
    /// and types, in its order.
    ///
    /// Its nullable flags say nothing about the rows: a batch can hold nulls in a
    /// column the schema declares non-nullable. Each batch keeps the schema it
    /// came with.
    pub fn schema(&self) -> &SchemaRef {
        &self.schema
    }

    /// The batches, in the order of their rows.
    pub fn batches(&self) -> &[RecordBatch] {
        &self.batches
    }
}

/// One batch, with its own schema.
impl From<RecordBatch> for RecordBatches {
    fn from(batch: RecordBatch) -> Self {
        Self {
            schema: batch.schema(),
            batches: vec![batch],
        }
    }
}

/// Lend the batches to a library with an Arrow C interface, as a stream that
/// it reads and releases. No column is copied: the stream owns the arrays, and
/// a column that borrows an R vector keeps the vector alive until the reader
/// releases it, on any thread.
impl From<RecordBatches> for FFI_ArrowArrayStream {
    fn from(batches: RecordBatches) -> Self {
        let RecordBatches { schema, batches } = batches;
        Self::new(Box::new(RecordBatchIterator::new(
            batches.into_iter().map(Ok),
            schema,
        )))
    }
}

/// Read every batch of a stream that a library with an Arrow C interface gave,
/// then release the stream. The arrays are the library's own memory, which each
/// one releases when it is dropped.
impl TryFrom<FFI_ArrowArrayStream> for RecordBatches {
    type Error = ArrowError;

    /// # Errors
    ///
    /// The stream's own error, or an error if it was released already, as
    /// [`FFI_ArrowArrayStream::empty`] is.
    fn try_from(stream: FFI_ArrowArrayStream) -> Result<Self, ArrowError> {
        Self::try_from_reader(ArrowArrayStreamReader::try_new(stream)?)
    }
}

impl IntoR for RecordBatches {
    type Error = RError;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        // Batches without columns can claim any number of rows.
        let nrow = self.batches.iter().fold(0, |rows: usize, batch| {
            rows.saturating_add(batch.num_rows())
        });
        let mut batches: Vec<_> = self
            .batches
            .into_iter()
            .map(|batch| batch.into_parts().1.into_iter())
            .collect();
        let columns = self.schema.fields().iter().map(|_| {
            batches
                .iter_mut()
                .filter_map(Iterator::next)
                .collect::<Vec<_>>()
        });
        Ok(columns_to_data_frame(self.schema.fields(), columns, nrow)?)
    }
}

// endregion

// region: IntoR — ArrayRef dynamic dispatch

impl IntoR for ArrayRef {
    type Error = RError;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(arrow_chunks_to_sexp(
            self.data_type(),
            slice::from_ref(&self),
        )?)
    }
}

// endregion

// region: ALTREP support for Arrow arrays (Altrep<T>)
//
// These impls allow `Altrep<Float64Array>`, `Altrep<Int32Array>`, etc. to return
// Arrow data as ALTREP vectors. R reads elements on demand; for null-free
// arrays the Dataptr callback returns the Arrow buffer pointer directly
// (true zero-copy, O(1)).

use crate::altrep_data::{
    AltIntegerData, AltLogicalData, AltRawData, AltRealData, AltrepDataptr, AltrepLen, Logical,
};
use crate::externalptr::TypedExternal;

// region: TypedExternal impls (required for ExternalPtr wrapping in ALTREP)

impl TypedExternal for Float64Array {
    const TYPE_NAME: &'static str = "arrow::Float64Array";
    const TYPE_NAME_CSTR: &'static [u8] = b"arrow::Float64Array\0";
    const TYPE_ID_CSTR: &'static [u8] = b"arrow::Float64Array\0";
}

impl TypedExternal for Int32Array {
    const TYPE_NAME: &'static str = "arrow::Int32Array";
    const TYPE_NAME_CSTR: &'static [u8] = b"arrow::Int32Array\0";
    const TYPE_ID_CSTR: &'static [u8] = b"arrow::Int32Array\0";
}

impl TypedExternal for UInt8Array {
    const TYPE_NAME: &'static str = "arrow::UInt8Array";
    const TYPE_NAME_CSTR: &'static [u8] = b"arrow::UInt8Array\0";
    const TYPE_ID_CSTR: &'static [u8] = b"arrow::UInt8Array\0";
}

impl TypedExternal for BooleanArray {
    const TYPE_NAME: &'static str = "arrow::BooleanArray";
    const TYPE_NAME_CSTR: &'static [u8] = b"arrow::BooleanArray\0";
    const TYPE_ID_CSTR: &'static [u8] = b"arrow::BooleanArray\0";
}

impl TypedExternal for StringArray {
    const TYPE_NAME: &'static str = "arrow::StringArray";
    const TYPE_NAME_CSTR: &'static [u8] = b"arrow::StringArray\0";
    const TYPE_ID_CSTR: &'static [u8] = b"arrow::StringArray\0";
}

// endregion

// region: AltrepLen impls

impl AltrepLen for Float64Array {
    fn altrep_len(&self) -> usize {
        Array::len(self)
    }
}

impl AltrepLen for Int32Array {
    fn altrep_len(&self) -> usize {
        Array::len(self)
    }
}

impl AltrepLen for UInt8Array {
    fn altrep_len(&self) -> usize {
        Array::len(self)
    }
}

impl AltrepLen for BooleanArray {
    fn altrep_len(&self) -> usize {
        Array::len(self)
    }
}

// endregion

// region: ALTREP data trait impls

impl AltRealData for Float64Array {
    fn elt(&self, i: usize) -> f64 {
        if self.is_null(i) {
            NA_REAL
        } else {
            self.value(i)
        }
    }

    fn as_slice(&self) -> Option<&[f64]> {
        // Zero-copy: return Arrow buffer pointer directly if no nulls.
        // Arrow's null bitmap marks nulls but data buffer has garbage there,
        // so we can only expose the raw buffer when null_count == 0.
        if self.null_count() == 0 {
            Some(self.values().as_ref())
        } else {
            None
        }
    }

    fn no_na(&self) -> Option<bool> {
        // `ISNAN`, not `R_IsNA`: R's `anyNA()` trusts this hint, and a
        // non-null slot can still hold a NaN (`AltRealData::no_na`).
        Some(self.null_count() == 0 && !self.values().iter().any(|x| x.is_nan()))
    }
}

impl AltIntegerData for Int32Array {
    fn elt(&self, i: usize) -> i32 {
        if self.is_null(i) {
            crate::altrep_traits::NA_INTEGER
        } else {
            self.value(i)
        }
    }

    fn as_slice(&self) -> Option<&[i32]> {
        if self.null_count() == 0 {
            Some(self.values().as_ref())
        } else {
            None
        }
    }

    fn no_na(&self) -> Option<bool> {
        Some(self.null_count() == 0)
    }
}

impl AltRawData for UInt8Array {
    fn elt(&self, i: usize) -> u8 {
        if self.is_null(i) { 0 } else { self.value(i) }
    }

    fn as_slice(&self) -> Option<&[u8]> {
        if self.null_count() == 0 {
            Some(self.values().as_ref())
        } else {
            None
        }
    }
}

impl AltLogicalData for BooleanArray {
    fn elt(&self, i: usize) -> Logical {
        if self.is_null(i) {
            Logical::Na
        } else if self.value(i) {
            Logical::True
        } else {
            Logical::False
        }
    }

    fn no_na(&self) -> Option<bool> {
        Some(self.null_count() == 0)
    }
}

// endregion

// region: AltrepDataptr impls (zero-copy when no nulls)

impl AltrepDataptr<f64> for Float64Array {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut f64> {
        // Arrow buffers are immutable — can't provide writable pointer.
        // Return read-only pointer cast to mut (R handles const-correctness).
        if self.null_count() == 0 {
            Some(self.values().as_ptr().cast_mut())
        } else {
            None
        }
    }

    fn dataptr_or_null(&self) -> Option<*const f64> {
        if self.null_count() == 0 {
            Some(self.values().as_ptr())
        } else {
            None
        }
    }
}

impl AltrepDataptr<i32> for Int32Array {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut i32> {
        if self.null_count() == 0 {
            Some(self.values().as_ptr().cast_mut())
        } else {
            None
        }
    }

    fn dataptr_or_null(&self) -> Option<*const i32> {
        if self.null_count() == 0 {
            Some(self.values().as_ptr())
        } else {
            None
        }
    }
}

impl AltrepDataptr<u8> for UInt8Array {
    fn dataptr(&mut self, _writable: bool) -> Option<*mut u8> {
        if self.null_count() == 0 {
            Some(self.values().as_ptr().cast_mut())
        } else {
            None
        }
    }

    fn dataptr_or_null(&self) -> Option<*const u8> {
        if self.null_count() == 0 {
            Some(self.values().as_ptr())
        } else {
            None
        }
    }
}

// endregion

// region: ALTREP bridge traits + InferBase + RegisterAltrep
//
// impl_alt*_from_data! generates the bridge traits (Altrep, AltVec, AltReal/etc.)
// AND calls impl_inferbase_*! to register the class creation.

// On disk the vector is an ordinary R value, not an Arrow buffer.
crate::impl_altreal_from_data!(Float64Array, dataptr);
crate::impl_altinteger_from_data!(Int32Array, dataptr);
crate::impl_altraw_from_data!(UInt8Array, dataptr);
crate::impl_altlogical_from_data!(BooleanArray);

use crate::altrep_impl::builtins::impl_register_altrep_builtin;

impl_register_altrep_builtin!(Float64Array, "arrow_Float64Array");
impl_register_altrep_builtin!(Int32Array, "arrow_Int32Array");
impl_register_altrep_builtin!(UInt8Array, "arrow_UInt8Array");
impl_register_altrep_builtin!(BooleanArray, "arrow_BooleanArray");

// StringArray ALTREP — Elt creates CHARSXP on demand, no Dataptr (not contiguous).

impl AltrepLen for StringArray {
    fn altrep_len(&self) -> usize {
        Array::len(self)
    }
}

impl crate::altrep_data::AltStringData for StringArray {
    fn elt(&self, i: usize) -> Option<&str> {
        if self.is_null(i) {
            None
        } else {
            Some(self.value(i))
        }
    }

    fn no_na(&self) -> Option<bool> {
        Some(self.null_count() == 0)
    }
}

crate::impl_altstring_from_data!(StringArray);

impl_register_altrep_builtin!(StringArray, "arrow_StringArray");

// endregion

#[cfg(test)]
mod tests;
