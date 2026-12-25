//! Checked matrix selections. A selection borrows the rooted handle, never
//! a data pointer, and cannot outlive its matrix.

use super::RMatrix;
use crate::from_r::ElementErrors;
use crate::rvector::Iter;
use crate::{RNativeType, RVector, RVectorElement, SexpError};
use std::{borrow::Cow, iter::StepBy, ops::Range};

/// One row or column of an [`RMatrix`], with zero-based indexing. Selecting
/// it reads no elements; iteration requests one element at a time.
pub struct MatrixSelection<'a, T> {
    values: &'a RVector<T>,
    start: usize,
    stride: usize,
    len: usize,
}

impl<T: RVectorElement> RMatrix<T> {
    /// A column in R's storage order. Does not request a data pointer.
    pub fn column(&self, col: usize) -> Result<MatrixSelection<'_, T>, SexpError> {
        if col >= self.ncol() {
            return Err(SexpError::InvalidValue(format!(
                "column index {col} out of bounds for a matrix with {} columns",
                self.ncol()
            )));
        }
        Ok(MatrixSelection {
            values: &self.values,
            start: col * self.nrow(),
            stride: 1,
            len: self.nrow(),
        })
    }

    /// A row across successive columns. A strided row is never a Rust slice.
    pub fn row(&self, row: usize) -> Result<MatrixSelection<'_, T>, SexpError> {
        if row >= self.nrow() {
            return Err(SexpError::InvalidValue(format!(
                "row index {row} out of bounds for a matrix with {} rows",
                self.nrow()
            )));
        }
        Ok(MatrixSelection {
            values: &self.values,
            start: row,
            stride: self.nrow(),
            len: self.ncol(),
        })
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
            vector: Cow::Borrowed(self.values),
            remaining: (self.start..end).step_by(self.stride),
        }
    }
    /// Copy the selection to Rust. Decoding errors refer to positions in the
    /// original vector, as for [`RVector::try_copy`].
    pub fn try_to_vec(&self) -> Result<Vec<T>, SexpError> {
        if self.stride == 1 {
            return self.values.try_copy(self.start..self.start + self.len);
        }
        let mut values = Vec::with_capacity(self.len);
        let mut errors = ElementErrors::default();
        for (i, element) in self.iter().enumerate() {
            match element {
                Ok(v) => values.push(v),
                Err(e) => errors.push(self.start + i * self.stride, e),
            }
        }
        errors.into_result(values, "element")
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
            return crate::rvector::fold_blocks::<T, _>(
                self.values.as_sexp(),
                self.start..self.start + self.len,
                (),
                |(), block| visit(block),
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
        RVector::try_from_fn(self.len, |i| self.values.get(self.start + i * self.stride))
    }
}
