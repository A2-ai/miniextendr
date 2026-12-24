//! One ALTREP class per output family. The function is erased once at construction,
//! not per element, and never holds the input root: R traces the source sidecar.
use super::{BLOCK, ElementErrors, RVector, RVectorElement, copy_range};
use crate::altrep::RegisterAltrep;
use crate::altrep_data::AltrepRead;
use crate::altrep_data::{
    AltComplexData, AltIntegerData, AltLogicalData, AltRawData, AltRealData, AltrepLen, Logical,
};
use crate::externalptr::Sidecar;
use crate::{IntoR, OwnedProtect, RLogical, RNativeType, Rcomplex, SEXP, SexpError, SexpExt};
use std::any::{Any, TypeId};
use std::cell::Cell;
use std::rc::Rc;

impl<T: MapOutput> RVector<T> {
    /// Give an owned, exact-size iterator to R without advancing it.
    ///
    /// R reads a stable prefix shared by duplicates, even for a stateful,
    /// non-`Clone` iterator. Asking for the last element generates and caches
    /// all preceding values. Prefer indexed [`RVector::map`] for sparse reads
    /// of an existing vector and [`crate::Altrep`] for an owned native buffer.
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
        crate::into_r_error::r_length(len)?;
        let state = crate::altrep_data::IterState::new(iter.map(T::encode), len);
        // If next() unwinds, its effects may already have occurred. Never
        // retry it at the same index or allow a recursive read to advance it.
        let reading = Cell::new(false);
        let fill = move |_: SEXP, start, dst: &mut [T::Slot]| {
            assert!(
                !reading.replace(true),
                "recursive read or previously panicked ALTREP iterator"
            );
            let result = state.copy_region(start, dst);
            reading.set(false);
            if let Err(n) = result {
                panic!(
                    "ALTREP iterator ended before element {} of its declared length {len}",
                    n + 1
                );
            }
        };
        // SAFETY: R's NULL is permanently rooted. Unlike an indexed map this
        // producer reads no sidecar; its cache contains only T's physical slots.
        Ok(unsafe { T::mapped(SEXP::nil(), len, fill) })
    }
}

impl<T: MapInput> RVector<T> {
    /// Lazily transform native or nullable elements. No input values are read here.
    ///
    /// `f` must be deterministic: R may request indices repeatedly, in any
    /// order, and cache the result. Native slots include R's NA sentinels;
    /// an `Option<T>` element instead passes `None` for NA (not ordinary NaN).
    /// The result is a plain, unnamed ALTREP vector. An `Option<i32>` result
    /// always uses doubles to keep `Some(i32::MIN)` distinct from `None`.
    ///
    /// ```no_run
    /// # use miniextendr_api::RVector;
    /// fn roots(x: RVector<Option<f64>>) -> RVector<Option<f64>> {
    ///     x.map(|v| v.map(f64::sqrt))
    /// }
    /// ```
    ///
    /// Consecutive maps can run in a single ALTREP read. Intermediate
    /// handles remain valid; materializing one makes its buffer authoritative.
    /// Keep captures to owned Rust data: R cannot trace a captured Rust root.
    /// Serialization writes the values, not the closure.
    ///
    /// ```no_run
    /// # use miniextendr_api::RVector;
    /// fn squares(x: RVector<f64>) -> RVector<f64> {
    ///     x.map(|value| value * value)
    /// }
    /// ```
    pub fn map<U: MapOutput>(&self, f: impl Fn(T) -> U + 'static) -> RVector<U> {
        // SAFETY: the source is rooted by self and has T slots. Only the
        // private callback reads it, through the R-traced sidecar.
        unsafe {
            U::mapped(self.as_sexp(), self.len(), move |x, start, dst| {
                Source(x).apply::<T, U>(start, dst, &f);
            })
        }
    }

    /// Combine native slots lazily. Equal lengths pair by index. A length-one
    /// input broadcasts to the other length (including zero); other unequal
    /// lengths are errors. No truncation or partial recycling. Like [`Self::map`],
    /// the result is unnamed and `f` must be replayable and handle NA itself.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// fn add(x: RVector<f64>, y: RVector<f64>) -> Result<RVector<f64>, SexpError> {
    ///     x.zip_map(&y, |a, b| a + b)
    /// }
    /// ```
    pub fn zip_map<V: MapInput, U: MapOutput>(
        &self,
        other: &RVector<V>,
        f: impl Fn(T, V) -> U + 'static,
    ) -> Result<RVector<U>, SexpError> {
        let len = match (self.len(), other.len()) {
            (1, n) | (n, 1) => n,
            (n, m) if n == m => n,
            (n, m) => {
                return Err(
                    format!("zip_map requires equal lengths or a scalar, got {n} and {m}").into(),
                );
            }
        };
        let left_scalar = self.len() == 1;
        let right_scalar = other.len() == 1;
        // Both R inputs are rooted. Keep their pair in one ordinary list so
        // GC and mutable-borrow preflight see both edges, including shared DAGs.
        let pair = unsafe {
            OwnedProtect::new(crate::unwind_protect::call_r_callback(|| {
                SEXP::alloc_list(2)
            })?)
        };
        pair.get().set_vector_elt(0, self.as_sexp());
        pair.get().set_vector_elt(1, other.as_sexp());
        let fill = move |pair: SEXP, start: usize, dst: &mut [U::Slot]| {
            let x = Source(pair.vector_elt(0));
            let y = Source(pair.vector_elt(1));
            if dst.len() == 1 {
                dst[0] = U::encode(f(
                    x.one(if left_scalar { 0 } else { start }),
                    y.one(if right_scalar { 0 } else { start }),
                ));
            } else if left_scalar {
                let a = x.one(0);
                y.apply::<V, U>(start, dst, |b| f(a, b));
            } else if right_scalar {
                let b = y.one(0);
                x.apply::<T, U>(start, dst, |a| f(a, b));
            } else {
                let mut lhs = [T::Raw::R_NA; BLOCK];
                let mut rhs = [V::Raw::R_NA; BLOCK];
                for (chunk, out) in dst.chunks_mut(BLOCK).enumerate() {
                    let offset = start + chunk * BLOCK;
                    x.read_block::<T>(offset, &mut lhs[..out.len()]);
                    y.read_block::<V>(offset, &mut rhs[..out.len()]);
                    let mut errors = ElementErrors::default();
                    for (i, slot) in out.iter_mut().enumerate() {
                        match (T::decode(lhs[i]), V::decode(rhs[i])) {
                            (Ok(a), Ok(b)) => *slot = U::encode(f(a, b)),
                            (a, b) => {
                                for e in [a.err(), b.err()].into_iter().flatten() {
                                    errors.push(offset + i, e);
                                }
                            }
                        }
                    }
                    errors
                        .into_result((), "element")
                        .unwrap_or_else(|e| panic!("{e}"));
                }
            }
        };
        // SAFETY: pair stays rooted until the sidecar adopts it; the private
        // fill only accesses the two fixed, typed entries above.
        Ok(unsafe { U::mapped(pair.get(), len, fill) })
    }
}

/// Elements accepted by [`RVector::map`] and [`RVector::zip_map`]: native
/// slots (including transparent newtypes), `bool`, `Option<i32>`, `Option<f64>`,
/// `Option<Rcomplex>`, `Option<RLogical>` and `Option<bool>`.
pub trait MapInput: RVectorElement + Input {}
impl<T: RVectorElement + Input> MapInput for T {}

// A reader interprets slots, never an R buffer as an array of Rust Options.
pub trait Input: Copy {
    type Raw: RNativeType;
    fn decode(slot: Self::Raw) -> Result<Self, SexpError>;

    /// # Safety
    /// The source is rooted, checked for Self and the range was admitted.
    /// The private destination holds at most BLOCK elements.
    unsafe fn fill(source: SEXP, start: usize, dst: &mut [Self::Raw]) -> Result<(), SexpError> {
        unsafe { copy_range(source, start, dst.as_mut_ptr(), dst.len()) }
    }
}

impl<T: RNativeType> Input for T {
    type Raw = T;
    #[inline]
    fn decode(slot: T) -> Result<Self, SexpError> {
        Ok(slot)
    }
}

/// Results of [`RVector::map`] and [`RVector::zip_map`]: the five native
/// types, `bool` and the nullable types accepted by [`MapInput`].
pub trait MapOutput: MapInput + Family {}

// Not re-exported. In particular, shape attachment relies on every output
// family creating a fresh, unpublished ALTREP, never an alias of an input.
pub trait Family: Sized {
    type Slot: RNativeType;
    fn encode(value: Self) -> Self::Slot;
    /// # Safety
    /// `source` is rooted through construction. The fill closure may access
    /// it only while the bridge holds the owner and only at admitted indices.
    unsafe fn mapped(
        source: SEXP,
        len: usize,
        fill: impl Fn(SEXP, usize, &mut [Self::Slot]) + 'static,
    ) -> RVector<Self>;
}

// Sidecar access uses TryFromSexp. The ordinary SEXP conversion forces an
// ALTREP buffer, whereas this internal slot is already typed by the map's
// constructor and rooted by the reader. Never return it to package code.
#[derive(Clone)]
pub(super) struct Source(pub(super) SEXP);

impl Source {
    pub(super) fn one<T: MapInput>(&self, i: usize) -> T {
        let x = self.0;
        let read = || {
            assert!(i < x.len(), "vector shortened after admission");
            // SAFETY: the source is checked at admission and rooted by the reader.
            unsafe { T::read(x, isize::try_from(i).expect("index below XLENGTH")) }
        };
        if x.is_altrep() {
            // SAFETY: the reader roots x; the callback holds no Rust resources.
            unsafe { crate::unwind_protect::call_r_callback(read) }
                .unwrap_or_else(|e| panic!("{e}"))
        } else {
            read()
        }
        .unwrap_or_else(|e| panic!("element {}: {e}", i + 1))
    }

    // Resolve the producer on each read. A writable pointer obtained even
    // *after* composition makes that layer's R buffer authoritative. Never
    // assume matching SEXPTYPE implies a compatible Rust slot (newtypes).
    pub(super) fn with_fill<S: RNativeType>(&self, visit: impl FnOnce(SEXP, &Fill<S>)) -> bool {
        // SAFETY: the enclosing reader roots the intermediate and the call
        // stays inside its checked borrow, including reentrant callbacks.
        unsafe {
            with_map(self.0, |source, producer| {
                let Some(fill) = producer.downcast_ref::<Rc<Fill<S>>>() else {
                    return false;
                };
                visit(source, fill.as_ref());
                true
            })
        }
        .unwrap_or(false)
    }

    pub(super) fn read_block<T: MapInput>(&self, start: usize, dst: &mut [T::Raw]) {
        if !self.with_fill(|input, fill| fill(input, start, dst)) {
            // SAFETY: the owner roots and types the source. Read only the
            // requested range and never borrow R storage across user code.
            unsafe { T::fill(self.0, start, dst) }.unwrap_or_else(|e| panic!("{e}"));
        }
    }

    fn apply<T: MapInput, U: MapOutput>(
        &self,
        start: usize,
        dst: &mut [U::Slot],
        f: impl Fn(T) -> U,
    ) {
        // A matching producer writes the exact intermediate R slots straight
        // into our destination. Decode them in place: a native NA, e.g., must
        // become None when the next map reads it as an optional element.
        let same = TypeId::of::<T::Raw>() == TypeId::of::<U::Slot>();
        let mut errors = ElementErrors::default();
        let mut transform = |i, raw, slot: &mut U::Slot| match T::decode(raw) {
            Ok(v) => *slot = U::encode(f(v)),
            Err(e) => errors.push(start + i, e),
        };
        if same && self.with_fill(|input, fill| fill(input, start, dst)) {
            for (i, slot) in dst.iter_mut().enumerate() {
                // Monomorphization folds the exact-type check. No bit casts
                // between same-sized but differently interpreted R types.
                let raw = *(&*slot as &dyn Any).downcast_ref::<T::Raw>().unwrap();
                transform(i, raw, slot);
            }
        } else if dst.len() == 1 {
            dst[0] = U::encode(f(self.one(start)));
        } else {
            let mut raw = [T::Raw::R_NA; BLOCK];
            for (chunk, out) in dst.chunks_mut(BLOCK).enumerate() {
                let offset = chunk * BLOCK;
                let input = &mut raw[..out.len()];
                // Matching slots already tried the producer above. A type
                // change can still fill a bounded input block directly.
                if same {
                    // SAFETY: rooted, admitted source; private bounded block.
                    unsafe { T::fill(self.0, start + offset, input) }
                        .unwrap_or_else(|e| panic!("{e}"));
                } else {
                    self.read_block::<T>(start + offset, input);
                }
                for (i, (&value, slot)) in input.iter().zip(out).enumerate() {
                    transform(offset + i, value, slot);
                }
            }
        }
        errors
            .into_result((), "element")
            .unwrap_or_else(|e| panic!("{e}"));
    }
}

impl IntoR for Source {
    type Error = std::convert::Infallible;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        Ok(self.0)
    }
}

impl crate::TryFromSexp for Source {
    type Error = std::convert::Infallible;
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, Self::Error> {
        Ok(Self(x))
    }
}

pub(super) type Fill<U> = dyn Fn(SEXP, usize, &mut [U]);

macro_rules! mapped {
    ($($class:ident, $reader:ident, $derive:ident, $data:ident, $out:ty, $elt:ty, $slot:ty, $($result:ty => $encode:expr),+;)+) => {
        // A map reads its source only until it has a cache. Borrow preflight
        // and fused evaluation must follow exactly the same edges.
        // SAFETY: the caller roots x throughout the visit and while using
        // any returned sidecar. Never retain a reference to the producer.
        pub(crate) unsafe fn with_map<R>(x: SEXP, visit: impl FnOnce(SEXP, &dyn Any) -> R) -> Option<R> {
            if !x.is_altrep() { return None; }
            $(
                if x.type_of() == <$out as RNativeType>::SEXP_TYPE
                    && unsafe { $class::get_or_init_class().inherits(x) }
                    && unsafe { x.altrep_data2_raw_unchecked() }.is_nil()
                {
                    // SAFETY: class identity establishes the private owner
                    // type. Rooting it can run finalizers; recheck the cache.
                    return unsafe { $class::with_reader(x, |view| {
                        if !x.altrep_data2_raw_unchecked().is_nil() { return None; }
                        Some(visit($class::source(&view.owner).0, &view.owner.fill))
                    }) };
                }
            )+
            None
        }
        $(
        #[derive(Clone, miniextendr_macros::$derive)]
        #[altrep(reader = $reader, duplicate = "clone")]
        struct $class {
            #[r_data(ref)]
            source: Sidecar<Source>,
            len: usize,
            fill: Rc<Fill<$out>>,
        }

        impl AltrepLen for $reader<'_> {
            fn altrep_len(&self) -> usize {
                self.owner.len
            }
        }

        impl $data for $reader<'_> {
            fn elt(&self, i: usize) -> $elt {
                let mut value = [<$out as RNativeType>::R_NA];
                (self.owner.fill)($class::source(&self.owner).0, i, &mut value);
                <$elt>::from(value[0])
            }
            fn get_region(&self, start: usize, len: usize, buf: &mut [$slot]) -> usize {
                let n = len.min(buf.len()).min(self.owner.len.saturating_sub(start));
                if n != 0 {
                    // The logical ABI takes i32, while map slots use its
                    // repr(transparent) RLogical wrapper (all bits valid).
                    // All other families use identical types on both sides.
                    let slots = unsafe { std::slice::from_raw_parts_mut(buf.as_mut_ptr().cast::<$out>(), n) };
                    (self.owner.fill)($class::source(&self.owner).0, start, slots);
                }
                n
            }
        }

        $(
        impl MapOutput for $result {}
        impl Family for $result {
            type Slot = $out;
            fn encode(value: Self) -> $out { ($encode)(value) }
            unsafe fn mapped(source: SEXP, len: usize, fill: impl Fn(SEXP, usize, &mut [$out]) + 'static) -> RVector<Self> {
                let mapped = $class {
                    source: Sidecar::new(Source(source)),
                    len,
                    fill: Rc::new(fill),
                };
                // SAFETY: the family fixes the slot type and length never changes.
                unsafe { RVector::from_storage(mapped.into_sexp(), len) }
            }
        }
        )+
        )+
    };
}

mapped! {
    MappedInteger, IntegerReader, AltrepInteger, AltIntegerData, i32, i32, i32,
        i32 => std::convert::identity;
    MappedReal, RealReader, AltrepReal, AltRealData, f64, f64, f64,
        f64 => std::convert::identity,
        Option<f64> => |v: Option<f64>| v.unwrap_or(f64::R_NA),
        // The class is fixed before the first read. Do not scan or replay f
        // to decide whether a present minimum will collide with NA_INTEGER.
        Option<i32> => |v: Option<i32>| v.map_or(f64::R_NA, f64::from);
    MappedRaw, RawReader, AltrepRaw, AltRawData, u8, u8, u8,
        u8 => std::convert::identity;
    MappedComplex, ComplexReader, AltrepComplex, AltComplexData, Rcomplex, Rcomplex, Rcomplex,
        Rcomplex => std::convert::identity,
        Option<Rcomplex> => |v: Option<Rcomplex>| v.unwrap_or(Rcomplex::R_NA);
    MappedLogical, LogicalReader, AltrepLogical, AltLogicalData, RLogical, Logical, i32,
        RLogical => std::convert::identity,
        bool => RLogical::from,
        Option<RLogical> => |v: Option<RLogical>| v.unwrap_or(RLogical::NA),
        Option<bool> => |v: Option<bool>| v.map_or(RLogical::NA, RLogical::from);
}
