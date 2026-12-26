//! Core ALTREP data traits and helpers.
//!
//! Defines shared infrastructure used by all ALTREP families:
//!
//! - [`AltrepLen`] — length query trait
//! - [`AltrepDataptr`] / [`AltrepSerialize`] / [`AltrepExtractSubset`] — optional capabilities
//! - [`InferBase`] — maps data types to their R base type + class registration
//! - [`Sortedness`] — sort-order metadata constants
//! - [`Logical`] — three-valued logical (TRUE/FALSE/NA)
//! - [`fill_region`] — helper for `get_region` implementations

use crate::altrep_traits::{
    KNOWN_UNSORTED, SORTED_DECR, SORTED_DECR_NA_1ST, SORTED_INCR, SORTED_INCR_NA_1ST,
    UNKNOWN_SORTEDNESS,
};
use crate::sys::{self};
use crate::{IsNA, SEXP, SexpExt};

/// Helper for ALTREP `get_region` implementations.
///
/// R guarantees that the caller-provided buffer is at least `len` long. This
/// helper clamps the requested range to the vector's total length and the
/// actual buffer length, then fills `out` with values from the provided
/// element accessor.
#[inline]
pub(crate) fn fill_region<T>(
    start: usize,
    len: usize,
    total_len: usize,
    out: &mut [T],
    mut elt: impl FnMut(usize) -> T,
) -> usize {
    let n = len.min(out.len()).min(total_len.saturating_sub(start));
    for (i, slot) in out.iter_mut().enumerate().take(n) {
        *slot = elt(start + i);
    }
    n
}

/// Base trait for ALTREP data types. All ALTREP types must provide length.
///
/// The `altrep_` prefix keeps importing this trait from changing ordinary
/// `len()` / `is_empty()` calls on arrays, slices and their owners.
pub trait AltrepLen {
    /// Returns the length of this ALTREP vector.
    fn altrep_len(&self) -> usize;

    /// Returns true if the vector is empty.
    fn altrep_is_empty(&self) -> bool {
        self.altrep_len() == 0
    }
}

// region: Logical value type

/// Logical value: TRUE, FALSE, or NA.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Logical {
    /// Logical false.
    False,
    /// Logical true.
    True,
    /// Missing logical value.
    Na,
}

impl Logical {
    /// Convert to R's integer representation.
    #[inline]
    pub fn to_r_int(self) -> i32 {
        self.into()
    }

    /// Convert from R's integer representation.
    #[inline]
    pub fn from_r_int(i: i32) -> Self {
        i.into()
    }

    /// Convert from Rust bool (no NA representation).
    #[inline]
    pub fn from_bool(b: bool) -> Self {
        b.into()
    }
}

/// Convert Logical to R's integer representation.
impl From<Logical> for i32 {
    fn from(logical: Logical) -> i32 {
        match logical {
            Logical::False => 0,
            Logical::True => 1,
            Logical::Na => i32::MIN,
        }
    }
}

/// Convert from R's integer representation to Logical.
impl From<i32> for Logical {
    fn from(i: i32) -> Self {
        match i {
            0 => Logical::False,
            v if v.is_na() => Logical::Na,
            _ => Logical::True,
        }
    }
}

/// Convert from Rust bool to Logical (no NA representation).
impl From<bool> for Logical {
    fn from(b: bool) -> Self {
        if b { Logical::True } else { Logical::False }
    }
}

/// Convert from R's binary boolean (no NA representation).
impl From<crate::Rboolean> for Logical {
    fn from(b: crate::Rboolean) -> Self {
        Logical::from_bool(b == crate::Rboolean::TRUE)
    }
}

/// Convert from RLogical (FFI type) to Logical (semantic type).
impl From<crate::RLogical> for Logical {
    fn from(r: crate::RLogical) -> Self {
        Logical::from_r_int(r.to_i32())
    }
}

/// Convert from Logical (semantic type) to RLogical (FFI type).
impl From<Logical> for crate::RLogical {
    fn from(l: Logical) -> Self {
        crate::RLogical::from_i32(l.to_r_int())
    }
}
// endregion

// region: Sortedness hint

/// Sortedness hint for ALTREP vectors.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Sortedness {
    /// Unknown sortedness.
    Unknown,
    /// Known to be unsorted.
    ///
    /// This corresponds to `KNOWN_UNSORTED` in R.
    KnownUnsorted,
    /// Sorted in increasing order (may have ties).
    Increasing,
    /// Sorted in decreasing order (may have ties).
    Decreasing,
    /// Sorted in increasing order, with NAs first.
    ///
    /// This corresponds to `SORTED_INCR_NA_1ST` in R.
    IncreasingNaFirst,
    /// Sorted in decreasing order, with NAs first.
    ///
    /// This corresponds to `SORTED_DECR_NA_1ST` in R.
    DecreasingNaFirst,
}

impl Sortedness {
    /// Convert to R's integer representation.
    #[inline]
    pub fn to_r_int(self) -> i32 {
        self.into()
    }

    /// Convert from R's integer representation.
    #[inline]
    pub fn from_r_int(i: i32) -> Self {
        i.into()
    }
}

/// Convert Sortedness to R's integer representation.
impl From<Sortedness> for i32 {
    fn from(s: Sortedness) -> i32 {
        match s {
            Sortedness::Unknown => UNKNOWN_SORTEDNESS,
            Sortedness::KnownUnsorted => KNOWN_UNSORTED,
            Sortedness::Increasing => SORTED_INCR,
            Sortedness::Decreasing => SORTED_DECR,
            Sortedness::IncreasingNaFirst => SORTED_INCR_NA_1ST,
            Sortedness::DecreasingNaFirst => SORTED_DECR_NA_1ST,
        }
    }
}

/// Convert R's integer sortedness code to Sortedness.
impl From<i32> for Sortedness {
    fn from(i: i32) -> Self {
        match i {
            KNOWN_UNSORTED => Sortedness::KnownUnsorted,
            SORTED_INCR => Sortedness::Increasing,
            SORTED_DECR => Sortedness::Decreasing,
            SORTED_INCR_NA_1ST => Sortedness::IncreasingNaFirst,
            SORTED_DECR_NA_1ST => Sortedness::DecreasingNaFirst,
            _ => Sortedness::Unknown,
        }
    }
}
// endregion

// region: Dataptr / serialization / subset helpers

/// Trait for ALTREP types that can expose a data pointer.
///
/// # Writability contract
///
/// When `writable = true`, R **will** write through the returned pointer
/// (e.g., `x[i] <- val`). The implementation must ensure:
///
/// 1. The returned pointer is safe to write to (not read-only memory).
/// 2. Writes are visible to subsequent `Elt`/`Get_region` calls (no stale cache).
///
/// For owned containers (`Vec<T>`, `Box<[T]>`), this is automatic because
/// DATAPTR and Elt both access the same allocation (data1).
///
/// For copy-on-write types (`Cow<'static, [T]>`), `writable = true` should
/// trigger the copy so writes go to owned memory. When `writable = false`,
/// the borrowed pointer can be returned directly.
///
/// For immutable data (`&'static [T]`), return `None` for writable access
/// so the generated callback materializes a private R buffer.
///
/// The `__impl_altvec_dataptr` macro first tries `dataptr_or_null` for
/// read-only access. If no contiguous buffer exists yet, it calls
/// `dataptr(&mut self, false)`; writable requests call
/// `dataptr(&mut self, true)` directly.
pub trait AltrepDataptr<T> {
    /// Direct owners that lend Rust slices must remember when R gets a
    /// writable pointer. Custom providers retain control of both slots.
    #[doc(hidden)]
    const TRACK_WRITABLE: bool = false;

    /// Get a pointer to the underlying data, possibly triggering materialization.
    ///
    /// When `writable` is true, R will write through the returned pointer.
    /// Immutable storage must return `None` in that case.
    ///
    /// Return `None` if data cannot be accessed as a contiguous buffer.
    fn dataptr(&mut self, writable: bool) -> Option<*mut T>;

    /// Get a read-only pointer without forcing materialization.
    ///
    /// Return `None` if data is not already materialized or cannot provide
    /// a contiguous buffer. R will fall back to element-by-element access
    /// via `Elt` when this returns `None`.
    ///
    /// The `__impl_altvec_dataptr` macro calls this for `Dataptr(x, writable=false)`
    /// to avoid unnecessary mutable borrows and copy-on-write overhead.
    fn dataptr_or_null(&self) -> Option<*const T> {
        None
    }
}

/// Return the bridge's R vector cache, if materialization has started.
///
/// Only returns dense storage of the ALTREP's type. A sparse character
/// cache is private to the bridge and does not provide contiguous storage.
/// Once present, its values are the vector's: read them, not the Rust data.
/// A string cache can be partial: slots not computed yet are C `NULL`, so
/// read it through the string Elt callback, never directly.
///
/// # Safety
/// `x` must be a live ALTREP using the bridge's data2 convention, on R's thread.
#[doc(hidden)]
pub unsafe fn materialized_altrep_data2(x: SEXP) -> Option<SEXP> {
    use crate::SexpExt;
    use crate::altrep_ext::AltrepSexpExt;

    let data2 = unsafe { AltrepSexpExt::altrep_data2_raw(&x) };
    (!data2.is_null_ptr() && data2.type_of() == x.type_of()).then_some(data2)
}

/// Include the sparse character cache when tracking writes or duplicating.
/// Same safety contract as `materialized_altrep_data2`.
pub(crate) unsafe fn cached_altrep_data2(x: SEXP) -> Option<SEXP> {
    use crate::SexpExt;
    unsafe {
        if x.is_character() {
            return crate::altrep_impl::StringCache::current(x)
                .map(crate::altrep_impl::StringCache::data2);
        }
        materialized_altrep_data2(x)
    }
}

/// Whether R may have changed the vector's values since it was built.
///
/// Until then the Rust data is current, so a class may answer from it:
/// serialize its state, subset it, report its sortedness, NAs, sum or range.
/// A numeric cache filled for read-only access still mirrors the Rust data.
/// A writable pointer request removes its read-only marker. An unmarked
/// numeric cache, including one installed by a custom class, may hold edits.
/// String caches track writes separately, and list caches are created on write.
///
/// # Safety
/// As for [`materialized_altrep_data2`].
#[doc(hidden)]
pub unsafe fn altrep_values_written(x: SEXP) -> bool {
    use crate::SexpExt;

    match unsafe { cached_altrep_data2(x) } {
        None => false,
        Some(cache) if x.is_character() => unsafe {
            crate::altrep_impl::altstring_cache_written(cache)
        },
        Some(cache) if cache.type_of() == crate::SEXPTYPE::VECSXP => true,
        Some(cache) => unsafe {
            cache
                .get_attr_unchecked(crate::cached_class::altrep_read_only_symbol())
                .is_nil()
        },
    }
}

/// Return a cached numeric buffer for a `Dataptr` request, if present.
/// A writable request permanently ends the read-only status of this cache.
///
/// # Safety
/// `x` must be a live ALTREP of storage type `T` using the bridge's data2
/// convention, on R's thread. Only write through the pointer if `writable`.
#[doc(hidden)]
pub unsafe fn cached_numeric_dataptr<T: crate::RNativeType>(
    x: SEXP,
    writable: bool,
) -> Option<*mut core::ffi::c_void> {
    use crate::SexpExt;

    let cache = unsafe { materialized_altrep_data2(x) }?;
    Some(unsafe {
        if writable {
            let marker = crate::cached_class::altrep_read_only_symbol();
            if !cache.get_attr_unchecked(marker).is_nil() {
                cache.set_attr_unchecked(marker, SEXP::nil());
            }
            T::dataptr_mut(cache).cast()
        } else {
            sys::DATAPTR_RO_unchecked(cache).cast_mut()
        }
    })
}

/// Read a region from a materialized atomic vector, without consulting data1.
///
/// # Safety
/// `data2` must be a live plain R vector with element layout `T`, on R's thread.
#[doc(hidden)]
pub unsafe fn materialized_altrep_region<T: Copy>(
    data2: SEXP,
    start: usize,
    len: usize,
    out: &mut [T],
) -> usize {
    use crate::SexpExt;

    let n = len.min(out.len()).min(data2.len().saturating_sub(start));
    if n != 0 {
        let ptr = unsafe { sys::DATAPTR_RO_unchecked(data2).cast::<T>().add(start) };
        out[..n].copy_from_slice(unsafe { std::slice::from_raw_parts(ptr, n) });
    }
    n
}

/// Materialize an ALTREP SEXP into a plain R vector in data2.
///
/// Called by `__impl_altvec_dataptr` when the custom `dataptr()` returns `None`.
/// Allocates a destination vector via `alloc_r_vector_unchecked`, fills it
/// through R's `Get_region` dispatch (and `Elt` where a region reads nothing),
/// stores in data2, and returns its pointer. A read-only request records that the new cache
/// still mirrors the Rust values. Use [`cached_numeric_dataptr`] to service
/// subsequent requests for the same cache.
///
/// # Safety
/// - `x` must be a valid ALTREP SEXP of element type `T` with no existing cache
/// - Only write through the pointer when `writable` is true
/// - Must be called on R's main thread
pub unsafe fn materialize_altrep_data2<T: crate::RNativeType>(
    x: SEXP,
    writable: bool,
) -> *mut core::ffi::c_void {
    use crate::SexpExt;
    use crate::altrep_ext::AltrepSexpExt;

    let n = x.len();
    let (vec, dst) = unsafe { crate::into_r::alloc_r_vector_unchecked::<T>(n) };
    let cache = unsafe { crate::OwnedProtect::new(vec) };
    // One dispatch for a run of elements: each is guarded against unwinding.
    let mut filled = 0;
    while filled < n {
        let start = isize::try_from(filled).expect("ALTREP length fits isize");
        let rest = isize::try_from(n - filled).expect("ALTREP length fits isize");
        // SAFETY: `rest` slots follow `filled` in the buffer. It is not cached
        // on `x` yet, so the read goes to the class's own methods.
        let read = unsafe { T::get_region(x, start, rest, dst[filled..].as_mut_ptr().cast()) };
        if let Ok(read @ 1..) = usize::try_from(read) {
            filled += read;
        } else {
            dst[filled].write(T::elt(x, start));
            filled += 1;
        }
    }

    unsafe {
        if !writable {
            let marker = crate::cached_class::altrep_read_only_symbol();
            cache.get().set_attr_unchecked(marker, marker);
        }
        AltrepSexpExt::set_altrep_data2(&x, cache.get());
        if writable {
            T::dataptr_mut(cache.get()).cast()
        } else {
            sys::DATAPTR_RO_unchecked(cache.get()).cast_mut()
        }
    }
}

/// Trait for ALTREP types that support serialization.
///
/// Saving and loading come as a pair: a class that writes its own state must
/// be able to rebuild itself from it, or `readRDS()` of a saved vector fails.
/// That is why the trait needs `Sized` (and `unserialize` has no default),
/// although [`AltrepExtract`] accepts unsized views. A type that can't rebuild
/// itself, such as a custom DST of runtime length, leaves serialization to R,
/// which saves an ordinary vector.
pub trait AltrepSerialize: Sized {
    /// Convert the ALTREP data to a serializable R object.
    fn serialized_state(&self) -> SEXP;

    /// Reconstruct the ALTREP data from a serialized state.
    ///
    /// Return `None` if the state is invalid or cannot be deserialized.
    fn unserialize(state: SEXP) -> Option<Self>;
}

/// Trait for ALTREP types that can provide optimized subsetting.
pub trait AltrepExtractSubset {
    /// Extract a subset of this ALTREP.
    ///
    /// `indices` contains 1-based R indices.
    /// Return `None` to fall back to R's default subsetting.
    fn extract_subset(&self, indices: &[i32]) -> Option<SEXP>;
}
// endregion

// region: AltrepExtract - how to get &Self from an ALTREP SEXP

/// Access the Rust data behind an ALTREP. Custom storage can project through
/// a sized owner to an unsized slice or DST. References are scoped to the
/// supplied operation, including when a callback re-enters R.
pub trait AltrepExtract {
    /// Read the stored data.
    ///
    /// # Safety
    /// `x` must be a live ALTREP of this class on R's main thread.
    unsafe fn with_altrep_data<R>(x: crate::SEXP, read: impl FnOnce(&Self) -> R) -> R;

    /// Modify the stored data exclusively.
    ///
    /// # Safety
    /// `x` must be a live ALTREP of this class on R's main thread.
    unsafe fn with_altrep_data_mut<R>(x: crate::SEXP, edit: impl FnOnce(&mut Self) -> R) -> R;
}

/// The callback receiver, distinct from the stored owner for `#[altrep(reader = ...)]`.
/// The result cannot borrow the call-local reader. Custom extraction and plain
/// providers still dispatch directly on the original value.
#[doc(hidden)]
pub trait AltrepRead {
    type Reader<'a>: AltrepLen + ?Sized;

    /// # Safety
    /// `x` must be a live ALTREP of this class on the R thread.
    unsafe fn with_reader<R>(x: SEXP, read: impl for<'a> FnOnce(&Self::Reader<'a>) -> R) -> R;
}

impl<T: AltrepExtract + AltrepLen + ?Sized> AltrepRead for T {
    type Reader<'a> = T;

    #[inline]
    unsafe fn with_reader<R>(x: SEXP, read: impl for<'a> FnOnce(&Self::Reader<'a>) -> R) -> R {
        unsafe { T::with_altrep_data(x, read) }
    }
}

/// Release the cell borrow even if a provider exits through R. R runs the
/// cleanup before returning or continuing a jump. A Rust panic is resumed
/// after R has removed its cleanup context.
pub(crate) fn with_data_borrow<G, F, R>(guard: G, op: F) -> R
where
    F: FnOnce(&mut G) -> R,
{
    use core::ffi::c_void;
    use std::panic::{AssertUnwindSafe, catch_unwind, resume_unwind};

    struct Call<G, F, R> {
        guard: Option<G>,
        op: Option<F>,
        result: Option<std::thread::Result<R>>,
    }

    unsafe extern "C-unwind" fn run<G, F: FnOnce(&mut G) -> R, R>(data: *mut c_void) -> SEXP {
        let call = unsafe { &mut *data.cast::<Call<G, F, R>>() };
        let op = call.op.take().expect("ALTREP operation called twice");
        let value = call.guard.as_mut().expect("ALTREP borrow already released");
        call.result = Some(catch_unwind(AssertUnwindSafe(|| op(value))));
        SEXP::nil()
    }

    unsafe extern "C-unwind" fn release<G, F, R>(data: *mut c_void) {
        unsafe { &mut *data.cast::<Call<G, F, R>>() }.guard.take();
    }

    let mut call = Call {
        guard: Some(guard),
        op: Some(op),
        result: None,
    };
    let data = (&raw mut call).cast();
    // SAFETY: the two callbacks run synchronously on R's thread. Only the
    // borrow guard and its owner drop in cleanup, in that order.
    unsafe {
        sys::R_ExecWithCleanup_unchecked(run::<G, F, R>, data, release::<G, F, R>, data);
    }
    call.result
        .expect("ALTREP operation did not run")
        .unwrap_or_else(|panic| resume_unwind(panic))
}

/// Read a typed ALTREP data1 slot when it contains a live owner of the expected type.
/// A serializable list can reattach a saved pointer. Other callbacks require live storage.
///
/// # Safety
/// `x` must be a live ALTREP on R's main thread.
#[doc(hidden)]
#[inline]
pub unsafe fn with_altrep_data1<T: crate::externalptr::TypedExternal, R, const REATTACH: bool>(
    x: SEXP,
    read: impl FnOnce(&crate::ExternalPtrRef<'_, T>) -> R,
) -> Option<R> {
    let slot = unsafe { x.altrep_data1_raw_unchecked() };
    if !slot.is_external_ptr() {
        return None;
    }
    let owner = unsafe { crate::externalptr::ErasedExternalPtr::from_sexp(slot) };
    // A callback can replace data1 or return its own protect-stack guard.
    let root = owner.same_object();
    if REATTACH && unsafe { sys::R_ExternalPtrAddr_unchecked(slot) }.is_null() {
        // Match the checked slot accessor used by serializable list elements.
        unsafe { crate::externalptr::ExternalPtr::<T>::wrap_sexp(slot) }?;
    }
    let guard = owner.downcast_ref::<T>()?;
    Some(with_data_borrow((guard, root), |(value, _)| read(value)))
}

impl<T: crate::externalptr::TypedExternal> AltrepExtract for T {
    #[inline]
    unsafe fn with_altrep_data<R>(x: crate::SEXP, read: impl FnOnce(&Self) -> R) -> R {
        unsafe { with_altrep_data1::<T, _, false>(x, |owner| read(owner)) }
            .expect("ALTREP data1 ExternalPtr extraction failed")
    }

    #[inline]
    unsafe fn with_altrep_data_mut<R>(x: crate::SEXP, edit: impl FnOnce(&mut Self) -> R) -> R {
        let slot = unsafe { x.altrep_data1_raw_unchecked() };
        assert!(slot.is_external_ptr(), "ALTREP data1 is not an ExternalPtr");
        let owner = unsafe { crate::externalptr::ErasedExternalPtr::from_sexp(slot) };
        // A callback can replace data1 or return its own protect-stack guard.
        let root = owner.same_object();
        let guard = owner
            .downcast_mut::<T>()
            .expect("ALTREP data1 ExternalPtr extraction failed");
        with_data_borrow((guard, root), |(value, _)| edit(value))
    }
}
// endregion

// region: InferBase trait - automatic base type inference from data traits

/// The R base type of an ALTREP data type, and how to make and fill its class.
///
/// The family derives implement it through the `impl_inferbase_*!` macros;
/// a `#[derive(Altrep)]` slice owner gets it from its element's family.
pub trait InferBase {
    /// The inferred R base type.
    const BASE: crate::altrep::RBase;

    /// Create the ALTREP class handle.
    ///
    /// # Safety
    /// Call on R's main thread with valid NUL-terminated names.
    unsafe fn make_class(
        class_name: *const ::core::ffi::c_char,
        pkg_name: *const ::core::ffi::c_char,
    ) -> crate::sys::altrep::R_altrep_class_t {
        unsafe { crate::altrep::make_class_by_base(class_name, pkg_name, Self::BASE) }
    }

    /// Install ALTREP methods on the class.
    ///
    /// # Safety
    /// Call on R's main thread with a valid class handle for this DLL load.
    unsafe fn install_methods(cls: crate::sys::altrep::R_altrep_class_t);
}
// endregion
