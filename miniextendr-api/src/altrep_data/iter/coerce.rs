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
    iter: std::cell::RefCell<Option<I>>,
    len: usize,
    filled: std::cell::Cell<usize>,
    pages: Box<[std::cell::OnceCell<StringPage>]>,
}

type StringPage = Box<[std::cell::OnceCell<String>]>;

impl<I: Iterator<Item = String>> IterStringData<I> {
    /// Cache at most `len` items. Does not advance `iter`.
    pub fn from_iter(iter: I, len: usize) -> Self {
        Self::new(Some(iter), len)
    }

    fn new(iter: Option<I>, len: usize) -> Self {
        Self {
            iter: std::cell::RefCell::new(iter),
            len,
            filled: std::cell::Cell::new(0),
            pages: (0..usize::BITS - len.leading_zeros())
                .map(|_| std::cell::OnceCell::new())
                .collect(),
        }
    }

    // One-based indices [1], [2..4), [4..8), ... share a page. Growth never
    // moves a previous page, so no RefCell guard or unsafe lifetime is needed.
    fn slot(&self, i: usize) -> &std::cell::OnceCell<String> {
        let n = i + 1;
        let page = usize::try_from(n.ilog2()).unwrap();
        let base = 1usize << page;
        let cells = self.pages[page].get_or_init(|| {
            let count = base.min(self.len - (base - 1));
            (0..count).map(|_| std::cell::OnceCell::new()).collect()
        });
        &cells[n - base]
    }

    fn read(&self, i: usize) -> Option<&str> {
        let start = self.filled.get();
        if start <= i {
            // Taking ownership also prevents retry after a panic or early None.
            let mut source = self.iter.take()?;
            for k in start..=i {
                self.slot(k).set(source.next()?).unwrap();
                self.filled.set(k + 1);
            }
            if i + 1 < self.len {
                self.iter.replace(Some(source));
            }
        }
        self.slot(i).get().map(String::as_str)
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
        Some(self.read(i).unwrap_or_else(|| {
            panic!(
                "ALTREP iterator ended before element {} of its declared length {}",
                self.filled.get() + 1,
                self.len
            )
        }))
    }
}

impl<I: Iterator<Item = String>> crate::altrep_data::AltrepSerialize for IterStringData<I> {
    fn serialized_state(&self) -> crate::SEXP {
        let values = (0..self.len)
            .map(|i| self.read(i))
            .collect::<Option<Vec<_>>>();
        values.map_or_else(crate::SEXP::null, crate::IntoR::into_sexp)
    }
    fn unserialize(state: crate::SEXP) -> Option<Self> {
        let values = <Vec<String> as crate::TryFromSexp>::try_from_sexp(state).ok()?;
        let data = Self::new(None, values.len());
        for (i, s) in values.into_iter().enumerate() {
            data.slot(i).set(s).unwrap();
        }
        data.filled.set(data.len);
        Some(data)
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
}
