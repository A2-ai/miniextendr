//! One ALTREP class per output family. The function is erased once at construction,
//! not per element, and never holds the input root: R traces the source sidecar.
use super::{BLOCK, RVector, RVectorElement, copy_range};
use crate::altrep::RegisterAltrep;
use crate::altrep_data::AltrepRead;
use crate::altrep_data::{
    AltComplexData, AltIntegerData, AltLogicalData, AltRawData, AltRealData, AltrepLen, Logical,
};
use crate::externalptr::Sidecar;
use crate::{IntoR, OwnedProtect, RLogical, RNativeType, Rcomplex, SEXP, SexpError, SexpExt};
use std::rc::Rc;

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
                let mut slots = dst.iter_mut();
                Source(x).visit::<T>(start, slots.len(), |_, block| {
                    for (&value, slot) in block.iter().zip(&mut slots) {
                        *slot = U::encode(f(value));
                    }
                });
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
                y.visit::<V>(start, dst.len(), |offset, block| {
                    for (&b, slot) in block.iter().zip(&mut dst[offset..]) {
                        *slot = U::encode(f(a, b));
                    }
                });
            } else if right_scalar {
                let b = y.one(0);
                x.visit::<T>(start, dst.len(), |offset, block| {
                    for (&a, slot) in block.iter().zip(&mut dst[offset..]) {
                        *slot = U::encode(f(a, b));
                    }
                });
            } else {
                let mut rhs = [V::EMPTY; BLOCK];
                x.visit::<T>(start, dst.len(), |offset, block| {
                    // SAFETY: both sources have the admitted length. The
                    // first visit bounds each chunk by BLOCK; rhs is private.
                    unsafe { V::fill(y.0, start + offset, &mut rhs[..block.len()]) }
                        .unwrap_or_else(|e| panic!("{e}"));
                    for ((&a, &b), slot) in block.iter().zip(&rhs).zip(&mut dst[offset..]) {
                        *slot = U::encode(f(a, b));
                    }
                });
            }
        };
        // SAFETY: pair stays rooted until the sidecar adopts it; the private
        // fill only accesses the two fixed, typed entries above.
        Ok(unsafe { U::mapped(pair.get(), len, fill) })
    }
}

/// Elements accepted by [`RVector::map`] and [`RVector::zip_map`]: native
/// slots (including transparent newtypes), `Option<i32>`, `Option<f64>`,
/// `Option<Rcomplex>`, `Option<RLogical>` and `Option<bool>`.
pub trait MapInput: RVectorElement + Input {}
impl<T: RVectorElement + Input> MapInput for T {}

// A reader interprets slots, never an R buffer as an array of Rust Options.
pub trait Input: Copy {
    const EMPTY: Self;
    /// # Safety
    /// The source is rooted, checked for Self and the range was admitted.
    /// The private destination holds at most BLOCK elements.
    unsafe fn fill(source: SEXP, start: usize, dst: &mut [Self]) -> Result<(), SexpError>;
}

impl<T: RNativeType> Input for T {
    const EMPTY: Self = T::R_NA;
    unsafe fn fill(source: SEXP, start: usize, dst: &mut [Self]) -> Result<(), SexpError> {
        unsafe { copy_range(source, start, dst.as_mut_ptr(), dst.len()) }
    }
}

/// Results of [`RVector::map`] and [`RVector::zip_map`]: the five native
/// types and the nullable types accepted by [`MapInput`].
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
struct Source(SEXP);

impl Source {
    fn one<T: MapInput>(&self, i: usize) -> T {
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

    fn visit<T: MapInput>(&self, start: usize, n: usize, mut visit: impl FnMut(usize, &[T])) {
        if n == 1 {
            visit(0, &[self.one(start)]);
            return;
        }
        let mut slots = [T::EMPTY; BLOCK];
        for offset in (0..n).step_by(BLOCK) {
            let block = &mut slots[..BLOCK.min(n - offset)];
            // SAFETY: the owner roots and types the source. Only read the
            // requested range and never hold a pointer to R storage across f.
            unsafe { T::fill(self.0, start + offset, block) }.unwrap_or_else(|e| panic!("{e}"));
            visit(offset, block);
        }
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

type Fill<U> = dyn Fn(SEXP, usize, &mut [U]);

macro_rules! mapped {
    ($($class:ident, $reader:ident, $derive:ident, $data:ident, $out:ty, $elt:ty, $slot:ty, $($result:ty => $encode:expr),+;)+) => {
        /// The dependency of an unmaterialized map for mutable-slice preflight.
        /// The caller roots `x` and must keep it rooted through the walk.
        pub(crate) unsafe fn map_source(x: SEXP) -> Option<SEXP> {
            if !x.is_altrep() { return None; }
            $(
                // Check the class before interpreting either private slot. A
                // materialized map reads only its own buffer, already checked.
                if x.type_of() == <$out as RNativeType>::SEXP_TYPE
                    && unsafe { $class::get_or_init_class().inherits(x) }
                    && unsafe { x.altrep_data2_raw_unchecked() }.is_nil()
                {
                    return Some(unsafe { $class::with_reader(x, |view| $class::source(&view.owner).0) });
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
            fill: Rc<Fill<$slot>>,
        }

        impl AltrepLen for $reader<'_> {
            fn altrep_len(&self) -> usize {
                self.owner.len
            }
        }

        impl $data for $reader<'_> {
            fn elt(&self, i: usize) -> $elt {
                let mut value = [<$slot as RNativeType>::R_NA];
                (self.owner.fill)($class::source(&self.owner).0, i, &mut value);
                <$elt>::from(value[0])
            }
            fn get_region(&self, start: usize, len: usize, buf: &mut [$slot]) -> usize {
                let n = len.min(buf.len()).min(self.owner.len.saturating_sub(start));
                if n != 0 {
                    (self.owner.fill)($class::source(&self.owner).0, start, &mut buf[..n]);
                }
                n
            }
        }

        $(
        impl MapOutput for $result {}
        impl Family for $result {
            type Slot = $slot;
            fn encode(value: Self) -> $slot { ($encode)(value) }
            unsafe fn mapped(source: SEXP, len: usize, fill: impl Fn(SEXP, usize, &mut [$slot]) + 'static) -> RVector<Self> {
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
        RLogical => RLogical::to_i32,
        Option<RLogical> => |v: Option<RLogical>| v.unwrap_or(RLogical::NA).to_i32(),
        Option<bool> => |v: Option<bool>| v.map_or(RLogical::NA, RLogical::from).to_i32();
}
