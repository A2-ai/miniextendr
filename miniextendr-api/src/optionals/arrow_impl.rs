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
//! | `data.frame` | `RecordBatch` | Column-wise conversion |
//!
//! An integer-backed `Date` or `POSIXct` reads like a double one. An infinite
//! date or time, or one outside Arrow's range, is an error that lists the
//! positions.
//!
//! # Arrow → R
//!
//! The columns of a `RecordBatch` and an `ArrayRef` convert by their Arrow type:
//!
//! | Arrow type | R |
//! |------------|---|
//! | `Boolean`, `Null` | logical (`Null`: all `NA`) |
//! | `Int8`, `Int16`, `Int32`, `UInt16` | integer |
//! | `UInt8` | raw (a null becomes `00`) |
//! | `Float16`, `Float32`, `Float64` | double |
//! | `Int64`, `UInt32`, `UInt64`, `Decimal128`, `Decimal256` | double (rounded when it needs more than 53 bits) |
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

use std::ops::Deref;
use std::sync::Arc;

pub use arrow_array::{
    self, Array, ArrayRef, BooleanArray, Date32Array, DictionaryArray, Float64Array, Int32Array,
    RecordBatch, StringArray, TimestampMicrosecondArray, TimestampMillisecondArray,
    TimestampNanosecondArray, TimestampSecondArray, UInt8Array,
    types::{Date32Type, Float64Type, Int32Type, TimestampSecondType, UInt8Type},
};
pub use arrow_buffer;
pub use arrow_schema::{self, DataType, Field, Schema};

use arrow_array::types::{self, ArrowDictionaryKeyType, ArrowPrimitiveType};
use arrow_array::{ArrayAccessor, downcast_dictionary_array};
use arrow_buffer::ArrowNativeType;
use arrow_schema::TimeUnit;

use crate::condition::RError;
use crate::from_r::{SexpError, SexpTypeError, TryFromSexp};
use crate::into_r::IntoR;
use crate::sys;
use crate::{IsNA, R_xlen_t, RNativeType, SEXP, SEXPTYPE, SexpExt};

// region: RSourced trait — R buffer provenance for Arrow types

/// Trait for Arrow types that may be backed by R memory.
///
/// Types implementing this trait carry optional provenance information:
/// the original R SEXP whose data buffer backs the Arrow array. When
/// converting back to R, this enables zero-copy return of the original
/// vector instead of allocating and copying.
pub trait RSourced {
    /// The original R SEXP if this value is zero-copy from R.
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
    source: Option<SEXP>,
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
            source: Some(sexp),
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
        self.source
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
    source: Option<SEXP>,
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
            source: Some(sexp),
        }
    }

    /// Get the inner StringArray, discarding provenance.
    pub fn into_inner(self) -> StringArray {
        self.array
    }
}

impl RSourced for RStringArray {
    fn r_source(&self) -> Option<SEXP> {
        self.source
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
// RecordBatch.into_sexp() → arrow_array_to_sexp() → Float64Array.into_sexp().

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
    is_na: impl Fn(A::Native) -> bool,
) -> Option<SEXP>
where
    A: ArrowPrimitiveType,
    A::Native: RNativeType,
{
    let sexp = r_backed_buffer_sexp::<A::Native>(array.values().inner(), array.len())?;
    let nulls_hold_na = array.null_count() == 0
        || (0..array.len()).all(|i| array.is_valid(i) || is_na(array.value(i)));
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

        let n = sexp.len();
        let levels_sexp = sexp.get_levels();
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
        let mut keys_builder = arrow_array::builder::Int32Builder::with_capacity(n);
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
    let tzone_sexp = sexp.get_attr(crate::cached_class::tzone_symbol());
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
        let slice: &[f64] = unsafe { sexp.as_slice() };
        let mut builder =
            arrow_array::builder::TimestampMicrosecondBuilder::with_capacity(slice.len());
        let mut errors = crate::from_r::BatchedErrors::default();
        for (i, &v) in slice.iter().enumerate() {
            // `ISNAN`, not `R_IsNA`: a NaN time is missing in R too.
            if v.is_nan() {
                builder.append_null();
                continue;
            }
            // Whole seconds and fraction apart: `v * 1e6` is itself rounded,
            // which gives some of today's times a neighbouring microsecond.
            // The cast saturates, so an infinite or too large time overflows
            // the multiplication.
            let whole = v.trunc();
            #[allow(clippy::cast_possible_truncation)]
            let micros = (whole as i64)
                .checked_mul(1_000_000)
                .and_then(|us| us.checked_add(((v - whole) * 1e6).round() as i64));
            match micros {
                Some(us) => builder.append_value(us),
                None => errors.push(i, || {
                    if v.is_infinite() {
                        "infinite time".into()
                    } else {
                        "time outside the range of an Arrow microsecond timestamp".into()
                    }
                }),
            }
        }
        if !errors.is_empty() {
            return Err(errors.into_element_error());
        }
        builder.finish()
    };

    if let Some(tz) = tz {
        arr = arr.with_timezone(tz);
    }
    Ok(arr)
}

// endregion

// region: IntoR — Factor, Date, POSIXct

/// Convert Arrow `DictionaryArray<Int32Type>` to R factor.
///
/// A dictionary whose values are not strings is an error.
impl IntoR for StringDictionaryArray {
    type Error = RError;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(dictionary_to_factor(&self)?)
    }
}

/// Convert a dictionary array with string values to an R factor.
///
/// A null dictionary value makes its rows `NA`, and a repeated one (Arrow
/// allows it, `levels()` does not) shares the level of its first occurrence.
fn dictionary_to_factor<K: ArrowDictionaryKeyType>(
    array: &DictionaryArray<K>,
) -> Result<SEXP, ArrowToRError> {
    use arrow_array::cast::AsArray;

    let values = array.values();
    let strings: Box<dyn Iterator<Item = Option<&str>>> = match values.data_type() {
        DataType::Utf8 => Box::new(values.as_string::<i32>().iter()),
        DataType::LargeUtf8 => Box::new(values.as_string::<i64>().iter()),
        DataType::Utf8View => Box::new(values.as_string_view().iter()),
        _ => return Err(ArrowToRError::unsupported(array)),
    };

    // The distinct strings, and the 1-based code each dictionary slot gets.
    let mut levels: Vec<&str> = Vec::with_capacity(values.len());
    let mut codes_by_level = std::collections::HashMap::with_capacity(values.len());
    let slot_codes: Vec<i32> = strings
        .map(|string| {
            string.map_or(NA_INTEGER, |s| {
                *codes_by_level.entry(s).or_insert_with(|| {
                    levels.push(s);
                    i32::try_from(levels.len()).expect("more levels than a factor can have")
                })
            })
        })
        .collect();

    unsafe {
        let scope = crate::gc_protect::ProtectScope::new();
        let codes = primitive_to_sexp(array.keys(), |key: K::Native| slot_codes[key.as_usize()]);
        scope.protect_raw(codes);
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
        let sexp = primitive_to_sexp(&self, f64::from);
        let _root = unsafe { crate::OwnedProtect::new(sexp) };
        sexp.set_class(crate::cached_class::date_class_sexp());
        sexp
    }
}

/// Convert an Arrow timestamp array to R POSIXct. The array's time zone becomes
/// the `tzone` attribute.
macro_rules! impl_timestamp_into_r {
    ($($array:ident: $per_second:literal),+ $(,)?) => {$(
        impl IntoR for $array {
            type Error = std::convert::Infallible;

            fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
                Ok(self.into_sexp())
            }

            fn into_sexp(self) -> SEXP {
                let sexp = seconds_to_sexp(&self, $per_second);
                let _root = unsafe { crate::OwnedProtect::new(sexp) };
                match self.data_type() {
                    DataType::Timestamp(_, Some(tz)) => {
                        crate::cached_class::set_posixct_tz(sexp, tz);
                    }
                    _ => sexp.set_class(crate::cached_class::posixct_class_sexp()),
                }
                sexp
            }
        }
    )+};
}

impl_timestamp_into_r!(
    TimestampSecondArray: 1,
    TimestampMillisecondArray: 1_000,
    TimestampMicrosecondArray: 1_000_000,
    TimestampNanosecondArray: 1_000_000_000,
);

// endregion

// region: TryFromSexp — RecordBatch from data.frame (class-aware dispatch)

/// Convert a single R column SEXP to an Arrow ArrayRef.
///
/// Dispatches on R class attributes first (factor, Date, POSIXct), then
/// falls back to TYPEOF for plain vectors.
fn sexp_column_to_arrow(col_sexp: SEXP, col_name: &str) -> Result<(Field, ArrayRef), SexpError> {
    // Check class-based types first (before plain TYPEOF dispatch)
    if is_factor(col_sexp) {
        let arr = StringDictionaryArray::try_from_sexp(col_sexp)?;
        let nullable = arr.logical_null_count() > 0;
        return Ok((
            Field::new(
                col_name,
                DataType::Dictionary(Box::new(DataType::Int32), Box::new(DataType::Utf8)),
                nullable,
            ),
            Arc::new(arr),
        ));
    }
    if is_date(col_sexp) {
        let arr = Date32Array::try_from_sexp(col_sexp)?;
        let nullable = arr.null_count() > 0;
        return Ok((
            Field::new(col_name, DataType::Date32, nullable),
            Arc::new(arr),
        ));
    }
    if is_posixct(col_sexp) {
        let arr = posixct_to_timestamp(col_sexp)?;
        let nullable = arr.null_count() > 0;
        return Ok((
            Field::new(col_name, arr.data_type().clone(), nullable),
            Arc::new(arr),
        ));
    }

    // Plain TYPEOF dispatch
    let (field, array): (Field, ArrayRef) = match col_sexp.type_of() {
        SEXPTYPE::REALSXP => {
            let arr = Float64Array::try_from_sexp(col_sexp)?;
            let nullable = arr.null_count() > 0;
            (
                Field::new(col_name, DataType::Float64, nullable),
                Arc::new(arr),
            )
        }
        SEXPTYPE::INTSXP => {
            let arr = Int32Array::try_from_sexp(col_sexp)?;
            let nullable = arr.null_count() > 0;
            (
                Field::new(col_name, DataType::Int32, nullable),
                Arc::new(arr),
            )
        }
        SEXPTYPE::LGLSXP => {
            let arr = BooleanArray::try_from_sexp(col_sexp)?;
            let nullable = arr.null_count() > 0;
            (
                Field::new(col_name, DataType::Boolean, nullable),
                Arc::new(arr),
            )
        }
        SEXPTYPE::STRSXP => {
            let arr = StringArray::try_from_sexp(col_sexp)?;
            let nullable = arr.null_count() > 0;
            (
                Field::new(col_name, DataType::Utf8, nullable),
                Arc::new(arr),
            )
        }
        SEXPTYPE::RAWSXP => {
            let arr = UInt8Array::try_from_sexp(col_sexp)?;
            (Field::new(col_name, DataType::UInt8, false), Arc::new(arr))
        }
        other => {
            return Err(SexpError::InvalidValue(format!(
                "unsupported column type for Arrow conversion: {other:?}"
            )));
        }
    };
    Ok((field, array))
}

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
        let names_sexp = sexp.get_names();
        let names: Vec<String> = if names_sexp.type_of() == SEXPTYPE::STRSXP {
            crate::from_r::map_strsxp_with(names_sexp, |charsxp, _| {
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
            let col_sexp = sexp.vector_elt(i as R_xlen_t);
            match sexp_column_to_arrow(col_sexp, name) {
                Ok((field, array)) => {
                    fields.push(field);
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

impl TryFromSexp for ArrayRef {
    const R_EXPECTATION: Option<&'static str> =
        Some("a double, integer, logical, character or raw vector");
    type Error = SexpError;

    crate::owned_sexp!();
    fn try_from_sexp(sexp: SEXP) -> Result<Self, Self::Error> {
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

impl IntoR for Float64Array {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        // Zero-copy: hand back the source R vector when the buffer is one
        // registered over a whole R vector and its nulls are already NA.
        if let Some(sexp) = try_recover_r_backed_array(&self, |v| v.is_na()) {
            return sexp;
        }

        // Fallback: allocate and copy
        unsafe {
            let (sexp, dst) = crate::into_r::alloc_r_vector::<f64>(self.len());
            if self.null_count() == 0 {
                for (slot, &value) in dst.iter_mut().zip(self.values().iter()) {
                    slot.write(value);
                }
            } else {
                for (i, slot) in dst.iter_mut().enumerate() {
                    slot.write(if self.is_null(i) {
                        NA_REAL
                    } else {
                        self.value(i)
                    });
                }
            }
            sexp
        }
    }
}

impl IntoR for Int32Array {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        // Zero-copy for a registered R-backed buffer whose nulls are already NA.
        if let Some(sexp) = try_recover_r_backed_array(&self, |v| v.is_na()) {
            return sexp;
        }

        unsafe {
            let (sexp, dst) = crate::into_r::alloc_r_vector::<i32>(self.len());
            if self.null_count() == 0 {
                for (slot, &value) in dst.iter_mut().zip(self.values().iter()) {
                    slot.write(value);
                }
            } else {
                for (i, slot) in dst.iter_mut().enumerate() {
                    slot.write(if self.is_null(i) {
                        NA_INTEGER
                    } else {
                        self.value(i)
                    });
                }
            }
            sexp
        }
    }
}

impl IntoR for UInt8Array {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        // Zero-copy for a registered R-backed buffer whose nulls already hold
        // 0, what the copy below writes (raw vectors have no NA).
        if let Some(sexp) = try_recover_r_backed_array(&self, |v| v == 0) {
            return sexp;
        }

        unsafe {
            let (sexp, dst) = crate::into_r::alloc_r_vector::<u8>(self.len());
            if self.null_count() == 0 {
                for (slot, &value) in dst.iter_mut().zip(self.values().iter()) {
                    slot.write(value);
                }
            } else {
                for (i, slot) in dst.iter_mut().enumerate() {
                    slot.write(if self.is_null(i) { 0 } else { self.value(i) });
                }
            }
            sexp
        }
    }
}

impl IntoR for BooleanArray {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        unsafe {
            let (sexp, dst) = crate::into_r::alloc_r_vector::<crate::RLogical>(self.len());
            for (i, slot) in dst.iter_mut().enumerate() {
                slot.write(if self.is_null(i) {
                    crate::RLogical::NA
                } else if self.value(i) {
                    crate::RLogical::TRUE
                } else {
                    crate::RLogical::FALSE
                });
            }
            sexp
        }
    }
}

impl IntoR for StringArray {
    type Error = std::convert::Infallible;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.into_sexp())
    }

    fn into_sexp(self) -> SEXP {
        let n = Array::len(&self);
        unsafe {
            // STRSXP literal is the source of truth (#882): R strings are
            // write-barriered CHARSXP-pointer arrays, not a `RNativeType` element
            // type, so there is no `alloc_r_vector::<T>` collapse here.
            let sexp = sys::Rf_allocVector(SEXPTYPE::STRSXP, n as R_xlen_t);
            let guard = crate::gc_protect::OwnedProtect::new(sexp);
            for i in 0..n {
                if self.is_null(i) {
                    guard.get().set_string_elt(i as R_xlen_t, SEXP::na_string());
                } else {
                    let s = self.value(i);
                    guard.get().set_string_elt(i as R_xlen_t, SEXP::charsxp(s));
                }
            }
            guard.get()
        }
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
                if let Some(sexp) = self.source {
                    return sexp;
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
        if let Some(sexp) = self.source {
            return sexp;
        }
        self.array.into_sexp()
    }
}

// Note: RRecordBatch removed — RecordBatch.into_sexp() already calls
// arrow_array_to_sexp() per column, which delegates to the individual array
// IntoR impls that recover an R-backed buffer's vector. No wrapper needed.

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
    fn unsupported(array: &dyn Array) -> Self {
        Self::UnsupportedTypes(vec![(String::new(), array.data_type().clone())])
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

/// Copy a primitive array into a fresh, unprotected R vector, a null slot as
/// R's `NA`.
fn primitive_to_sexp<T: ArrowPrimitiveType, R: RNativeType>(
    array: &arrow_array::PrimitiveArray<T>,
    to_r: impl Fn(T::Native) -> R,
) -> SEXP {
    unsafe {
        let (sexp, dst) = crate::into_r::alloc_r_vector::<R>(array.len());
        for (i, slot) in dst.iter_mut().enumerate() {
            slot.write(if array.is_null(i) {
                R::R_NA
            } else {
                to_r(array.value(i))
            });
        }
        sexp
    }
}

/// Copy counts of a time unit, `per_second` of them to the second, into a fresh,
/// unprotected double vector of seconds.
fn seconds_to_sexp<T: ArrowPrimitiveType>(
    array: &arrow_array::PrimitiveArray<T>,
    per_second: i64,
) -> SEXP
where
    i64: From<T::Native>,
{
    // Whole seconds and fraction apart: today's time in nanoseconds has more
    // digits than a double, so `v as f64 / 1e9` would round twice.
    primitive_to_sexp(array, |v| {
        let v = i64::from(v);
        (v / per_second) as f64 + (v % per_second) as f64 / per_second as f64
    })
}

/// Convert a time of day or a duration, `per_second` of its units to the
/// second, to an R `difftime` in seconds.
fn difftime_to_sexp<T: ArrowPrimitiveType>(array: &ArrayRef, per_second: i64) -> SEXP
where
    i64: From<T::Native>,
{
    use arrow_array::cast::AsArray;

    let sexp = seconds_to_sexp(array.as_primitive::<T>(), per_second);
    let _root = unsafe { crate::OwnedProtect::new(sexp) };
    crate::cached_class::set_difftime_secs(sexp);
    sexp
}

/// Convert a decimal array to double, each value to the nearest double.
fn decimal_to_sexp<T: types::DecimalType>(array: &ArrayRef, scale: i8) -> SEXP
where
    T::Native: std::fmt::Display,
{
    use arrow_array::cast::AsArray;

    let scale = i32::from(scale);
    // Up to 10^22 a power of ten is exact in a double, as an integer is up to
    // 2^53, so one division rounds once. Other values are read as text.
    let exact_power: Option<f64> = (0..=22)
        .contains(&scale)
        .then(|| format!("1e{scale}").parse().expect("a number literal"));
    primitive_to_sexp(array.as_primitive::<T>(), |v| {
        match (exact_power, v.to_i64()) {
            (Some(power), Some(n)) if n.unsigned_abs() <= 1 << 53 => n as f64 / power,
            _ => format!("{v}e{}", -scale).parse().expect("a number literal"),
        }
    })
}

/// Convert each row of a binary or list array to one element of an R list, a
/// null row to `NULL`.
fn rows_to_sexp<A: ArrayAccessor>(
    array: A,
    row_to_sexp: impl Fn(A::Item) -> Result<SEXP, ArrowToRError>,
) -> Result<SEXP, ArrowToRError> {
    unsafe {
        let scope = crate::gc_protect::ProtectScope::new();
        // A new list holds `NULL` in every slot, and roots each row stored in it.
        let list = scope.alloc_vecsxp(array.len()).into_raw();
        for i in 0..array.len() {
            if array.is_valid(i) {
                list.set_vector_elt(i as R_xlen_t, row_to_sexp(array.value(i))?);
            }
        }
        Ok(list)
    }
}

/// Convert an array of lists to an R list of converted vectors. `items` is the
/// array's child, which all rows are slices of.
fn lists_to_sexp<A: ArrayAccessor<Item = ArrayRef>>(
    array: A,
    items: &ArrayRef,
) -> Result<SEXP, ArrowToRError> {
    // The type decides, not the data: an item type R has no conversion for is
    // an error in an empty or all-null array too.
    if arrow_array_to_sexp(&items.slice(0, 0)).is_err() {
        return Err(ArrowToRError::unsupported(&array));
    }
    rows_to_sexp(array, |row| arrow_array_to_sexp(&row))
}

/// Convert columns to a data frame, collecting every column without an R
/// conversion in one error.
fn columns_to_data_frame(
    fields: &arrow_schema::Fields,
    columns: &[ArrayRef],
    nrow: usize,
) -> Result<SEXP, ArrowToRError> {
    // A zero-column batch can carry any usize row count. Validate compact
    // row.names before allocating the frame or converting any columns.
    let nrow = i32::try_from(nrow).map_err(|_| ArrowToRError::TooManyRows)?;
    let ncol = columns.len();
    let mut unsupported = Vec::new();

    unsafe {
        let scope = crate::gc_protect::ProtectScope::new();

        // Create list for columns
        let list = scope.alloc_vecsxp(ncol).into_raw();

        // Create names vector
        let names = scope.alloc_character(ncol).into_raw();

        for (i, (col, field)) in columns.iter().zip(fields).enumerate() {
            let name = field.name();
            match arrow_array_to_sexp(col) {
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

/// Convert an Arrow ArrayRef to an R SEXP, dispatching on DataType. The module
/// docs hold the table of types.
fn arrow_array_to_sexp(array: &ArrayRef) -> Result<SEXP, ArrowToRError> {
    use arrow_array::cast::AsArray;

    Ok(match array.data_type() {
        DataType::Null => BooleanArray::new_null(array.len()).into_sexp(),
        DataType::Boolean => array.as_boolean().clone().into_sexp(),

        DataType::Int8 => primitive_to_sexp(array.as_primitive::<types::Int8Type>(), i32::from),
        DataType::Int16 => primitive_to_sexp(array.as_primitive::<types::Int16Type>(), i32::from),
        DataType::Int32 => array.as_primitive::<Int32Type>().clone().into_sexp(),
        DataType::UInt8 => array.as_primitive::<UInt8Type>().clone().into_sexp(),
        DataType::UInt16 => primitive_to_sexp(array.as_primitive::<types::UInt16Type>(), i32::from),
        DataType::UInt32 => primitive_to_sexp(array.as_primitive::<types::UInt32Type>(), f64::from),
        // R has no 64-bit integer: a value beyond 2^53 is rounded to a double.
        DataType::Int64 => {
            primitive_to_sexp(array.as_primitive::<types::Int64Type>(), |v| v as f64)
        }
        DataType::UInt64 => {
            primitive_to_sexp(array.as_primitive::<types::UInt64Type>(), |v| v as f64)
        }
        DataType::Float16 => {
            primitive_to_sexp(array.as_primitive::<types::Float16Type>(), f64::from)
        }
        DataType::Float32 => {
            primitive_to_sexp(array.as_primitive::<types::Float32Type>(), f64::from)
        }
        DataType::Float64 => array.as_primitive::<Float64Type>().clone().into_sexp(),
        DataType::Decimal128(_, scale) => decimal_to_sexp::<types::Decimal128Type>(array, *scale),
        DataType::Decimal256(_, scale) => decimal_to_sexp::<types::Decimal256Type>(array, *scale),

        DataType::Utf8 => array.as_string::<i32>().clone().into_sexp(),
        DataType::LargeUtf8 => {
            let strings: Vec<Option<&str>> = array.as_string::<i64>().iter().collect();
            strings.into_sexp()
        }
        DataType::Utf8View => {
            let strings: Vec<Option<&str>> = array.as_string_view().iter().collect();
            strings.into_sexp()
        }
        DataType::Dictionary(..) => downcast_dictionary_array!(
            array => dictionary_to_factor(array)?,
            _ => unreachable!("the data type is a dictionary"),
        ),
        DataType::Binary => rows_to_sexp(array.as_binary::<i32>(), |v| Ok(v.into_sexp()))?,
        DataType::LargeBinary => rows_to_sexp(array.as_binary::<i64>(), |v| Ok(v.into_sexp()))?,
        DataType::BinaryView => rows_to_sexp(array.as_binary_view(), |v| Ok(v.into_sexp()))?,
        DataType::FixedSizeBinary(_) => {
            rows_to_sexp(array.as_fixed_size_binary(), |v| Ok(v.into_sexp()))?
        }

        DataType::Date32 => array.as_primitive::<Date32Type>().clone().into_sexp(),
        DataType::Date64 => {
            // Milliseconds since the epoch, a whole number of days by the spec.
            let sexp = primitive_to_sexp(array.as_primitive::<types::Date64Type>(), |v| {
                v as f64 / 86_400_000.0
            });
            let _root = unsafe { crate::OwnedProtect::new(sexp) };
            sexp.set_class(crate::cached_class::date_class_sexp());
            sexp
        }
        DataType::Timestamp(unit, _) => match unit {
            TimeUnit::Second => array
                .as_primitive::<TimestampSecondType>()
                .clone()
                .into_sexp(),
            TimeUnit::Millisecond => array
                .as_primitive::<types::TimestampMillisecondType>()
                .clone()
                .into_sexp(),
            TimeUnit::Microsecond => array
                .as_primitive::<types::TimestampMicrosecondType>()
                .clone()
                .into_sexp(),
            TimeUnit::Nanosecond => array
                .as_primitive::<types::TimestampNanosecondType>()
                .clone()
                .into_sexp(),
        },
        DataType::Time32(TimeUnit::Second) => difftime_to_sexp::<types::Time32SecondType>(array, 1),
        DataType::Time32(TimeUnit::Millisecond) => {
            difftime_to_sexp::<types::Time32MillisecondType>(array, 1_000)
        }
        DataType::Time64(TimeUnit::Microsecond) => {
            difftime_to_sexp::<types::Time64MicrosecondType>(array, 1_000_000)
        }
        DataType::Time64(TimeUnit::Nanosecond) => {
            difftime_to_sexp::<types::Time64NanosecondType>(array, 1_000_000_000)
        }
        DataType::Duration(unit) => match unit {
            TimeUnit::Second => difftime_to_sexp::<types::DurationSecondType>(array, 1),
            TimeUnit::Millisecond => {
                difftime_to_sexp::<types::DurationMillisecondType>(array, 1_000)
            }
            TimeUnit::Microsecond => {
                difftime_to_sexp::<types::DurationMicrosecondType>(array, 1_000_000)
            }
            TimeUnit::Nanosecond => {
                difftime_to_sexp::<types::DurationNanosecondType>(array, 1_000_000_000)
            }
        },

        DataType::List(_) => {
            let lists = array.as_list::<i32>();
            lists_to_sexp(lists, lists.values())?
        }
        DataType::LargeList(_) => {
            let lists = array.as_list::<i64>();
            lists_to_sexp(lists, lists.values())?
        }
        DataType::FixedSizeList(..) => {
            let lists = array.as_fixed_size_list();
            lists_to_sexp(lists, lists.values())?
        }
        DataType::Struct(fields) => {
            let structs = array.as_struct();
            let masked: Vec<ArrayRef>;
            let columns = match structs.nulls() {
                // Under a null struct a field's own slot can hold any value.
                Some(nulls) if nulls.null_count() > 0 => {
                    masked = structs
                        .columns()
                        .iter()
                        .map(|column| match column.data_type() {
                            // These types have no null mask of their own.
                            DataType::Null | DataType::Union(..) | DataType::RunEndEncoded(..) => {
                                Arc::clone(column)
                            }
                            _ => {
                                let nulls =
                                    arrow_buffer::NullBuffer::union(Some(nulls), column.nulls());
                                let data = column.to_data().into_builder().nulls(nulls);
                                // SAFETY: the mask covers the same slots, and only adds nulls.
                                arrow_array::make_array(unsafe { data.build_unchecked() })
                            }
                        })
                        .collect();
                    &masked
                }
                _ => structs.columns(),
            };
            columns_to_data_frame(fields, columns, structs.len())?
        }
        _ => return Err(ArrowToRError::unsupported(array)),
    })
}

impl IntoR for RecordBatch {
    type Error = RError;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(columns_to_data_frame(
            self.schema_ref().fields(),
            self.columns(),
            self.num_rows(),
        )?)
    }
}

// endregion

// region: IntoR — ArrayRef dynamic dispatch

impl IntoR for ArrayRef {
    type Error = RError;

    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(arrow_array_to_sexp(&self)?)
    }
}

// endregion

// region: ALTREP support for Arrow arrays (Lazy<T>)
//
// These impls allow `Lazy<Float64Array>`, `Lazy<Int32Array>`, etc. to return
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
