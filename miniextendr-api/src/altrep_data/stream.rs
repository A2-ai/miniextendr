//! Streaming ALTREP data adaptors backed by chunk-cached reader closures.
//!
//! These types provide backing data for ALTREP vectors where elements are
//! loaded on-demand from a reader function in fixed-size chunks. Chunks are
//! cached for repeated access within the same region.
//!
//! Move an owned stream into [`crate::RVector`] with `RVector::try_from`.
//! This preserves both scalar caching and bulk reads without a wrapper or
//! registration. The reader must be replayable and own its Rust data. R
//! cannot trace a captured Rust root. Serialization writes the values, not
//! the reader. A custom ALTREP class can still delegate the data traits.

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

        impl<F: Fn(usize, &mut [$ty]) -> usize + 'static> TryFrom<$name<F>>
            for crate::RVector<$ty>
        {
            type Error = crate::SexpError;

            fn try_from(stream: $name<F>) -> Result<Self, Self::Error> {
                let len = stream.len;
                crate::into_r_error::r_length(len)?;
                let fill = move |_: crate::SEXP, start: usize, dst: &mut [$ty], _: &mut (dyn FnMut(usize, crate::SexpError) + '_)| {
                    if let [slot] = dst {
                        *slot = stream.elt(start);
                    } else {
                        stream.get_region(start, dst.len(), dst);
                    }
                };
                // SAFETY: R's NULL is permanently rooted. The owned stream
                // fills every slot within the mapped family's checked bounds.
                Ok(unsafe {
                    <$ty as crate::rvector::Family>::mapped(crate::SEXP::nil(), len, fill)
                })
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
/// ```no_run
/// use miniextendr_api::altrep_data::StreamingRealData;
///
/// let data = StreamingRealData::new(1000, 64, |start, buf| {
///     let count = buf.len().min(1000 - start);
///     for (i, slot) in buf[..count].iter_mut().enumerate() {
///         *slot = (start + i) as f64 * 0.1;
///     }
///     count
/// });
/// let vector = miniextendr_api::RVector::try_from(data).unwrap();
/// assert_eq!(vector.len(), 1000);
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
/// ```no_run
/// use miniextendr_api::altrep_data::StreamingIntData;
///
/// let data = StreamingIntData::new(1000, 64, |start, buf| {
///     let count = buf.len().min(1000 - start);
///     for (i, slot) in buf[..count].iter_mut().enumerate() {
///         *slot = (start + i) as i32;
///     }
///     count
/// });
/// let vector = miniextendr_api::RVector::try_from(data).unwrap();
/// assert_eq!(vector.len(), 1000);
/// ```
StreamingIntData, i32, AltIntegerData, crate::altrep_traits::NA_INTEGER
}

#[cfg(test)]
mod tests;
