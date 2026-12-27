//! Rooted, type-directed access to ordinary and ALTREP vectors.
//!
//! [`RVector`] does not borrow a pointer. Its accessors read the R value,
//! including edits made after a Rust producer handed off its storage.
mod detach;
mod lazy;
mod map;
mod scoped;
mod selection;
mod string;
#[cfg(all(test, not(miri)))]
mod tests;
pub(crate) use detach::detached;
pub use lazy::LazyElement;
pub(crate) use lazy::Provider;
pub use map::MapElement;
pub(crate) use map::{Codec, Physical, Report, read_strided, with_map};
pub use scoped::ScopedElement;
pub use selection::IndexRange;
pub(crate) use selection::{Rows, child, refuses_elements, selected_list};
pub use string::RString;

use std::{
    fmt,
    marker::PhantomData,
    ops::{Bound, Range, RangeBounds},
    rc::Rc,
};

use crate::externalptr::PoolRoot;
use crate::from_r::{
    ElementErrors, NativeBorrow, TryFromSexpCoerced, native_slice_type, optional_i32_from_real,
    try_charsxp_to_cow,
};
use crate::unwind_protect::call_r_callback;
use crate::{
    IntoR, IsNA, OwnedProtect, R_xlen_t, RLogical, RNativeType, Rcomplex, SEXP, SEXPTYPE,
    SexpError, SexpExt, SexpNaError, SexpTypeError, TryFromSexp, sys,
};

/// One independently rooted R object. A list element can outlive the list,
/// including when a lazy provider allocates the element on demand. Clones
/// share one pool slot. A handle stays on R's thread:
///
/// ```compile_fail,E0277
/// fn assert_send<T: Send>() {}
/// assert_send::<miniextendr_api::RObject>();
/// ```
///
/// ```compile_fail,E0277
/// fn assert_sync<T: Sync>() {}
/// assert_sync::<miniextendr_api::RVector<f64>>();
/// ```
#[derive(Clone)]
pub struct RObject(PoolRoot);

impl RObject {
    pub(crate) fn root(x: SEXP) -> Self {
        // SAFETY: conversion and list access run on R's thread. The pool
        // protects a fresh child before growing its backing list.
        Self(unsafe { PoolRoot::new(x) })
    }

    /// The original SEXP, rooted while a handle is alive.
    pub fn as_sexp(&self) -> SEXP {
        self.0.get()
    }

    /// Check storage and semantic type without requesting a data pointer.
    pub fn vector<T: RVectorElement>(&self) -> Result<RVector<T>, SexpError> {
        self.clone().into_vector()
    }

    // An argument moves its only root into the vector handle.
    fn into_vector<T: RVectorElement>(self) -> Result<RVector<T>, SexpError> {
        let x = self.0.get();
        T::check(x)?;
        let len = if x.is_altrep() {
            unsafe { call_r_callback(|| x.len())? }
        } else {
            x.len()
        };
        Ok(RVector {
            object: self,
            len,
            marker: PhantomData,
        })
    }

    /// Whether this is R's NULL (distinct from a missing vector element).
    pub fn is_null(&self) -> bool {
        self.0.get().is_nil()
    }

    /// R storage tag, without forcing a promise or reading the payload.
    pub fn sexptype(&self) -> SEXPTYPE {
        self.0.get().type_of()
    }
}

/// The object's header only: its type, whether it is ALTREP and its address.
/// A length is left out, as an ALTREP provider would have to compute it.
impl fmt::Debug for RObject {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let x = self.as_sexp();
        f.debug_struct("RObject")
            .field("type", &self.sexptype())
            .field("altrep", &x.is_altrep())
            .field("sexp", &x)
            .finish()
    }
}

impl TryFromSexp for RObject {
    type Error = SexpError;
    // Its elements are read while the call's other borrows are live.
    const NATIVE_BORROW: Option<NativeBorrow> = Some(NativeBorrow::lazy());
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, Self::Error> {
        Ok(Self::root(x))
    }
}

impl IntoR for RObject {
    type Error = std::convert::Infallible;
    // The pool root belongs to this handle, not to the current R call.
    const OUTLIVES_CALL: bool = true;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.0.get())
    }
}

/// A rooted R vector, ordinary or ALTREP. Cloning and returning the
/// handle preserve the original object, attributes and storage. Indices are
/// zero-based; an array is read in its underlying column-major order.
///
/// `i32`, `f64`, `RLogical`, `Rcomplex` and `u8` read exact native slots
/// (including missing sentinels). `bool`, `String` and [`RString`] reject missing elements;
/// wrap the type in `Option` to keep them. A factor needs its
/// matching `RFactor` enum, not `i32`. A non-native integer such as `i64`
/// reads integer storage but rejects missing slots instead of widening the
/// sentinel into a number. `RVector<RObject>` reads a list.
///
/// A root gives reachability, not an exclusive borrow. No accessor hands out
/// a reference to shared R storage. [`Self::make_mut`] detaches first. Do not
/// change the vector's shape or semantic class behind a live handle.
pub struct RVector<T> {
    object: RObject,
    len: usize,
    marker: PhantomData<T>,
}

impl<T> Clone for RVector<T> {
    fn clone(&self) -> Self {
        Self {
            object: self.object.clone(),
            len: self.len,
            marker: PhantomData,
        }
    }
}

/// Storage type, length at admission, whether it is ALTREP and address. No
/// element is read, so `T` need not be `Debug` and a lazy vector stays lazy.
impl<T> fmt::Debug for RVector<T> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("RVector")
            .field("type", &self.object.sexptype())
            .field("len", &self.len)
            .field("altrep", &self.is_altrep())
            .field("sexp", &self.as_sexp())
            .finish()
    }
}

/// Change how the same R storage is read, without converting any values.
/// Checks the target's storage and class now; element errors stay lazy.
/// Both handles share the existing root and length. Edits still detach.
impl<T, U: RVectorElement> TryFrom<&RVector<T>> for RVector<U> {
    type Error = SexpError;

    fn try_from(source: &RVector<T>) -> Result<Self, Self::Error> {
        U::check(source.as_sexp())?;
        Ok(Self {
            object: source.object.clone(),
            len: source.len,
            marker: PhantomData,
        })
    }
}

/// Erase the reader and move its root, for example into a list child.
impl<T> From<RVector<T>> for RObject {
    fn from(vector: RVector<T>) -> Self {
        vector.object
    }
}

/// Move an ALTREP owner into a rooted vector, checking the requested reader
/// without touching the payload. Prefer `RVector::try_from(values)` for a
/// standard collection whose element type already determines the reader.
impl<C: crate::IntoRAltrep, T: RVectorElement> TryFrom<crate::Altrep<C>> for RVector<T> {
    type Error = SexpError;

    fn try_from(owner: crate::Altrep<C>) -> Result<Self, Self::Error> {
        Self::try_from_sexp(owner.into_sexp())
    }
}

// Keep the owner-specific ALTREP implementation (including optional integer
// widening) and infer the reader from the collection, not its storage tag.
macro_rules! vector_owner {
    ({$($gen:tt)*} $owner:ty => $item:ty) => {
        impl<$($gen)*> TryFrom<$owner> for RVector<$item>
        where
            $owner: crate::IntoRAltrep,
            $item: RVectorElement,
        {
            type Error = SexpError;

            fn try_from(owner: $owner) -> Result<Self, Self::Error> {
                Self::try_from(crate::Altrep(owner))
            }
        }
    };
}

vector_owner!({T} Vec<T> => T);
vector_owner!({T} Box<[T]> => T);
vector_owner!({T: 'static} &'static [T] => T);
vector_owner!({T} Rc<[T]> => T);
vector_owner!({T} std::sync::Arc<[T]> => T);
vector_owner!({T: Clone + 'static} std::borrow::Cow<'static, [T]> => T);
vector_owner!({T,const N:usize} [T;N] => T);
vector_owner!({T} std::collections::VecDeque<T> => T);
vector_owner!({T} std::collections::BinaryHeap<T> => T);
vector_owner!({T} std::collections::LinkedList<T> => T);
vector_owner!({T} std::collections::BTreeSet<T> => T);
vector_owner!({T,S} std::collections::HashSet<T,S> => T);
vector_owner!({V} std::collections::BTreeMap<String,V> => RObject);
vector_owner!({V,S} std::collections::HashMap<String,V,S> => RObject);
#[cfg(feature = "indexmap")]
vector_owner!({V,S} indexmap::IndexMap<String,V,S> => RObject);
vector_owner!({T,M: IntoIterator<Item=(String,T)>} crate::NamedVector<M> => T);

impl<T: RVectorElement> TryFromSexp for RVector<T> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = Some(NativeBorrow::lazy());
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, Self::Error> {
        RObject::root(x).into_vector()
    }
}

// A coercion produces a plain vector, not a view of the original attributes.
// Share matching bare storage; map only when the representation must change.
impl TryFromSexpCoerced for RVector<f64> {
    fn try_from_sexp_coerced(x: SEXP) -> Result<Self, SexpError> {
        Ok(match x.type_of() {
            SEXPTYPE::INTSXP => {
                RVector::<Option<i32>>::try_from_sexp(x)?.map(|v| v.map_or(f64::R_NA, f64::from))
            }
            SEXPTYPE::LGLSXP => RVector::<Option<RLogical>>::try_from_sexp(x)?
                .map(|v| v.map_or(f64::R_NA, |b| f64::from(b.to_i32()))),
            SEXPTYPE::RAWSXP => RVector::<u8>::try_from_sexp(x)?.map(f64::from),
            _ => {
                let values = Self::try_from_sexp(x)?;
                if !x.has_attributes() {
                    return Ok(values);
                }
                values.map(std::convert::identity)
            }
        })
    }
}

impl TryFromSexpCoerced for RVector<Option<f64>> {
    fn try_from_sexp_coerced(x: SEXP) -> Result<Self, SexpError> {
        Self::try_from(&RVector::<f64>::try_from_sexp_coerced(x)?)
    }
}

impl TryFromSexpCoerced for RVector<i32> {
    fn try_from_sexp_coerced(x: SEXP) -> Result<Self, SexpError> {
        use crate::coerce::TryCoerce;
        Ok(match x.type_of() {
            SEXPTYPE::REALSXP => RVector::<f64>::try_from_sexp(x)?.try_map(|v| {
                if v.is_na() {
                    Ok(i32::R_NA)
                } else {
                    v.try_coerce()
                }
            }),
            SEXPTYPE::LGLSXP => RVector::<RLogical>::try_from_sexp(x)?.map(|v| v.to_i32()),
            SEXPTYPE::RAWSXP => RVector::<u8>::try_from_sexp(x)?.map(i32::from),
            _ => {
                let values = Self::try_from_sexp(x)?;
                if !x.has_attributes() {
                    return Ok(values);
                }
                values.map(std::convert::identity)
            }
        })
    }
}

impl TryFromSexpCoerced for RVector<Option<i32>> {
    fn try_from_sexp_coerced(x: SEXP) -> Result<Self, SexpError> {
        if x.type_of() == SEXPTYPE::REALSXP {
            // Returning a retyped view alone would expose unchecked fractional
            // slots to R. Decode on every read, retaining Some(i32::MIN) as real.
            return Ok(Self::try_from_sexp(x)?.map(std::convert::identity));
        }
        Self::try_from(&RVector::<i32>::try_from_sexp_coerced(x)?)
    }
}

impl TryFromSexpCoerced for RVector<bool> {
    fn try_from_sexp_coerced(x: SEXP) -> Result<Self, SexpError> {
        use crate::coerce::TryCoerce;
        if x.type_of() == SEXPTYPE::INTSXP {
            return Ok(RVector::<i32>::try_from_sexp(x)?.try_map(TryCoerce::try_coerce));
        }
        // A bare logical can contain NA. R must see the same rejection as Rust.
        Ok(Self::try_from_sexp(x)?.map(std::convert::identity))
    }
}

impl TryFromSexpCoerced for RVector<Option<bool>> {
    fn try_from_sexp_coerced(x: SEXP) -> Result<Self, SexpError> {
        use crate::coerce::TryCoerce;
        if x.type_of() == SEXPTYPE::INTSXP {
            return Ok(RVector::<Option<i32>>::try_from_sexp(x)?
                .try_map(|v| v.map(TryCoerce::try_coerce).transpose()));
        }
        let values = Self::try_from_sexp(x)?;
        if !x.has_attributes() {
            return Ok(values);
        }
        Ok(values.map(std::convert::identity))
    }
}

/// `NULL` is `None`. A missing element is not: `RVector<Option<T>>` reads
/// that one as `None`.
impl<T: RVectorElement> TryFromSexp for Option<RVector<T>> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = RVector::<T>::NATIVE_BORROW;
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, Self::Error> {
        if x.is_nil() {
            return Ok(None);
        }
        RVector::try_from_sexp(x).map(Some)
    }
}

impl<T> crate::newtype::IntoROptionElement for RVector<T> {
    type Repr = crate::Nullable<Self>;
    fn option_repr(value: Option<Self>) -> Self::Repr {
        crate::Nullable(value)
    }
}

impl<T> IntoR for RVector<T> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = RObject::OUTLIVES_CALL;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.object.try_into_sexp()
    }
}

pub(crate) fn vector_names(x: SEXP) -> Result<Option<RVector<Option<RString>>>, SexpError> {
    // R's names() also reads the first dimnames child on a rank-one array.
    let read = || Option::<RVector<Option<RString>>>::try_from_sexp(x.get_names());
    if x.get_dimnames().is_altrep() {
        unsafe { call_r_callback(read)? }
    } else {
        read()
    }
}

impl<T> RVector<T> {
    // Only for fresh ordinary or ALTREP vectors. The producer guarantees
    // both the storage type and the number of slots.
    pub(crate) unsafe fn from_storage(x: SEXP, len: usize) -> Self {
        Self {
            object: RObject::root(x),
            len,
            marker: PhantomData,
        }
    }

    /// The original SEXP. Keep the handle alive while using this pointer.
    pub fn as_sexp(&self) -> SEXP {
        self.object.as_sexp()
    }

    /// Read `names(x)` as a separately rooted, potentially lazy vector.
    /// `None` means no names attribute; an individual `NA` is a missing name.
    pub fn names(&self) -> Result<Option<RVector<Option<RString>>>, SexpError> {
        vector_names(self.as_sexp())
    }

    /// Number of elements at admission, without visiting them.
    pub fn len(&self) -> usize {
        self.len
    }
    /// True for a zero-length vector.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Whether R represents the object as ALTREP (not a materialization test).
    pub fn is_altrep(&self) -> bool {
        self.object.as_sexp().is_altrep()
    }
}

/// An owned, replayable Rust source for [`RVector::indexed`] or [`RVector::try_indexed`].
///
/// Implement `len` and `get`. Override `region` when you can decode a whole
/// run more cheaply. All reads must agree, in any order, for the lifetime of
/// the source. Keep only owned Rust data here: R cannot trace a Rust capture.
/// For a transformation of an R vector, use [`RVector::map`] instead.
///
/// ```no_run
/// use miniextendr_api::{IndexedSource, RVector, SexpError};
///
/// struct Ramp { start: f64, n: usize }
/// impl IndexedSource for Ramp {
///     type Item = f64;
///     fn len(&self) -> usize { self.n }
///     fn get(&self, i: usize) -> f64 { self.start + f64::from(u32::try_from(i).unwrap()) }
/// }
///
/// let x = RVector::indexed(Ramp { start: 0.5, n: 1_000_000 })?;
/// assert_eq!(x.get(999_999)?, 999_999.5);
/// # Ok::<(), SexpError>(())
/// ```
pub trait IndexedSource {
    /// A [`LazyElement`] for `indexed`, or `Result<T, E>` with a [`LazyElement`]
    /// success value and a displayable error for `try_indexed`.
    type Item;

    /// Fixed length, checked once at construction.
    fn len(&self) -> usize;

    /// Whether there are no elements.
    fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Value at a zero-based index strictly below [`Self::len`].
    fn get(&self, index: usize) -> Self::Item;

    /// Iterate over positions before looking up values. Skipping and counting
    /// do not call `get` on skipped items. Unlike an ALTREP read, this borrows
    /// the provider directly and needs no R runtime or `'static` lifetime.
    fn iter(
        &self,
    ) -> impl DoubleEndedIterator<Item = Self::Item>
    + ExactSizeIterator
    + std::iter::FusedIterator
    + Clone
    + '_ {
        Cursor {
            source: |i| self.get(i),
            remaining: 0..self.len(),
        }
    }

    /// Yield exactly the requested values in order. The range is in bounds.
    /// A short or long iterator fails the read. The default calls [`Self::get`]
    /// once per position. Single-element reads, strings and list children
    /// use `get` directly. Yield an `Err` for each failing position, rather
    /// than ending a fallible region early.
    fn region(&self, range: Range<usize>) -> impl Iterator<Item = Self::Item> + '_ {
        range.map(|i| self.get(i))
    }
}

/// Indexed, fallible reads from a borrowed or owned [`RVector`]. Cloning
/// copies the remaining range and shares the vector, not its elements.
/// `nth`, `nth_back` and `last` request only the chosen index; `count` uses
/// the length. A one-pass provider may still have to generate a prefix.
pub type Iter<'a, T, I = Range<usize>> = Cursor<Elements<'a, T>, I>;

/// Positional iterator shared by indexed Rust sources and R vector readers.
/// Only library-chosen lookups may skip evaluation; ordinary iterator adapters
/// still observe their closures in standard Rust order.
#[derive(Clone)]
pub struct Cursor<S, I> {
    pub(crate) source: S,
    pub(crate) remaining: I,
}

trait Lookup {
    type Item;
    fn at(&self, index: usize) -> Self::Item;
}

impl<T, F: Fn(usize) -> T> Lookup for F {
    type Item = T;
    fn at(&self, index: usize) -> T {
        self(index)
    }
}

/// The elements of an [`RVector`], borrowed or owned, as an [`Iter`] reads them.
pub struct Elements<'a, T> {
    vector: std::borrow::Cow<'a, RVector<T>>,
    /// The storage of an ordinary vector, or null. R neither moves nor frees it
    /// while `vector` roots it, and an ordinary vector never becomes ALTREP, so
    /// asking once is enough. Each slot is still read when its turn comes, so an
    /// edit made in between is seen.
    slots: *const std::ffi::c_void,
}

impl<T> Clone for Elements<'_, T> {
    fn clone(&self) -> Self {
        Self {
            vector: self.vector.clone(),
            slots: self.slots,
        }
    }
}

impl<'a, T: RVectorElement> From<std::borrow::Cow<'a, RVector<T>>> for Elements<'a, T> {
    fn from(vector: std::borrow::Cow<'a, RVector<T>>) -> Self {
        let x = vector.as_sexp();
        let slots = if x.is_altrep() {
            std::ptr::null()
        } else {
            // SAFETY: the handle roots an ordinary vector that passed `check`.
            unsafe { T::__mx_slots(x) }
        };
        Self { vector, slots }
    }
}

impl<T: RVectorElement> Lookup for Elements<'_, T> {
    type Item = Result<T, SexpError>;
    #[inline]
    fn at(&self, index: usize) -> Self::Item {
        if self.slots.is_null() || index >= self.vector.len {
            return self.vector.get(index);
        }
        // SAFETY: the storage of the rooted vector, and an index inside it.
        unsafe { T::__mx_read_slot(self.slots, index) }
    }
}

impl<T, S: Lookup<Item = T>, I: IndexRange> Iterator for Cursor<S, I> {
    type Item = T;

    #[inline]
    fn next(&mut self) -> Option<Self::Item> {
        self.remaining.next().map(|i| self.source.at(i))
    }

    fn nth(&mut self, n: usize) -> Option<Self::Item> {
        self.remaining.nth(n).map(|i| self.source.at(i))
    }

    fn last(mut self) -> Option<Self::Item> {
        self.next_back()
    }

    fn count(self) -> usize {
        self.remaining.len()
    }

    fn size_hint(&self) -> (usize, Option<usize>) {
        self.remaining.size_hint()
    }
}

impl<T, S: Lookup<Item = T>, I: IndexRange> DoubleEndedIterator for Cursor<S, I> {
    #[inline]
    fn next_back(&mut self) -> Option<Self::Item> {
        self.remaining.next_back().map(|i| self.source.at(i))
    }

    fn nth_back(&mut self, n: usize) -> Option<Self::Item> {
        self.remaining.nth_back(n).map(|i| self.source.at(i))
    }
}

impl<T, S: Lookup<Item = T>, I: IndexRange> ExactSizeIterator for Cursor<S, I> {}
impl<T, S: Lookup<Item = T>, I: IndexRange + std::iter::FusedIterator> std::iter::FusedIterator
    for Cursor<S, I>
{
}

impl<T: RVectorElement> IntoIterator for RVector<T> {
    type Item = Result<T, SexpError>;
    type IntoIter = Iter<'static, T>;

    fn into_iter(self) -> Self::IntoIter {
        Iter {
            remaining: 0..self.len,
            source: std::borrow::Cow::<RVector<T>>::Owned(self).into(),
        }
    }
}

impl<'a, T: RVectorElement> IntoIterator for &'a RVector<T> {
    type Item = Result<T, SexpError>;
    type IntoIter = Iter<'a, T>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T: RVectorElement> RVector<T> {
    /// Read one element, without examining other elements.
    pub fn get(&self, index: usize) -> Result<T, SexpError> {
        self.read_at(index, false)
    }

    fn read_at(&self, index: usize, batch: bool) -> Result<T, SexpError> {
        if index >= self.len {
            return Err(SexpError::InvalidValue(format!(
                "index {index} out of bounds for a vector of length {}",
                self.len
            )));
        }
        // SAFETY: self roots the admitted storage and index is in range.
        unsafe { Self::read_slot(self.as_sexp(), index, batch) }
    }

    // SAFETY: x is rooted and admitted as T, index is within the admitted length.
    unsafe fn read_slot(x: SEXP, index: usize, batch: bool) -> Result<T, SexpError> {
        // A live ALTREP provider may have shortened the vector since admission.
        let i = isize::try_from(index).expect("index below XLENGTH");
        // SAFETY: x stays rooted by the caller. No Rust borrow of its data survives
        // a provider call. The bridge catches R exits before dropping roots.
        unsafe {
            let read = || {
                if x.is_altrep() && i >= x.xlength() {
                    return Err(SexpError::InvalidValue(
                        "vector shortened after admission".into(),
                    ));
                }
                T::read(x, i, batch)
            };
            if x.is_altrep() || T::MAY_CALL_R {
                call_r_callback(read)?
            } else {
                read()
            }
        }
    }

    /// Lazy, fallible element reads. `for value in &x` borrows the same way;
    /// `for value in x` transfers the handle to the iterator instead.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// # fn odds(x: RVector<i32>) -> Result<RVector<i32>, SexpError> {
    /// RVector::from_results(x.into_iter().skip(1).step_by(2))
    /// # }
    /// ```
    pub fn iter(&self) -> Iter<'_, T> {
        Iter {
            source: std::borrow::Cow::Borrowed(self).into(),
            remaining: 0..self.len,
        }
    }

    // Normalize inclusive and open bounds before either destination allocates.
    fn checked_range(&self, bounds: impl RangeBounds<usize>) -> Result<Range<usize>, SexpError> {
        let start = match bounds.start_bound() {
            Bound::Included(&i) => i,
            Bound::Excluded(&i) => i.checked_add(1).ok_or("range start out of bounds")?,
            Bound::Unbounded => 0,
        };
        let end = match bounds.end_bound() {
            Bound::Included(&i) => i.checked_add(1).ok_or("range end out of bounds")?,
            Bound::Excluded(&i) => i,
            Bound::Unbounded => self.len,
        };
        if start > end || end > self.len {
            return Err(SexpError::InvalidValue(format!(
                "range {start}..{end} out of bounds for a vector of length {}",
                self.len
            )));
        }
        Ok(start..end)
    }

    /// Copy an independent range into Rust. Native vectors use bulk or
    /// bounded region reads. Decoded values report all failing positions.
    pub fn try_copy(&self, range: impl RangeBounds<usize>) -> Result<Vec<T>, SexpError> {
        let range = self.checked_range(range)?;
        // SAFETY: this handle roots the checked storage, and the range is in bounds.
        unsafe { T::copy(self, range, 1) }
    }

    pub(crate) fn copy_elements(
        &self,
        range: impl ExactSizeIterator<Item = usize>,
    ) -> Result<Vec<T>, SexpError> {
        let mut values = Vec::with_capacity(range.len());
        let mut errors = ElementErrors::default();
        for i in range {
            match self.read_at(i, true) {
                Ok(value) => values.push(value),
                Err(error) => errors.push(i, error),
            }
        }
        errors.into_result(values, "element")
    }

    /// Run `read` once with the vector's current values in contiguous storage.
    ///
    /// A matching Rust-owned ALTREP can lend its original allocation under a
    /// checked shared borrow. A direct writer cannot acquire that allocation
    /// during the call. After a writable pointer was published, after R edits,
    /// or when the source cannot lend exactly `T`, this takes a Rust snapshot
    /// with `Vec::try_from(&vector)` first. No slice ever points into
    /// ordinary R storage. Use [`Self::try_copy`] for a smaller range.
    ///
    /// ```compile_fail
    /// fn escape(v: &miniextendr_api::RVector<i32>) -> &[i32] {
    ///     v.try_with_slice(|s| s).unwrap()
    /// }
    /// ```
    pub fn try_with_slice<U>(&self, read: impl FnOnce(&[T]) -> U) -> Result<U, SexpError> {
        self.try_with_storage(false, |values, _| read(values))
    }

    /// Read the logical sequence as `front` followed by `back`, like
    /// [`VecDeque::as_slices`](std::collections::VecDeque::as_slices).
    /// A wrapped Rust deque can lend both segments without rearranging them.
    /// Other owners and snapshots pass the whole vector in `front`.
    /// As with [`Self::try_with_slice`], neither borrow can escape the callback.
    ///
    /// ```compile_fail
    /// fn escape(v: &miniextendr_api::RVector<i32>) -> &[i32] {
    ///     v.try_with_slices(|_, back| back).unwrap()
    /// }
    /// ```
    pub fn try_with_slices<U>(&self, read: impl FnOnce(&[T], &[T]) -> U) -> Result<U, SexpError> {
        self.try_with_storage(true, read)
    }

    // Decide whether to borrow before invoking user code. A single-slice
    // snapshot must run *after* releasing the split owner's borrow.
    fn try_with_storage<U>(
        &self,
        split: bool,
        read: impl FnOnce(&[T], &[T]) -> U,
    ) -> Result<U, SexpError> {
        use crate::altrep_data::{
            OptionalIntegers, SharedSlice, altrep_values_written, with_data_borrow,
        };
        use crate::externalptr::ErasedExternalPtr;
        use std::collections::VecDeque;
        use std::sync::Arc;

        let x = self.as_sexp();
        if self.is_altrep() {
            // Only inspect slots of a class registered for this exact owner in
            // this DLL load. In particular a foreign data1 need not be Rust.
            macro_rules! owner {
                ($ty:ty) => {
                    owner!($ty, |value| (value.as_ref(), &[]))
                };
                ($ty:ty, $slices:expr) => {
                    if let Some(class) = crate::altrep::registered_class::<$ty>()
                        && unsafe { class.inherits(x) }
                    {
                        // SAFETY: these built-ins always store the typed owner
                        // in data1. Keep the slot rooted through reentrant calls.
                        let owner =
                            unsafe { ErasedExternalPtr::from_sexp(x.altrep_data1_raw_unchecked()) };
                        let root = owner.same_object();
                        // Rooting can run finalizers. Only now check for a prior
                        // direct writer (EXTPTR marker) or an edited R cache.
                        if !unsafe { x.altrep_data2_raw_unchecked() }.is_external_ptr()
                            && !unsafe { altrep_values_written(x) }
                            && let Some(guard) = owner.try_downcast_ref::<$ty>().map_err(|_| {
                                SexpError::InvalidValue("ALTREP owner is borrowed mutably".into())
                            })?
                        {
                            let parts: for<'a> fn(&'a $ty) -> (&'a [T], &'a [T]) = $slices;
                            let (front, back) = parts(&guard);
                            if (split || back.is_empty())
                                && front.len() + back.len() == self.len
                                && T::can_lend(front)
                                && T::can_lend(back)
                            {
                                return Ok(with_data_borrow((guard, root), |(data, _)| {
                                    let (front, back) = parts(data);
                                    read(front, back)
                                }));
                            }
                        }
                    }
                };
            }
            owner!(Vec<T>);
            owner!(Box<[T]>);
            owner!(Rc<[T]>);
            owner!(Arc<[T]>);
            owner!(&'static [T]);
            owner!(SharedSlice<T>);
            owner!(VecDeque<T>, VecDeque::as_slices);
            macro_rules! optional {
                ($owner:ty, $parts:expr) => {
                    owner!(OptionalIntegers<false, $owner>, $parts);
                    owner!(OptionalIntegers<true, $owner>, $parts);
                };
            }
            optional!(Vec<T>, |v| (v.as_ref().as_slice(), &[]));
            optional!(VecDeque<T>, |v| v.as_ref().as_slices());
            optional!(SharedSlice<T>, |v| (v.as_ref().as_ref(), &[]));
        }
        Ok(read(&self.try_copy(..)?, &[]))
    }
}

/// Decode every value into independent Rust storage, retaining the R handle.
/// Unlike collecting `Result` items, this reports all invalid positions.
impl<T: RVectorElement> TryFrom<&RVector<T>> for Vec<T> {
    type Error = SexpError;

    fn try_from(source: &RVector<T>) -> Result<Self, Self::Error> {
        source.try_copy(..)
    }
}

/// Consuming a handle still copies: R may hold other references to its storage.
impl<T: RVectorElement> TryFrom<RVector<T>> for Vec<T> {
    type Error = SexpError;

    fn try_from(source: RVector<T>) -> Result<Self, Self::Error> {
        Self::try_from(&source)
    }
}

impl<T: RNativeType> RVector<T> {
    /// Allocate and root an unpublished vector before a scalar or bulk fill.
    ///
    /// # Safety
    /// `T` must have the layout of the indicated native R slots.
    /// `fill` must initialize all `len` slots on success and must not retain
    /// the pointer. For an empty vector `fill` receives an aligned dangling pointer.
    pub(crate) unsafe fn init_native(
        len: usize,
        fill: impl FnOnce(*mut T) -> Result<(), SexpError>,
    ) -> Result<Self, SexpError> {
        let (out, dst) = unsafe { Self::allocate_native(len)? };
        fill(dst)?;
        Ok(out)
    }

    /// # Safety
    /// Use only with the matching native layout. Keep the handle private
    /// until every slot is initialized, or drop it without publishing it.
    unsafe fn allocate_native(len: usize) -> Result<(Self, *mut T), SexpError> {
        let count = crate::into_r_error::r_length(len)?;
        std::alloc::Layout::array::<T>(len)
            .map_err(|_| crate::into_r_error::IntoRError::LengthOverflow { len })?;
        // A fresh atomic vector contains no child SEXPs for GC to traverse.
        // Only the allocation needs an R boundary. Keep Rust-owned state
        // outside it and never lend a slice across a generator call.
        let x = crate::with_r_thread(|| unsafe {
            call_r_callback(|| sys::Rf_allocVector(T::SEXP_TYPE, count))
        })?;
        let out = unsafe { Self::from_storage(x, len) };
        Ok((out, unsafe { T::dataptr_mut(x) }))
    }
}

impl<T: RNativeType + RVectorElement> RVector<T> {
    /// Collector shared with the native newtype derive.
    #[doc(hidden)]
    pub fn collect_native(
        values: impl Iterator<Item = Result<T, SexpError>>,
    ) -> Result<Self, SexpError> {
        let mut errors = ElementErrors::default();
        let mut iter = values.enumerate().map(|(i, value)| {
            value.unwrap_or_else(|error| {
                errors.push(i, error);
                T::R_NA
            })
        });

        let (lower, upper) = iter.size_hint();
        let mut staged = Vec::new();
        if upper == Some(lower) {
            // SAFETY: size_hint is not a TrustedLen guarantee. Bound every
            // write and only return the rooted allocation after checking EOF.
            let (out, dst) = unsafe { Self::allocate_native(lower)? };
            for i in 0..lower {
                let Some(value) = iter.next() else {
                    // A short iterator may resume after None. Stop now and
                    // copy only the initialized prefix while out roots it.
                    let prefix = unsafe {
                        Self::init_native(i, |target| {
                            target.copy_from_nonoverlapping(dst, i);
                            Ok(())
                        })
                    }?;
                    return errors.into_result(prefix, "element");
                };
                unsafe { dst.add(i).write(value) };
            }
            let Some(extra) = iter.next() else {
                return errors.into_result(out, "element");
            };
            // The hint was too small. Keep the prefix and the extra value;
            // never restart the iterator or write beyond the R allocation.
            staged
                .try_reserve_exact(lower + 1)
                .map_err(|e| SexpError::InvalidValue(e.to_string()))?;
            // SAFETY: all lower slots are initialized. No R calls are
            // needed to append them, and out still owns the storage.
            staged.extend_from_slice(unsafe { std::slice::from_raw_parts(dst, lower) });
            staged.push(extra);
        }
        for value in iter {
            staged
                .try_reserve(1)
                .map_err(|e| SexpError::InvalidValue(e.to_string()))?;
            staged.push(value);
        }
        // SAFETY: the two allocations are disjoint, and the staging vector
        // holds exactly this many initialized native slots.
        let out = unsafe {
            Self::init_native(staged.len(), |dst| {
                dst.copy_from_nonoverlapping(staged.as_ptr(), staged.len());
                Ok(())
            })
        }?;
        errors.into_result(out, "element")
    }
}

/// Collect typed values into an ordinary R vector. Like other infallible
/// conversions, this panics on a construction error. Use
/// [`RVector::try_from_iter`] to return the error instead.
impl<T: RVectorElement> FromIterator<T> for RVector<T> {
    fn from_iter<I: IntoIterator<Item = T>>(iter: I) -> Self {
        Self::try_from_iter(iter).unwrap_or_else(|e| panic!("{e}"))
    }
}

impl<T: RVectorElement> RVector<T> {
    /// Collect values once, on R's thread. Equal bounds in the
    /// iterator's size hint let us write directly into rooted R storage.
    /// When length is unknown, atomic slots grow in Rust and character or
    /// list slots grow in R so the garbage collector can trace their children.
    /// `Option<i32>` keeps integer storage unless `Some(i32::MIN)` requires
    /// doubles to distinguish it from `None`.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// let squares: RVector<_> = (0..10).map(|i| i * i).collect();
    /// let odds = RVector::try_from_iter((0..10).filter(|i| i % 2 == 1))?;
    /// assert_eq!(odds.len(), 5);
    /// # Ok::<(), SexpError>(())
    /// ```
    pub fn try_from_iter(values: impl IntoIterator<Item = T>) -> Result<Self, SexpError> {
        Self::from_results(values.into_iter().map(Ok))
    }

    /// Collect every returned error, unlike Rust's short-circuiting
    /// `collect::<Result<_, _>>()`. Positions start at one, as in R.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// # fn reverse(x: &RVector<i32>) -> Result<RVector<i32>, SexpError> {
    /// RVector::from_results(x.iter().rev())
    /// # }
    /// ```
    pub fn from_results(
        values: impl IntoIterator<Item = Result<T, SexpError>>,
    ) -> Result<Self, SexpError> {
        T::collect_vector(values.into_iter())
    }

    /// Replace the decoded values in order, preserving aliases of the original.
    /// Unlike [`Self::map`], this is eager and accepts a stateful, borrowing
    /// closure. Unlike [`Self::make_mut`], it works for non-native elements too.
    /// See [`Self::try_update`] for the attribute and error rules.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// # fn roots(x: &mut RVector<Option<f64>>) -> Result<(), SexpError> {
    /// x.update(|value| value.map(f64::sqrt))
    /// # }
    /// ```
    pub fn update(&mut self, mut edit: impl FnMut(T) -> T) -> Result<(), SexpError> {
        self.try_update(|value| Ok(edit(value)))
    }

    /// Edit into fresh ordinary R storage, replacing this handle only on success.
    /// Calls `edit` once per readable value. Read, edit and encoding errors are
    /// collected together by one-based position. This does not undo closure
    /// side effects or deep-copy list children.
    ///
    /// Equal storage types keep all attributes (shallow copy). When collection
    /// changes storage (`Option<i32>` widens integers for a present `i32::MIN`,
    /// `MatchArg` converts a factor to labels), only names, dimensions and
    /// dimension labels carry over. Use the class-specific interface for data
    /// frames and S4 objects.
    pub fn try_update(
        &mut self,
        mut edit: impl FnMut(T) -> Result<T, SexpError>,
    ) -> Result<(), SexpError> {
        self.transaction(|source| T::__mx_edit(source, &mut edit))
    }

    fn transaction(
        &mut self,
        build: impl FnOnce(&Self) -> Result<Self, SexpError>,
    ) -> Result<(), SexpError> {
        let src = self.as_sexp();
        // A list of replacement columns need not have the same row count.
        if src.is_s4()
            || (src.type_of() == SEXPTYPE::VECSXP
                && unsafe { call_r_callback(|| src.is_data_frame())? })
        {
            return Err("update requires a vector, not a data frame or S4 object".into());
        }
        let replacement = build(self)?;
        let dst = replacement.as_sexp();
        // Both handles stay rooted until the last attribute succeeds. A
        // factor's integer codes and class must never decorate character data.
        unsafe {
            call_r_callback(|| {
                if src.type_of() == dst.type_of() {
                    sys::SHALLOW_DUPLICATE_ATTRIB(dst, src);
                } else {
                    let dim = src.get_dim();
                    if !dim.is_nil() {
                        sys::Rf_dimgets(dst, dim);
                        let labels = src.get_dimnames();
                        if !labels.is_nil() {
                            sys::Rf_dimnamesgets(dst, labels);
                        }
                    }
                    // For a rank-one array, names are already dimnames[[1]].
                    // Reinstalling them would erase the title of that axis.
                    if dim.is_nil() || dim.len() != 1 {
                        let names = src.get_names();
                        if !names.is_nil() {
                            sys::Rf_namesgets(dst, names);
                        }
                    }
                }
            })?;
        }
        *self = replacement;
        Ok(())
    }

    // Numeric encoders produce their physical slots before collection. Move
    // the same root into the logical handle without re-reading the payload.
    fn encoded<S: RNativeType + RVectorElement>(
        items: impl Iterator<Item = Result<S, SexpError>>,
    ) -> Result<Self, SexpError> {
        let slots = RVector::<S>::collect_native(items)?;
        Ok(Self {
            object: slots.object,
            len: slots.len,
            marker: PhantomData,
        })
    }

    // Unlike native slots, references to R children must never be staged
    // in a Rust Vec. R initializes pointer vectors to GC-safe values.
    fn children<V>(
        kind: SEXPTYPE,
        items: impl Iterator<Item = Result<V, SexpError>>,
        write: impl Fn(SEXP, isize, V) -> Result<(), SexpError>,
    ) -> Result<Self, SexpError> {
        let (lo, hi) = items.size_hint();
        let mut capacity = if hi == Some(lo) { lo } else { 0 };
        let n = crate::into_r_error::r_length(capacity)?;
        let mut object = RObject::root(crate::with_r_thread(|| unsafe {
            call_r_callback(|| sys::Rf_allocVector(kind, n))
        })?);
        let mut errors = ElementErrors::default();
        let mut len = 0;
        for item in items {
            if len == capacity {
                capacity = capacity.saturating_mul(2).max(8);
                let n = crate::into_r_error::r_length(capacity)?;
                let x = object.as_sexp();
                object = RObject::root(unsafe { call_r_callback(|| sys::Rf_xlengthgets(x, n))? });
            }
            if let Err(e) =
                item.and_then(|value| write(object.as_sexp(), isize::try_from(len).unwrap(), value))
            {
                errors.push(len, e);
            }
            len += 1;
        }
        errors.into_result((), "element")?;
        if len != capacity {
            let n = crate::into_r_error::r_length(len)?;
            let x = object.as_sexp();
            object = RObject::root(unsafe { call_r_callback(|| sys::Rf_xlengthgets(x, n))? });
        }
        Ok(Self {
            object,
            len,
            marker: PhantomData,
        })
    }

    fn characters<S: AsRef<str>>(
        items: impl Iterator<Item = Result<Option<S>, SexpError>>,
    ) -> Result<Self, SexpError> {
        Self::children(SEXPTYPE::STRSXP, items, |x, i, value| {
            let text = value.as_ref().map(AsRef::as_ref);
            // Keep the String outside the unwind boundary. Install the new
            // CHARSXP in the rooted destination before another allocation.
            unsafe {
                call_r_callback(|| {
                    let ch = text
                        .map(RString::intern)
                        .transpose()?
                        .unwrap_or_else(SEXP::na_string);
                    x.set_string_elt(i, ch);
                    Ok(())
                })?
            }
        })
    }

    pub(crate) fn choices<E: crate::match_arg::MatchArg>(
        items: impl Iterator<Item = Result<Option<E>, SexpError>>,
    ) -> Result<Self, SexpError> {
        if let Some((code, _)) = E::__MX_FACTOR {
            let out = Self::encoded(items.map(|v| v.map(|v| v.as_ref().map_or(i32::MIN, code))))?;
            let x = out.as_sexp();
            let levels = RVector::<String>::characters(E::CHOICES.iter().map(|&s| Ok(Some(s))))?;
            x.set_levels(levels.as_sexp());
            x.set_class(crate::factor::factor_class_sexp());
            Ok(out)
        } else {
            Self::characters(items.map(|v| v.map(|v| v.as_ref().map(E::to_choice))))
        }
    }
}

impl<T: RNativeType + RVectorElement> RVector<T> {
    /// Detach before writing. Unlike `Rc::make_mut`, every call makes a fresh
    /// ordinary R vector: even a unique Rust handle may have R aliases, or
    /// have exposed a pointer. Attributes are copied, not the ALTREP provider.
    /// Use one borrow for all edits, e.g. `x.make_mut()?.iter_mut()`.
    pub fn make_mut(&mut self) -> Result<&mut [T], SexpError> {
        let detached = self.try_copy_to_r(..)?;
        let src = self.as_sexp();
        let dst = detached.as_sexp();
        // Both handles root their payloads. Nothing has seen dst; even a
        // retained source pointer cannot alias the new native allocation.
        unsafe { call_r_callback(|| sys::SHALLOW_DUPLICATE_ATTRIB(dst, src))? };
        *self = detached;
        Ok(unsafe { std::slice::from_raw_parts_mut(T::dataptr_mut(dst), self.len) })
    }

    /// Copy native values into an independent, ordinary R vector. Use `..` for
    /// all values or e.g. `..10` for the first ten. No attributes or links to
    /// the original owner are retained. Unlike cloning a projected column,
    /// this lets R collect the rows once all original projections are gone.
    ///
    /// This uses the current R values, including edits. It copies directly to
    /// the rooted destination without a Rust `Vec` or a request for a full
    /// source pointer. A provider can still choose to materialize internally.
    pub fn try_copy_to_r(&self, range: impl RangeBounds<usize>) -> Result<Self, SexpError> {
        let range = self.checked_range(range)?;
        // SAFETY: self roots the source; the checked range initializes the
        // entire fresh, non-overlapping destination on success.
        unsafe {
            Self::init_native(range.len(), |dst| {
                copy_range(self.as_sexp(), range.start, dst, range.len())
            })
        }
    }

    /// Native storage copy used by `#[derive(RNativeType)]` and the primitives.
    ///
    /// # Safety
    /// The range was checked by `try_copy`, and the storage is native `T`.
    #[doc(hidden)]
    pub unsafe fn copy_native_range(
        &self,
        range: Range<usize>,
        stride: usize,
    ) -> Result<Vec<T>, SexpError> {
        if stride != 1 {
            return decode_blocks(self.as_sexp(), range, stride, Ok);
        }
        let mut out = Vec::with_capacity(range.len());
        // On error the Vec stays empty. Success initialized every slot.
        unsafe {
            copy_range(self.as_sexp(), range.start, out.as_mut_ptr(), range.len())?;
            out.set_len(range.len());
        }
        Ok(out)
    }

    /// Visit the vector in bounded scratch space. The visitor runs outside
    /// the provider call, with a Rust-owned slice, never a pointer into R.
    /// Returning an error stops the scan without reading the remaining blocks.
    pub fn try_for_each_region(
        &self,
        visit: impl FnMut(&[T]) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        visit_regions(self.as_sexp(), 0..self.len, visit)
    }
}

impl<T: MapElement> RVector<T> {
    /// Fold decoded values in order, reading at most 256 slots at a time.
    /// The reducer receives values, not `Result`s, and runs outside the R
    /// read. It can allocate, call R, and move a non-`Copy` accumulator.
    ///
    /// A reducer error stops immediately. A provider can already have read
    /// the rest of the current block, and a failed block is not visited.
    /// Returned producer errors and invalid encodings are collected across the
    /// input without resuming the reducer. Panics and R exits stop the read.
    /// Use `x.iter().try_fold(...)` instead when even one extra read matters.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// fn total(x: &RVector<Option<f64>>) -> Result<f64, SexpError> {
    ///     x.try_fold(0.0, |sum, x| Ok(sum + x.unwrap_or_default()))
    /// }
    /// ```
    pub fn try_fold<A>(
        &self,
        init: A,
        mut reduce: impl FnMut(A, T) -> Result<A, SexpError>,
    ) -> Result<A, SexpError> {
        let mut errors = ElementErrors::default();
        let mut valid = true;
        let mut result = init;
        let mut block = [T::Raw::R_NA; BLOCK];
        for start in (0..self.len).step_by(BLOCK) {
            let slots = &mut block[..BLOCK.min(self.len - start)];
            // SAFETY: the handle roots the admitted slots and bounds the read.
            let mut failed = unsafe { map::Rejected::read::<T>(self.as_sexp(), start, slots)? };
            valid &= failed.0.is_empty();
            for (i, &slot) in slots.iter().enumerate() {
                match failed.decode::<T>(start + i, slot) {
                    Ok(value) if valid => result = reduce(result, value)?,
                    Ok(_) => (),
                    Err(error) => {
                        valid = false;
                        errors.push(start + i, error);
                    }
                }
            }
        }
        errors.into_result(result, "element")
    }
}

/// What one element of an [`RVector`] reads as. Implemented for the seven R
/// vector families and for enums that derive `MatchArg` or `RFactor`, which
/// is how a package adds its own element type. Transparent native newtypes
/// get the same reads as their storage through `#[derive(RNativeType)]`.
///
/// # Safety
/// `check` must reject incompatible storage before a safe read can reach
/// `read` or `copy`. Never retain a pointer into the vector across R calls.
/// Set `MAY_CALL_R` to false only if ordinary-vector reads cannot signal R
/// errors. `collect_vector` and `__mx_edit` must return fresh, fully
/// initialized storage matching `Self` and the input length. When also
/// implementing `RNativeType`, its pointer and
/// layout must match every admitted native slot, and `Storage` must
/// represent the same R type, including its missing values. Prefer the derives to
/// implementing this contract manually.
#[diagnostic::on_unimplemented(
    message = "`{Self}` is not an element type of `RVector`",
    note = "an `RVector` reads `i32`, `f64`, `RLogical`, `bool`, `u8`, `Rcomplex`, `String`, `RString`, \
            `RObject` (a list) or an enum that derives `MatchArg` or `RFactor`; wrap the type in \
            `Option` to accept `NA`"
)]
pub unsafe trait RVectorElement: Sized + 'static {
    /// Build fresh ordinary storage matching `check`, consuming each item once.
    #[doc(hidden)]
    fn collect_vector(
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<RVector<Self>, SexpError>;
    /// Collect the values of an edited `source`. A type that chooses its storage
    /// from the values keeps the source's if that holds every value: attributes
    /// carry over only to the same storage.
    #[doc(hidden)]
    fn __mx_collect_edited(
        _source: SEXP,
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<RVector<Self>, SexpError> {
        Self::collect_vector(items)
    }
    /// Build an ordinary vector, decoding and editing each readable value.
    #[doc(hidden)]
    fn __mx_edit(
        source: &RVector<Self>,
        edit: &mut dyn FnMut(Self) -> Result<Self, SexpError>,
    ) -> Result<RVector<Self>, SexpError> {
        RVector::from_results((0..source.len()).map(|i| edit(source.read_at(i, true)?)))
    }
    /// A conventional vector can itself contain a lazy child, e.g. factor levels.
    #[doc(hidden)]
    const MAY_CALL_R: bool = true;
    /// Whether the original elements are equivalent to decoding their R slots.
    #[doc(hidden)]
    fn can_lend(_values: &[Self]) -> bool {
        true
    }
    #[doc(hidden)]
    fn check(x: SEXP) -> Result<(), SexpError>;
    /// # Safety
    /// `x` passed `check`, is rooted on R's thread and `i` is in bounds.
    /// Do not hold Rust resources across R operations which can longjmp.
    /// In a batch the caller supplies the position for child read failures.
    #[doc(hidden)]
    unsafe fn read(x: SEXP, i: isize, batch: bool) -> Result<Self, SexpError>;
    /// The storage of the ordinary vector `x` for [`Self::__mx_read_slot`], or
    /// null when its elements must be read through R.
    ///
    /// # Safety
    /// `x` passed `check`, is no ALTREP object and is rooted on R's thread.
    #[doc(hidden)]
    unsafe fn __mx_slots(_x: SEXP) -> *const std::ffi::c_void {
        std::ptr::null()
    }
    /// The element at `i`, without calling R.
    ///
    /// # Safety
    /// `slots` came from [`Self::__mx_slots`], is not null, and its vector is
    /// still rooted and longer than `i`.
    #[doc(hidden)]
    unsafe fn __mx_read_slot(
        _slots: *const std::ffi::c_void,
        _i: usize,
    ) -> Result<Self, SexpError> {
        unreachable!("`__mx_slots` gave no storage")
    }
    /// # Safety
    /// `range` is ordered and within the length checked at admission.
    /// `stride` is nonzero and selects `range.step_by(stride)`.
    #[doc(hidden)]
    unsafe fn copy(
        v: &RVector<Self>,
        range: Range<usize>,
        stride: usize,
    ) -> Result<Vec<Self>, SexpError> {
        v.copy_elements(range.step_by(stride))
    }
}

// Use the same physical readers and NA rules as lazy maps. Only a block
// of copied slots, never an R pointer or slice, lives across user code.
macro_rules! edit_slots {
    () => {
        edit_slots!(Self, Ok::<_, SexpError>);
    };
    ($input:ty, $decode:expr) => {
        fn __mx_edit(
            source: &RVector<Self>,
            edit: &mut dyn FnMut(Self) -> Result<Self, SexpError>,
        ) -> Result<RVector<Self>, SexpError> {
            let x = source.as_sexp();
            if x.is_altrep() {
                // No read-ahead: an edit can publish or replace the buffer.
                // Resolve each slot afresh and release the producer before edit.
                let items = (0..source.len()).map(|i| {
                    let mut raw = [<$input as map::Codec>::Raw::R_NA];
                    // SAFETY: source roots the checked storage, i is in bounds.
                    let value = match unsafe { map::Rejected::try_producer(x, i, &mut raw)? } {
                        Some(mut failed) => ($decode)(failed.decode::<$input>(i, raw[0])?)?,
                        None => source.get(i)?,
                    };
                    edit(value)
                });
                return Self::__mx_collect_edited(x, items);
            }
            let mut block = [<$input as map::Codec>::Raw::R_NA; BLOCK];
            let items = (0..source.len()).map(|i| {
                let offset = i % BLOCK;
                if offset == 0 {
                    let n = BLOCK.min(source.len() - i);
                    // SAFETY: ordinary checked storage, bounded by the source.
                    unsafe { <$input as map::Codec>::fill(x, i, &mut block[..n])? };
                }
                edit(($decode)(<$input as map::Codec>::decode(block[offset])?)?)
            });
            Self::__mx_collect_edited(x, items)
        }
    };
}

macro_rules! native {
    ($($t:ty),*) => {$(

        unsafe impl RVectorElement for $t {
            edit_slots!();
            fn collect_vector(items: impl Iterator<Item = Result<Self, SexpError>>) -> Result<RVector<Self>, SexpError> {
                RVector::collect_native(items)
            }
            const MAY_CALL_R: bool = false;
            fn check(x: SEXP) -> Result<(), SexpError> { native_slice_type::<Self>(x) }
            unsafe fn read(x: SEXP, i: isize, _: bool) -> Result<Self,SexpError> {
                let mut value = Self::R_NA;
                // SAFETY: read's contract roots the checked vector. This is a
                // single private physical slot; foreign providers retain Elt.
                if let Some(result) = unsafe { map::Source(x).read_native(i.unsigned_abs(), &mut value, 1) } {
                    result?;
                    return Ok(value);
                }
                Ok(Self::elt(x,i))
            }
            unsafe fn __mx_slots(x: SEXP) -> *const std::ffi::c_void {
                unsafe { <Self as RNativeType>::dataptr_or_null(x) }.cast()
            }
            #[inline]
            unsafe fn __mx_read_slot(slots: *const std::ffi::c_void, i: usize) -> Result<Self, SexpError> {
                Ok(unsafe { *slots.cast::<Self>().add(i) })
            }
            unsafe fn copy(v: &RVector<Self>, range: Range<usize>, stride: usize) -> Result<Vec<Self>,SexpError> {
                unsafe { v.copy_native_range(range, stride) }
            }
        }
    )*};
}
native!(i32, f64, RLogical, u8, Rcomplex);

macro_rules! optional_native {
    ($($t:ty => $some:ty, $decode:expr $(, $check:expr)?;)*) => {$(

        impl map::Codec for Option<$some> {
            type Raw = $t;
            #[inline]
            fn encode(value: Self) -> $t {
                value.map_or(<$t>::R_NA, <$t>::from)
            }
            #[inline]
            fn decode(slot: $t) -> Result<Self, SexpError> { Ok(($decode)(slot)) }
        }
        unsafe impl RVectorElement for Option<$some> {
            edit_slots!();
            fn collect_vector(items: impl Iterator<Item = Result<Self, SexpError>>) -> Result<RVector<Self>, SexpError> {
                RVector::encoded(items.map(|v| v.map(<Self as map::Codec>::encode)))
            }
            $(fn can_lend(values: &[Self]) -> bool { values.iter().flatten().all($check) })?
            const MAY_CALL_R: bool = false;
            fn check(x: SEXP) -> Result<(), SexpError> { native_slice_type::<$t>(x) }
            unsafe fn read(x: SEXP, i: isize, _: bool) -> Result<Self,SexpError> { Ok($decode(unsafe { <$t>::read(x, i, false)? })) }
            unsafe fn __mx_slots(x: SEXP) -> *const std::ffi::c_void {
                unsafe { <$t>::__mx_slots(x) }
            }
            #[inline]
            unsafe fn __mx_read_slot(slots: *const std::ffi::c_void, i: usize) -> Result<Self, SexpError> {
                Ok($decode(unsafe { <$t>::__mx_read_slot(slots, i)? }))
            }
            unsafe fn copy(v: &RVector<Self>, range: Range<usize>, stride: usize) -> Result<Vec<Self>,SexpError> {
                decode_blocks(v.object.as_sexp(), range, stride, |x: $t| Ok($decode(x)))
            }
        }
    )*};
}
optional_native!(
    f64 => f64, |x: f64| (!x.is_na()).then_some(x), |x| !x.is_na();
    RLogical => RLogical, |x: RLogical| (!x.is_na()).then_some(x), |x| !x.is_na();
    Rcomplex => Rcomplex, |x: Rcomplex| (!x.is_na()).then_some(x), |x| !x.is_na();
    RLogical => bool, |x: RLogical| x.to_option_bool();
);

impl map::Codec for Option<i32> {
    type Raw = f64;
    // Never scan or replay a lazy source to decide if MIN collides with NA.
    fn encode(value: Self) -> f64 {
        value.map_or(f64::R_NA, f64::from)
    }
    fn decode(slot: f64) -> Result<Self, SexpError> {
        optional_i32_from_real(slot)
    }

    unsafe fn fill(x: SEXP, start: usize, dst: &mut [f64]) -> Result<(), SexpError> {
        // Unlike the other inputs there are two possible R storage types.
        // Normalize integer NA before widening. Never read an INTSXP as f64.
        if x.type_of() == SEXPTYPE::INTSXP {
            let range = start..start + dst.len();
            let mut values = dst.iter_mut();
            return visit_regions::<i32>(x, range, |slots| {
                for (&n, value) in slots.iter().zip(&mut values) {
                    *value = if n.is_na() { f64::R_NA } else { f64::from(n) };
                }
                Ok(())
            });
        }
        unsafe { copy_range(x, start, dst.as_mut_ptr(), dst.len()) }
    }
}

unsafe impl RVectorElement for Option<i32> {
    edit_slots!();
    fn collect_vector(
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<RVector<Self>, SexpError> {
        // A single-pass source cannot be scanned before allocation. Start with
        // integers and remember only the positions that collide with R's NA.
        let mut minima = selection::Matches::default();
        let mut out: RVector<Self> = RVector::encoded(items.enumerate().map(|(i, item)| {
            item.map(|value| {
                if value == Some(i32::MIN) {
                    minima.push(i);
                }
                value.unwrap_or(i32::R_NA)
            })
        }))?;
        let minima = Rows::from(minima);
        if minima.len() != 0 {
            // Coercion preserves true NAs. Both allocations are rooted while
            // R converts the private integer buffer and we restore the minima.
            let x = out.as_sexp();
            out.object = RObject::root(unsafe { call_r_callback(|| x.coerce(SEXPTYPE::REALSXP))? });
            let real = out.as_sexp();
            for i in minima.positions(0) {
                real.set_real_elt(isize::try_from(i).unwrap(), f64::from(i32::MIN));
            }
        }
        Ok(out)
    }
    fn __mx_collect_edited(
        source: SEXP,
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<RVector<Self>, SexpError> {
        if source.type_of() == SEXPTYPE::REALSXP {
            return RVector::encoded(items.map(|v| v.map(<Self as map::Codec>::encode)));
        }
        Self::collect_vector(items)
    }
    const MAY_CALL_R: bool = false;
    fn check(x: SEXP) -> Result<(), SexpError> {
        if x.type_of() == SEXPTYPE::REALSXP {
            Ok(())
        } else {
            native_slice_type::<i32>(x)
        }
    }
    unsafe fn read(x: SEXP, i: isize, _: bool) -> Result<Self, SexpError> {
        if x.type_of() == SEXPTYPE::INTSXP {
            let n = unsafe { i32::read(x, i, false)? };
            return Ok((!n.is_na()).then_some(n));
        }
        optional_i32_from_real(unsafe { f64::read(x, i, false)? })
    }
    // Doubles read as integers keep the checked path: a slot alone doesn't say
    // which of the two storages it belongs to.
    unsafe fn __mx_slots(x: SEXP) -> *const std::ffi::c_void {
        if x.type_of() == SEXPTYPE::INTSXP {
            unsafe { i32::__mx_slots(x) }
        } else {
            std::ptr::null()
        }
    }
    #[inline]
    unsafe fn __mx_read_slot(slots: *const std::ffi::c_void, i: usize) -> Result<Self, SexpError> {
        let n = unsafe { i32::__mx_read_slot(slots, i)? };
        Ok((!n.is_na()).then_some(n))
    }
    unsafe fn copy(
        v: &RVector<Self>,
        range: Range<usize>,
        stride: usize,
    ) -> Result<Vec<Self>, SexpError> {
        let x = v.object.as_sexp();
        if x.type_of() == SEXPTYPE::INTSXP {
            return decode_blocks(x, range, stride, |n: i32| Ok((!n.is_na()).then_some(n)));
        }
        decode_blocks(x, range, stride, optional_i32_from_real)
    }
}

fn expect(x: SEXP, expected: SEXPTYPE) -> Result<(), SexpError> {
    let actual = x.type_of();
    if actual != expected {
        return Err(SexpTypeError { expected, actual }.into());
    }
    Ok(())
}

unsafe impl RVectorElement for RObject {
    fn collect_vector(
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<RVector<Self>, SexpError> {
        RVector::children(SEXPTYPE::VECSXP, items, |x, i, child| {
            x.set_vector_elt(i, child.as_sexp());
            Ok(())
        })
    }
    fn check(x: SEXP) -> Result<(), SexpError> {
        expect(x, SEXPTYPE::VECSXP)
    }
    unsafe fn read(x: SEXP, i: isize, batch: bool) -> Result<Self, SexpError> {
        Ok(Self::root(unsafe { child(x, i, batch)? }))
    }
}

unsafe impl RVectorElement for Option<RString> {
    fn collect_vector(
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<RVector<Self>, SexpError> {
        RVector::children(SEXPTYPE::STRSXP, items, |x, i, value| {
            x.set_string_elt(
                i,
                value
                    .as_ref()
                    .map_or_else(SEXP::na_string, RString::as_charsxp),
            );
            Ok(())
        })
    }
    fn check(x: SEXP) -> Result<(), SexpError> {
        expect(x, SEXPTYPE::STRSXP)
    }
    unsafe fn read(x: SEXP, i: isize, batch: bool) -> Result<Self, SexpError> {
        let ch = unsafe { child(x, i, batch)? };
        if ch.is_na_string() {
            Ok(None)
        } else {
            unsafe { RString::retain(ch) }.map(Some)
        }
    }
}

unsafe impl RVectorElement for Option<String> {
    fn collect_vector(
        items: impl Iterator<Item = Result<Self, SexpError>>,
    ) -> Result<RVector<Self>, SexpError> {
        RVector::characters(items)
    }
    fn can_lend(values: &[Self]) -> bool {
        values.iter().flatten().all(|s| !s.as_bytes().contains(&0))
    }
    fn check(x: SEXP) -> Result<(), SexpError> {
        expect(x, SEXPTYPE::STRSXP)
    }
    unsafe fn read(x: SEXP, i: isize, batch: bool) -> Result<Self, SexpError> {
        let ch = unsafe { child(x, i, batch)? };
        if ch.is_na_string() {
            return Ok(None);
        }
        // ALTSTRING need not retain the child across translation.
        let _child = unsafe { OwnedProtect::new(ch) };
        Ok(Some(unsafe { try_charsxp_to_cow(ch)? }.into_owned()))
    }
}

macro_rules! present {
    ($t:ty, $kind:ident, $items:ident => $writer:expr $(, $($extra:item)*)?) => {

        unsafe impl RVectorElement for $t {
            fn collect_vector($items: impl Iterator<Item = Result<Self, SexpError>>) -> Result<RVector<Self>, SexpError> { $writer }
            const MAY_CALL_R: bool = Option::<Self>::MAY_CALL_R;
            fn check(x: SEXP) -> Result<(), SexpError> {
                Option::<Self>::check(x)
            }
            unsafe fn read(x: SEXP, i: isize, batch: bool) -> Result<Self, SexpError> {
                unsafe { Option::<Self>::read(x, i, batch)? }.ok_or_else(|| {
                    SexpNaError {
                        sexp_type: SEXPTYPE::$kind,
                    }
                    .into()
                })
            }
            unsafe fn __mx_slots(x: SEXP) -> *const std::ffi::c_void {
                unsafe { Option::<Self>::__mx_slots(x) }
            }
            #[inline]
            unsafe fn __mx_read_slot(slots: *const std::ffi::c_void, i: usize) -> Result<Self, SexpError> {
                unsafe { Option::<Self>::__mx_read_slot(slots, i)? }.ok_or_else(|| {
                    SexpNaError {
                        sexp_type: SEXPTYPE::$kind,
                    }
                    .into()
                })
            }
            $($($extra)*)?
        }
    };
}
present!(
    RString,
    STRSXP, items => RVector::children(SEXPTYPE::STRSXP, items, |x, i, value| {
        x.set_string_elt(i, value.as_charsxp());
        Ok(())
    })
);
present!(
    String,
    STRSXP, items => RVector::characters(items.map(|v| v.map(Some))),
    fn can_lend(values: &[Self]) -> bool {
        values.iter().all(|s| !s.as_bytes().contains(&0))
    }
);
impl map::Codec for bool {
    type Raw = RLogical;
    fn encode(value: Self) -> RLogical {
        RLogical::from(value)
    }
    fn decode(slot: RLogical) -> Result<Self, SexpError> {
        slot.to_option_bool().ok_or_else(|| {
            SexpNaError {
                sexp_type: SEXPTYPE::LGLSXP,
            }
            .into()
        })
    }
}

present!(
    bool,
    LGLSXP, items => RVector::encoded(items.map(|v| v.map(<Self as map::Codec>::encode))),
    edit_slots!();
    unsafe fn copy(v: &RVector<Self>, range: Range<usize>, stride: usize) -> Result<Vec<Self>, SexpError> {
        decode_blocks(v.object.as_sexp(), range, stride, <Self as map::Codec>::decode)
    }
);

pub(crate) const BLOCK: usize = 256;

// A narrow interpretation validates only requested slots. A bulk copy
// still collects every invalid position, including for strided selections.
macro_rules! coerced {
    ($source:ty, $decode:ident, $encode:expr => $($t:ty),+) => {$(

        unsafe impl RVectorElement for $t {
            edit_slots!($source, crate::from_r::$decode);
            const MAY_CALL_R: bool = false;
            fn collect_vector(items: impl Iterator<Item = Result<Self, SexpError>>) -> Result<RVector<Self>, SexpError> {
                RVector::encoded(items.map(|v| v.and_then($encode)))
            }
            fn check(x: SEXP) -> Result<(), SexpError> { native_slice_type::<$source>(x) }
            unsafe fn read(x: SEXP, i: isize, _: bool) -> Result<Self, SexpError> {
                crate::from_r::$decode(unsafe { <$source>::read(x, i, false)? })
            }
            unsafe fn __mx_slots(x: SEXP) -> *const std::ffi::c_void {
                unsafe { <$source>::__mx_slots(x) }
            }
            #[inline]
            unsafe fn __mx_read_slot(slots: *const std::ffi::c_void, i: usize) -> Result<Self, SexpError> {
                crate::from_r::$decode(unsafe { <$source>::__mx_read_slot(slots, i)? })
            }
            unsafe fn copy(v: &RVector<Self>, range: Range<usize>, stride: usize) -> Result<Vec<Self>, SexpError> {
                decode_blocks(v.as_sexp(), range, stride, crate::from_r::$decode)
            }
        }
    )+};
}
coerced!(i32, coerce_integer_value, |v| Ok(i32::from(v)) => i8, i16, u16);
coerced!(i32, coerce_integer_value, |v| i32::try_from(v).ok().filter(|n| !n.is_na())
    .ok_or_else(|| SexpError::InvalidValue(format!("{v} is not representable as a non-missing R integer"))) => i64, isize, u32, u64, usize);
coerced!(f64, coerce_real_value, |v| Ok(f64::from(v)) => f32);

/// Read admitted slots of a rooted vector into private Rust scratch space.
/// The provider call ends before the visitor receives the block.
pub(crate) fn visit_regions<T: RNativeType>(
    x: SEXP,
    range: Range<usize>,
    mut visit: impl FnMut(&[T]) -> Result<(), SexpError>,
) -> Result<(), SexpError> {
    let mut block = [T::R_NA; BLOCK];
    for start in range.clone().step_by(BLOCK) {
        let slots = &mut block[..BLOCK.min(range.end - start)];
        // SAFETY: the caller checked type and range and roots x. The scratch
        // buffer is private and large enough for the current region.
        unsafe { copy_range(x, start, slots.as_mut_ptr(), slots.len())? };
        visit(slots)?;
    }
    Ok(())
}

/// Decode `range` of a vector of `S` slots block by block, with one error for
/// every position that fails. The contract is [`visit_regions`]'s.
pub(crate) fn decode_blocks<S: RNativeType, T>(
    x: SEXP,
    range: Range<usize>,
    stride: usize,
    decode: impl Fn(S) -> Result<T, SexpError>,
) -> Result<Vec<T>, SexpError> {
    if stride != 1 {
        let positions = range.step_by(stride);
        let mut values = Vec::with_capacity(positions.len());
        // SAFETY: the caller checked the physical type and range and roots x.
        unsafe {
            map::read_strided(x, positions, &mut |slot| {
                values.push(decode(slot)?);
                Ok(())
            })?;
        }
        return Ok(values);
    }
    let mut values = Vec::with_capacity(range.len());
    let mut errors = ElementErrors::default();
    // Each read enters R's error handling once. A long vector shares that
    // between 16 blocks; the provider still gets requests of one block.
    let mut short = [S::Storage::R_NA; BLOCK];
    let mut long = Vec::new();
    let buffer = if range.len() <= BLOCK {
        &mut short[..]
    } else {
        long.resize(range.len().min(16 * BLOCK), S::Storage::R_NA);
        &mut long[..]
    };
    let size = buffer.len();
    for start in range.clone().step_by(size) {
        let slots = &mut buffer[..size.min(range.end - start)];
        // SAFETY: the caller checked type and range and roots x throughout.
        let mut failed = unsafe { map::Rejected::read::<S>(x, start, slots)? };
        for (i, &slot) in slots.iter().enumerate() {
            match failed.decode::<S>(start + i, slot).and_then(&decode) {
                Ok(value) => values.push(value),
                Err(error) => errors.push(start + i, error),
            }
        }
    }
    errors.into_result(values, "element")
}

/// The vector inside base R's wrapper class, or `x` itself for anything else.
/// `structure()` and attribute replacement wrap a long shared vector instead
/// of copying it.
///
/// Every `*_GET_REGION` first asks its vector for a buffer. From R 4.6.2 a
/// wrapper answers by duplicating data it shares, which expands a compact
/// sequence in full (#2391). The wrapped vector answers for itself, and the
/// wrapper stays as it was. `R_altrep_class_name` arrived in R 4.6.0, and
/// before 4.6.2 a wrapper has nothing to avoid.
///
/// # Safety
/// `x` is rooted, on R's main thread. The result is reachable only through
/// `x`, whose provider can replace it: root it before calling back into R.
pub(crate) unsafe fn unwrapped(x: SEXP) -> SEXP {
    #[cfg(r_4_6)]
    if x.is_altrep()
        && unsafe { sys::R_altrep_class_package(x) }
            .printname()
            .r_char_str()
            == Some("base")
        && unsafe { sys::R_altrep_class_name(x) }
            .printname()
            .r_char_str()
            .is_some_and(|name| name.starts_with("wrap_"))
    {
        let data = unsafe { sys::R_altrep_data1(x) };
        if data.type_of() == x.type_of() {
            // A wrapper around a wrapper is possible, if rare.
            return unsafe { unwrapped(data) };
        }
    }
    x
}

/// Write `src[start..start + count]` to `dst`. One copy if the vector is
/// ordinary or already has a buffer. Our maps can fill the full destination;
/// other ALTREP vectors receive bounded region requests. Neither path asks
/// for `DATAPTR`, which would force the source to build a buffer. A
/// short answer is continued, and one that makes no progress or claims too
/// much is an error.
///
/// # Safety
/// On R's main thread, with `src` rooted and checked to hold `T` slots, and
/// `start + count` within its length at admission. `dst` is valid for `count`
/// writes, need not be initialized, and is no part of `src`. After an error
/// its contents are unspecified. Catch a provider's R exit here, before
/// it could skip Rust values owned by the caller.
unsafe fn copy_range<T: RNativeType>(
    src: SEXP,
    start: usize,
    dst: *mut T,
    count: usize,
) -> Result<(), SexpError> {
    if count == 0 {
        return Ok(());
    }
    let start = R_xlen_t::try_from(start).expect("index below XLENGTH");
    let count = R_xlen_t::try_from(count).expect("bounded by XLENGTH");
    let copy = || {
        let x = unsafe { unwrapped(src) };
        // A provider callback can make a wrapper drop the vector it holds.
        unsafe { sys::Rf_protect(x) };
        let result = 'copy: {
            if count > x.xlength() - start {
                break 'copy Err(SexpError::InvalidValue(
                    "vector shortened after admission".into(),
                ));
            }
            let buffer = unsafe { T::dataptr_or_null(x) };
            if !buffer.is_null() {
                unsafe {
                    std::ptr::copy_nonoverlapping(buffer.offset(start), dst, count.unsigned_abs());
                }
                break 'copy Ok(());
            }
            // A map bounds its own scratch and reports errors for the whole
            // destination. T has the exact layout of its admitted physical slot
            // (also for transparent newtypes). Never cast the producer itself.
            if let Some(result) = unsafe {
                map::Source(x).read_native(
                    start.unsigned_abs(),
                    dst.cast::<T::Storage>(),
                    count.unsigned_abs(),
                )
            } {
                break 'copy result;
            }
            let block = R_xlen_t::try_from(BLOCK).expect("a small constant");
            let (mut done, mut initialized) = (0, 0);
            while done < count {
                let wanted = (count - done).min(block);
                // A Rust provider views its destination as `&mut [T]`.
                while initialized < done + wanted {
                    unsafe { dst.offset(initialized).write(T::R_NA) };
                    initialized += 1;
                }
                let got = unsafe { T::get_region(x, start + done, wanted, dst.offset(done)) };
                if !(1..=wanted).contains(&got) {
                    break 'copy Err(SexpError::InvalidValue(format!(
                        "ALTREP region reader returned {got} values for a request of {wanted}"
                    )));
                }
                done += got;
            }
            Ok(())
        };
        unsafe { sys::Rf_unprotect(1) };
        result
    };
    if src.is_altrep() {
        unsafe { call_r_callback(copy)? }
    } else {
        copy()
    }
}
