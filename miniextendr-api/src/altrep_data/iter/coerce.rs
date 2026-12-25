//! Iterator-backed ALTREP data adaptors with coercion support.
//!
//! Provides `IterIntCoerceData`, `IterRealCoerceData`, and `IterIntFromBoolData`
//! for iterators that produce values coercible to the target R type, plus the
//! string/complex adaptors (`IterStringData`, `IterComplexData`).
//!
//! See the iterator-adaptor section in the [`altrep_data`](crate::altrep_data)
//! module docs for how to expose
//! these adaptors to R (wrap in a `#[derive(Altrep*)]` + `#[altrep(manual)]`
//! struct).

use super::IterState;
use super::macros::define_iter_data;
use crate::altrep_data::{AltComplexData, AltIntegerData, AltRealData, AltStringData, AltrepLen};

/// Iterator-backed integer vector data adaptor with coercion from any integer-like type.
///
/// Wraps an iterator producing values that coerce to `i32` (e.g., `u16`, `i8`, etc.)
/// and implements the data-level traits ([`AltrepLen`] + [`AltIntegerData`]).
/// To expose it to R, wrap it in a `#[derive(AltrepInteger)]` +
/// `#[altrep(manual)]` struct (see the iterator module documentation).
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::altrep_data::IterIntCoerceData;
///
/// // Create from an iterator of u16 values
/// let iter = (0..10u16).map(|x| x * 100);
/// let data = IterIntCoerceData::from_iter(iter, 10);
/// // Values are coerced from u16 to i32 when accessed
/// ```
pub struct IterIntCoerceData<I, T>
where
    I: Iterator<Item = T>,
    T: crate::coerce::Coerce<i32> + Copy,
{
    state: IterState<I, T>,
}

impl<I, T> IterIntCoerceData<I, T>
where
    I: Iterator<Item = T>,
    T: crate::coerce::Coerce<i32> + Copy,
{
    /// Create from an iterator with explicit length.
    pub fn from_iter(iter: I, len: usize) -> Self {
        Self {
            state: IterState::new(iter, len),
        }
    }
}

impl<I, T> IterIntCoerceData<I, T>
where
    I: ExactSizeIterator<Item = T>,
    T: crate::coerce::Coerce<i32> + Copy,
{
    /// Create from an ExactSizeIterator (length auto-detected).
    pub fn from_exact_iter(iter: I) -> Self {
        Self {
            state: IterState::from_exact_size(iter),
        }
    }
}

impl<I, T> AltrepLen for IterIntCoerceData<I, T>
where
    I: Iterator<Item = T>,
    T: crate::coerce::Coerce<i32> + Copy,
{
    fn altrep_len(&self) -> usize {
        self.state.len()
    }
}

impl<I, T> AltIntegerData for IterIntCoerceData<I, T>
where
    I: Iterator<Item = T>,
    T: crate::coerce::Coerce<i32> + Copy,
{
    fn elt(&self, i: usize) -> i32 {
        self.state
            .get_element(i)
            .map(|val| val.coerce())
            .unwrap_or(crate::altrep_traits::NA_INTEGER)
    }
}

/// Iterator-backed real vector data adaptor with coercion from any float-like type.
///
/// Wraps an iterator producing values that coerce to `f64` (e.g., `f32`, integer types).
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::altrep_data::IterRealCoerceData;
///
/// // Create from an iterator of f32 values
/// let iter = (0..5).map(|x| x as f32 * 1.5);
/// let data = IterRealCoerceData::from_iter(iter, 5);
/// // Values are coerced from f32 to f64 when accessed
/// ```
pub struct IterRealCoerceData<I, T>
where
    I: Iterator<Item = T>,
    T: crate::coerce::Coerce<f64> + Copy,
{
    state: IterState<I, T>,
}

impl<I, T> IterRealCoerceData<I, T>
where
    I: Iterator<Item = T>,
    T: crate::coerce::Coerce<f64> + Copy,
{
    /// Create from an iterator with explicit length.
    pub fn from_iter(iter: I, len: usize) -> Self {
        Self {
            state: IterState::new(iter, len),
        }
    }
}

impl<I, T> IterRealCoerceData<I, T>
where
    I: ExactSizeIterator<Item = T>,
    T: crate::coerce::Coerce<f64> + Copy,
{
    /// Create from an ExactSizeIterator (length auto-detected).
    pub fn from_exact_iter(iter: I) -> Self {
        Self {
            state: IterState::from_exact_size(iter),
        }
    }
}

impl<I, T> AltrepLen for IterRealCoerceData<I, T>
where
    I: Iterator<Item = T>,
    T: crate::coerce::Coerce<f64> + Copy,
{
    fn altrep_len(&self) -> usize {
        self.state.len()
    }
}

impl<I, T> AltRealData for IterRealCoerceData<I, T>
where
    I: Iterator<Item = T>,
    T: crate::coerce::Coerce<f64> + Copy,
{
    fn elt(&self, i: usize) -> f64 {
        self.state
            .get_element(i)
            .map(|val| val.coerce())
            .unwrap_or(crate::altrep_traits::NA_REAL)
    }
}

define_iter_data! {
/// Iterator-backed integer vector data adaptor with coercion from bool.
///
/// Wraps an iterator producing `bool` values that coerce to `i32`.
/// Useful for converting boolean iterators to integer vectors.
IterIntFromBoolData, bool
}

impl<I> AltIntegerData for IterIntFromBoolData<I>
where
    I: Iterator<Item = bool>,
{
    fn elt(&self, i: usize) -> i32 {
        use crate::coerce::Coerce;
        self.state
            .get_element(i)
            .map(|val| val.coerce())
            .unwrap_or(crate::altrep_traits::NA_INTEGER)
    }

    fn get_region(&self, start: usize, len: usize, out: &mut [i32]) -> usize {
        self.state.get_region(start, len, out, i32::from)
    }
}

/// Iterator-backed character data. Reading `i` generates through `i` only.
/// Cached strings stay at stable addresses while later reads extend the prefix.
/// For a registered R vector use [`crate::RVector::lazy`] directly.
///
/// ```
/// use miniextendr_api::altrep_data::{AltStringData, IterStringData};
/// let data = IterStringData::from_iter((0..).map(|i| i.to_string()), 100);
/// let first = data.elt(0).unwrap();
/// assert_eq!(data.elt(80), Some("80"));
/// assert_eq!(first, "0");
/// ```
#[derive(Clone)]
pub struct IterStringData<I: Iterator<Item = String>> {
    len: usize,
    source: Strings<I>,
}

// Only a growing prefix needs stable pages. Deserialization already owns
// every string in a contiguous buffer that will never have to grow.
#[derive(Clone)]
enum Strings<I> {
    Complete(Vec<String>),
    Growing {
        iter: std::cell::RefCell<Option<I>>,
        filled: std::cell::Cell<usize>,
        pages: Box<[std::cell::OnceCell<StringPage>]>,
    },
}

type StringPage = Box<[std::cell::OnceCell<String>]>;

impl<I: Iterator<Item = String>> IterStringData<I> {
    /// Cache at most `len` items. Does not advance `iter`.
    pub fn from_iter(iter: I, len: usize) -> Self {
        Self {
            len,
            source: Strings::Growing {
                iter: std::cell::RefCell::new(Some(iter)),
                filled: std::cell::Cell::new(0),
                pages: (0..usize::BITS - len.leading_zeros())
                    .map(|_| std::cell::OnceCell::new())
                    .collect(),
            },
        }
    }

    fn read(&self, i: usize) -> Result<&str, usize> {
        let (iter, filled, pages) = match &self.source {
            Strings::Complete(values) => return Ok(&values[i]),
            Strings::Growing {
                iter,
                filled,
                pages,
            } => (iter, filled, pages),
        };
        // One-based indices [1], [2..4), [4..8), ... share a page. Growth
        // never moves a previous page, so earlier borrows stay valid.
        let slot = |index: usize| {
            let n = index + 1;
            let page = usize::try_from(n.ilog2()).unwrap();
            let base = 1usize << page;
            let cells = pages[page].get_or_init(|| {
                let count = base.min(self.len - (base - 1));
                (0..count).map(|_| std::cell::OnceCell::new()).collect()
            });
            &cells[n - base]
        };
        let start = filled.get();
        if start <= i {
            // Taking ownership also prevents retry after a panic or early None.
            let mut source = iter.take().ok_or(start)?;
            for k in start..=i {
                let value = source.next().ok_or(k)?;
                slot(k).set(value).unwrap();
                filled.set(k + 1);
            }
            if i + 1 < self.len {
                iter.replace(Some(source));
            }
        }
        Ok(slot(i).get().unwrap())
    }
}

impl<I: ExactSizeIterator<Item = String>> IterStringData<I> {
    /// Use the remaining length of an exact-size source.
    pub fn from_exact_iter(iter: I) -> Self {
        let len = iter.len();
        Self::from_iter(iter, len)
    }
}

impl<I: Iterator<Item = String>> AltrepLen for IterStringData<I> {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl<I: Iterator<Item = String>> AltStringData for IterStringData<I> {
    fn elt(&self, i: usize) -> Option<&str> {
        if i >= self.len {
            return None;
        }
        Some(self.read(i).unwrap_or_else(|missing| {
            panic!(
                "ALTREP iterator ended before element {} of its declared length {}",
                missing + 1,
                self.len
            )
        }))
    }
}

impl<I: Iterator<Item = String>> crate::altrep_data::AltrepSerialize for IterStringData<I> {
    fn serialized_state(&self) -> crate::SEXP {
        // A short iterator must decline serialization before allocating R's
        // destination. Once complete each lookup just lends the cached bytes.
        if self.len != 0 && self.read(self.len - 1).is_err() {
            return crate::SEXP::null();
        }
        crate::into_r::str_iter_to_strsxp((0..self.len).map(|i| self.read(i).unwrap()))
    }
    fn unserialize(state: crate::SEXP) -> Option<Self> {
        let values = <Vec<String> as crate::TryFromSexp>::try_from_sexp(state).ok()?;
        Some(Self {
            len: values.len(),
            source: Strings::Complete(values),
        })
    }
}

define_iter_data! {
/// Iterator-backed complex number vector data adaptor.
///
/// Wraps an iterator producing `Rcomplex` values and implements the data-level
/// traits ([`AltrepLen`] + [`AltComplexData`]) for backing an ALTREP complex
/// vector. To expose it to R, wrap it in a `#[derive(AltrepComplex)]` +
/// `#[altrep(manual)]` struct (see the iterator module documentation).
///
/// # Example
///
/// ```ignore
/// use miniextendr_api::altrep_data::IterComplexData;
/// use miniextendr_api::Rcomplex;
///
/// let iter = (0..5).map(|x| Rcomplex { r: x as f64, i: (x * 2) as f64 });
/// let data = IterComplexData::from_iter(iter, 5);
/// ```
IterComplexData, crate::Rcomplex
}

impl<I> AltComplexData for IterComplexData<I>
where
    I: Iterator<Item = crate::Rcomplex>,
{
    fn elt(&self, i: usize) -> crate::Rcomplex {
        self.state
            .get_element(i)
            .unwrap_or(<crate::Rcomplex as crate::RNativeType>::R_NA)
    }

    fn as_slice(&self) -> Option<&[crate::Rcomplex]> {
        self.state.as_materialized()
    }

    fn get_region(&self, start: usize, len: usize, out: &mut [crate::Rcomplex]) -> usize {
        self.state
            .get_region(start, len, out, std::convert::identity)
    }
}
