//! Checked matrix selections. A selection borrows the rooted handle, never
//! a data pointer, and cannot outlive its matrix.

use super::RMatrix;
use crate::rvector::{Cursor, Iter, Rows};
use crate::{OwnedProtect, RNativeType, RVector, RVectorElement, SexpError, SexpExt};
use std::{borrow::Cow, iter::StepBy, ops::Range};

/// One row or column of an [`RMatrix`], with zero-based indexing. Selecting
/// it reads no elements; iteration requests one element at a time.
/// Convert with `RVector::from(selection)` for a lazy vector that outlives
/// the borrow and drops dimensions as in R’s matrix subsetting.
pub struct MatrixSelection<'a, T> {
    values: &'a RVector<T>,
    start: usize,
    stride: usize,
    // A one-row matrix has stride one in either direction.
    label_axis: isize,
    len: usize,
}

impl<T: RVectorElement> RMatrix<T> {
    /// A column in R's storage order. Does not request a data pointer.
    pub fn column(&self, col: usize) -> Result<MatrixSelection<'_, T>, SexpError> {
        self.columns().nth(col).ok_or_else(|| {
            SexpError::InvalidValue(format!(
                "column index {col} out of bounds for a matrix with {} columns",
                self.ncol()
            ))
        })
    }

    /// All columns in matrix order. Each item borrows this matrix without reading
    /// its cells. Skipping and counting operate on positions only.
    pub fn columns(
        &self,
    ) -> impl DoubleEndedIterator<Item = MatrixSelection<'_, T>>
    + ExactSizeIterator
    + std::iter::FusedIterator
    + Clone {
        Cursor {
            source: move |col| MatrixSelection {
                values: &self.values,
                start: col * self.nrow(),
                stride: 1,
                label_axis: 0,
                len: self.nrow(),
            },
            remaining: 0..self.ncol(),
        }
    }

    /// A row across successive columns. A strided row is never a Rust slice.
    pub fn row(&self, row: usize) -> Result<MatrixSelection<'_, T>, SexpError> {
        self.rows().nth(row).ok_or_else(|| {
            SexpError::InvalidValue(format!(
                "row index {row} out of bounds for a matrix with {} rows",
                self.nrow()
            ))
        })
    }

    /// All rows in matrix order. Each item borrows this matrix without reading
    /// its cells. Skipping and counting operate on positions only.
    pub fn rows(
        &self,
    ) -> impl DoubleEndedIterator<Item = MatrixSelection<'_, T>>
    + ExactSizeIterator
    + std::iter::FusedIterator
    + Clone {
        Cursor {
            source: move |row| MatrixSelection {
                values: &self.values,
                start: row,
                stride: self.nrow(),
                label_axis: 1,
                len: self.ncol(),
            },
            remaining: 0..self.nrow(),
        }
    }
}

impl<'a, T: RVectorElement> MatrixSelection<'a, T> {
    /// Number of cells in this selection.
    pub fn len(&self) -> usize {
        self.len
    }
    /// Whether this row or column contains no cells.
    pub fn is_empty(&self) -> bool {
        self.len == 0
    }
    /// Read one cell by its position in the selection.
    pub fn get(&self, i: usize) -> Result<T, SexpError> {
        if i >= self.len {
            return Err(SexpError::InvalidValue(format!(
                "index {i} out of bounds for a selection of length {}",
                self.len
            )));
        }
        self.values.get(self.start + i * self.stride)
    }
    /// Iterate over positions before reading their values. As on [`RVector::iter`],
    /// `nth`, `nth_back` and `last` request only the chosen cell; `count`
    /// requests none. The iterator borrows the matrix, not the selection.
    pub fn iter(&self) -> Iter<'a, T, StepBy<Range<usize>>> {
        // A column ends at start + len. A row runs to the end of the
        // matrix with a stride of nrow, including for a one-row matrix.
        let end = if self.stride == 1 {
            self.start + self.len
        } else {
            self.values.len()
        };
        Iter {
            source: Cow::Borrowed(self.values).into(),
            remaining: (self.start..end).step_by(self.stride),
        }
    }
}

/// Copy only the selected cells, reporting errors at their original positions.
impl<T: RVectorElement> TryFrom<&MatrixSelection<'_, T>> for Vec<T> {
    type Error = SexpError;

    fn try_from(source: &MatrixSelection<'_, T>) -> Result<Self, Self::Error> {
        if source.is_empty() {
            return Ok(Self::new());
        }
        // SAFETY: the validated shape bounds the last selected cell, whether
        // these are consecutive positions in a column or a strided row.
        let end = source.start + (source.len - 1) * source.stride + 1;
        unsafe { T::copy(source.values, source.start..end, source.stride) }
    }
}

impl<T: RVectorElement> TryFrom<MatrixSelection<'_, T>> for Vec<T> {
    type Error = SexpError;

    fn try_from(source: MatrixSelection<'_, T>) -> Result<Self, Self::Error> {
        Self::try_from(&source)
    }
}

/// Keep the selected cells lazy and trace their source through R. Unlike
/// [`MatrixSelection::try_copy_to_r`], this works for all element types.
impl<T: RVectorElement> From<MatrixSelection<'_, T>> for RVector<T> {
    fn from(selection: MatrixSelection<'_, T>) -> Self {
        let MatrixSelection {
            values,
            start,
            stride,
            len,
            label_axis,
        } = selection;
        let rows = if stride == 1 {
            Rows::Run(start..start + len)
        } else {
            Rows::Stride {
                first: start,
                step: stride,
                descending: false,
                len,
            }
        };
        // SAFETY: row/column checked the fixed coordinate and computed the
        // remaining positions from the validated shape. The matrix roots
        // the input and gather preserves its storage, class and levels.
        unsafe {
            let out = rows.gather(values.as_sexp(), 0, 1);
            let labels = values.as_sexp().get_dimnames();
            if !labels.is_nil() {
                let names = OwnedProtect::new(labels.vector_elt(label_axis));
                if len == 1 {
                    // R's DropDims keeps a single name only if unambiguous.
                    // The flat offset is also the fixed-axis index here.
                    let fixed = OwnedProtect::new(labels.vector_elt(1 - label_axis));
                    if fixed.is_nil() && !names.is_nil() {
                        out.set_names(names.get());
                    } else if !fixed.is_nil() && names.is_nil() {
                        out.set_names(Rows::Run(start..start + 1).values(fixed.get(), 0, 1).get());
                    }
                } else if !names.is_nil() {
                    out.set_names(names.get());
                }
            }
            Self::from_storage(out.get(), len)
        }
    }
}

impl<'a, T: RVectorElement> IntoIterator for MatrixSelection<'a, T> {
    type Item = Result<T, SexpError>;
    type IntoIter = Iter<'a, T, StepBy<Range<usize>>>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<'a, T: RVectorElement> IntoIterator for &MatrixSelection<'a, T> {
    type Item = Result<T, SexpError>;
    type IntoIter = Iter<'a, T, StepBy<Range<usize>>>;

    fn into_iter(self) -> Self::IntoIter {
        self.iter()
    }
}

impl<T: RNativeType + RVectorElement> MatrixSelection<'_, T> {
    /// Visit bounded Rust-owned blocks. The visitor can enter R or stop the
    /// scan. Contiguous columns use the vector's bulk/region path; rows read
    /// only selected cells, not every intervening value.
    pub fn try_for_each_region(
        &self,
        mut visit: impl FnMut(&[T]) -> Result<(), SexpError>,
    ) -> Result<(), SexpError> {
        if self.stride == 1 {
            return crate::rvector::visit_regions(
                self.values.as_sexp(),
                self.start..self.start + self.len,
                visit,
            );
        }
        let mut block = [T::R_NA; crate::rvector::BLOCK];
        let mut cells = self.iter();
        while cells.len() > 0 {
            let n = cells.len().min(block.len());
            for (slot, cell) in block[..n].iter_mut().zip(&mut cells) {
                *slot = cell?;
            }
            visit(&block[..n])?;
        }
        Ok(())
    }

    /// Copy directly into a rooted ordinary R vector. The result has no
    /// dimensions, names or link to its parent. No intermediate `Vec`.
    pub fn try_copy_to_r(&self) -> Result<RVector<T>, SexpError> {
        if self.stride == 1 {
            return self.values.try_copy_to_r(self.start..self.start + self.len);
        }
        // SAFETY: the checked row has exactly len positions. No R pointer
        // is borrowed across calls. On any failure init_native drops the
        // private destination without exposing its unwritten slots.
        unsafe {
            RVector::<T>::init_native(self.len, |mut dst| {
                crate::rvector::read_strided(
                    self.values.as_sexp(),
                    self.iter().remaining,
                    &mut |value| {
                        dst.write(value);
                        dst = dst.add(1);
                        Ok(())
                    },
                )
            })
        }
    }
}
