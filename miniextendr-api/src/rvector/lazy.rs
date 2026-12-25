//! A one-pass source advances only when an R read extends the shared prefix.
use super::{ElementErrors, MapOutput, RObject, RString, RVector, RVectorElement};
use crate::{RNativeType, SEXP, SEXPTYPE, SexpError, SexpExt, sys};
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    convert::Infallible,
    fmt::Display,
    rc::Rc,
};

/// Elements that can be generated once and read repeatedly by R. Atomic
/// map outputs, `String`, `RString`, their optional forms, and `RObject`.
pub trait LazyElement: RVectorElement + Provider {}
impl<T: RVectorElement + Provider> LazyElement for T {}

// Sealed: the provider must return fresh storage of the admitted family.
pub trait Provider: RVectorElement {
    fn provide<E: Display + 'static>(
        iter: impl Iterator<Item = Result<Self, E>> + 'static,
        len: usize,
    ) -> RVector<Self>;
}

impl<T: LazyElement> RVector<T> {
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
            let result = state.copy_region(start, dst);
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
    iter: impl Iterator<Item = Result<T, E>> + 'static,
    len: usize,
    kind: SEXPTYPE,
    encode: fn(&T) -> Result<SEXP, SexpError>,
) -> RVector<T> {
    let iter = RefCell::new(Some(iter));
    let produced = Cell::new(0usize);
    let reading = Cell::new(false);
    let failures = RefCell::new(BTreeMap::new());
    let read = move |holder: SEXP, i: usize| {
        assert!(
            !reading.replace(true),
            "recursive read or previously panicked ALTREP iterator"
        );
        let mut cache = holder.vector_elt(0);
        if i >= produced.get() {
            let mut cursor = iter.borrow_mut();
            if let Some(source) = cursor.as_mut() {
                let size = if cache.is_nil() { 0 } else { cache.len() };
                if i >= size {
                    let capacity = (i + 1).max(size.saturating_mul(2)).max(8).min(len);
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
                while produced.get() <= i {
                    let index = produced.get();
                    let Some(item) = source.next() else { break };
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
                        failures.borrow_mut().insert(index, message);
                    }
                    produced.set(index + 1);
                }
                if produced.get() <= i || produced.get() == len {
                    *cursor = None;
                }
            }
        }
        reading.set(false);
        assert!(
            i < produced.get(),
            "ALTREP iterator ended before element {} of its declared length {len}",
            produced.get() + 1
        );
        if let Some(message) = failures.borrow().get(&i) {
            panic!("element {}: {message}", i + 1);
        }
        let slot = isize::try_from(i).unwrap();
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
            fn provide<E: Display + 'static>(
                iter: impl Iterator<Item = Result<Self, E>> + 'static,
                len: usize,
            ) -> RVector<Self> {
                children(iter, len, SEXPTYPE::$kind, $encode)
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
