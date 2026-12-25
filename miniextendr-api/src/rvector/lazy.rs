//! Indexed providers read positions on demand; one-pass sources extend a shared prefix.
use super::{ElementErrors, IndexedSource, MapOutput, RObject, RString, RVector, RVectorElement};
use crate::{RNativeType, SEXP, SEXPTYPE, SexpError, SexpExt, sys};
use std::{
    cell::{Cell, RefCell},
    collections::{BTreeMap, HashMap},
    convert::Infallible,
    fmt::Display,
    rc::Rc,
};

/// Elements supported by both indexed and one-pass providers. Atomic
/// map outputs, `String`, `RString`, their optional forms, and `RObject`.
pub trait LazyElement: RVectorElement + Provider {}
impl<T: RVectorElement + Provider> LazyElement for T {}

// Sealed: the provider must return fresh storage of the admitted family.
pub trait Provider: RVectorElement {
    fn indexed<S: IndexedSource + 'static, E: Display + 'static>(
        source: S,
        len: usize,
        decode: impl Fn(S::Item) -> Result<Self, E> + 'static,
    ) -> RVector<Self>;

    fn provide<E: Display + 'static>(
        iter: impl Iterator<Item = Result<Self, E>> + 'static,
        len: usize,
    ) -> RVector<Self>;
}

struct ByIndex<F>(usize, F);

impl<T, F: Fn(usize) -> T> IndexedSource for ByIndex<F> {
    type Item = T;
    fn len(&self) -> usize {
        self.0
    }
    fn get(&self, index: usize) -> T {
        (self.1)(index)
    }
}

impl<T: LazyElement> RVector<T> {
    /// Compute a zero-based position on demand, without generating a prefix.
    /// R may request positions repeatedly and out of order. Capture owned Rust
    /// data, not R roots; use [`Self::map`] for an existing R vector. See
    /// [`Self::indexed`] for caching and the custom bulk-read interface.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// let x = RVector::indexed_fn(1_000_000, |i| i % 2 == 0)?;
    /// assert!(!x.get(999_999)?);
    /// # Ok::<(), SexpError>(())
    /// ```
    pub fn indexed_fn(
        len: usize,
        generate: impl Fn(usize) -> T + 'static,
    ) -> Result<Self, SexpError> {
        Self::indexed(ByIndex(len, generate))
    }

    /// Like [`Self::indexed_fn`], with retryable failures at requested
    /// positions. Atomic regions report errors together as in [`Self::try_indexed`].
    pub fn try_indexed_fn<E: Display + 'static>(
        len: usize,
        generate: impl Fn(usize) -> Result<T, E> + 'static,
    ) -> Result<Self, SexpError> {
        Self::try_indexed(ByIndex(len, generate))
    }

    /// Give an owned Rust source to R without allocating a vector of indices
    /// or advancing a prefix. Native and nullable map outputs can replay reads.
    /// Character and list sources retain successful reads in an R-traced cache
    /// shared by duplicates, so list children keep their identity. A private
    /// writable buffer takes precedence once materialized. Serialization saves
    /// values, not the Rust provider. Use [`Self::lazy`] for a one-pass source.
    pub fn indexed(source: impl IndexedSource<Item = T> + 'static) -> Result<Self, SexpError> {
        let len = source.len();
        crate::into_r_error::r_length(len)?;
        Ok(T::indexed(source, len, Ok::<_, Infallible>))
    }

    /// Read a fallible indexed source. Only length is checked at construction.
    /// Each requested atomic region reports all errors at their absolute
    /// one-based positions. Failed reads are retryable, including for strings
    /// and lists, whose successful children keep their identity. Use
    /// [`Self::try_lazy`] for one-pass sources that must remember failures.
    ///
    /// ```no_run
    /// # use miniextendr_api::{IndexedSource, RVector, SexpError};
    /// struct Roots(Vec<f64>);
    /// impl IndexedSource for Roots {
    ///     type Item = Result<f64, &'static str>;
    ///     fn len(&self) -> usize { self.0.len() }
    ///     fn get(&self, i: usize) -> Self::Item {
    ///         let x = self.0[i];
    ///         if x < 0.0 { Err("negative input") } else { Ok(x.sqrt()) }
    ///     }
    /// }
    /// let x = RVector::try_indexed(Roots(vec![-1.0, 4.0]))?;
    /// assert_eq!(x.get(1)?, 2.0);
    /// assert!(x.get(0).is_err());
    /// # Ok::<(), SexpError>(())
    /// ```
    pub fn try_indexed<E: Display + 'static>(
        source: impl IndexedSource<Item = Result<T, E>> + 'static,
    ) -> Result<Self, SexpError> {
        let len = source.len();
        crate::into_r_error::r_length(len)?;
        Ok(T::indexed(source, len, std::convert::identity))
    }

    /// Give an owned, exact-size iterator to R without advancing it.
    ///
    /// R reads a stable prefix shared by duplicates, even for a stateful,
    /// non-`Clone` iterator. Asking for the last element generates and caches
    /// all preceding values. Prefer indexed [`RVector::map`] for sparse reads
    /// of an existing vector and [`struct@crate::Altrep`] for an owned native buffer.
    /// Keep captures to owned Rust data, not R roots invisible to R's GC.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// let squares = RVector::lazy((0..100).rev().map(|i| i * i))?;
    /// assert_eq!(squares.get(0)?, 9801);
    /// # Ok::<(), SexpError>(())
    /// ```
    pub fn lazy(iter: impl ExactSizeIterator<Item = T> + 'static) -> Result<Self, SexpError> {
        let len = iter.len();
        Self::lazy_prefix(iter, len)
    }

    /// Expose exactly the first `len` items, including from an infinite source.
    ///
    /// Never probes past the prefix. A short source raises an R error on a
    /// read of a missing slot, not a fabricated NA. Already produced slots
    /// remain readable. A panicking source cannot safely resume. For an
    /// unknown finite count use [`Self::try_from_iter`] to discover it eagerly.
    /// The iterator must own its data just as in [`Self::lazy`].
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// let odds = RVector::lazy_prefix((0..).filter(|i| i % 2 == 1), 50)?;
    /// assert_eq!(odds.get(4)?, 9);
    /// # Ok::<(), SexpError>(())
    /// ```
    pub fn lazy_prefix(
        iter: impl Iterator<Item = T> + 'static,
        len: usize,
    ) -> Result<Self, SexpError> {
        Self::try_lazy_prefix(iter.map(Ok::<_, Infallible>), len)
    }

    /// Like [`Self::lazy`], with a fallible item. An error is remembered at
    /// its output position, not treated as the end of the iterator or NA.
    /// A later successful item is still readable. Use [`Self::from_results`]
    /// to validate the entire output eagerly instead.
    pub fn try_lazy<E: Display + 'static>(
        iter: impl ExactSizeIterator<Item = Result<T, E>> + 'static,
    ) -> Result<Self, SexpError> {
        let len = iter.len();
        Self::try_lazy_prefix(iter, len)
    }

    /// Fallible counterpart of [`Self::lazy_prefix`]. The declared length
    /// counts all outputs, including errors. No item after the prefix is read.
    pub fn try_lazy_prefix<E: Display + 'static>(
        iter: impl Iterator<Item = Result<T, E>> + 'static,
        len: usize,
    ) -> Result<Self, SexpError> {
        crate::into_r_error::r_length(len)?;
        Ok(T::provide(iter, len))
    }
}

impl<T: MapOutput> Provider for T {
    fn indexed<S: IndexedSource + 'static, E: Display + 'static>(
        source: S,
        len: usize,
        decode: impl Fn(S::Item) -> Result<T, E> + 'static,
    ) -> RVector<T> {
        let fill = move |_: SEXP, start: usize, dst: &mut [T::Slot]| {
            if let [slot] = dst {
                *slot = T::encode(
                    decode(source.get(start))
                        .unwrap_or_else(|e| panic!("element {}: {e}", start + 1)),
                );
                return;
            }
            let end = start + dst.len();
            let mut errors = ElementErrors::default();
            let mut values = source.region(start..end);
            for (offset, slot) in dst.iter_mut().enumerate() {
                let value = values.next().unwrap_or_else(|| {
                    panic!(
                        "indexed region {start}..{end} ended before element {}",
                        start + offset + 1
                    )
                });
                match decode(value) {
                    Ok(value) => *slot = T::encode(value),
                    Err(e) => errors.push(start + offset, e.to_string().into()),
                }
            }
            assert!(
                values.next().is_none(),
                "indexed region {start}..{end} returned extra values"
            );
            errors
                .into_result((), "element")
                .unwrap_or_else(|e| panic!("{e}"));
        };
        // SAFETY: R's NULL is permanently rooted. The provider owns its data,
        // and the mapped family bounds requests by the checked length.
        unsafe { T::mapped(SEXP::nil(), len, fill) }
    }

    fn provide<E: Display + 'static>(
        iter: impl Iterator<Item = Result<T, E>> + 'static,
        len: usize,
    ) -> RVector<T> {
        // Keep contiguous physical slots and sparse diagnostics. Never expose
        // the placeholder at a failed position, even on overlapping reads.
        let failures = (std::any::TypeId::of::<E>() != std::any::TypeId::of::<Infallible>())
            .then(|| Rc::new(RefCell::new(BTreeMap::new())));
        let record = failures.clone();
        let state = crate::altrep_data::IterState::new(
            iter.enumerate().map(move |(i, item)| match item {
                Ok(value) => T::encode(value),
                Err(e) => {
                    record
                        .as_ref()
                        .unwrap()
                        .borrow_mut()
                        .insert(i, e.to_string());
                    T::Slot::R_NA
                }
            }),
            len,
        );
        let reading = Cell::new(false);
        let fill = move |_: SEXP, start: usize, dst: &mut [T::Slot]| {
            assert!(
                !reading.replace(true),
                "recursive read or previously panicked ALTREP iterator"
            );
            let result = state.read_region(start, dst.len(), |values| {
                dst[..values.len()].copy_from_slice(values);
            });
            reading.set(false);
            let mut errors = ElementErrors::default();
            if let Some(failures) = &failures {
                for (&index, msg) in failures.borrow().range(start..start + dst.len()) {
                    errors.push(index, msg.clone().into());
                }
            }
            if let Err(n) = result {
                errors.push(
                    n,
                    format!(
                        "ALTREP iterator ended before element {} of its declared length {len}",
                        n + 1
                    )
                    .into(),
                );
            }
            errors
                .into_result((), "element")
                .unwrap_or_else(|e| panic!("{e}"));
        };
        // SAFETY: R's NULL is permanently rooted. Only physical slots are cached.
        unsafe { T::mapped(SEXP::nil(), len, fill) }
    }
}

// A child enters an ordinary R vector before another next() may allocate.
// This also preserves RString encoding and list element identity. The holder
// is a sidecar, not an independently preserved root that could create a cycle.
fn children<T: RVectorElement, E: Display + 'static>(
    next: impl FnMut(usize) -> Option<Result<T, E>> + 'static,
    indexed: bool,
    len: usize,
    kind: SEXPTYPE,
    encode: fn(&T) -> Result<SEXP, SexpError>,
) -> RVector<T> {
    let producer = RefCell::new(Some(next));
    // Store only positions here, never untraced R pointers. A sequential
    // prefix maps to itself, so a full scan needs no index allocation.
    let positions = RefCell::new(HashMap::new());
    let produced = Cell::new(0usize);
    let reading = Cell::new(false);
    let failures = RefCell::new(BTreeMap::new());
    let read = move |holder: SEXP, i: usize| {
        assert!(
            !reading.replace(true),
            "recursive read or previously panicked ALTREP iterator"
        );
        let mut positions = positions.borrow_mut();
        let slot = if indexed && i >= produced.get() - positions.len() {
            positions.get(&i).copied().unwrap_or(produced.get())
        } else {
            i
        };
        let mut cache = holder.vector_elt(0);
        if slot >= produced.get() {
            let mut cursor = producer.borrow_mut();
            if let Some(source) = cursor.as_mut() {
                let size = if cache.is_nil() { 0 } else { cache.len() };
                if slot >= size {
                    let capacity = (slot + 1).max(size.saturating_mul(2)).max(8).min(len);
                    let n = isize::try_from(capacity).unwrap();
                    // SAFETY: the live owner traces holder and the old cache.
                    // Install the replacement immediately, before calling user code.
                    cache = unsafe {
                        crate::unwind_protect::call_r_callback(|| {
                            let next = if size == 0 {
                                sys::Rf_allocVector(kind, n)
                            } else {
                                sys::Rf_xlengthgets(cache, n)
                            };
                            holder.set_vector_elt(0, next);
                            next
                        })
                    }
                    .unwrap_or_else(|e| panic!("{e}"));
                }
                while produced.get() <= slot {
                    let index = produced.get();
                    let Some(item) = source(if indexed { i } else { index }) else {
                        break;
                    };
                    let result = item.map_err(|e| e.to_string()).and_then(|value| {
                        // Hold the value through the barrier, even if it is the
                        // only root of an otherwise unreachable list child.
                        // SAFETY: the owner traces cache through holder; encode
                        // returns a matching child and there is no intervening allocation.
                        unsafe {
                            crate::unwind_protect::call_r_callback(|| {
                                let child = encode(&value)?;
                                let slot = isize::try_from(index).unwrap();
                                if kind == SEXPTYPE::STRSXP {
                                    cache.set_string_elt(slot, child)
                                } else {
                                    cache.set_vector_elt(slot, child)
                                }
                                Ok::<_, SexpError>(())
                            })
                        }
                        .map_err(|e| e.to_string())?
                        .map_err(|e| e.to_string())
                    });
                    if let Err(message) = result {
                        if indexed {
                            // Failed conversions occupy no slot and may be retried.
                            reading.set(false);
                            panic!("element {}: {message}", i + 1);
                        }
                        failures.borrow_mut().insert(index, message);
                    }
                    if indexed && (i != index || !positions.is_empty()) {
                        positions.insert(i, index);
                    }
                    produced.set(index + 1);
                }
                if produced.get() <= slot || produced.get() == len {
                    *cursor = None;
                }
            }
        }
        reading.set(false);
        assert!(
            slot < produced.get(),
            "ALTREP iterator ended before element {} of its declared length {len}",
            produced.get() + 1
        );
        if let Some(message) = failures.borrow().get(&i) {
            panic!("element {}: {message}", i + 1);
        }
        let slot = isize::try_from(slot).unwrap();
        if kind == SEXPTYPE::STRSXP {
            cache.string_elt(slot)
        } else {
            cache.vector_elt(slot)
        }
    };
    // SAFETY: the private implementations below select matching storage.
    unsafe { super::selection::generated(kind, len, read) }
}

macro_rules! pointer_provider {
    ($t:ty,$kind:ident,$encode:expr) => {
        impl Provider for $t {
            fn indexed<S: IndexedSource + 'static, E: Display + 'static>(
                source: S,
                len: usize,
                decode: impl Fn(S::Item) -> Result<Self, E> + 'static,
            ) -> RVector<Self> {
                children(
                    move |i| Some(decode(source.get(i))),
                    true,
                    len,
                    SEXPTYPE::$kind,
                    $encode,
                )
            }

            fn provide<E: Display + 'static>(
                mut iter: impl Iterator<Item = Result<Self, E>> + 'static,
                len: usize,
            ) -> RVector<Self> {
                children(move |_| iter.next(), false, len, SEXPTYPE::$kind, $encode)
            }
        }
    };
}
pointer_provider!(String, STRSXP, |v| RString::intern(v));
pointer_provider!(Option<String>, STRSXP, |v| v
    .as_deref()
    .map_or_else(|| Ok(SEXP::na_string()), RString::intern));
pointer_provider!(RString, STRSXP, |v| Ok(v.as_charsxp()));
pointer_provider!(Option<RString>, STRSXP, |v| Ok(v
    .as_ref()
    .map_or_else(SEXP::na_string, RString::as_charsxp)));
pointer_provider!(RObject, VECSXP, |v| Ok(v.as_sexp()));
