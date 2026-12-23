//! One immutable row selection, shared by the selected columns and their copies.
use super::map::{Family, Source};
use super::{BLOCK, ElementErrors, MapInput, RVector, RVectorElement};
use crate::altrep_data::AltrepExtract;
use crate::altrep_traits::{AltList, AltString, AltVec, Altrep};
use crate::externalptr::Sidecar;
use crate::{
    IntoR, OwnedProtect, R_xlen_t, RLogical, RNativeType, Rcomplex, SEXP, SEXPTYPE, SexpError,
    SexpExt, sys,
};
use std::{ops::Range, rc::Rc};

impl<T: RVectorElement> RVector<T> {
    /// Select zero-based positions in output order, with repetitions. The
    /// vector keeps its storage type, class, levels and selected names; like
    /// `get`, positions in a matrix refer to its flat column-major sequence.
    /// The result has no dimensions. Bounds are checked before reading values.
    pub fn select(&self, indices: &[usize]) -> Result<Self, SexpError> {
        let rows = Rows::checked(indices, self.len())?;
        // SAFETY: the handle roots the source and selection preserves T's storage.
        unsafe {
            let out = rows.column(self.as_sexp());
            Ok(Self::from_storage(out.get(), rows.len()))
        }
    }
}

impl<T: MapInput> RVector<T> {
    /// Scan once in bounded blocks to determine the length. Retain positions,
    /// not the predicate or the decoded values. Subsequent reads use the source.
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
    Indexed(Rc<[usize]>),
}

impl Rows {
    pub(crate) fn checked(indices: &[usize], len: usize) -> Result<Self, SexpError> {
        crate::into_r_error::r_length(indices.len()).map_err(|e| e.to_string())?;
        let mut errors = ElementErrors::default();
        let start = indices.first().copied().unwrap_or(0);
        let mut run = true;
        for (i, &row) in indices.iter().enumerate() {
            if row >= len {
                errors.push(
                    i,
                    format!("row index out of bounds: {row} for length {len}").into(),
                );
            }
            run &= row.checked_sub(start) == Some(i);
        }
        errors.into_result((), "element")?;
        Ok(if run {
            Self::Run(start..start + indices.len())
        } else {
            Self::Indexed(Rc::from(indices))
        })
    }

    pub(crate) fn matching<T: MapInput>(
        v: &RVector<T>,
        mut keep: impl FnMut(&T) -> bool,
    ) -> Result<Self, SexpError> {
        let mut range = 0..0;
        let mut indices: Option<Vec<usize>> = None;
        let mut errors = ElementErrors::default();
        let mut block = [T::Raw::R_NA; BLOCK];
        for start in (0..v.len()).step_by(BLOCK) {
            let slots = &mut block[..BLOCK.min(v.len() - start)];
            // SAFETY: typed, rooted input and a private, bounded destination.
            unsafe { T::fill(v.as_sexp(), start, slots)? };
            for (i, &slot) in slots.iter().enumerate() {
                let row = start + i;
                match T::decode(slot) {
                    Err(e) => errors.push(row, e),
                    Ok(value) if keep(&value) => {
                        if let Some(idx) = &mut indices {
                            idx.push(row);
                        } else if range.is_empty() {
                            range = row..row + 1;
                        } else if range.end == row {
                            range.end += 1;
                        } else {
                            indices = Some(range.clone().chain(std::iter::once(row)).collect());
                        }
                    }
                    Ok(_) => {}
                }
            }
        }
        errors.into_result((), "element")?;
        Ok(match indices {
            None => Self::Run(range),
            Some(idx) => Self::Indexed(Rc::from(idx)),
        })
    }

    pub(crate) fn len(&self) -> usize {
        match self {
            Self::Run(range) => range.len(),
            Self::Indexed(idx) => idx.len(),
        }
    }

    fn at(&self, i: usize) -> usize {
        match self {
            Self::Run(range) => range.start + i,
            Self::Indexed(idx) => idx[i],
        }
    }

    // Names are metadata: R needs them immediately for lookup and row-name repair.
    pub(crate) fn names(&self, names: SEXP) -> OwnedProtect {
        let n = R_xlen_t::try_from(self.len()).unwrap();
        let out = unsafe { OwnedProtect::new(SEXP::alloc_strsxp(n)) };
        for i in 0..n {
            let index = self.at(i.unsigned_abs());
            out.set_string_elt(i, names.string_elt(R_xlen_t::try_from(index).unwrap()));
        }
        out
    }

    /// Select a flat column including its names, dropping any dimensions.
    /// SAFETY: `x` is rooted on R's thread and the selection fits it.
    pub(crate) unsafe fn column(&self, x: SEXP) -> OwnedProtect {
        // No trailing axes: no stride and no length callback needed.
        let out = unsafe { self.gather(x, 0, 1) };
        let names = x.get_names();
        if !names.is_nil() {
            out.set_names(self.names(names).get());
        }
        out
    }

    /// The selected elements with the attributes of `x`, except its names and
    /// dimensions. As with R's `[`, a time series becomes a plain vector: its
    /// `tsp` describes all rows.
    /// SAFETY: `x` is a rooted column and the indices fit its first axis.
    pub(crate) unsafe fn gather(&self, x: SEXP, stride: usize, trailing: usize) -> OwnedProtect {
        let len = self
            .len()
            .checked_mul(trailing)
            .expect("selection too large");
        let n = crate::into_r_error::r_length(len).expect("selection exceeds R vector limit");
        let kind = x.type_of();
        let selection = Gather {
            rows: self.clone(),
            stride,
            len,
        };
        macro_rules! native {
            ($t:ty) => {{
                // SAFETY: the match fixes the physical family, independently of
                // the logical Rust type (e.g. factors or widened Option<i32>).
                let vector = unsafe {
                    <$t>::mapped(x, len, move |src, start, dst| {
                        selection.fill(src, start, dst);
                    })
                };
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
            SEXPTYPE::STRSXP => SelectedStrings {
                selection,
                source: Sidecar::new(Source(x)),
            }
            .into_sexp(),
            SEXPTYPE::VECSXP => SelectedList {
                selection,
                source: Sidecar::new(Source(x)),
            }
            .into_sexp(),
            _ => panic!("unsupported column storage: {kind:?}"),
        };
        let out = unsafe { OwnedProtect::new(result) };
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
    Some(SelectedList::source(&owner).0)
}

struct Gather {
    rows: Rows,
    stride: usize,
    len: usize,
}

impl Gather {
    fn index(&self, i: usize) -> usize {
        if self.stride == 0 {
            return self.rows.at(i);
        }
        let n = self.rows.len();
        (i / n) * self.stride + self.rows.at(i % n)
    }

    fn fill<T: RNativeType + MapInput<Raw = T>>(
        &self,
        src: SEXP,
        mut start: usize,
        mut dst: &mut [T],
    ) {
        // Ordinary R slots are already contiguous. No allocation, R dispatch
        // or user callback between acquiring their pointer and the final read.
        if !src.is_altrep() && matches!(self.rows, Rows::Indexed(_)) {
            let len = src.len();
            // SAFETY: gather checked the native family. src is rooted and
            // the destination is a private block, never part of src.
            let ptr = unsafe { T::dataptr_or_null(src) };
            for (i, slot) in dst.iter_mut().enumerate() {
                let index = self.index(start + i);
                assert!(index < len, "column shortened after selection");
                *slot = unsafe { *ptr.add(index) };
            }
            return;
        }
        let source = Source(src);
        let rows = self.rows.len();
        while !dst.is_empty() {
            let pos = start % rows;
            let offset = self.index(start);
            let limit = dst.len().min(rows - pos).min(BLOCK);
            let mut n = limit;
            if let Rows::Indexed(indices) = &self.rows {
                n = 1;
                while n < limit && indices[pos + n] == indices[pos] + n {
                    n += 1;
                }
            }
            // Never fetch skipped rows, even across an array-axis boundary.
            if n == 1 {
                dst[0] = source.one(offset);
            } else {
                source.read_block::<T>(offset, &mut dst[..n]);
            }
            dst = &mut dst[n..];
            start += n;
        }
    }
}

// Forward R pointers, not UTF-8 or converted list values. data1 is immutable;
// data2, once published, is a complete private R vector. R traces both edges.
macro_rules! selected_pointer {
    ($class:ident, $derive:ident, $family:ident, $infer:ident, $alloc:ident, $get:ident, $set:ident) => {
        #[derive(miniextendr_macros::$derive)]
        #[altrep(manual, no_lowlevel)]
        struct $class {
            selection: Gather,
            #[r_data(ref)]
            source: Sidecar<Source>,
        }

        impl Altrep for $class {
            fn length(x: SEXP) -> R_xlen_t {
                unsafe {
                    Self::with_altrep_data(x, |v| R_xlen_t::try_from(v.selection.len).unwrap())
                }
            }
            const HAS_DUPLICATE: bool = true;
            fn duplicate(x: SEXP, _: bool) -> SEXP {
                unsafe { crate::altrep_impl::duplicate_altrep_snapshot(x) }
            }
        }

        impl $class {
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

        impl $family for $class {
            fn elt(x: SEXP, i: R_xlen_t) -> SEXP {
                unsafe {
                    let cached = x.altrep_data2_raw();
                    if !cached.is_nil() {
                        return cached.$get(i);
                    }
                    let (src, index) = {
                        let owner = crate::altrep_data1_as::<Self>(x).unwrap();
                        let index = owner.borrow().selection.index(usize::try_from(i).unwrap());
                        (Self::source(&owner).0, R_xlen_t::try_from(index).unwrap())
                    };
                    assert!(index < src.xlength(), "column shortened after selection");
                    src.$get(index)
                }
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
