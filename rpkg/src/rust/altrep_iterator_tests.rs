//! R vectors over any Rust iterator: `AltrepIteratorExt` picks the data
//! adaptor from the item type, and `WindowedIterRealData` keeps only the
//! elements around the last one read.

use miniextendr_api::altrep_data::{AltIntegerData, AltRealData, AltrepLen, WindowedIterRealData};
use miniextendr_api::{AltrepIteratorExt, AltrepIteratorItem, miniextendr};

// region: AltrepIteratorExt over an iterator of unknown length

type Integers = Box<dyn Iterator<Item = i32>>;

/// Prime numbers, found as R reads them.
#[derive(miniextendr_api::AltrepInteger)]
#[altrep(class = "IteratorPrimes", manual)]
pub struct IteratorPrimes {
    inner: <i32 as AltrepIteratorItem>::Data<Integers>,
}

impl AltrepLen for IteratorPrimes {
    fn altrep_len(&self) -> usize {
        self.inner.altrep_len()
    }
}

impl AltIntegerData for IteratorPrimes {
    fn elt(&self, i: usize) -> i32 {
        self.inner.elt(i)
    }

    fn as_slice(&self) -> Option<&[i32]> {
        self.inner.as_slice()
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [i32]) -> usize {
        self.inner.get_region(start, len, buf)
    }
}

/// The first `n` primes, from an endless iterator.
/// @param n Number of primes.
#[miniextendr]
pub fn iterator_primes(n: usize) -> IteratorPrimes {
    let primes: Integers =
        Box::new((2..).filter(|k| (2..).take_while(|d| d * d <= *k).all(|d| k % d != 0)));
    IteratorPrimes {
        inner: primes.into_altrep_data(n),
    }
}

// endregion

// region: WindowedIterRealData

/// Square roots, of which only the last few stay in memory.
#[derive(miniextendr_api::AltrepReal)]
#[altrep(class = "WindowedRoots", manual)]
pub struct WindowedRoots {
    inner: WindowedIterRealData<Box<dyn Iterator<Item = f64>>>,
}

impl AltrepLen for WindowedRoots {
    fn altrep_len(&self) -> usize {
        self.inner.altrep_len()
    }
}

impl AltRealData for WindowedRoots {
    fn elt(&self, i: usize) -> f64 {
        self.inner.elt(i)
    }

    fn as_slice(&self) -> Option<&[f64]> {
        self.inner.as_slice()
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [f64]) -> usize {
        self.inner.get_region(start, len, buf)
    }
}

/// Square roots of `1..=n`, readable from front to back.
/// @param n Length of the vector.
/// @param window Number of elements kept.
#[miniextendr]
pub fn windowed_roots(n: u32, window: usize) -> WindowedRoots {
    let roots: Box<dyn Iterator<Item = f64>> = Box::new((1..=n).map(|i| f64::from(i).sqrt()));
    WindowedRoots {
        inner: WindowedIterRealData::from_iter(roots, n as usize, window),
    }
}

// endregion
