//! Built-in ALTREP data implementations for standard Rust types.
//!
//! Provides `AltIntegerData`, `AltRealData`, `AltLogicalData`, `AltRawData`,
//! `AltStringData`, and `AltComplexData` implementations for:
//!
//! - `Vec<T>` — owned vector (most common)
//! - `Box<[T]>` — boxed slice
//! - `Range<T>` — lazy arithmetic sequences (integer, real)
//! - `&'static [T]` — borrowed slices (zero-copy from static data)
//! - `[T; N]` — fixed-size arrays

use std::borrow::Cow;
use std::ops::Range;

use crate::sexp_types::R_XLEN_T_MAX;
use crate::{IsNA, RLogical, Rcomplex, SEXP};

use super::{
    AltComplexData, AltIntegerData, AltLogicalData, AltRawData, AltRealData, AltStringData,
    AltrepDataptr, AltrepLen, AltrepSerialize, Logical, Sortedness,
};

// region: Helper macros to reduce repetition

/// Implement AltrepLen for Vec<$elem>
macro_rules! impl_len_vec {
    ($elem:ty) => {
        impl AltrepLen for Vec<$elem> {
            fn altrep_len(&self) -> usize {
                Vec::len(self)
            }
        }
    };
}

/// Implement AltrepLen for Box<[$elem]>
macro_rules! impl_len_boxed {
    ($elem:ty) => {
        impl AltrepLen for Box<[$elem]> {
            fn altrep_len(&self) -> usize {
                <[$elem]>::len(self)
            }
        }
    };
}

/// Implement AltrepLen for [$elem; N]
macro_rules! impl_len_array {
    ($elem:ty) => {
        impl<const N: usize> AltrepLen for [$elem; N] {
            fn altrep_len(&self) -> usize {
                N
            }
        }
    };
}

/// Implement AltrepLen for &[$elem]
macro_rules! impl_len_slice {
    ($elem:ty) => {
        impl AltrepLen for &[$elem] {
            fn altrep_len(&self) -> usize {
                <[$elem]>::len(self)
            }
        }
    };
}

/// Implement AltrepDataptr for Vec<$elem> (types with direct memory access)
macro_rules! impl_dataptr_vec {
    ($elem:ty) => {
        impl_dataptr_vec!($elem => $elem);
    };
    // The storage type must have the same layout and valid bit patterns.
    ($elem:ty => $storage:ty) => {
        impl AltrepDataptr<$storage> for Vec<$elem> {
            const TRACK_WRITABLE: bool = true;

            fn dataptr(&mut self, _writable: bool) -> Option<*mut $storage> {
                Some(self.as_mut_ptr().cast())
            }

            fn dataptr_or_null(&self) -> Option<*const $storage> {
                Some(self.as_ptr().cast())
            }
        }
    };
}

/// Implement AltrepDataptr for Box<[$elem]> (types with direct memory access)
macro_rules! impl_dataptr_boxed {
    ($elem:ty) => {
        impl_dataptr_boxed!($elem => $elem);
    };
    // The storage type must have the same layout and valid bit patterns.
    ($elem:ty => $storage:ty) => {
        impl AltrepDataptr<$storage> for Box<[$elem]> {
            const TRACK_WRITABLE: bool = true;

            fn dataptr(&mut self, _writable: bool) -> Option<*mut $storage> {
                Some(self.as_mut_ptr().cast())
            }

            fn dataptr_or_null(&self) -> Option<*const $storage> {
                Some(self.as_ptr().cast())
            }
        }
    };
}

/// Implement AltrepSerialize for types that can be cloned and converted to/from R.
///
/// This serializes by converting to a native R vector, ensuring the data survives
/// even if the Rust package isn't loaded when unserializing.
macro_rules! impl_serialize {
    ($ty:ty) => {
        impl_serialize!($ty, $ty, std::convert::identity);
    };
    ($ty:ty, $owned:ty, $wrap:expr) => {
        impl AltrepSerialize for $ty {
            fn serialized_state(&self) -> SEXP {
                use crate::into_r::IntoR;
                self.clone().into_sexp()
            }

            fn unserialize(state: SEXP) -> Option<Self> {
                use crate::from_r::TryFromSexp;
                <$owned>::try_from_sexp(state).ok().map($wrap)
            }
        }
    };
}
// endregion

// region: Slice-backed family macros
//
// The numeric / raw / complex ALTREP families share byte-identical bodies
// across every container shape that derefs to `[T]` (`Vec<T>`, `Box<[T]>`,
// `&[T]`, `Cow<'static, [T]>`). The element type is the only axis that varies
// the *behaviour* (NA sentinel + statistic semantics); the container shape only
// varies how the slice is spelled. Each macro below collapses one element
// family across all slice-like containers by writing every method body against
// the deref'd `&[$elem]` slice.
//
// Arrays have const-generic impls below. Ranges keep their O(1) formulae.

/// `AltIntegerData` for any container that derefs to `[i32]`.
///
/// `s` binds the underlying `&[i32]` uniformly across `Vec` / `Box<[T]>` /
/// `&[T]` / `Cow`, using the same slice access for every owner.
macro_rules! impl_altinteger_slice {
    ($ty:ty) => {
        impl AltIntegerData for $ty {
            fn elt(&self, i: usize) -> i32 {
                self[i]
            }

            fn as_slice(&self) -> Option<&[i32]> {
                let s: &[i32] = self;
                Some(s)
            }

            fn get_region(&self, start: usize, len: usize, buf: &mut [i32]) -> usize {
                let s: &[i32] = self;
                let end = (start + len).min(s.len());
                let actual_len = end.saturating_sub(start);
                if actual_len > 0 {
                    buf[..actual_len].copy_from_slice(&s[start..end]);
                }
                actual_len
            }

            numeric_summaries!(AltIntegerData, (s => s.iter().copied()));
        }
    };
}

macro_rules! impl_altreal_slice {
    ($ty:ty) => {
        impl AltRealData for $ty {
            fn elt(&self, i: usize) -> f64 {
                self[i]
            }

            fn as_slice(&self) -> Option<&[f64]> {
                let s: &[f64] = self;
                Some(s)
            }

            fn get_region(&self, start: usize, len: usize, buf: &mut [f64]) -> usize {
                let s: &[f64] = self;
                let end = (start + len).min(s.len());
                let actual_len = end.saturating_sub(start);
                if actual_len > 0 {
                    buf[..actual_len].copy_from_slice(&s[start..end]);
                }
                actual_len
            }

            numeric_summaries!(AltRealData, (s => s.iter().copied()));
        }
    };
}

/// `AltRawData` for any container that derefs to `[u8]`. Raw has no NA.
macro_rules! impl_altraw_slice {
    ($ty:ty) => {
        impl AltRawData for $ty {
            fn elt(&self, i: usize) -> u8 {
                self[i]
            }

            fn as_slice(&self) -> Option<&[u8]> {
                let s: &[u8] = self;
                Some(s)
            }

            fn get_region(&self, start: usize, len: usize, buf: &mut [u8]) -> usize {
                let s: &[u8] = self;
                let end = (start + len).min(s.len());
                let actual_len = end.saturating_sub(start);
                if actual_len > 0 {
                    buf[..actual_len].copy_from_slice(&s[start..end]);
                }
                actual_len
            }
        }
    };
}

/// `AltComplexData` for any container that derefs to `[Rcomplex]`.
macro_rules! impl_altcomplex_slice {
    ($ty:ty) => {
        impl AltComplexData for $ty {
            fn elt(&self, i: usize) -> Rcomplex {
                self[i]
            }

            fn as_slice(&self) -> Option<&[Rcomplex]> {
                let s: &[Rcomplex] = self;
                Some(s)
            }

            fn get_region(&self, start: usize, len: usize, buf: &mut [Rcomplex]) -> usize {
                let s: &[Rcomplex] = self;
                let end = (start + len).min(s.len());
                let actual_len = end.saturating_sub(start);
                if actual_len > 0 {
                    buf[..actual_len].copy_from_slice(&s[start..end]);
                }
                actual_len
            }
        }
    };
}

/// `AltLogicalData` for any container that derefs to `[bool]`. `bool` can't be NA.
macro_rules! impl_altlogical_slice {
    ($ty:ty) => {
        impl AltLogicalData for $ty {
            fn elt(&self, i: usize) -> Logical {
                self[i].into()
            }

            fn no_na(&self) -> Option<bool> {
                Some(true) // bool can't be NA
            }

            fn sum(&self, _na_rm: bool) -> Option<i64> {
                let s: &[bool] = self;
                Some(s.iter().filter(|&&x| x).count() as i64)
            }
        }
    };
}
/// `AltLogicalData` for R-native logical slices, including NA and raw values.
macro_rules! impl_altlogical_native_slice {
    ($ty:ty) => {
        impl AltLogicalData for $ty {
            fn elt(&self, i: usize) -> Logical {
                self[i].into()
            }

            fn as_r_slice(&self) -> Option<&[i32]> {
                let values: &[RLogical] = self;
                // RLogical is repr(transparent) over i32; every bit pattern is valid.
                Some(unsafe { std::slice::from_raw_parts(values.as_ptr().cast(), values.len()) })
            }

            fn get_region(&self, start: usize, len: usize, out: &mut [i32]) -> usize {
                let values: &[RLogical] = self;
                super::fill_region(start, len, values.len(), out, |i| values[i].to_i32())
            }

            fn no_na(&self) -> Option<bool> {
                let values: &[RLogical] = self;
                Some(!values.iter().any(IsNA::is_na))
            }
        }
    };
}
// endregion

// region: AltrepSerialize implementations for Vec<T>

impl_serialize!(Vec<i32>);
impl_serialize!(Vec<f64>);
impl_serialize!(Vec<u8>);
impl_serialize!(Vec<bool>);
impl_serialize!(Vec<RLogical>);
impl_serialize!(Vec<String>);
impl_serialize!(Vec<Option<String>>);
impl_serialize!(Vec<Rcomplex>);
// The ALTREP outlives R's temporary serialization state. Its Rust backing
// must own the decoded strings; no sidecar roots the original CHARSXPs.
impl_serialize!(Vec<Cow<'static, str>>, Vec<String>, |values| {
    values.into_iter().map(Cow::Owned).collect()
});
impl_serialize!(
    Vec<Option<Cow<'static, str>>>,
    Vec<Option<String>>,
    |values| values
        .into_iter()
        .map(|value| value.map(Cow::Owned))
        .collect()
);
// endregion

// region: AltrepSerialize implementations for Box<[T]>

// Box<[T]>'s IntoR and TryFromSexp already delegate to Vec<T>.
impl_serialize!(Box<[i32]>);
impl_serialize!(Box<[f64]>);
impl_serialize!(Box<[u8]>);
impl_serialize!(Box<[bool]>);
impl_serialize!(Box<[RLogical]>);
impl_serialize!(Box<[String]>);
impl_serialize!(Box<[Rcomplex]>);
// endregion

// region: Built-in implementations for Vec<T>

impl_len_vec!(i32);
impl_altinteger_slice!(Vec<i32>);
impl_dataptr_vec!(i32);

impl_len_vec!(f64);
impl_altreal_slice!(Vec<f64>);
impl_dataptr_vec!(f64);

impl_len_vec!(u8);
impl_altraw_slice!(Vec<u8>);
impl_dataptr_vec!(u8);

impl_len_vec!(String);

impl AltStringData for Vec<String> {
    fn elt(&self, i: usize) -> Option<&str> {
        Some(self[i].as_str())
    }

    fn no_na(&self) -> Option<bool> {
        Some(true) // String vectors don't have NA
    }
}

impl_len_vec!(Option<String>);

impl AltStringData for Vec<Option<String>> {
    fn elt(&self, i: usize) -> Option<&str> {
        self[i].as_deref()
    }

    fn no_na(&self) -> Option<bool> {
        Some(!self.iter().any(|x| x.is_none()))
    }
}

impl AltrepLen for Vec<std::borrow::Cow<'static, str>> {
    fn altrep_len(&self) -> usize {
        self.len()
    }
}

impl AltStringData for Vec<std::borrow::Cow<'static, str>> {
    fn elt(&self, i: usize) -> Option<&str> {
        Some(self[i].as_ref())
    }

    fn no_na(&self) -> Option<bool> {
        Some(true) // Cow vectors don't have NA
    }
}

impl AltrepLen for Vec<Option<std::borrow::Cow<'static, str>>> {
    fn altrep_len(&self) -> usize {
        self.len()
    }
}

impl AltStringData for Vec<Option<std::borrow::Cow<'static, str>>> {
    fn elt(&self, i: usize) -> Option<&str> {
        self[i].as_deref()
    }

    fn no_na(&self) -> Option<bool> {
        Some(!self.iter().any(|x| x.is_none()))
    }
}

impl_len_vec!(bool);
impl_altlogical_slice!(Vec<bool>);

impl_len_vec!(RLogical);
impl_altlogical_native_slice!(Vec<RLogical>);
impl_dataptr_vec!(RLogical => i32);
// endregion

// region: Built-in implementations for Box<[T]> (owned slices)
// Box<[T]> is a fat pointer (Sized) that wraps a DST slice.
// Unlike Vec<T>, it has no capacity field - just ptr + len (2 words).
// This makes it more memory-efficient for fixed-size data.
//
// Box<[T]> CAN be used directly with ALTREP via the derive: a bare
// `#[derive(Altrep)]` on a struct with one `Box<[i32]>` field exposes it as an
// integer vector.
// ```
// #[derive(miniextendr_api::Altrep)]
// pub struct BoxedInts(Box<[i32]>);
// ```
//
// Or use these trait implementations in a manual `Alt*Data` impl.

impl_len_boxed!(i32);
impl_altinteger_slice!(Box<[i32]>);
impl_dataptr_boxed!(i32);

impl_len_boxed!(f64);
impl_altreal_slice!(Box<[f64]>);
impl_dataptr_boxed!(f64);

impl_len_boxed!(u8);
impl_altraw_slice!(Box<[u8]>);
impl_dataptr_boxed!(u8);

impl_len_boxed!(bool);
impl_altlogical_slice!(Box<[bool]>);

impl_len_boxed!(RLogical);
impl_altlogical_native_slice!(Box<[RLogical]>);
impl_dataptr_boxed!(RLogical => i32);

impl_len_boxed!(String);

impl AltStringData for Box<[String]> {
    fn elt(&self, i: usize) -> Option<&str> {
        Some(self[i].as_str())
    }

    fn no_na(&self) -> Option<bool> {
        Some(true) // String can't be NA
    }
}
// endregion

// region: AltrepSerialize implementations for Range types
impl AltrepSerialize for Range<i32> {
    fn serialized_state(&self) -> SEXP {
        use crate::into_r::IntoR;
        [self.start, self.end].into_sexp()
    }

    fn unserialize(state: SEXP) -> Option<Self> {
        use crate::from_r::TryFromSexp;
        let [start, end] = <[i32; 2]>::try_from_sexp(state).ok()?;
        let range = start..end;
        range.checked_len()?;
        Some(range)
    }
}

// R's text serializers can round doubles and discard NaN payloads (including
// negative i64 endpoints bit-cast to doubles). Raw bytes survive all modes.
macro_rules! range_state_64 {
    ($ty:ty) => {
        impl AltrepSerialize for Range<$ty> {
            fn serialized_state(&self) -> SEXP {
                use crate::into_r::IntoR;
                [self.start.to_le_bytes(), self.end.to_le_bytes()]
                    .as_flattened()
                    .into_sexp()
            }

            fn unserialize(state: SEXP) -> Option<Self> {
                use crate::from_r::TryFromSexp;
                let bytes = <[u8; 16]>::try_from_sexp(state).ok()?;
                let (ends, _) = bytes.as_chunks::<8>();
                let range = <$ty>::from_le_bytes(ends[0])..<$ty>::from_le_bytes(ends[1]);
                range.checked_len()?;
                Some(range)
            }
        }
    };
}

range_state_64!(i64);
range_state_64!(f64);
// endregion

// region: Built-in implementations for Range types

// A direct conversion and a saved recipe can reject an invalid length
// before handing R a vector. The low-level length callback is infallible.
trait CompactRange {
    fn span(&self) -> u64;

    fn checked_len(&self) -> Option<usize> {
        let len = self.span();
        if len > R_XLEN_T_MAX {
            return None;
        }
        usize::try_from(len).ok()
    }

    fn check_reader(&self) -> Result<(), crate::SexpError> {
        Ok(())
    }
}

impl CompactRange for Range<i32> {
    fn span(&self) -> u64 {
        self.len() as u64
    }
}

impl CompactRange for Range<i64> {
    fn span(&self) -> u64 {
        if self.is_empty() {
            0
        } else {
            self.end.abs_diff(self.start)
        }
    }

    // Unlike the native i32 reader, i64 cannot read an NA slot.
    fn check_reader(&self) -> Result<(), crate::SexpError> {
        if self.no_na() == Some(false) {
            return Err(crate::SexpError::InvalidValue(format!(
                "{self:?} contains values outside R's non-missing integer range"
            )));
        }
        Ok(())
    }
}

impl CompactRange for Range<f64> {
    fn span(&self) -> u64 {
        // Step is 1. Negative and unordered spans cast to zero; positive
        // overflow saturates above R's limit and fails checked_len.
        (self.end - self.start).ceil() as u64
    }
}

impl<T> AltrepLen for Range<T>
where
    Self: CompactRange,
{
    fn altrep_len(&self) -> usize {
        self.checked_len()
            .expect("range exceeds R's maximum vector length")
    }
}

impl<T: crate::RVectorElement> TryFrom<Range<T>> for crate::RVector<T>
where
    Range<T>: CompactRange + crate::IntoRAltrep,
{
    type Error = crate::SexpError;

    fn try_from(range: Range<T>) -> Result<Self, Self::Error> {
        range.checked_len().ok_or_else(|| {
            crate::SexpError::InvalidValue("range exceeds R's maximum vector length".into())
        })?;
        range.check_reader()?;
        Self::try_from(crate::Altrep(range))
    }
}

// Use the iterator's remaining endpoints, not RangeInclusive::into_inner:
// an exhausted inclusive range can have the same endpoints as a singleton.
// All admitted iterators have unit stride and constant-time next_back.
fn integer_owner<T: crate::RVectorElement + Copy + TryInto<i32>>(
    mut values: impl DoubleEndedIterator<Item = T>,
    native: bool,
) -> Result<crate::RVector<T>, crate::SexpError> {
    let Some(first) = values.next() else {
        return crate::RVector::try_from(crate::Altrep(0i32..0));
    };
    let last = values.next_back().unwrap_or(first);
    let (Ok(first), Ok(last)) = (first.try_into(), last.try_into()) else {
        return Err(crate::SexpError::InvalidValue(
            "range exceeds R's integer domain".into(),
        ));
    };
    // The exclusive upper bound after i32::MAX needs one extra bit.
    let owner = i64::from(first)..i64::from(last) + 1;
    if !native {
        owner.check_reader()?;
    }
    owner.checked_len().ok_or_else(|| {
        crate::SexpError::InvalidValue("range exceeds R's maximum vector length".into())
    })?;
    crate::RVector::try_from(crate::Altrep(owner))
}

macro_rules! integer_owners {
    ($range:ident: $($t:ty),+) => {$(
        impl TryFrom<std::ops::$range<$t>> for crate::RVector<$t> {
            type Error = crate::SexpError;
            fn try_from(values: std::ops::$range<$t>) -> Result<Self, Self::Error> {
                integer_owner(values, false)
            }
        }
    )+};
}

integer_owners!(Range: i8, i16, u16, u32, u64, usize, isize);
integer_owners!(RangeInclusive: i8, i16, u16, i64, u32, u64, usize, isize);

impl TryFrom<std::ops::RangeInclusive<i32>> for crate::RVector<i32> {
    type Error = crate::SexpError;
    fn try_from(values: std::ops::RangeInclusive<i32>) -> Result<Self, Self::Error> {
        integer_owner(values, true)
    }
}

// A Rust byte is raw, not integer. Both byte ranges know their remaining
// length and can jump to a position. Keep the adapter private: implementing
// IndexedSource directly would collide with ExactSizeIterator::len.
struct Bytes<I>(I);

impl<I: ExactSizeIterator<Item = u8> + Clone> crate::IndexedSource for Bytes<I> {
    type Item = u8;
    fn len(&self) -> usize {
        self.0.len()
    }
    fn get(&self, index: usize) -> u8 {
        self.0
            .clone()
            .nth(index)
            .expect("index is within the byte range")
    }
}

impl TryFrom<Range<u8>> for crate::RVector<u8> {
    type Error = crate::SexpError;
    fn try_from(values: Range<u8>) -> Result<Self, Self::Error> {
        Self::indexed(Bytes(values))
    }
}

impl TryFrom<std::ops::RangeInclusive<u8>> for crate::RVector<u8> {
    type Error = crate::SexpError;
    fn try_from(values: std::ops::RangeInclusive<u8>) -> Result<Self, Self::Error> {
        Self::indexed(Bytes(values))
    }
}

// The representable R integers form one contiguous run. Anything outside
// it (including i32::MIN) reads as NA. A propagated NA asks R for its typed
// result; removing all values leaves a zero sum and R's usual extrema warnings.
fn integer_run<T: Copy + Into<i64>>(range: &Range<T>, na_rm: bool) -> Option<Range<i64>> {
    let (start, end) = (range.start.into(), range.end.into());
    if start >= end {
        return Some(0..0);
    }
    let lo = i64::from(i32::MIN) + 1;
    let hi = i64::from(i32::MAX) + 1;
    if !na_rm && (start < lo || end > hi) {
        return None;
    }
    Some(start.clamp(lo, hi)..end.clamp(lo, hi))
}

macro_rules! integer_range_summaries {
    () => {
        fn sum(&self, na_rm: bool) -> Option<i64> {
            let run = integer_run(self, na_rm)?;
            // Twice the sum fits: even the whole positive half is bounded
            // by i32::MAX * (i32::MAX + 1), and the negative half mirrors it.
            Some((run.end - run.start) * (run.start + run.end - 1) / 2)
        }

        fn min(&self, na_rm: bool) -> Option<i32> {
            i32::try_from(integer_run(self, na_rm)?.next()?).ok()
        }

        fn max(&self, na_rm: bool) -> Option<i32> {
            i32::try_from(integer_run(self, na_rm)?.next_back()?).ok()
        }
    };
}

impl AltIntegerData for Range<i32> {
    fn elt(&self, i: usize) -> i32 {
        self.clone()
            .nth(i)
            .expect("ALTREP index is within the range")
    }

    fn is_sorted(&self) -> Option<Sortedness> {
        if self.start.is_na() && !self.is_empty() {
            Some(Sortedness::IncreasingNaFirst)
        } else {
            Some(Sortedness::Increasing)
        }
    }

    fn no_na(&self) -> Option<bool> {
        Some(self.is_empty() || !self.start.is_na())
    }

    integer_range_summaries!();
}

impl AltIntegerData for Range<i64> {
    fn elt(&self, i: usize) -> i32 {
        let val = self.start.saturating_add(i as i64);
        // Bounds check: return NA_INTEGER for values outside i32 range
        // Also, i32::MIN is the NA sentinel, so values equal to it are NA
        if val > i32::MAX as i64 || val <= i32::MIN as i64 {
            crate::altrep_traits::NA_INTEGER
        } else {
            val as i32
        }
    }

    fn is_sorted(&self) -> Option<Sortedness> {
        if self.is_empty() || self.start > i64::from(i32::MIN) {
            return Some(Sortedness::Increasing);
        }
        // Out-of-range values are NA. R has no sortedness code for
        // NAs at both ends of a run of ordinary values.
        (self.end <= i64::from(i32::MAX) + 1).then_some(Sortedness::IncreasingNaFirst)
    }

    fn no_na(&self) -> Option<bool> {
        Some(
            self.is_empty()
                || (self.start > i64::from(i32::MIN) && self.end <= i64::from(i32::MAX) + 1),
        )
    }

    integer_range_summaries!();
}

impl AltRealData for Range<f64> {
    fn elt(&self, i: usize) -> f64 {
        self.start + i as f64
    }

    fn is_sorted(&self) -> Option<Sortedness> {
        Some(Sortedness::Increasing)
    }

    fn no_na(&self) -> Option<bool> {
        Some(true)
    }

    fn sum(&self, _na_rm: bool) -> Option<f64> {
        let n = AltrepLen::altrep_len(self) as f64;
        if n == 0.0 {
            return Some(0.0);
        }
        let last = self.start + (n - 1.0);
        // Use the formula only when every slot and every partial sum is
        // exactly representable even with a double accumulator. Otherwise
        // R must sum the actual rounded slots with its own accumulator.
        if self.start.fract() != 0.0 || n * self.start.abs().max(last.abs()) >= 2.0_f64.powi(53) {
            return None;
        }
        Some(n * (self.start + last) / 2.0)
    }

    fn min(&self, _na_rm: bool) -> Option<f64> {
        if AltrepLen::altrep_len(self) > 0 {
            Some(self.start)
        } else {
            None
        }
    }

    fn max(&self, _na_rm: bool) -> Option<f64> {
        if AltrepLen::altrep_len(self) > 0 {
            Some(self.start + (AltrepLen::altrep_len(self) - 1) as f64)
        } else {
            None
        }
    }
}
// endregion

// region: Built-in implementations for slices (read-only)

impl_len_slice!(i32);
impl_altinteger_slice!(&[i32]);

impl_len_slice!(f64);
impl_altreal_slice!(&[f64]);

impl_len_slice!(u8);
impl_altraw_slice!(&[u8]);

impl_len_slice!(bool);
impl_altlogical_slice!(&[bool]);

impl_len_slice!(String);

impl AltStringData for &[String] {
    fn elt(&self, i: usize) -> Option<&str> {
        Some(self[i].as_str())
    }
}

impl_len_slice!(&str);

impl AltStringData for &[&str] {
    fn elt(&self, i: usize) -> Option<&str> {
        Some(self[i])
    }
}
// endregion

// region: NOTE on &'static [T] (static slices)
//
// `&'static [T]` is Sized (fat pointer: ptr + len) and satisfies 'static,
// so it can be used DIRECTLY with ALTREP via ExternalPtr.
//
// The data trait implementations above for `&[T]` already cover `&'static [T]`
// since `&'static [T]` is a subtype of `&[T]`. The ALTREP trait implementations
// (Altrep, AltVec, AltInteger, etc.) are provided separately in altrep_impl.rs.
//
// Use cases:
// - Const arrays: `static DATA: [i32; 5] = [1, 2, 3, 4, 5]; create_altrep(&DATA[..])`
// - Leaked data: `let s: &'static [i32] = Box::leak(vec.into_boxed_slice());`
// - Memory-mapped files with 'static lifetime
// endregion

// region: Built-in implementations for arrays (owned, fixed-size)

// Native arrays live directly inside their ExternalPtr allocation.
macro_rules! impl_dataptr_array {
    ($elem:ty => $storage:ty) => {
        impl<const N: usize> AltrepDataptr<$storage> for [$elem; N] {
            fn dataptr(&mut self, _writable: bool) -> Option<*mut $storage> {
                Some(self.as_mut_ptr().cast())
            }

            fn dataptr_or_null(&self) -> Option<*const $storage> {
                Some(self.as_ptr().cast())
            }
        }
    };
}

impl_dataptr_array!(i32 => i32);
impl_dataptr_array!(f64 => f64);
impl_dataptr_array!(u8 => u8);
impl_dataptr_array!(Rcomplex => Rcomplex);
impl_dataptr_array!(RLogical => i32);

impl_len_array!(RLogical);

impl<const N: usize> AltLogicalData for [RLogical; N] {
    fn elt(&self, i: usize) -> Logical {
        self[i].into()
    }

    fn as_r_slice(&self) -> Option<&[i32]> {
        // RLogical is transparent over i32 and accepts every bit pattern.
        Some(unsafe { std::slice::from_raw_parts(self.as_ptr().cast(), N) })
    }

    fn get_region(&self, start: usize, len: usize, out: &mut [i32]) -> usize {
        super::fill_region(start, len, N, out, |i| self[i].to_i32())
    }

    fn no_na(&self) -> Option<bool> {
        Some(!self.contains(&RLogical::NA))
    }
}

impl_len_array!(i32);

impl<const N: usize> AltIntegerData for [i32; N] {
    fn elt(&self, i: usize) -> i32 {
        self[i]
    }

    fn as_slice(&self) -> Option<&[i32]> {
        Some(self.as_slice())
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [i32]) -> usize {
        super::fill_region(start, len, N, buf, |i| self[i])
    }

    numeric_summaries!(AltIntegerData, (s => s.iter().copied()));
}

impl_len_array!(f64);

impl<const N: usize> AltRealData for [f64; N] {
    fn elt(&self, i: usize) -> f64 {
        self[i]
    }

    fn as_slice(&self) -> Option<&[f64]> {
        Some(self.as_slice())
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [f64]) -> usize {
        super::fill_region(start, len, N, buf, |i| self[i])
    }

    numeric_summaries!(AltRealData, (s => s.iter().copied()));
}

impl_len_array!(bool);

impl<const N: usize> AltLogicalData for [bool; N] {
    fn elt(&self, i: usize) -> Logical {
        Logical::from_bool(self[i])
    }

    fn no_na(&self) -> Option<bool> {
        Some(true) // bool arrays can't have NA
    }
}

impl_len_array!(u8);

impl<const N: usize> AltRawData for [u8; N] {
    fn elt(&self, i: usize) -> u8 {
        self[i]
    }

    fn as_slice(&self) -> Option<&[u8]> {
        Some(self.as_slice())
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [u8]) -> usize {
        super::fill_region(start, len, N, buf, |i| self[i])
    }
}

impl_len_array!(String);

impl<const N: usize> AltStringData for [String; N] {
    fn elt(&self, i: usize) -> Option<&str> {
        Some(self[i].as_str())
    }
}
// endregion

// region: Built-in implementations for Vec<Rcomplex> (complex numbers)

impl_len_vec!(Rcomplex);
impl_altcomplex_slice!(Vec<Rcomplex>);
impl_dataptr_vec!(Rcomplex);
// endregion

// region: Built-in implementations for Box<[Rcomplex]>

impl_len_boxed!(Rcomplex);
impl_altcomplex_slice!(Box<[Rcomplex]>);
impl_dataptr_boxed!(Rcomplex);
// endregion

// region: Built-in implementations for [Rcomplex; N] (complex arrays)

impl_len_array!(Rcomplex);

impl<const N: usize> AltComplexData for [Rcomplex; N] {
    fn elt(&self, i: usize) -> Rcomplex {
        self[i]
    }

    fn as_slice(&self) -> Option<&[Rcomplex]> {
        Some(self.as_slice())
    }

    fn get_region(&self, start: usize, len: usize, buf: &mut [Rcomplex]) -> usize {
        super::fill_region(start, len, N, buf, |i| self[i])
    }
}
// endregion

// region: Vectors of owned unsized strings

macro_rules! impl_owned_str_altrep_data {
    ($owner:ident) => {
        impl_len_vec!($owner<str>);
        impl_len_vec!(Option<$owner<str>>);
        impl AltStringData for Vec<$owner<str>> {
            fn elt(&self, i: usize) -> Option<&str> {
                Some(self[i].as_ref())
            }
            fn no_na(&self) -> Option<bool> {
                Some(true)
            }
        }
        impl AltStringData for Vec<Option<$owner<str>>> {
            fn elt(&self, i: usize) -> Option<&str> {
                self[i].as_deref()
            }
            fn no_na(&self) -> Option<bool> {
                Some(self.iter().all(Option::is_some))
            }
        }
        impl_serialize!(Vec<$owner<str>>);
        impl_serialize!(Vec<Option<$owner<str>>>);
    };
}
impl_owned_str_altrep_data!(Box);
impl_owned_str_altrep_data!(Rc);
impl_owned_str_altrep_data!(Arc);
// endregion

// region: Shared slices

// A unique owner may already have supplied a pointer to R. Shared owners have
// not: Dataptr_or_null refuses them, and Dataptr detaches before exposing one.
// The duplicate callback uses the same rule, so it never re-shares exposed data.
macro_rules! impl_shared_slice_data {
    ($owner:ident) => {
        impl<T> AltrepLen for $owner<[T]> {
            fn altrep_len(&self) -> usize {
                <[T]>::len(self)
            }
        }
        impl_altinteger_slice!($owner<[i32]>);
        impl_altreal_slice!($owner<[f64]>);
        impl_altraw_slice!($owner<[u8]>);
        impl_altcomplex_slice!($owner<[Rcomplex]>);
        impl_altlogical_native_slice!($owner<[RLogical]>);
        impl_altlogical_slice!($owner<[bool]>);
        impl AltStringData for $owner<[String]> {
            fn elt(&self, i: usize) -> Option<&str> {
                Some(&self[i])
            }
            fn no_na(&self) -> Option<bool> {
                Some(true)
            }
        }
    };
}
macro_rules! impl_shared_slice_dataptr {
    ($owner:ident, $elem:ty, $storage:ty) => {
        impl AltrepDataptr<$storage> for $owner<[$elem]> {
            const TRACK_WRITABLE: bool = true;

            fn dataptr(&mut self, _writable: bool) -> Option<*mut $storage> {
                // Even a read-only pointer request detaches shared storage.
                // This keeps that pointer valid if a later write requests COW.
                Some($owner::make_mut(self).as_mut_ptr().cast())
            }
            fn dataptr_or_null(&self) -> Option<*const $storage> {
                ($owner::strong_count(self) == 1 && $owner::weak_count(self) == 0)
                    .then(|| self.as_ptr().cast())
            }
        }
    };
}
use std::rc::Rc;
use std::sync::Arc;
impl_shared_slice_data!(Rc);
impl_shared_slice_data!(Arc);
impl_shared_slice_dataptr!(Rc, i32, i32);
impl_shared_slice_dataptr!(Rc, f64, f64);
impl_shared_slice_dataptr!(Rc, u8, u8);
impl_shared_slice_dataptr!(Rc, Rcomplex, Rcomplex);
impl_shared_slice_dataptr!(Rc, RLogical, i32);
impl_shared_slice_dataptr!(Arc, i32, i32);
impl_shared_slice_dataptr!(Arc, f64, f64);
impl_shared_slice_dataptr!(Arc, u8, u8);
impl_shared_slice_dataptr!(Arc, Rcomplex, Rcomplex);
impl_shared_slice_dataptr!(Arc, RLogical, i32);
// endregion

// region: Built-in implementations for Cow<'static, [T]>
//
// Cow<'static, [T]> supports static Rust borrows or owned R conversions, retaining
// ownership semantics. Borrowed variants expose the underlying R data directly
// via dataptr; Owned variants behave like Vec<T>. Copy-on-write happens
// automatically when R requests a writable dataptr on a Borrowed variant.

macro_rules! impl_len_cow {
    ($elem:ty) => {
        impl AltrepLen for Cow<'static, [$elem]> {
            fn altrep_len(&self) -> usize {
                <[$elem]>::len(self)
            }
        }
    };
}

macro_rules! impl_dataptr_cow {
    ($elem:ty) => {
        impl_dataptr_cow!($elem => $elem);
    };
    // The storage type must have the same layout and valid bit patterns.
    ($elem:ty => $storage:ty) => {
        impl AltrepDataptr<$storage> for Cow<'static, [$elem]> {
            fn dataptr(&mut self, writable: bool) -> Option<*mut $storage> {
                if writable {
                    // to_mut() triggers copy-on-write for Borrowed variants.
                    // Only do this when R intends to write through the pointer.
                    Some(self.to_mut().as_mut_ptr().cast())
                } else {
                    // Read-only access: return the existing pointer without
                    // forcing a copy for Borrowed variants.
                    Some(self.as_ptr().cast_mut().cast())
                }
            }

            fn dataptr_or_null(&self) -> Option<*const $storage> {
                Some(self.as_ptr().cast())
            }
        }
    };
}

// A restored ALTREP must not borrow the temporary state SEXP: data1 owns
// only the Rust value, and data2 is reserved for materialization.
impl_len_cow!(RLogical);
impl_altlogical_native_slice!(Cow<'static, [RLogical]>);
impl_dataptr_cow!(RLogical => i32);
impl_serialize!(Cow<'static, [RLogical]>, Vec<RLogical>, Cow::Owned);

impl_len_cow!(i32);
impl_altinteger_slice!(Cow<'static, [i32]>);
impl_dataptr_cow!(i32);
impl_serialize!(Cow<'static, [i32]>, Vec<i32>, Cow::Owned);

impl_len_cow!(f64);
impl_altreal_slice!(Cow<'static, [f64]>);
impl_dataptr_cow!(f64);
impl_serialize!(Cow<'static, [f64]>, Vec<f64>, Cow::Owned);

impl_len_cow!(u8);
impl_altraw_slice!(Cow<'static, [u8]>);
impl_dataptr_cow!(u8);
impl_serialize!(Cow<'static, [u8]>, Vec<u8>, Cow::Owned);

impl_len_cow!(Rcomplex);
impl_altcomplex_slice!(Cow<'static, [Rcomplex]>);
impl_dataptr_cow!(Rcomplex);
impl_serialize!(Cow<'static, [Rcomplex]>, Vec<Rcomplex>, Cow::Owned);
// endregion

// region: Low-level ALTREP trait implementations
//
// The low-level trait impls (Altrep, AltVec, Alt*, InferBase) for builtin types
// are located in altrep_impl.rs. This is because the impl_alt*_from_data! macros
// are defined there and need to be in the same module.
//
// See altrep_impl.rs for:
// - Vec<i32>, Vec<f64>, Vec<bool>, Vec<u8>, Vec<String>, Vec<Rcomplex>
// - Box<[i32]>, Box<[f64]>, Box<[bool]>, Box<[u8]>, Box<[String]>, Box<[Rcomplex]>
// - Cow<'static, [i32]>, Cow<'static, [f64]>, Cow<'static, [u8]>, Cow<'static, [Rcomplex]>
// - Range<i32>, Range<i64>, Range<f64>
// endregion

#[cfg(test)]
mod tests;
