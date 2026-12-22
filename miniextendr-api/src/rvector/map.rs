//! One ALTREP class per output family. The function is erased once at construction,
//! not per element, and never holds the input root: R traces the source sidecar.
use super::{RVector, RVectorElement, for_each_block};
use crate::altrep::RegisterAltrep;
use crate::altrep_data::AltrepRead;
use crate::altrep_data::{
    AltComplexData, AltIntegerData, AltLogicalData, AltRawData, AltRealData, AltrepLen, Logical,
};
use crate::externalptr::Sidecar;
use crate::{IntoR, RLogical, RNativeType, Rcomplex, SEXP, SexpExt};
use std::rc::Rc;

impl<T: RNativeType + RVectorElement> RVector<T> {
    /// Lazily transform native elements. No input values are read here.
    ///
    /// `f` must be deterministic: R may request indices repeatedly, in any
    /// order, and cache the result. It receives native values, including R's
    /// missing sentinels. The result is a plain, unnamed ALTREP vector.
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
        U::mapped(self, f)
    }
}

/// The five native output types of [`RVector::map`].
pub trait MapOutput: RNativeType + RVectorElement {
    #[doc(hidden)]
    fn mapped<T: RNativeType + RVectorElement>(
        source: &RVector<T>,
        f: impl Fn(T) -> Self + 'static,
    ) -> RVector<Self>;
}

// Sidecar access uses TryFromSexp. The ordinary SEXP conversion forces an
// ALTREP buffer, whereas this internal slot is already typed by the map's
// constructor and rooted by the reader. Never return it to package code.
#[derive(Clone)]
struct Source(SEXP);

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
    ($($class:ident, $reader:ident, $derive:ident, $data:ident, $out:ty, $elt:ty, $slot:ty, $encode:expr;)+) => {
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

        impl MapOutput for $out {
            fn mapped<T: RNativeType + RVectorElement>(
                source: &RVector<T>,
                f: impl Fn(T) -> Self + 'static,
            ) -> RVector<Self> {
                let len = source.len();
                let mapped = $class {
                    source: Sidecar::new(Source(source.as_sexp())),
                    len,
                    fill: Rc::new(move |x, start, dst| {
                        if dst.len() == 1 {
                            let read = || {
                                assert!(start < x.len(), "vector shortened after admission");
                                T::elt(x, isize::try_from(start).expect("index below XLENGTH"))
                            };
                            // As for RVector::get, a foreign provider may signal
                            // through R. The sidecar roots x across both calls.
                            let value = if x.is_altrep() {
                                unsafe { crate::unwind_protect::call_r_callback(read) }
                                    .unwrap_or_else(|e| panic!("{e}"))
                            } else { read() };
                            dst[0] = ($encode)(f(value));
                            return;
                        }
                        let end = start + dst.len();
                        let mut slots = dst.iter_mut();
                        // The sidecar keeps the typed input alive for the entire read.
                        for_each_block::<T>(x, start..end, |block| {
                            for (&value, slot) in block.iter().zip(&mut slots) {
                                *slot = ($encode)(f(value));
                            }
                            Ok(())
                        })
                        .unwrap_or_else(|e| panic!("{e}"));
                    }),
                };
                // SAFETY: the family fixes the slot type and length never changes.
                unsafe { RVector::from_storage(mapped.into_sexp(), len) }
            }
        }
        )+
    };
}

mapped! {
    MappedInteger, IntegerReader, AltrepInteger, AltIntegerData, i32, i32, i32, std::convert::identity;
    MappedReal, RealReader, AltrepReal, AltRealData, f64, f64, f64, std::convert::identity;
    MappedRaw, RawReader, AltrepRaw, AltRawData, u8, u8, u8, std::convert::identity;
    MappedComplex, ComplexReader, AltrepComplex, AltComplexData, Rcomplex, Rcomplex, Rcomplex, std::convert::identity;
    MappedLogical, LogicalReader, AltrepLogical, AltLogicalData, RLogical, Logical, i32, RLogical::to_i32;
}
