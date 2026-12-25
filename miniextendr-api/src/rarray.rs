//! N-dimensional R arrays with const generic dimension count.
//!
//! This module provides [`RArray<T, NDIM>`], a wrapper around R arrays that
//! tracks the number of dimensions at compile time.
//!
//! # Type Aliases
//!
//! | Alias | Type | R Equivalent |
//! |-------|------|--------------|
//! | [`RArray1D<T>`] | `RArray<T, 1>` | `vector` (with dim) |
//! | [`RMatrix<T>`] | `RArray<T, 2>` | `matrix` |
//! | [`RArray3D<T>`] | `RArray<T, 3>` | `array(..., dim=c(a,b,c))` |
//!
//! # Memory Layout
//!
//! R arrays are stored in **column-major** (Fortran) order. For a 2×3 matrix:
//!
//! ```text
//! Logical layout:     Memory layout:
//! [0,0] [0,1] [0,2]   [0,0] [1,0] [0,1] [1,1] [0,2] [1,2]
//! [1,0] [1,1] [1,2]
//! ```
//!
//! The [`get`][RArray::get] method handles index translation automatically.
//!
//! # Thread Safety
//!
//! **`RArray` is `!Send` and `!Sync`** - it cannot be transferred to or accessed
//! from other threads. This is because the underlying R APIs (`DATAPTR_RO`, etc.)
//! must be called on the R main thread.
//!
//! Every `#[miniextendr]` function runs on R's main thread, so `RArray` /
//! `RMatrix` parameters are read there. No attribute is required.
//!
//! To use the data on other threads (Rayon, `std::thread::spawn`), copy it with
//! [`try_to_vec()`][RVector::try_to_vec] on the main thread. A selection borrows
//! its array, not R's data pointer; use [`RMatrix::column`] or [`RMatrix::row`]
//! to limit a copy or reduction to just one axis.

use crate::from_r::{NativeBorrow, SexpError, SexpLengthError, TryFromSexp};
use crate::{IntoR, RNativeType, RVector, RVectorElement, SEXP, SEXPTYPE, SexpExt, sys};

mod column;
pub use column::MatrixSelection;

/// One-dimensional array. A vector with no dim attribute also has rank one.
pub type RArray1D<T> = RArray<T, 1>;
/// Two-dimensional R array, indexed in column-major order.
pub type RMatrix<T> = RArray<T, 2>;
/// Three-dimensional R array.
pub type RArray3D<T> = RArray<T, 3>;

/// A rooted R vector and its checked dimensions at admission. Cloning shares
/// the root, not a Rust reference to the payload. Reads see current R values.
/// Do not change the length, dimensions or class behind a live handle.
///
/// ```compile_fail,E0277
/// fn assert_send<T: Send>() {}
/// assert_send::<miniextendr_api::RMatrix<f64>>();
/// ```
pub struct RArray<T, const NDIM: usize> {
    values: RVector<T>,
    dims: [usize; NDIM],
}

impl<T, const N: usize> Clone for RArray<T, N> {
    fn clone(&self) -> Self {
        Self {
            values: self.values.clone(),
            dims: self.dims,
        }
    }
}

// A zero anywhere makes the product zero even if earlier axes would overflow.
fn checked_len<const N: usize>(dims: [usize; N]) -> Option<usize> {
    if dims.contains(&0) {
        return Some(0);
    }
    dims.into_iter().try_fold(1usize, usize::checked_mul)
}

impl<T, const N: usize> RArray<T, N> {
    // Check dimensions before invoking the producer. It must return a fresh,
    // unpublished vector: changing attributes through an existing handle could
    // silently reshape every clone. Do not expose this on RVector.
    fn build(
        dims: [usize; N],
        produce: impl FnOnce(usize) -> Result<RVector<T>, SexpError>,
    ) -> Result<Self, SexpError> {
        if N == 0 {
            return Err("an R array needs at least one dimension".into());
        }
        // Rf_dimgets multiplies from the left, even for a later zero axis.
        let mut shape = [0; N];
        let mut len = 1_isize;
        for (out, d) in shape.iter_mut().zip(dims) {
            *out = i32::try_from(d).map_err(|_| format!("array dimension {d} exceeds i32::MAX"))?;
            len = len
                .checked_mul(isize::try_from(d).expect("dimension fits i32"))
                .ok_or("array dimension product exceeds R_xlen_t::MAX")?;
        }
        let expected = usize::try_from(len).expect("nonnegative dimension product");
        let values = produce(expected)?;
        if values.len() != expected {
            return Err(SexpLengthError {
                expected,
                actual: values.len(),
            }
            .into());
        }
        let x = values.as_sexp();
        // SAFETY: keep both roots outside the R calls. The callbacks only
        // capture plain data. As in R's dim<-, remove flat names.
        unsafe {
            let dim = crate::OwnedProtect::new(crate::unwind_protect::call_r_callback(|| {
                shape.into_sexp()
            })?);
            let shape = dim.get();
            crate::unwind_protect::call_r_callback(|| {
                sys::Rf_dimgets(x, shape);
                sys::Rf_setAttrib(x, sys::R_NamesSymbol, sys::R_NilValue);
            })?;
        }
        Ok(Self { values, dims })
    }
}

impl<C: crate::IntoRAltrep> crate::Altrep<C> {
    /// Shape a fresh lazy output in R's column-major order. Does not read the
    /// payload or duplicate it. The result type selects the element reader.
    ///
    /// ```no_run
    /// use miniextendr_api::{Altrep, RMatrix, SexpError};
    /// fn grid() -> Result<RMatrix<i32>, SexpError> {
    ///     Altrep(1..7).with_dim([2, 3])
    /// }
    /// ```
    pub fn with_dim<T: RVectorElement, const N: usize>(
        self,
        dims: [usize; N],
    ) -> Result<RArray<T, N>, SexpError> {
        RArray::build(dims, |_| RVector::try_from(self))
    }

    /// Like [`Self::with_dim`], with optional labels for each axis. Pass
    /// `None` for an unnamed axis. Labels are metadata, not payload elements.
    pub fn with_dimnames<T: RVectorElement, const N: usize, S: AsRef<str>>(
        self,
        dims: [usize; N],
        labels: [Option<&[S]>; N],
    ) -> Result<RArray<T, N>, SexpError> {
        let mut errors = crate::from_r::ElementErrors::default();
        for (i, names) in labels.iter().enumerate() {
            if let Some(names) = names
                && names.len() != dims[i]
            {
                errors.push(
                    i,
                    SexpLengthError {
                        expected: dims[i],
                        actual: names.len(),
                    }
                    .into(),
                );
            }
        }
        errors.into_result((), "dimnames axis")?;
        let array = self.with_dim(dims)?;
        let x = array.as_sexp();
        // The list roots completed axes; only one guard is needed even for
        // many dimensions. Keep both roots outside R's unwind boundary.
        unsafe {
            let rank = isize::try_from(N).expect("rank fits R_xlen_t");
            let names = crate::OwnedProtect::new(crate::unwind_protect::call_r_callback(|| {
                sys::Rf_allocVector(SEXPTYPE::VECSXP, rank)
            })?);
            for (i, axis) in labels.into_iter().enumerate() {
                if let Some(axis) = axis {
                    let labels = crate::into_r::str_iter_to_strsxp(axis.iter().map(AsRef::as_ref));
                    names
                        .get()
                        .set_vector_elt(isize::try_from(i).unwrap(), labels);
                }
            }
            let names = names.get();
            crate::unwind_protect::call_r_callback(|| {
                sys::Rf_dimnamesgets(x, names);
            })?;
        }
        Ok(array)
    }
}

// A lazy frame is an ordinary data.frame. Only a source with a vector
// representation can be shaped, using the same checks as explicit Altrep.
impl<C: crate::IntoRAltrep> crate::Lazy<C> {
    /// Shape a vector as in [`Altrep::with_dim`](crate::Altrep::with_dim).
    pub fn with_dim<T: RVectorElement, const N: usize>(
        self,
        dims: [usize; N],
    ) -> Result<RArray<T, N>, SexpError> {
        crate::Altrep(self.into_inner()).with_dim(dims)
    }

    /// Shape and label a vector as in [`Altrep::with_dimnames`](crate::Altrep::with_dimnames).
    pub fn with_dimnames<T: RVectorElement, const N: usize, S: AsRef<str>>(
        self,
        dims: [usize; N],
        labels: [Option<&[S]>; N],
    ) -> Result<RArray<T, N>, SexpError> {
        crate::Altrep(self.into_inner()).with_dimnames(dims, labels)
    }
}

impl<T> RVector<T> {
    /// Check the current rank and shape, sharing this vector's existing root.
    /// No payload elements are read. An absent `dim` means rank one.
    pub fn array<const N: usize>(&self) -> Result<RArray<T, N>, SexpError> {
        let dim = self.as_sexp().get_dim();
        let mut dims = [0; N];
        if dim.is_nil() {
            if N != 1 {
                return Err(SexpLengthError {
                    expected: N,
                    actual: 1,
                }
                .into());
            }
            dims[0] = self.len();
        } else {
            if dim.type_of() != SEXPTYPE::INTSXP {
                return Err(SexpError::InvalidValue(
                    "expected integer array dimensions".into(),
                ));
            }
            // A reentrant provider can replace the attribute during Length or Elt.
            let _guard = unsafe { crate::OwnedProtect::new(dim) };
            let read = || {
                let actual = dim.len();
                if actual != N {
                    return Err(SexpLengthError {
                        expected: N,
                        actual,
                    }
                    .into());
                }
                let mut shape = [0usize; N];
                for (i, d) in shape.iter_mut().enumerate() {
                    *d = usize::try_from(
                        dim.integer_elt(isize::try_from(i).expect("index below XLENGTH")),
                    )
                    .map_err(|_| SexpError::InvalidValue(format!("invalid array dimension {i}")))?;
                }
                Ok::<_, SexpError>(shape)
            };
            dims = if dim.is_altrep() {
                unsafe { crate::unwind_protect::call_r_callback(read)? }
            } else {
                read()
            }?;
        }
        if checked_len(dims) != Some(self.len()) {
            return Err(SexpError::InvalidValue(
                "array dimensions do not match its length".into(),
            ));
        }
        Ok(RArray {
            values: self.clone(),
            dims,
        })
    }
}

/// Read the same array through another compatible element reader. The
/// dimensions and labels stay on the original object; no cells are read.
impl<T, U: RVectorElement, const N: usize> TryFrom<&RArray<T, N>> for RArray<U, N> {
    type Error = SexpError;

    fn try_from(source: &RArray<T, N>) -> Result<Self, Self::Error> {
        Ok(Self {
            values: RVector::try_from(&source.values)?,
            dims: source.dims,
        })
    }
}

/// Move the array's root without stripping its dimensions or axis labels.
impl<T, const N: usize> From<RArray<T, N>> for crate::RObject {
    fn from(array: RArray<T, N>) -> Self {
        array.values.into()
    }
}

impl<T: RVectorElement, const N: usize> TryFromSexp for RArray<T, N> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = RVector::<T>::NATIVE_BORROW;
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, SexpError> {
        RVector::<T>::try_from_sexp(x)?.array()
    }
}

impl<T: RVectorElement, const N: usize> TryFromSexp for Option<RArray<T, N>> {
    type Error = SexpError;
    const NATIVE_BORROW: Option<NativeBorrow> = RArray::<T, N>::NATIVE_BORROW;
    crate::owned_sexp!();
    fn try_from_sexp(x: SEXP) -> Result<Self, SexpError> {
        Option::<RVector<T>>::try_from_sexp(x)?
            .map(|v| v.array())
            .transpose()
    }
}

impl<T, const N: usize> crate::newtype::IntoROptionElement for RArray<T, N> {
    type Repr = crate::Nullable<Self>;
    fn option_repr(value: Option<Self>) -> Self::Repr {
        crate::Nullable(value)
    }
}

impl<T, const N: usize> IntoR for RArray<T, N> {
    type Error = std::convert::Infallible;
    const OUTLIVES_CALL: bool = RVector::<T>::OUTLIVES_CALL;
    fn try_into_sexp(self) -> Result<SEXP, Self::Error> {
        self.values.try_into_sexp()
    }
}

impl<T, const N: usize> RArray<T, N> {
    /// Original R object. The raw pointer does not itself keep the object alive.
    pub fn as_sexp(&self) -> SEXP {
        self.values.as_sexp()
    }
    /// Flat view in R's storage order. The dim attribute stays on the object.
    pub fn values(&self) -> &RVector<T> {
        &self.values
    }
    /// The dimensions recorded at admission.
    pub fn dims(&self) -> [usize; N] {
        self.dims
    }
    /// Length of the selected axis (zero-based).
    pub fn dim(&self, axis: usize) -> usize {
        self.dims[axis]
    }
    /// Number of slots at admission, without calling the provider again.
    pub fn len(&self) -> usize {
        self.values.len()
    }
    /// Whether any dimension has length zero.
    pub fn is_empty(&self) -> bool {
        self.values.is_empty()
    }
    /// Translate zero-based coordinates into a column-major offset.
    pub fn linear_index(&self, indices: [usize; N]) -> Result<usize, SexpError> {
        let mut index = 0;
        // Admission checked the product. A zero axis rejects every coordinate
        // before any stride is calculated, including for very wide empty arrays.
        for (axis, (&i, &size)) in indices.iter().zip(&self.dims).enumerate() {
            if i >= size {
                return Err(SexpError::InvalidValue(format!(
                    "index {i} out of bounds for dimension {axis} (size {size})"
                )));
            }
        }
        for (i, size) in indices.into_iter().zip(self.dims).rev() {
            index = index * size + i;
        }
        Ok(index)
    }
}

// The first coordinate changes fastest. Decode a region's starting offset
// once; the remaining cells need only carry across axes, as in eager generation.
struct Cells<F, const N: usize> {
    dims: [usize; N],
    len: usize,
    generate: F,
}

impl<F, const N: usize> Cells<F, N> {
    fn coordinates(&self, mut offset: usize) -> [usize; N] {
        self.dims.map(|size| {
            let coord = offset % size;
            offset /= size;
            coord
        })
    }
}

fn advance<const N: usize>(index: &mut [usize; N], dims: [usize; N]) {
    for (i, size) in index.iter_mut().zip(dims) {
        *i += 1;
        if *i < size {
            break;
        }
        *i = 0;
    }
}

impl<T, F: Fn([usize; N]) -> T, const N: usize> crate::IndexedSource for Cells<F, N> {
    type Item = T;
    fn len(&self) -> usize {
        self.len
    }
    fn get(&self, index: usize) -> T {
        (self.generate)(self.coordinates(index))
    }
    fn region(&self, range: std::ops::Range<usize>) -> impl Iterator<Item = T> + '_ {
        let mut index = if range.is_empty() {
            [0; N]
        } else {
            self.coordinates(range.start)
        };
        range.map(move |_| {
            let value = (self.generate)(index);
            advance(&mut index, self.dims);
            value
        })
    }
}

impl<T: crate::rvector::LazyElement, const N: usize> RArray<T, N> {
    /// Generate just the requested cells from zero-based coordinates, in
    /// any order. The generator must be repeatable and own its Rust inputs
    /// as in [`RVector::indexed_fn`]. Only the shape is checked up front.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RMatrix, SexpError};
    /// let diagonal = RMatrix::indexed_fn([1000, 1000], |[i, j]| i == j)?;
    /// assert!(diagonal.get([999, 999])?);
    /// # Ok::<(), SexpError>(())
    /// ```
    pub fn indexed_fn(
        dims: [usize; N],
        generate: impl Fn([usize; N]) -> T + 'static,
    ) -> Result<Self, SexpError> {
        Self::build(dims, |len| {
            RVector::indexed(Cells {
                dims,
                len,
                generate,
            })
        })
    }

    /// Fallible [`Self::indexed_fn`]. Errors are retryable and refer to
    /// one-based column-major positions, as in [`RVector::try_indexed_fn`].
    pub fn try_indexed_fn<E: std::fmt::Display + 'static>(
        dims: [usize; N],
        generate: impl Fn([usize; N]) -> Result<T, E> + 'static,
    ) -> Result<Self, SexpError> {
        Self::build(dims, |len| {
            RVector::try_indexed(Cells {
                dims,
                len,
                generate,
            })
        })
    }

    /// Publish the prefix of `iter` specified by `dims`, in column-major order.
    /// Dimensions are checked before the first read, even for infinite sources.
    pub fn lazy(
        dims: [usize; N],
        iter: impl Iterator<Item = T> + 'static,
    ) -> Result<Self, SexpError> {
        Self::build(dims, |len| RVector::lazy_prefix(iter, len))
    }

    /// As [`Self::lazy`], remembering item errors at their flat positions.
    pub fn try_lazy<E: std::fmt::Display + 'static>(
        dims: [usize; N],
        iter: impl Iterator<Item = Result<T, E>> + 'static,
    ) -> Result<Self, SexpError> {
        Self::build(dims, |len| RVector::try_lazy_prefix(iter, len))
    }
}

impl<T: RVectorElement, const N: usize> IntoIterator for RArray<T, N> {
    type Item = Result<T, SexpError>;
    type IntoIter = crate::rvector::Iter<'static, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.values.into_iter()
    }
}

impl<'a, T: RVectorElement, const N: usize> IntoIterator for &'a RArray<T, N> {
    type Item = Result<T, SexpError>;
    type IntoIter = crate::rvector::Iter<'a, T>;
    fn into_iter(self) -> Self::IntoIter {
        self.values.iter()
    }
}

impl<T: RVectorElement, const N: usize> RArray<T, N> {
    /// Iterate over the flat column-major storage without copying it.
    pub fn iter(&self) -> crate::rvector::Iter<'_, T> {
        self.values.iter()
    }

    /// Read one cell without requesting contiguous storage.
    pub fn get(&self, indices: [usize; N]) -> Result<T, SexpError> {
        self.values.get(self.linear_index(indices)?)
    }
}

impl<T: RNativeType, const N: usize> RArray<T, N> {
    /// Adopt a freshly constructed native array.
    ///
    /// # Safety
    /// On R's thread `x` must be a live, ordinary vector of `T` slots with
    /// exactly the given shape. No ALTREP callbacks may be needed.
    #[cfg(feature = "rayon")]
    pub(crate) unsafe fn from_allocated(x: SEXP, dims: [usize; N]) -> Self {
        Self {
            values: unsafe { RVector::from_storage(x, x.len()) },
            dims,
        }
    }

    /// Borrow contiguous native storage, materializing if necessary.
    ///
    /// # Safety
    /// Prevent mutations, pointer invalidation and R reentry for the borrow.
    pub unsafe fn as_slice(&self) -> &[T] {
        unsafe { self.as_sexp().as_slice() }
    }
    /// Borrow writable contiguous native storage, materializing if necessary.
    ///
    /// # Safety
    /// Ensure exclusive, unshared access and no R reentry for the borrow.
    pub unsafe fn as_slice_mut(&mut self) -> &mut [T] {
        let len = self.len();
        unsafe { crate::from_r::r_slice_mut(T::dataptr_mut(self.as_sexp()), len) }
    }
    /// Write one native slot.
    ///
    /// # Safety
    /// As for [`Self::as_slice_mut`].
    pub unsafe fn set(&mut self, indices: [usize; N], value: T) {
        let i = self
            .linear_index(indices)
            .expect("array index out of bounds");
        unsafe {
            self.as_slice_mut()[i] = value;
        }
    }
}

impl<T> RMatrix<T> {
    /// Rows at admission.
    pub fn nrow(&self) -> usize {
        self.dims[0]
    }
    /// Columns at admission.
    pub fn ncol(&self) -> usize {
        self.dims[1]
    }
}

impl<T: RNativeType> RMatrix<T> {
    /// Write one matrix cell.
    ///
    /// # Safety
    /// As for [`Self::as_slice_mut`].
    pub unsafe fn set_rc(&mut self, row: usize, col: usize, value: T) {
        unsafe {
            self.set([row, col], value);
        }
    }
    /// Borrow one contiguous column, possibly materializing the whole matrix.
    ///
    /// # Safety
    /// As for [`Self::as_slice_mut`].
    pub unsafe fn column_mut(&mut self, col: usize) -> &mut [T] {
        let rows = self.nrow();
        assert!(col < self.ncol(), "column index out of bounds");
        unsafe { &mut self.as_slice_mut()[col * rows..(col + 1) * rows] }
    }
}

// region: Attribute access (equivalent to R's GET_*/SET_* macros)

impl<T, const NDIM: usize> RArray<T, NDIM> {
    // region: Attribute getters

    /// Get the `names` attribute if present.
    ///
    /// Equivalent to R's `GET_NAMES(x)`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid.
    #[inline]
    pub unsafe fn get_names(&self) -> Option<SEXP> {
        // Safety: R_NamesSymbol is a known symbol
        self.as_sexp().get_attr_opt(SEXP::names_symbol())
    }

    /// Get the `class` attribute if present.
    ///
    /// Equivalent to R's `GET_CLASS(x)`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid.
    #[inline]
    pub unsafe fn get_class(&self) -> Option<SEXP> {
        // Safety: R_ClassSymbol is a known symbol
        self.as_sexp().get_attr_opt(SEXP::class_symbol())
    }

    /// Get the `dimnames` attribute if present.
    ///
    /// Equivalent to R's `GET_DIMNAMES(x)`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid.
    #[inline]
    pub unsafe fn get_dimnames(&self) -> Option<SEXP> {
        // Safety: R_DimNamesSymbol is a known symbol
        self.as_sexp().get_attr_opt(SEXP::dimnames_symbol())
    }

    /// Get row names from the `dimnames` attribute.
    ///
    /// Equivalent to R's `GET_ROWNAMES(x)` / `Rf_GetRowNames(x)`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid.
    #[inline]
    pub unsafe fn get_rownames(&self) -> Option<SEXP> {
        unsafe {
            let dimnames = self.as_sexp().get_dimnames();
            if dimnames.is_nil() {
                return None;
            }
            let rownames = sys::Rf_GetRowNames(dimnames);
            if rownames.is_nil() {
                None
            } else {
                Some(rownames)
            }
        }
    }

    /// Get column names from the `dimnames` attribute.
    ///
    /// Equivalent to R's `GET_COLNAMES(x)` / `Rf_GetColNames(x)`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid.
    #[inline]
    pub unsafe fn get_colnames(&self) -> Option<SEXP> {
        unsafe {
            let dimnames = self.as_sexp().get_dimnames();
            if dimnames.is_nil() {
                return None;
            }
            let colnames = sys::Rf_GetColNames(dimnames);
            if colnames.is_nil() {
                None
            } else {
                Some(colnames)
            }
        }
    }
    // endregion

    // region: Attribute setters

    /// Set the `names` attribute.
    ///
    /// Equivalent to R's `SET_NAMES(x, n)`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid and not shared.
    #[inline]
    pub unsafe fn set_names(&mut self, names: SEXP) {
        self.as_sexp().set_names(names);
    }

    /// Set the `class` attribute.
    ///
    /// Equivalent to R's `SET_CLASS(x, n)`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid and not shared.
    #[inline]
    pub unsafe fn set_class(&mut self, class: SEXP) {
        self.as_sexp().set_class(class);
    }

    /// Set the `dimnames` attribute.
    ///
    /// Equivalent to R's `SET_DIMNAMES(x, n)`.
    ///
    /// # Safety
    ///
    /// The SEXP must be valid and not shared.
    #[inline]
    pub unsafe fn set_dimnames(&mut self, dimnames: SEXP) {
        self.as_sexp().set_dimnames(dimnames);
    }
    // endregion
}
// endregion

// region: Allocation

impl<T: crate::rvector::MapInput, const N: usize> RArray<T, N> {
    /// Map native or nullable slots lazily, preserving shape and axis labels, not class
    /// or other attributes. See [`RVector::map`] for the closure contract.
    pub fn map<U: crate::rvector::MapOutput>(&self, f: impl Fn(T) -> U + 'static) -> RArray<U, N> {
        self.shaped_map(self.values.map(f))
    }

    /// Map only requested positions, preserving shape and axis labels. Errors
    /// use one-based column-major positions. See [`RVector::try_map`].
    pub fn try_map<U: crate::rvector::MapOutput, E: std::fmt::Display>(
        &self,
        f: impl Fn(T) -> Result<U, E> + 'static,
    ) -> RArray<U, N> {
        self.shaped_map(self.values.try_map(f))
    }

    /// Pair identical shapes by position. Output labels come from `self`;
    /// names do not align or reorder values. Use [`RVector::zip_map`] on
    /// [`Self::values`] for flat pairing and scalar broadcasting.
    pub fn zip_map<V: crate::rvector::MapInput, U: crate::rvector::MapOutput>(
        &self,
        other: &RArray<V, N>,
        f: impl Fn(T, V) -> U + 'static,
    ) -> Result<RArray<U, N>, SexpError> {
        self.try_zip_map(other, move |a, b| {
            Ok::<_, std::convert::Infallible>(f(a, b))
        })
    }

    /// Fallible [`Self::zip_map`]. Shapes must match before reading either
    /// input. Pair failures use one-based column-major positions and the
    /// result keeps the left axis labels. See [`RVector::try_zip_map`].
    pub fn try_zip_map<
        V: crate::rvector::MapInput,
        U: crate::rvector::MapOutput,
        E: std::fmt::Display,
    >(
        &self,
        other: &RArray<V, N>,
        f: impl Fn(T, V) -> Result<U, E> + 'static,
    ) -> Result<RArray<U, N>, SexpError> {
        if self.dims != other.dims {
            return Err(format!(
                "zip_map requires equal dimensions, got {:?} and {:?}",
                self.dims, other.dims
            )
            .into());
        }
        Ok(self.shaped_map(self.values.try_zip_map(&other.values, f)?))
    }

    // Only attach metadata to a fresh map. Reuse the validated dimensions
    // instead of reconstructing them, including the bare rank-one case.
    fn shaped_map<U>(&self, values: RVector<U>) -> RArray<U, N> {
        let src = self.as_sexp();
        let dst = values.as_sexp();
        let dim = src.get_dim();
        if dim.is_nil() {
            let names = src.get_names();
            if !names.is_nil() {
                dst.set_names(names);
            }
        } else {
            dst.set_dim(dim);
            let names = src.get_dimnames();
            if !names.is_nil() {
                dst.set_dimnames(names);
            }
        }
        RArray {
            values,
            dims: self.dims,
        }
    }
}

impl<T: RNativeType + RVectorElement, const N: usize> RArray<T, N> {
    /// Detach from all aliases and edit the column-major slots. Preserves
    /// dimensions and labels. See [`RVector::make_mut`].
    pub fn make_mut(&mut self) -> Result<&mut [T], SexpError> {
        self.values.make_mut()
    }
}

macro_rules! scoped_array_edit {
    ($t:ty, $view:ty, $replacement:ty) => {
        impl<const N: usize> RArray<$t, N> {
            /// Borrow and edit in column-major order, preserving shape and labels.
            /// See the corresponding `RVector::try_update_with` for replacement rules.
            pub fn try_update_with(
                &mut self,
                edit: impl for<'a> FnMut($view) -> Result<$replacement, SexpError>,
            ) -> Result<(), SexpError> {
                self.values.try_update_with(edit)
            }
        }
    };
}
scoped_array_edit!(String, &'a str, std::borrow::Cow<'a, str>);
scoped_array_edit!(crate::RString, &'a str, std::borrow::Cow<'a, str>);
scoped_array_edit!(
    Option<String>,
    Option<&'a str>,
    Option<std::borrow::Cow<'a, str>>
);
scoped_array_edit!(
    Option<crate::RString>,
    Option<&'a str>,
    Option<std::borrow::Cow<'a, str>>
);
scoped_array_edit!(crate::RObject, crate::Root<'a>, Option<crate::RObject>);

impl<T: RVectorElement, const N: usize> RArray<T, N> {
    /// Replace decoded values in column-major order, preserving shape and
    /// labels. See [`RVector::update`].
    pub fn update(&mut self, edit: impl FnMut(T) -> T) -> Result<(), SexpError> {
        self.values.update(edit)
    }

    /// Like [`Self::update`], but batch errors by one-based linear position.
    /// See [`RVector::try_update`] for the commit and attribute rules.
    pub fn try_update(
        &mut self,
        edit: impl FnMut(T) -> Result<T, SexpError>,
    ) -> Result<(), SexpError> {
        self.values.try_update(edit)
    }

    /// Generate a rooted, ordinary R array directly in column-major order.
    /// The first zero-based coordinate varies fastest. A zero axis means no
    /// calls. Invalid dimensions are rejected before the generator runs.
    ///
    /// ```no_run
    /// # use miniextendr_api::{RMatrix, SexpError};
    /// # fn example() -> Result<(), SexpError> {
    /// let m = RMatrix::from_fn([2, 3], |[row, col]| i32::from(row == col))?;
    /// assert_eq!(m.get([1, 1])?, 1);
    /// # Ok(()) }
    /// ```
    pub fn from_fn(
        dims: [usize; N],
        mut generate: impl FnMut([usize; N]) -> T,
    ) -> Result<Self, SexpError> {
        Self::try_from_fn(dims, |index| Ok(generate(index)))
    }

    /// Like [`Self::from_fn`], collecting all returned errors by one-based
    /// linear position, as in [`RVector::try_from_fn`]. No partial result
    /// is returned. R exits still interrupt generation.
    pub fn try_from_fn(
        dims: [usize; N],
        mut generate: impl FnMut([usize; N]) -> Result<T, SexpError>,
    ) -> Result<Self, SexpError> {
        Self::build(dims, |len| {
            let mut index = [0; N];
            RVector::try_from_fn(len, |_| {
                let result = generate(index);
                // Carry into the next axis even when this cell failed.
                advance(&mut index, dims);
                result
            })
        })
    }
}

impl<T: RNativeType, const NDIM: usize> RArray<T, NDIM> {
    // `new` must offer readable slots, whereas `zeros` needs only one fill.
    unsafe fn filled(dims: [usize; NDIM], value: T) -> Self {
        Self::build(dims, |len| unsafe {
            RVector::init_native(len, |dst: *mut T| {
                for i in 0..len {
                    dst.add(i).write(value);
                }
                Ok(())
            })
        })
        .expect("cannot allocate R array")
    }

    /// Allocate a new R array with the given dimensions.
    ///
    /// The array is allocated. The closure receives a mutable slice to
    /// initialize the data; every element starts as `NA` (`0` for raw).
    ///
    /// # Safety
    ///
    /// Must be called from the R main thread (or via routed FFI).
    /// The returned array retains its own GC root.
    ///
    /// # Example
    ///
    /// ```no_run
    /// use miniextendr_api::{RMatrix, RNativeType};
    /// // SAFETY: run on R's main thread.
    /// let matrix = unsafe { RMatrix::<f64>::new([3, 4], |slots| slots[0] = 1.0) };
    /// assert_eq!(matrix.get([0, 0]).unwrap(), 1.0);
    /// assert_eq!(matrix.get([1, 0]).unwrap().to_bits(), f64::R_NA.to_bits());
    /// ```
    pub unsafe fn new<F>(dims: [usize; NDIM], init: F) -> Self
    where
        F: FnOnce(&mut [T]),
    {
        let mut array = unsafe { Self::filled(dims, T::R_NA) };
        // No other handle to this freshly initialized array exists.
        init(unsafe { array.as_slice_mut() });
        array
    }

    /// Allocate a new R array filled with zeros.
    ///
    /// # Safety
    ///
    /// Must be called from the R main thread (or via routed FFI).
    /// The returned array retains its own GC root.
    pub unsafe fn zeros(dims: [usize; NDIM]) -> Self
    where
        T: Default + Copy,
    {
        unsafe { Self::filled(dims, T::default()) }
    }
}
// endregion

impl<T, const N: usize> std::fmt::Debug for RArray<T, N> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RArray")
            .field("dims", &self.dims)
            .field("sexp", &self.as_sexp())
            .finish()
    }
}

#[cfg(test)]
mod tests;
