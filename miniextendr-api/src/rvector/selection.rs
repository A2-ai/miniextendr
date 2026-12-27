//! One immutable row selection, shared by the selected columns and their copies.
use super::map::{Codec, Fill, Report, Source};
use super::{BLOCK, ElementErrors, MapElement, RVector, RVectorElement};
use crate::altrep_data::AltrepExtract;
use crate::altrep_traits::{AltList, AltString, AltVec, Altrep};
use crate::externalptr::Sidecar;
use crate::{
    IntoR, OwnedProtect, R_xlen_t, RLogical, RNativeType, Rcomplex, SEXP, SEXPTYPE, SexpError,
    SexpExt, sys,
};
use std::{ops::Range, rc::Rc};

// Only these adapters preserve arithmetic progressions. ExactSizeIterator
// alone says nothing about the values between the two endpoints.
mod sealed {
    pub trait Regular {}
    impl Regular for std::ops::Range<usize> {}
    impl<I: Regular> Regular for std::iter::Rev<I> {}
    impl<I: Regular> Regular for std::iter::Skip<I> {}
    impl<I: Regular> Regular for std::iter::Take<I> {}
    impl<I: Regular> Regular for std::iter::StepBy<I> {}
}

/// A zero-based range of positions for [`RVector::project`]. Sealed to
/// `Range<usize>` and combinations of `rev`, `skip`, `take` and `step_by`.
pub trait IndexRange:
    sealed::Regular + DoubleEndedIterator<Item = usize> + ExactSizeIterator
{
}
impl<I> IndexRange for I where
    I: sealed::Regular + DoubleEndedIterator<Item = usize> + ExactSizeIterator
{
}

// Keep only the remaining arithmetic progression, not the adapter chain.
// A run can use the integer range class (including its compact RDS state).
// For a stride, the same descriptor as project() supplies integer slots.
impl RVector<usize> {
    fn from_positions(indices: impl IndexRange) -> Result<Self, SexpError> {
        let limit = usize::try_from(i32::MAX).unwrap() + 1;
        let rows = Rows::from_positions(indices, limit).map_err(|index| {
            SexpError::InvalidValue(format!("position {index} exceeds R's integer domain"))
        })?;
        if let Rows::Run(range) = rows {
            return Self::try_from(range);
        }
        struct Positions(Rows);
        impl crate::IndexedSource for Positions {
            type Item = i32;
            fn len(&self) -> usize {
                self.0.len()
            }
            fn get(&self, index: usize) -> i32 {
                i32::try_from(self.0.positions(index).next().unwrap()).unwrap()
            }
            fn region(&self, range: Range<usize>) -> impl Iterator<Item = i32> + '_ {
                self.0
                    .positions(range.start)
                    .take(range.len())
                    .map(|i| i32::try_from(i).unwrap())
            }
        }
        Self::try_from(&RVector::indexed(Positions(rows))?)
    }
}

macro_rules! position_owners {
    ($($adapter:ident),+) => {$(
        impl<I: IndexRange> TryFrom<std::iter::$adapter<I>> for RVector<usize> {
            type Error = SexpError;
            fn try_from(indices: std::iter::$adapter<I>) -> Result<Self, Self::Error> {
                Self::from_positions(indices)
            }
        }
    )+};
}
position_owners!(Rev, Skip, Take, StepBy);

impl<T: RVectorElement> RVector<T> {
    /// Project a regular sequence of flat positions without storing indices or
    /// consuming a prefix of values. The closure runs once on `0..self.len()`;
    /// R traces the source, not a captured Rust iterator. Names are projected
    /// lazily, other attributes follow [`Self::select`]. A one-pass source
    /// may itself need to generate a prefix to answer a particular read.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// fn newest(x: &RVector<f64>) -> Result<RVector<f64>, SexpError> {
    ///     x.project(|i| i.rev().step_by(2).take(1000))
    /// }
    /// ```
    ///
    /// Use [`Self::select`] for an arbitrary permutation, or [`Self::filter`]
    /// for a predicate on the values. An arbitrary mapping is not a stride:
    /// ```compile_fail,E0277
    /// # use miniextendr_api::RVector;
    /// fn irregular(x: RVector<i32>) {
    ///     let _ = x.project(|i| i.map(|n| n % 3));
    /// }
    /// ```
    pub fn project<I: IndexRange>(
        &self,
        positions: impl FnOnce(Range<usize>) -> I,
    ) -> Result<Self, SexpError> {
        let rows = Rows::project(self.len(), positions)?;
        // SAFETY: the endpoints bound every position and the handle roots x.
        unsafe {
            let out = rows.column(self.as_sexp());
            Ok(Self::from_storage(out.get(), rows.len()))
        }
    }

    /// Select zero-based positions in output order, with repetitions. The
    /// vector keeps its storage type, class, levels and selected names; like
    /// `get`, positions in a matrix refer to its flat column-major sequence.
    /// The result has no dimensions. Bounds are checked before reading values.
    /// The result reads the source on demand, except that up to 1024 irregular
    /// positions of an ordinary vector are copied at once.
    pub fn select(&self, indices: &[usize]) -> Result<Self, SexpError> {
        let rows = Rows::checked(indices, self.len())?;
        // SAFETY: the handle roots the source and selection preserves T's storage.
        unsafe {
            let out = rows.column(self.as_sexp());
            Ok(Self::from_storage(out.get(), rows.len()))
        }
    }
}

impl<T: MapElement> RVector<T> {
    /// Scan once in bounded blocks to determine the length. The predicate is
    /// not retained. The matches are a view or a copy, as in [`Self::select`].
    ///
    /// ```no_run
    /// # use miniextendr_api::{RVector, SexpError};
    /// fn roots(x: RVector<f64>) -> Result<RVector<f64>, SexpError> {
    ///     Ok(x.filter(|v| *v > 0.0)?.map(f64::sqrt))
    /// }
    /// ```
    pub fn filter(&self, keep: impl FnMut(&T) -> bool) -> Result<Self, SexpError> {
        let rows = Rows::matching(self, keep)?;
        // SAFETY: as for select; every position came from this vector.
        unsafe {
            let out = rows.column(self.as_sexp());
            Ok(Self::from_storage(out.get(), rows.len()))
        }
    }
}

#[derive(Clone)]
pub(crate) enum Rows {
    Run(Range<usize>),
    Stride {
        first: usize,
        step: usize,
        descending: bool,
        len: usize,
    },
    Indexed(Rc<[usize]>),
    Bitmap(Rc<Bitmap>),
}

// A cumulative count per 512 input rows lets a region seek once, then
// enumerate set bits. Empty pages simply repeat the preceding count.
#[derive(Clone, Default)]
struct Page {
    words: [u64; 8],
    end: usize,
}

pub(crate) struct Bitmap {
    first: usize,
    pages: Box<[Page]>,
}

impl Bitmap {
    // Compare storage, including the rank table and bitmap descriptor. Both
    // representations also pay for the Rc counters. Count in slots so a
    // very long logical input never has to fit an allocation of indices.
    fn cutoff(pages: usize) -> usize {
        (size_of::<Self>() + pages * size_of::<Page>()) / size_of::<usize>()
    }

    fn insert(pages: &mut [Page], offset: usize) {
        pages[offset / 512].words[offset / 64 % 8] |= 1 << (offset % 64);
    }

    fn ranked(first: usize, mut pages: Vec<Page>) -> Self {
        let mut count = 0;
        for page in &mut pages {
            count +=
                usize::try_from(page.words.iter().map(|w| w.count_ones()).sum::<u32>()).unwrap();
            page.end = count;
        }
        Self {
            first,
            pages: pages.into_boxed_slice(),
        }
    }

    fn positions(&self, rank: usize) -> impl Iterator<Item = usize> + '_ {
        let page = self.pages.partition_point(|p| p.end <= rank);
        let mut skip = rank
            - if page == 0 {
                0
            } else {
                self.pages[page - 1].end
            };
        let mut words = self.pages[page..].iter().flat_map(|p| &p.words).enumerate();
        let mut base = 0;
        let mut bits = 0u64;
        std::iter::from_fn(move || {
            while bits == 0 {
                let (i, &word) = words.next()?;
                if skip != 0 {
                    let count = usize::try_from(word.count_ones()).unwrap();
                    if skip >= count {
                        skip -= count;
                        continue;
                    }
                }
                base = self.first + page * 512 + i * 64;
                bits = word;
                while skip != 0 {
                    bits &= bits - 1;
                    skip -= 1;
                }
            }
            let row = base + usize::try_from(bits.trailing_zeros()).unwrap();
            bits &= bits - 1;
            Some(row)
        })
    }
}

/// Increasing positions discovered in a single pass, before the final count
/// is known. Regular runs and strides require no heap allocation.
#[derive(Default)]
pub(super) struct Matches {
    prefix: Range<usize>,
    step: usize,
    indices: Vec<usize>,
    pages: Vec<Page>,
    count: usize,
}

impl Matches {
    pub(super) fn push(&mut self, row: usize) {
        self.count += 1;
        // Expand the regular prefix only if a gap breaks the progression.
        if self.pages.is_empty() && self.indices.is_empty() {
            if self.count == 1 {
                self.prefix = row..row + 1;
                self.step = 1;
                return;
            }
            let gap = row - (self.prefix.end - 1);
            if self.count == 2 {
                self.step = gap;
            }
            if self.step == gap {
                self.prefix.end = row + 1;
                return;
            }
        }
        let offset = row - self.prefix.start;
        let needed = offset / 512 + 1;
        if needed > self.pages.len() {
            // Stage a sparse tail until growing the bitmap is cheaper than
            // keeping all matches as positions. One distant match is cheap.
            if self.count <= Bitmap::cutoff(needed) {
                self.indices.push(row);
                return;
            }
            let first_page = self.pages.is_empty();
            self.pages.resize(needed, Page::default());
            if first_page {
                for prev in self.prefix.clone().step_by(self.step) {
                    Bitmap::insert(&mut self.pages, prev - self.prefix.start);
                }
            }
            for prev in std::mem::take(&mut self.indices) {
                Bitmap::insert(&mut self.pages, prev - self.prefix.start);
            }
        }
        Bitmap::insert(&mut self.pages, offset);
    }
}

impl From<Matches> for Rows {
    fn from(matches: Matches) -> Self {
        let Matches {
            prefix,
            step,
            indices,
            pages,
            count,
        } = matches;
        if pages.is_empty() {
            return if !indices.is_empty() {
                Self::Indexed(prefix.step_by(step).chain(indices).collect())
            } else if step <= 1 {
                Self::Run(prefix)
            } else {
                Self::regular(prefix.start, prefix.end - 1, count)
            };
        }
        let bitmap = Bitmap::ranked(prefix.start, pages);
        if indices.is_empty() {
            return Self::Bitmap(Rc::new(bitmap));
        }
        // A sparse tail outlasted the scan. Expand the prefix once, without
        // consulting the key again, rather than retaining two lookup paths.
        let mut positions = Vec::with_capacity(count);
        positions.extend(bitmap.positions(0));
        positions.extend(indices);
        Self::Indexed(positions.into())
    }
}

impl Rows {
    pub(crate) fn project<I: IndexRange>(
        source_len: usize,
        positions: impl FnOnce(Range<usize>) -> I,
    ) -> Result<Self, SexpError> {
        Self::from_positions(positions(0..source_len), source_len).map_err(|index| {
            format!("row index out of bounds: {index} for length {source_len}").into()
        })
    }

    fn from_positions(mut indices: impl IndexRange, source_len: usize) -> Result<Self, usize> {
        let len = indices.len();
        let Some(first) = indices.next() else {
            return Ok(Self::Run(0..0));
        };
        let last = indices.next_back().unwrap_or(first);
        // The caller can return a different range. Both ends must fit;
        // every intermediate position is between them by construction.
        if first.max(last) >= source_len {
            return Err(first.max(last));
        }
        Ok(Self::regular(first, last, len))
    }

    fn regular(first: usize, last: usize, len: usize) -> Self {
        if last.checked_sub(first) == Some(len - 1) {
            // Includes the singleton case, where there is no stride.
            return Self::Run(first..last + 1);
        }
        Self::Stride {
            first,
            step: first.abs_diff(last) / (len - 1),
            descending: last < first,
            len,
        }
    }

    pub(crate) fn checked(indices: &[usize], len: usize) -> Result<Self, SexpError> {
        crate::into_r_error::r_length(indices.len()).map_err(|e| e.to_string())?;
        let mut errors = ElementErrors::default();
        let Some(&first) = indices.first() else {
            return Ok(Self::Run(0..0));
        };
        let mut previous = first;
        let mut step = 0;
        let mut regular = true;
        let mut increasing = true;
        for (i, &row) in indices.iter().enumerate() {
            if row >= len {
                errors.push(
                    i,
                    format!("row index out of bounds: {row} for length {len}").into(),
                );
            }
            increasing &= i == 0 || previous < row;
            if i == 1 {
                step = row.abs_diff(first);
                // Repeated rows need the frame's duplicate-name check.
                regular = step != 0;
            } else if i > 1 && regular {
                regular = row.abs_diff(previous) == step && (row < previous) == (previous < first);
            }
            previous = row;
        }
        errors.into_result((), "element")?;
        if regular {
            return Ok(Self::regular(first, previous, indices.len()));
        }
        // A bitmap preserves neither repetitions nor permutations. For a
        // sorted slice only its span matters, not the length of the source.
        if increasing {
            let pages = (previous - first + 1).div_ceil(512);
            if indices.len() > Bitmap::cutoff(pages) {
                let mut pages = vec![Page::default(); pages];
                for &row in indices {
                    Bitmap::insert(&mut pages, row - first);
                }
                return Ok(Self::Bitmap(Rc::new(Bitmap::ranked(first, pages))));
            }
        }
        Ok(Self::Indexed(Rc::from(indices)))
    }

    pub(crate) fn matching<T: MapElement>(
        v: &RVector<T>,
        mut keep: impl FnMut(&T) -> bool,
    ) -> Result<Self, SexpError> {
        let mut rows = Matches::default();
        let mut errors = ElementErrors::default();
        let mut block = [T::Raw::R_NA; BLOCK];
        for start in (0..v.len()).step_by(BLOCK) {
            let slots = &mut block[..BLOCK.min(v.len() - start)];
            // SAFETY: typed, rooted input and a private, bounded destination.
            let mut failed = unsafe { super::map::Rejected::read::<T>(v.as_sexp(), start, slots)? };
            for (i, &slot) in slots.iter().enumerate() {
                let row = start + i;
                let value = match failed.decode::<T>(row, slot) {
                    Ok(value) => value,
                    Err(e) => {
                        errors.push(row, e);
                        continue;
                    }
                };
                if keep(&value) {
                    rows.push(row);
                }
            }
        }
        errors.into_result((), "element")?;
        Ok(rows.into())
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Run(range) => range.len(),
            Self::Stride { len, .. } => *len,
            Self::Indexed(idx) => idx.len(),
            Self::Bitmap(bits) => bits.pages.last().unwrap().end,
        }
    }

    pub(super) fn positions(&self, start: usize) -> impl Iterator<Item = usize> + '_ {
        let mut bitmap = match self {
            Self::Bitmap(bits) => Some(bits.positions(start)),
            _ => None,
        };
        (start..self.len()).map(move |i| match self {
            Self::Run(range) => range.start + i,
            Self::Stride {
                first,
                step,
                descending,
                ..
            } => {
                if *descending {
                    first - i * step
                } else {
                    first + i * step
                }
            }
            Self::Indexed(idx) => idx[i],
            Self::Bitmap(_) => bitmap.as_mut().unwrap().next().unwrap(),
        })
    }

    /// Select a flat column including its names, dropping any dimensions.
    /// SAFETY: `x` is rooted on R's thread and the selection fits it.
    pub(crate) unsafe fn column(&self, x: SEXP) -> OwnedProtect {
        // No trailing axes: no stride and no length callback needed.
        let out = unsafe { self.gather(x, 0, 1) };
        let names = x.get_names();
        if !names.is_nil() {
            let names = unsafe { OwnedProtect::new(names) };
            // Keep the same positions as the values, including repetitions.
            out.set_names(unsafe { self.values(names.get(), 0, 1) }.get());
        }
        out
    }

    /// The selected elements with the attributes of `x`, except its names and
    /// dimensions. As with R's `[`, a time series becomes a plain vector: its
    /// `tsp` describes all rows.
    /// SAFETY: `x` is a rooted column and the indices fit its first axis.
    pub(crate) unsafe fn gather(&self, x: SEXP, stride: usize, trailing: usize) -> OwnedProtect {
        let out = unsafe { self.values(x, stride, trailing) };
        out.copy_most_attrib(x);
        let tsp = SEXP::tsp_symbol();
        if !x.get_attr(tsp).is_nil() {
            out.set_attr(tsp, SEXP::nil());
            // `ts()` gives a matrix the class c("mts", "ts", "matrix", "array").
            let class = x.get_class();
            let kept: Vec<&str> = (0..class.xlength())
                .filter_map(|i| crate::list::text_name(class.string_elt(i)))
                .filter(|name| !matches!(*name, "mts" | "ts" | "matrix" | "array"))
                .collect();
            let class = unsafe { OwnedProtect::new(kept.into_sexp()) };
            out.set_class(if class.xlength() == 0 {
                SEXP::nil()
            } else {
                class.get()
            });
        }
        out
    }

    /// As for `gather`, but without attributes. Names and dimnames are
    /// plain character data, even when the source has attributes of its own.
    ///
    /// Up to [`COPY_UP_TO`] irregular slots of an ordinary vector are copied;
    /// everything else is a view.
    /// SAFETY: the source is rooted and the selected positions fit it.
    pub(crate) unsafe fn values(&self, x: SEXP, stride: usize, trailing: usize) -> OwnedProtect {
        let len = self
            .len()
            .checked_mul(trailing)
            .expect("selection too large");
        let n = crate::into_r_error::r_length(len).expect("selection exceeds R vector limit");
        let kind = x.type_of();
        if (1..=COPY_UP_TO).contains(&len) && !x.is_altrep() {
            let starts = (0..trailing).map(|axis| axis * stride);
            // SAFETY: caller contract.
            match self {
                Self::Indexed(rows) => {
                    let slots = starts.flat_map(|start| rows.iter().map(move |row| start + row));
                    return unsafe { copied(x, n, slots) };
                }
                Self::Bitmap(bits) => {
                    let slots =
                        starts.flat_map(|start| bits.positions(0).map(move |row| start + row));
                    return unsafe { copied(x, n, slots) };
                }
                Self::Run(_) | Self::Stride { .. } => (),
            }
        }
        let mut selection = Gather {
            rows: self.clone(),
            stride,
            len,
        };
        macro_rules! native {
            ($t:ty) => {{
                // SAFETY: the match fixes the physical family, independently of
                // the logical Rust type (e.g. factors or widened Option<i32>).
                let mut source = x;
                Source(x).with_fill::<$t>(|input, producer| {
                    if let Some(inner) = (producer as &dyn std::any::Any).downcast_ref::<Gather>()
                        && selection.compose(inner)
                    {
                        source = input;
                    }
                });
                let vector = unsafe { <$t>::mapped(source, len, selection) };
                vector.into_sexp()
            }};
        }
        let result = match kind {
            // Empty outputs don't keep even a single source column alive.
            _ if len == 0 => unsafe { sys::Rf_allocVector(kind, n) },
            SEXPTYPE::INTSXP => native!(i32),
            SEXPTYPE::REALSXP => native!(f64),
            SEXPTYPE::LGLSXP => native!(RLogical),
            SEXPTYPE::RAWSXP => native!(u8),
            SEXPTYPE::CPLXSXP => native!(Rcomplex),
            SEXPTYPE::STRSXP => unsafe { SelectedStrings::select(x, selection) },
            SEXPTYPE::VECSXP => unsafe { SelectedList::select(x, selection) },
            _ => panic!("unsupported column storage: {kind:?}"),
        };
        unsafe { OwnedProtect::new(result) }
    }
}

/// A larger irregular selection is a view, so that filtering a wide table takes
/// neither time nor memory for columns nobody reads. For a small piece, such as
/// one group, a copy is cheaper than the view itself.
const COPY_UP_TO: usize = 1024;

/// The `n` slots of an ordinary `x` that `slots` names, in a fresh ordinary
/// vector.
/// SAFETY: `x` is rooted, on R's thread, and `slots` yields `n` positions.
unsafe fn copied(x: SEXP, n: R_xlen_t, slots: impl Iterator<Item = usize>) -> OwnedProtect {
    let len = x.len();
    let slots = slots.inspect(|&slot| assert!(slot < len, "column shortened after selection"));
    let count = usize::try_from(n).unwrap();
    macro_rules! native {
        ($t:ty) => {{
            let (out, cells) = unsafe { crate::into_r::alloc_r_vector_unchecked::<$t>(count) };
            // SAFETY: an ordinary vector's storage; nothing below allocates.
            let source = unsafe { <$t>::dataptr_or_null(x) };
            for (cell, slot) in cells.iter_mut().zip(slots) {
                cell.write(unsafe { *source.add(slot) });
            }
            unsafe { OwnedProtect::new(out) }
        }};
    }
    macro_rules! pointers {
        ($alloc:ident, $get:ident, $set:ident) => {{
            let out = unsafe { OwnedProtect::new(SEXP::$alloc(n)) };
            for (i, slot) in (0..n).zip(slots) {
                out.$set(i, x.$get(R_xlen_t::try_from(slot).unwrap()));
            }
            out
        }};
    }
    match x.type_of() {
        SEXPTYPE::INTSXP => native!(i32),
        SEXPTYPE::REALSXP => native!(f64),
        SEXPTYPE::LGLSXP => native!(RLogical),
        SEXPTYPE::RAWSXP => native!(u8),
        SEXPTYPE::CPLXSXP => native!(Rcomplex),
        SEXPTYPE::STRSXP => pointers!(alloc_strsxp, string_elt, set_string_elt),
        SEXPTYPE::VECSXP => pointers!(alloc_list, vector_elt, set_vector_elt),
        kind => panic!("unsupported column storage: {kind:?}"),
    }
}

/// The list that a selected list column reads: its source, or its own values
/// once it has them. `None` for any other vector. The source can hold elements
/// that are not selected.
/// SAFETY: `x` is rooted, on R's thread.
pub(crate) unsafe fn selected_list(x: SEXP) -> Option<SEXP> {
    if x.type_of() != SEXPTYPE::VECSXP
        || !x.is_altrep()
        || !unsafe {
            <SelectedList as crate::altrep::RegisterAltrep>::get_or_init_class().inherits(x)
        }
    {
        return None;
    }
    let values = unsafe { x.altrep_data2_raw() };
    if !values.is_nil() {
        return Some(values);
    }
    let owner = unsafe { crate::altrep_data1_as::<SelectedList>(x) }.unwrap();
    // A generated list can still produce arbitrary aliases. Its sidecar is
    // only a partial cache, not a preflightable source list.
    if matches!(owner.borrow().source_kind, PointerSource::Generated { .. }) {
        return None;
    }
    Some(SelectedList::source(&owner).0)
}

struct Gather {
    rows: Rows,
    stride: usize,
    len: usize,
}

impl Gather {
    // Compose only on matching axes. A flat selection from a projected
    // matrix may cross columns, and therefore is not necessarily a stride.
    fn compose(&mut self, inner: &Self) -> bool {
        if !(self.stride == 0 && inner.stride == 0
            || self.stride == inner.rows.len() && inner.stride != 0)
        {
            return false;
        }
        for rows in [&self.rows, &inner.rows] {
            if !matches!(rows, Rows::Run(_) | Rows::Stride { .. }) {
                return false;
            }
        }
        let len = self.rows.len();
        let at = |i| {
            let row = self.rows.positions(i).next().unwrap();
            inner.rows.positions(row).next().unwrap()
        };
        self.rows = Rows::regular(at(0), at(len - 1), len);
        self.stride = inner.stride;
        true
    }
}

impl<T: RNativeType + MapElement<Raw = T>> Fill<T> for Gather {
    fn read_into(&self, src: SEXP, mut start: usize, mut dst: &mut [T], report: &mut Report<'_>) {
        let rows = self.rows.len();
        let source = Source(src);
        // Split only at axis boundaries. No division or rank search per row.
        while !dst.is_empty() {
            let (base, pos) = if self.stride == 0 {
                (0, start)
            } else {
                (start / rows * self.stride, start % rows)
            };
            let (out, rest) = dst.split_at_mut(dst.len().min(rows - pos));
            start += out.len();
            dst = rest;
            if !src.is_altrep() {
                let len = src.len();
                // SAFETY: the source is ordinary and rooted, and the private
                // destination is disjoint. No R calls while using the pointer.
                let ptr = unsafe { T::dataptr_or_null(src) };
                if let Rows::Run(range) = &self.rows {
                    let offset = base + range.start + pos;
                    assert!(
                        offset + out.len() <= len,
                        "column shortened after selection"
                    );
                    unsafe {
                        std::ptr::copy_nonoverlapping(ptr.add(offset), out.as_mut_ptr(), out.len())
                    };
                } else {
                    for (slot, row) in out.iter_mut().zip(self.rows.positions(pos)) {
                        let index = base + row;
                        assert!(index < len, "column shortened after selection");
                        *slot = unsafe { *ptr.add(index) };
                    }
                }
                continue;
            }
            // Give mapped producers the full contiguous destination so one
            // diagnostic covers the whole request. copy_range bounds reads
            // from foreign providers. The reversed case uses the same range.
            let contiguous = match &self.rows {
                Rows::Run(range) => Some((base + range.start + pos, false)),
                Rows::Stride {
                    first,
                    step: 1,
                    descending: true,
                    ..
                } => Some((base + first + 1 - pos - out.len(), true)),
                _ => None,
            };
            // Resolve once per axis. Reentrant code can publish a buffer
            // between runs, after which the R values take precedence.
            let mut gather = |producer: Option<(SEXP, &dyn Fill<T>)>| {
                let first = start - out.len();
                let mut read = |offset: usize, dest: usize, reverse: bool, chunk: &mut [T]| {
                    if let Some((input, fill)) = producer
                        && unsafe { src.altrep_data2_raw() }.is_nil()
                    {
                        match report {
                            Report::Batch(_) => fill.read_into(input, offset, chunk, report),
                            Report::Slots(emit) => {
                                let n = chunk.len();
                                fill.read_into(
                                    input,
                                    offset,
                                    chunk,
                                    &mut Report::Slots(&mut |slot, e| {
                                        let i = slot - offset;
                                        emit(first + dest + if reverse { n - 1 - i } else { i }, e);
                                    }),
                                );
                            }
                        }
                    } else if let [slot] = chunk {
                        *slot = source
                            .try_one(offset)
                            .unwrap_or_else(|e| panic!("element {}: {e}", offset + 1));
                    } else {
                        // SAFETY: admitted and rooted as above, and no active producer.
                        unsafe { T::fill(src, offset, chunk) }.unwrap_or_else(|e| panic!("{e}"));
                    }
                };
                if let Some((offset, reverse)) = contiguous {
                    read(offset, 0, reverse, out);
                    if reverse {
                        out.reverse();
                    }
                    return;
                }
                // Never fetch skipped values: even one can raise an R condition.
                let mut selected = self.rows.positions(pos).take(out.len()).peekable();
                let mut offset = 0;
                while let Some(row) = selected.next() {
                    let mut n = 1;
                    while n < BLOCK && selected.next_if_eq(&(row + n)).is_some() {
                        n += 1;
                    }
                    read(base + row, offset, false, &mut out[offset..offset + n]);
                    offset += n;
                }
            };
            if !source.with_fill(|input, fill| gather(Some((input, fill)))) {
                gather(None);
            }
        }
    }
}

enum PointerSource {
    Selection(Gather),
    Generated {
        len: usize,
        read: Box<dyn Fn(SEXP, usize) -> Result<SEXP, String>>,
    },
}

/// The producer and its R-visible cache are shared across duplicates. Only
/// complete, private writable snapshots enter data2.
///
/// # Safety
/// `kind` and the rooted children returned by `read` match T's storage.
pub(super) unsafe fn generated<T>(
    kind: SEXPTYPE,
    len: usize,
    read: impl Fn(SEXP, usize) -> Result<SEXP, String> + 'static,
) -> RVector<T> {
    let source_kind = PointerSource::Generated {
        len,
        read: Box::new(read),
    };
    let holder = unsafe { OwnedProtect::new(SEXP::alloc_list(1)) };
    let source = Sidecar::new(Source(holder.get()));
    let x = match kind {
        SEXPTYPE::STRSXP => SelectedStrings {
            source_kind,
            source,
        }
        .into_sexp(),
        SEXPTYPE::VECSXP => SelectedList {
            source_kind,
            source,
        }
        .into_sexp(),
        _ => unreachable!(),
    };
    unsafe { RVector::from_storage(x, len) }
}

// Forward R pointers, not UTF-8 or converted list values. data1 is immutable;
// data2, once published, is a complete private R vector. R traces both edges.
macro_rules! selected_pointer {
    ($class:ident, $derive:ident, $family:ident, $infer:ident, $alloc:ident, $get:ident, $set:ident) => {
        #[derive(miniextendr_macros::$derive)]
        #[altrep(manual, no_lowlevel)]
        struct $class {
            source_kind: PointerSource,
            #[r_data(ref)]
            source: Sidecar<Source>,
        }

        impl Altrep for $class {
            fn length(x: SEXP) -> R_xlen_t {
                unsafe {
                    Self::with_altrep_data(x, |v| {
                        R_xlen_t::try_from(match &v.source_kind {
                            PointerSource::Selection(g) => g.len,
                            PointerSource::Generated { len, .. } => *len,
                        })
                        .unwrap()
                    })
                }
            }
            const HAS_DUPLICATE: bool = true;
            fn duplicate(x: SEXP, _: bool) -> SEXP {
                unsafe { crate::altrep_impl::duplicate_altrep_snapshot(x) }
            }
        }

        impl $class {
            unsafe fn select(x: SEXP, mut selection: Gather) -> SEXP {
                use crate::altrep::RegisterAltrep;
                let mut source = x;
                if x.is_altrep() && unsafe { Self::get_or_init_class().inherits(x) } {
                    let owner = unsafe { crate::altrep_data1_as::<Self>(x) }.unwrap();
                    if unsafe { x.altrep_data2_raw() }.is_nil()
                        && let PointerSource::Selection(inner) = &owner.borrow().source_kind
                        && selection.compose(inner)
                    {
                        source = Self::source(&owner).0;
                    }
                }
                Self {
                    source_kind: PointerSource::Selection(selection),
                    source: Sidecar::new(Source(source)),
                }
                .into_sexp()
            }

            fn materialize(x: SEXP) -> SEXP {
                unsafe {
                    let cached = x.altrep_data2_raw();
                    if !cached.is_nil() {
                        return cached;
                    }
                    let n = Self::length(x);
                    let out = OwnedProtect::new(SEXP::$alloc(n));
                    for i in 0..n {
                        out.$set(i, Self::elt(x, i));
                    }
                    // A reentrant write during an element read takes precedence.
                    if x.altrep_data2_raw().is_nil() {
                        x.set_altrep_data2(out.get());
                    }
                    x.altrep_data2_raw()
                }
            }
        }

        impl AltVec for $class {
            const HAS_DATAPTR: bool = true;
            fn dataptr(x: SEXP, _: bool) -> *mut std::ffi::c_void {
                unsafe { sys::DATAPTR_RO(Self::materialize(x)).cast_mut() }
            }
        }

        impl $class {
            // A scalar error names the generating position, not any intermediate
            // selection. Batches attach their own positions to the bare cause.
            fn read(x: SEXP, i: R_xlen_t, batch: bool) -> Result<SEXP, String> {
                unsafe {
                    let cached = x.altrep_data2_raw();
                    if !cached.is_nil() {
                        return Ok(cached.$get(i));
                    }
                    let (src, index) = {
                        let owner = crate::altrep_data1_as::<Self>(x).unwrap();
                        let borrowed = owner.borrow();
                        let selection = match &borrowed.source_kind {
                            PointerSource::Selection(g) => g,
                            PointerSource::Generated { read, .. } => {
                                let result =
                                    read(Self::source(&owner).0, usize::try_from(i).unwrap());
                                return if batch {
                                    result
                                } else {
                                    result
                                        .map_err(|message| format!("element {}: {message}", i + 1))
                                };
                            }
                        };
                        let rows = selection.rows.len();
                        let i = usize::try_from(i).unwrap();
                        let index = i / rows * selection.stride
                            + selection.rows.positions(i % rows).next().unwrap();
                        (Self::source(&owner).0, R_xlen_t::try_from(index).unwrap())
                    };
                    assert!(index < src.xlength(), "column shortened after selection");
                    child(src, index, batch)
                }
            }
        }

        impl $family for $class {
            fn elt(x: SEXP, i: R_xlen_t) -> SEXP {
                Self::read(x, i, false).unwrap_or_else(|message| {
                    crate::unwind_protect::return_altrep_error(crate::condition::plain_err_parts(
                        message,
                    ))
                })
            }
            const HAS_SET_ELT: bool = true;
            fn set_elt(x: SEXP, i: R_xlen_t, v: SEXP) {
                let value = unsafe { OwnedProtect::new(v) };
                Self::materialize(x).$set(i, value.get());
            }
        }
        crate::$infer!($class);
    };
}
selected_pointer!(
    SelectedStrings,
    AltrepString,
    AltString,
    impl_inferbase_string,
    alloc_strsxp,
    string_elt,
    set_string_elt
);
selected_pointer!(
    SelectedList,
    AltrepList,
    AltList,
    impl_inferbase_list,
    alloc_list,
    vector_elt,
    set_vector_elt
);

/// The lazy vector above that `x` is or wraps: these can refuse one element
/// and still give the others. `None` for any other vector.
/// SAFETY: `x` is a rooted character or list vector, on R's thread.
unsafe fn refusing(x: SEXP) -> Option<SEXP> {
    use crate::altrep::RegisterAltrep;
    if !x.is_altrep() {
        return None;
    }
    // Only R's wrappers hold a vector of their own type. Asking a class for
    // its name costs more than reading an element, so do it for those alone.
    let data = unsafe { x.altrep_data1_raw() };
    let kind = x.type_of();
    let inner = if data.is_external_ptr() {
        x
    } else if data.type_of() == kind {
        unsafe { super::unwrapped(x) }
    } else {
        return None;
    };
    if !inner.is_altrep() || !unsafe { inner.altrep_data1_raw() }.is_external_ptr() {
        return None;
    }
    let class = if kind == SEXPTYPE::STRSXP {
        SelectedStrings::get_or_init_class()
    } else {
        SelectedList::get_or_init_class()
    };
    unsafe { class.inherits(inner) }.then_some(inner)
}

/// Whether [`child`] can refuse single elements of `x`. Any other class
/// answers or raises an R error, so a caller can read many in one boundary.
/// SAFETY: as for `child`.
pub(crate) unsafe fn refuses_elements(x: SEXP) -> bool {
    unsafe { refusing(x) }.is_some()
}

// SAFETY: x is a rooted character or list vector, i is in bounds. Call
// inside an R exit boundary and protect the result before allocating.
pub(crate) unsafe fn child(x: SEXP, i: R_xlen_t, batch: bool) -> Result<SEXP, String> {
    let text = x.type_of() == SEXPTYPE::STRSXP;
    if let Some(inner) = unsafe { refusing(x) } {
        let root = unsafe { OwnedProtect::new(inner) };
        // Keep the child rooted through deferred condition handlers just
        // like the scalar ALTREP trampoline, even for an uncached child.
        return crate::altrep_bridge::guarded_altrep_r_call(|| {
            let child = if text {
                SelectedStrings::read(root.get(), i, batch)
            } else {
                SelectedList::read(root.get(), i, batch)
            };
            child.map(|value| unsafe { OwnedProtect::new(value) })
        })
        .map(|child| child.get());
    }
    Ok(if text {
        x.string_elt(i)
    } else {
        x.vector_elt(i)
    })
}
