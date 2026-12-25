//! Streaming ALTREP data adaptors backed by chunk-cached reader closures.
//!
//! These types provide backing data for ALTREP vectors where elements are
//! loaded on-demand from a reader function in fixed-size chunks. Chunks are
//! cached for repeated access within the same region.
//!
//! Like the iterator adaptors documented in
//! [`altrep_data`](crate::altrep_data), these implement only
//! the data-level traits ([`AltrepLen`] + `Alt*Data`); to expose one to R,
//! wrap it in a concrete `#[derive(Altrep*)]` + `#[altrep(manual)]` struct
//! that delegates the data-trait methods (see the
//! [`altrep_data`](crate::altrep_data) module docs for the pattern).

use std::cell::RefCell;
use std::collections::BTreeMap;

use super::{AltIntegerData, AltRealData, AltrepLen};

macro_rules! streaming_data {
    ($(#[$meta:meta])* $name:ident, $ty:ty, $family:ident, $na:expr) => {
        $(#[$meta])*
        pub struct $name<F: Fn(usize, &mut [$ty]) -> usize> {
            len: usize,
            reader: F,
            cache: RefCell<BTreeMap<usize, Vec<$ty>>>,
            chunk_size: usize,
            arbitrary_regions: bool,
        }

        impl<F: Fn(usize, &mut [$ty]) -> usize> $name<F> {
            /// Read fixed-size chunks aligned at multiples of `chunk_size`
            /// (zero means one). Only the final chunk can be shorter. A short
            /// response leaves NA slots in that chunk, not in the next one.
            pub fn new(len: usize, chunk_size: usize, reader: F) -> Self {
                Self {
                    len,
                    reader,
                    cache: RefCell::new(BTreeMap::new()),
                    chunk_size: chunk_size.max(1),
                    arbitrary_regions: false,
                }
            }

            /// Fill each nonempty region in one call, without scratch storage.
            /// Scalar reads still cache aligned chunks. The reader must return
            /// consistent values (including missing slots) for *all* overlapping
            /// ranges, independently of the starting offset and buffer length.
            pub fn from_regions(len: usize, chunk_size: usize, reader: F) -> Self {
                Self { arbitrary_regions: true, ..Self::new(len, chunk_size, reader) }
            }

            fn read(&self, start: usize, dst: &mut [$ty]) {
                let written = (self.reader)(start, dst).min(dst.len());
                // R's ITERATE_BY_REGION uses every requested slot.
                dst[written..].fill($na);
            }
        }

        impl<F: Fn(usize, &mut [$ty]) -> usize> AltrepLen for $name<F> {
            fn altrep_len(&self) -> usize {
                self.len
            }
        }

        impl<F: Fn(usize, &mut [$ty]) -> usize> $family for $name<F> {
            fn elt(&self, i: usize) -> $ty {
                if i >= self.len {
                    return $na;
                }
                let start = i - i % self.chunk_size;
                let mut cache = self.cache.borrow_mut();
                let chunk = cache.entry(start).or_insert_with(|| {
                    let mut chunk = vec![$na; self.chunk_size.min(self.len - start)];
                    self.read(start, &mut chunk);
                    chunk
                });
                chunk[i - start]
            }

            fn get_region(&self, start: usize, len: usize, buf: &mut [$ty]) -> usize {
                let count = len.min(self.len.saturating_sub(start)).min(buf.len());
                if count == 0 {
                    return 0;
                }
                let dst = &mut buf[..count];
                if self.arbitrary_regions {
                    self.read(start, dst);
                    return count;
                }

                // Do not grow the scalar cache during a scan. Write complete
                // chunks in place and reuse one buffer for both partial edges.
                let mut scratch = Vec::new();
                let mut done = 0;
                while done < count {
                    let i = start + done;
                    let offset = i % self.chunk_size;
                    let base = i - offset;
                    let width = self.chunk_size.min(self.len - base);
                    let n = (width - offset).min(count - done);
                    let target = &mut dst[done..done + n];
                    if n == width {
                        self.read(base, target);
                    } else {
                        scratch.resize(width, $na);
                        self.read(base, &mut scratch);
                        target.copy_from_slice(&scratch[offset..offset + n]);
                    }
                    done += n;
                }
                count
            }
        }
    };
}

streaming_data! {
/// Streaming data adaptor for ALTREP real (f64) vectors.
///
/// Elements are loaded on-demand via a reader closure in fixed-size chunks.
/// Chunks are cached in a `BTreeMap` for repeated access.
///
/// # Reader Contract
///
/// The reader `F(start, buf) -> count` fills `buf` with elements starting
/// at index `start` and returns the number of elements actually written.
/// Elements it does not write read as NA. The reader must reproduce the same
/// values on repeated calls. [`Self::new`] always reads aligned chunks;
/// [`Self::from_regions`] lets a reader fill arbitrary ranges directly.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::altrep_data::StreamingRealData;
///
/// let data = StreamingRealData::new(1000, 64, |start, buf| {
///     let count = buf.len().min(1000 - start);
///     for (i, slot) in buf[..count].iter_mut().enumerate() {
///         *slot = (start + i) as f64 * 0.1;
///     }
///     count
/// });
/// ```
StreamingRealData, f64, AltRealData, crate::altrep_traits::NA_REAL
}

streaming_data! {
/// Streaming data adaptor for ALTREP integer (i32) vectors.
///
/// Elements are loaded on-demand via a reader closure in fixed-size chunks.
/// Chunks are cached in a `BTreeMap` for repeated access.
///
/// # Reader Contract
///
/// The reader `F(start, buf) -> count` fills `buf` with elements starting
/// at index `start` and returns the number of elements actually written.
/// Elements it does not write read as NA. The reader must reproduce the same
/// values on repeated calls. [`Self::new`] always reads aligned chunks;
/// [`Self::from_regions`] lets a reader fill arbitrary ranges directly.
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::altrep_data::StreamingIntData;
///
/// let data = StreamingIntData::new(1000, 64, |start, buf| {
///     let count = buf.len().min(1000 - start);
///     for (i, slot) in buf[..count].iter_mut().enumerate() {
///         *slot = (start + i) as i32;
///     }
///     count
/// });
/// ```
StreamingIntData, i32, AltIntegerData, crate::altrep_traits::NA_INTEGER
}

#[cfg(test)]
mod tests;
