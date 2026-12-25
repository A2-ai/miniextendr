//! Windowed iterator-backed ALTREP data adaptors.
//!
//! Provides `WindowedIterState<I, T>` which keeps a sliding window of elements
//! in memory, and data-adaptor types for the integer/real ALTREP families.
//!
//! See the iterator-adaptor section in the [`altrep_data`](crate::altrep_data)
//! module docs for how to expose
//! these adaptors to R (wrap in a `#[derive(Altrep*)]` + `#[altrep(manual)]`
//! struct).

use std::cell::RefCell;
use std::collections::VecDeque;
use std::sync::OnceLock;

use crate::altrep_data::{AltIntegerData, AltRealData, AltrepLen, fill_region};

// region: WindowedIterState

/// Core state for windowed iterator-backed ALTREP vectors.
///
/// Like [`super::IterState`], but only keeps a sliding window of elements in memory.
/// Reading index `i` advances only through `i` and retains up to `window_size`
/// values ending there (a zero width means one). Repeated reads within that
/// window are O(1). Reading an evicted element is an error: the source cannot
/// rewind. Use [`super::IterState`] when R may revisit arbitrary positions.
///
/// This is useful for large iterators where only a small region is accessed
/// at a time (e.g., streaming data processed in order).
///
/// # Type Parameters
///
/// - `I`: The iterator type
/// - `T`: The element type produced by the iterator
pub struct WindowedIterState<I, T> {
    len: usize,
    cursor: RefCell<Window<I, T>>,
    window_size: usize,
    materialized: OnceLock<Vec<T>>,
}

// The next source position is always start + values.len().
struct Window<I, T> {
    iter: Option<I>,
    start: usize,
    values: VecDeque<T>,
}

impl<I, T> WindowedIterState<I, T>
where
    I: Iterator<Item = T>,
    T: Copy,
{
    /// Create a new windowed iterator state.
    pub fn new(iter: I, len: usize, window_size: usize) -> Self {
        Self {
            len,
            cursor: RefCell::new(Window {
                iter: (len != 0).then_some(iter),
                start: 0,
                values: VecDeque::new(),
            }),
            window_size: window_size.max(1),
            materialized: OnceLock::new(),
        }
    }

    /// Get element at index `i` without evaluating any later elements.
    pub fn get_element(&self, i: usize) -> Option<T> {
        if i >= self.len {
            return None;
        }
        if let Some(vec) = self.materialized.get() {
            return vec.get(i).copied();
        }

        let mut cursor = self.cursor.borrow_mut();
        let Window {
            iter,
            start,
            values,
        } = &mut *cursor;
        assert!(
            i >= *start,
            "windowed iterator ALTREP: element {} left the window, which now starts at element {}; \
             a windowed vector can only be read forward",
            i + 1,
            *start + 1
        );
        if let Some(value) = values.get(i - *start) {
            return Some(*value);
        }
        let source = iter.as_mut()?;
        let target = (i + 1).saturating_sub(self.window_size);
        // Keep the overlap; only a jump beyond the buffered values needs
        // to discard items directly from the iterator.
        let evict = (target - *start).min(values.len());
        values.drain(..evict);
        *start += evict;
        if *start < target {
            *start += source.by_ref().take(target - *start).count();
            if *start < target {
                iter.take();
                return None;
            }
        }
        let missing = i + 1 - *start - values.len();
        values.extend(source.take(missing));
        let value = values.get(i - *start).copied();
        if value.is_none() || i + 1 == self.len {
            // Never resume a non-fused source after its first None.
            iter.take();
        }
        value
    }

    /// Materialize all elements.
    ///
    /// # Panics
    ///
    /// If elements have already left the window, or if the iterator ends before
    /// the declared length.
    pub fn materialize_all(&self) -> &[T] {
        if let Some(vec) = self.materialized.get() {
            return vec;
        }

        let mut cursor = self.cursor.borrow_mut();
        let Window {
            iter,
            start,
            values,
        } = &mut *cursor;
        assert!(
            *start == 0,
            "windowed iterator ALTREP: the first {} elements left the window and cannot be read again",
            *start
        );
        // Keep a short prefix readable if the source ends prematurely.
        if let Some(iter) = iter.take() {
            values.extend(iter.take(self.len - values.len()));
        }
        assert!(
            values.len() == self.len,
            "ALTREP iterator ended before element {} of its declared length {}",
            values.len() + 1,
            self.len
        );
        self.materialized
            .get_or_init(|| std::mem::take(values).into())
    }

    /// Get materialized slice if available.
    pub fn as_materialized(&self) -> Option<&[T]> {
        self.materialized.get().map(|v| v.as_slice())
    }

    /// Get the length.
    pub fn len(&self) -> usize {
        self.len
    }

    /// Check if empty.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
}

impl<I, T> WindowedIterState<I, T>
where
    I: ExactSizeIterator<Item = T>,
    T: Copy,
{
    /// Create from an ExactSizeIterator.
    pub fn from_exact_size(iter: I, window_size: usize) -> Self {
        let len = iter.len();
        Self::new(iter, len, window_size)
    }
}
// endregion

// region: Windowed Iterator data adaptors

/// Windowed iterator-backed integer vector data adaptor.
///
/// Like [`super::IterIntData`], but only keeps a sliding window of elements in memory.
/// Sequential reads are amortized O(1); reading an evicted element is an
/// error (see [`WindowedIterState`]).
pub struct WindowedIterIntData<I: Iterator<Item = i32>> {
    state: WindowedIterState<I, i32>,
}

impl<I: Iterator<Item = i32>> WindowedIterIntData<I> {
    /// Create from an iterator with explicit length and window size.
    pub fn from_iter(iter: I, len: usize, window_size: usize) -> Self {
        Self {
            state: WindowedIterState::new(iter, len, window_size),
        }
    }
}

impl<I: ExactSizeIterator<Item = i32>> WindowedIterIntData<I> {
    /// Create from an ExactSizeIterator with window size (length auto-detected).
    pub fn from_exact_iter(iter: I, window_size: usize) -> Self {
        Self {
            state: WindowedIterState::from_exact_size(iter, window_size),
        }
    }
}

impl<I: Iterator<Item = i32>> AltrepLen for WindowedIterIntData<I> {
    fn altrep_len(&self) -> usize {
        self.state.len()
    }
}

impl<I: Iterator<Item = i32>> AltIntegerData for WindowedIterIntData<I> {
    fn elt(&self, i: usize) -> i32 {
        self.state
            .get_element(i)
            .unwrap_or(crate::altrep_traits::NA_INTEGER)
    }

    fn as_slice(&self) -> Option<&[i32]> {
        self.state.as_materialized()
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [i32]) -> usize {
        fill_region(start, len, self.altrep_len(), buf, |idx| self.elt(idx))
    }
}

/// Windowed iterator-backed real (f64) vector data adaptor.
///
/// Like [`super::IterRealData`], but only keeps a sliding window of elements in memory.
/// Sequential reads are amortized O(1); reading an evicted element is an
/// error (see [`WindowedIterState`]).
pub struct WindowedIterRealData<I: Iterator<Item = f64>> {
    state: WindowedIterState<I, f64>,
}

impl<I: Iterator<Item = f64>> WindowedIterRealData<I> {
    /// Create from an iterator with explicit length and window size.
    pub fn from_iter(iter: I, len: usize, window_size: usize) -> Self {
        Self {
            state: WindowedIterState::new(iter, len, window_size),
        }
    }
}

impl<I: ExactSizeIterator<Item = f64>> WindowedIterRealData<I> {
    /// Create from an ExactSizeIterator with window size (length auto-detected).
    pub fn from_exact_iter(iter: I, window_size: usize) -> Self {
        Self {
            state: WindowedIterState::from_exact_size(iter, window_size),
        }
    }
}

impl<I: Iterator<Item = f64>> AltrepLen for WindowedIterRealData<I> {
    fn altrep_len(&self) -> usize {
        self.state.len()
    }
}

impl<I: Iterator<Item = f64>> AltRealData for WindowedIterRealData<I> {
    fn elt(&self, i: usize) -> f64 {
        self.state
            .get_element(i)
            .unwrap_or(crate::altrep_traits::NA_REAL)
    }

    fn as_slice(&self) -> Option<&[f64]> {
        self.state.as_materialized()
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [f64]) -> usize {
        fill_region(start, len, self.altrep_len(), buf, |idx| self.elt(idx))
    }
}

// endregion

#[cfg(test)]
mod tests;
