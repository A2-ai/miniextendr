//! Core iterator-backed ALTREP data adaptors.
//!
//! Provides `IterState<I, T>` (the shared lazy-caching state machine) and
//! data-adaptor types for the integer/real/logical/raw ALTREP families:
//! `IterIntData`, `IterRealData`, `IterLogicalData`, `IterRawData`. The
//! string/complex adaptors live in `super::coerce`; the rooted list adaptor
//! lives in `super::list`.
//!
//! See the iterator-adaptor section in the [`altrep_data`](crate::altrep_data)
//! module docs for how to expose
//! these adaptors to R: they implement only the data-level traits
//! ([`AltrepLen`](crate::altrep_data::AltrepLen) + `Alt*Data`) and must be wrapped in a concrete
//! `#[derive(Altrep*)]` + `#[altrep(manual)]` struct to back a live ALTREP
//! vector.

use super::macros::define_iter_data;
use std::cell::RefCell;
use std::sync::OnceLock;

use crate::altrep_data::{AltIntegerData, AltLogicalData, AltRawData, AltRealData, Logical};

/// Core state for iterator-backed ALTREP vectors.
///
/// Provides lazy element generation with caching for random-access semantics.
/// Iterator elements are cached as they're accessed, enabling repeatable reads.
///
/// # Type Parameters
///
/// - `I`: The iterator type (must be `ExactSizeIterator` or provide explicit length)
/// - `T`: The element type produced by the iterator
///
/// # Design
///
/// - **Lazy:** No prefix storage until the first read; `elt(i)` generates through `i`
/// - **Cached:** Once generated, elements stored in cache for repeat access
/// - **Materializable:** Can be fully materialized for `Dataptr` or serialization
/// - **Borrow-checked:** Uses `RefCell` for interior mutability on the R thread
#[derive(Clone)]
pub struct IterState<I, T> {
    /// Vector length (from `ExactSizeIterator::len()` or explicit)
    len: usize,
    /// Iterator state (consumed as we advance)
    iter: RefCell<Option<I>>,
    /// Cache of generated elements (prefix of the vector)
    cache: RefCell<Vec<T>>,
    /// Full materialization (when all elements have been generated)
    materialized: OnceLock<Vec<T>>,
}

impl<I, T> IterState<I, T>
where
    I: Iterator<Item = T>,
{
    /// Create a new iterator state with an explicit length.
    ///
    /// # Arguments
    ///
    /// - `iter`: The iterator to wrap
    /// - `len`: The expected number of elements
    ///
    /// # Length Mismatch
    ///
    /// [`get_element`](Self::get_element) returns `None` for a missing index.
    /// [`materialize_all`](Self::materialize_all) requires the complete declared
    /// prefix and panics if the source ends early. Neither reads past `len`.
    pub fn new(iter: I, len: usize) -> Self {
        Self {
            len,
            iter: RefCell::new(Some(iter)),
            // A length query alone must not allocate a prefix.
            cache: RefCell::new(Vec::new()),
            materialized: OnceLock::new(),
        }
    }

    /// Restore a realized sequence without constructing or advancing an iterator.
    ///
    /// The iterator type is retained, but its state is absent: all reads use the
    /// supplied values. This supports deserialization even when `I: !Default`.
    pub fn from_values(values: Vec<T>) -> Self {
        Self {
            len: values.len(),
            iter: RefCell::new(None),
            cache: RefCell::new(Vec::new()),
            materialized: OnceLock::from(values),
        }
    }

    /// Ensure the element at index `i` is in the cache and return it by value.
    ///
    /// Advances the iterator as needed. Only works for `Copy` types.
    ///
    /// # Returns
    ///
    /// - `Some(T)` if element exists and has been generated
    /// - `None` if index is out of bounds or iterator exhausted before reaching index `i`
    pub fn get_element(&self, i: usize) -> Option<T>
    where
        T: Copy,
    {
        if i >= self.len {
            return None;
        }
        if let Some(vec) = self.materialized.get() {
            return vec.get(i).copied();
        }
        if i + 1 == self.len {
            return self.try_materialize_all().ok()?.last().copied();
        }

        let mut cache = self.cache.borrow_mut();
        if i >= cache.len() {
            // Take bounds both consumption and the size hint used by Vec.
            // Check the actual length: the source can finish early.
            let missing = i + 1 - cache.len();
            let mut iter = self.iter.borrow_mut();
            // A panic can consume an item without yielding it. Commit the
            // cursor only after the entire requested prefix is present.
            let mut source = iter.take()?;
            cache.extend(source.by_ref().take(missing));
            if cache.len() <= i {
                return None;
            }
            *iter = Some(source);
        }
        Some(cache[i])
    }

    /// Advance once, then lend the requested part of the prefix to the writer.
    /// A short source still supplies its available slots and reports the first
    /// missing position, even when it precedes the requested region.
    pub(crate) fn read_region(
        &self,
        start: usize,
        n: usize,
        write: impl FnOnce(&[T]),
    ) -> Result<(), usize>
    where
        T: Copy,
    {
        if n == 0 {
            return Ok(());
        }
        let end = start + n;
        let Some(last) = self.get_element(end - 1) else {
            let cache = self.cache.borrow();
            write(cache.get(start..).unwrap_or_default());
            return Err(cache.len());
        };
        if n == 1 {
            write(std::slice::from_ref(&last));
        } else if let Some(full) = self.materialized.get() {
            write(&full[start..end]);
        } else {
            write(&self.cache.borrow()[start..end]);
        }
        Ok(())
    }

    // Data adapters use their scalar missing value for a short source. The
    // fallible RVector reader instead reports the position from read_region.
    pub(super) fn get_region<U: crate::RNativeType>(
        &self,
        start: usize,
        len: usize,
        out: &mut [U],
        encode: impl Fn(T) -> U,
    ) -> usize
    where
        T: Copy,
    {
        let n = len.min(out.len()).min(self.len.saturating_sub(start));
        let result = self.read_region(start, n, |src| {
            for (slot, &value) in out.iter_mut().zip(src) {
                *slot = encode(value);
            }
        });
        if let Err(missing) = result {
            out[missing.saturating_sub(start)..n].fill(U::R_NA);
        }
        n
    }

    /// Materialize exactly the declared prefix, including already cached elements.
    ///
    /// Does not request an element beyond `len`, including when `len` is zero
    /// or the source is infinite. On success, [`Self::as_materialized`] returns
    /// a slice whose length is exactly [`Self::len`].
    ///
    /// # Panics
    ///
    /// If the source ends before the declared length. The partial prefix stays
    /// cached, but is never published as a complete buffer. A failed attempt
    /// drops the iterator; another attempt cannot resume an exhausted source.
    pub fn materialize_all(&self) -> &[T] {
        match self.try_materialize_all() {
            Ok(vec) => vec,
            Err(cached) => panic!(
                "ALTREP iterator ended before element {} of its declared length {}",
                cached + 1,
                self.len
            ),
        }
    }

    /// [`Self::materialize_all`] without the panic: `Err` carries the number
    /// of elements the source produced before it ended.
    pub fn try_materialize_all(&self) -> Result<&[T], usize> {
        if let Some(vec) = self.materialized.get() {
            return Ok(vec);
        }

        let mut cache = self.cache.borrow_mut();
        let mut iter_opt = self.iter.borrow_mut();
        if let Some(iter) = iter_opt.take() {
            let missing = self.len - cache.len();
            cache.extend(iter.take(missing));
        }
        if cache.len() != self.len {
            return Err(cache.len());
        }

        let vec = std::mem::take(&mut *cache);
        drop(cache);
        drop(iter_opt);
        Ok(self.materialized.get_or_init(|| vec))
    }

    /// Get the materialized vector if all elements have been generated.
    ///
    /// Returns `None` if not yet fully materialized.
    pub fn as_materialized(&self) -> Option<&[T]> {
        self.materialized.get().map(|v| v.as_slice())
    }

    /// Get the current length.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Check if the vector is empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<I, T> IterState<I, T>
where
    I: ExactSizeIterator<Item = T>,
{
    /// Create a new iterator state from an `ExactSizeIterator`.
    ///
    /// The length is automatically determined from `iter.len()`.
    pub fn from_exact_size(iter: I) -> Self {
        let len = iter.len();
        Self::new(iter, len)
    }
}

define_iter_data! {
/// Iterator-backed integer vector data adaptor.
///
/// Wraps an iterator producing `i32` values and implements the data-level
/// traits ([`AltrepLen`](crate::altrep_data::AltrepLen) + [`AltIntegerData`]) for backing an ALTREP integer
/// vector. To expose it to R, wrap it in a `#[derive(AltrepInteger)]` +
/// `#[altrep(manual)]` struct (see the iterator module documentation).
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::altrep_data::IterIntData;
///
/// // Create from an iterator
/// let data = IterIntData::from_iter((1..=10).map(|x| x * 2), 10);
/// ```
IterIntData, i32
}

impl<I: Iterator<Item = i32>> AltIntegerData for IterIntData<I> {
    fn elt(&self, i: usize) -> i32 {
        self.state
            .get_element(i)
            .unwrap_or(crate::altrep_traits::NA_INTEGER)
    }

    fn as_slice(&self) -> Option<&[i32]> {
        self.state.as_materialized()
    }

    fn get_region(&self, start: usize, len: usize, out: &mut [i32]) -> usize {
        self.state
            .get_region(start, len, out, std::convert::identity)
    }
}

define_iter_data! {
/// Iterator-backed real (f64) vector data adaptor.
///
/// Wraps an iterator producing `f64` values and implements the data-level
/// traits ([`AltrepLen`](crate::altrep_data::AltrepLen) + [`AltRealData`]) for backing an ALTREP real vector.
/// To expose it to R, wrap it in a `#[derive(AltrepReal)]` +
/// `#[altrep(manual)]` struct (see the iterator module documentation).
IterRealData, f64
}

impl<I: Iterator<Item = f64>> AltRealData for IterRealData<I> {
    fn elt(&self, i: usize) -> f64 {
        self.state
            .get_element(i)
            .unwrap_or(crate::altrep_traits::NA_REAL)
    }

    fn as_slice(&self) -> Option<&[f64]> {
        self.state.as_materialized()
    }

    fn get_region(&self, start: usize, len: usize, out: &mut [f64]) -> usize {
        self.state
            .get_region(start, len, out, std::convert::identity)
    }
}

define_iter_data! {
/// Iterator-backed logical vector data adaptor.
///
/// Wraps an iterator producing `bool` values and implements the data-level
/// traits ([`AltrepLen`](crate::altrep_data::AltrepLen) + [`AltLogicalData`]) for backing an ALTREP logical
/// vector. To expose it to R, wrap it in a `#[derive(AltrepLogical)]` +
/// `#[altrep(manual)]` struct (see the iterator module documentation).
IterLogicalData, bool
}

impl<I: Iterator<Item = bool>> AltLogicalData for IterLogicalData<I> {
    fn elt(&self, i: usize) -> Logical {
        self.state
            .get_element(i)
            .map(Logical::from_bool)
            .unwrap_or(Logical::Na)
    }

    fn get_region(&self, start: usize, len: usize, out: &mut [i32]) -> usize {
        self.state.get_region(start, len, out, i32::from)
    }
}

define_iter_data! {
/// Iterator-backed raw (u8) vector data adaptor.
///
/// Wraps an iterator producing `u8` values and implements the data-level
/// traits ([`AltrepLen`](crate::altrep_data::AltrepLen) + [`AltRawData`]) for backing an ALTREP raw vector.
/// To expose it to R, wrap it in a `#[derive(AltrepRaw)]` +
/// `#[altrep(manual)]` struct (see the iterator module documentation).
IterRawData, u8
}

impl<I: Iterator<Item = u8>> AltRawData for IterRawData<I> {
    fn elt(&self, i: usize) -> u8 {
        self.state.get_element(i).unwrap_or(0)
    }

    fn as_slice(&self) -> Option<&[u8]> {
        self.state.as_materialized()
    }

    fn get_region(&self, start: usize, len: usize, out: &mut [u8]) -> usize {
        self.state
            .get_region(start, len, out, std::convert::identity)
    }
}

define_iter_data! {
/// Iterator-backed logical data retaining R's native logical bit patterns.
IterRLogicalData, crate::RLogical
}

impl<I: Iterator<Item = crate::RLogical>> AltLogicalData for IterRLogicalData<I> {
    fn elt(&self, i: usize) -> Logical {
        self.state
            .get_element(i)
            .map(Logical::from)
            .unwrap_or(Logical::Na)
    }

    fn as_r_slice(&self) -> Option<&[i32]> {
        let values = self.state.as_materialized()?;
        // RLogical is transparent over i32 and accepts every bit pattern.
        Some(unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), values.len()) })
    }

    fn get_region(&self, start: usize, len: usize, out: &mut [i32]) -> usize {
        self.state
            .get_region(start, len, out, crate::RLogical::to_i32)
    }
}

#[cfg(test)]
mod tests;
