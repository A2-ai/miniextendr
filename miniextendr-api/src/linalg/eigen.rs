//! Eigenvalues and eigenvectors of symmetric and of general matrices.

use super::{LinalgError, Triangle, blas_int, check_len, with_workspace};
use crate::{Rcomplex, sys};

/// Owned result of [`symmetric_eigen`].
#[derive(Clone, Debug, PartialEq)]
pub struct SymmetricEigen {
    /// All eigenvalues in ascending order, including multiplicities.
    pub values: Vec<f64>,
    /// When requested, orthonormal eigenvectors in column-major order.
    /// Column `i` corresponds to `values[i]`. Signs and the choice of basis
    /// for a repeated eigenvalue may vary between LAPACK implementations.
    pub vectors: Option<Vec<f64>>,
}

/// Compute all eigenvalues of an `n` by `n` real symmetric matrix using
/// R's LAPACK (DSYEV). Set `vectors` to also compute eigenvectors.
///
/// `a` is column-major and both triangles must agree exactly. DSYEV reads
/// the upper triangle of a private copy. The eigenvalues are ascending,
/// the reverse of R's `eigen(symmetric = TRUE)` order. R calls DSYEVR
/// ([`sys::dsyevr_`]), so its vectors may have other signs. DSYEVR is usually
/// faster for large matrices and slower for small ones, and DSYEV's vectors
/// are closer to orthonormal. For `n = 0` each requested buffer is empty and
/// no LAPACK routine is called.
///
/// # Errors
///
/// Returns [`LinalgError`] for invalid dimensions or length, non-finite
/// or asymmetric input, a workspace that is too large, failed convergence or
/// invalid output. No partial results are returned.
///
/// # Panics
///
/// Off R's main thread when calling [`sys::dsyev_`].
pub fn symmetric_eigen(n: usize, a: &[f64], vectors: bool) -> Result<SymmetricEigen, LinalgError> {
    let order = blas_int("n", n)?;
    check_len("a", n, n, a)?;
    if n == 0 {
        return Ok(SymmetricEigen {
            values: Vec::new(),
            vectors: vectors.then(Vec::new),
        });
    }
    if !a.iter().all(|x| x.is_finite()) {
        return Err(LinalgError::NonFiniteMatrix);
    }
    if Triangle::Upper.pairs(n).any(|(u, l)| a[u] != a[l]) {
        return Err(LinalgError::NotSymmetric);
    }

    let jobz = if vectors { c"V" } else { c"N" };
    let mut matrix = a.to_vec();
    let mut values = vec![f64::NAN; n];
    with_workspace(
        "DSYEV",
        n.saturating_mul(3) - 1,
        |info| LinalgError::NonConvergence {
            routine: "DSYEV",
            info,
        },
        |work, lwork| {
            let mut info = 0;
            // SAFETY: n is positive, lda = n and all buffers are disjoint.
            // work holds lwork doubles, or one for the query. Both flags
            // are valid and have one hidden length.
            unsafe {
                sys::dsyev_(
                    jobz.as_ptr(),
                    Triangle::Upper.flag().as_ptr(),
                    &order,
                    matrix.as_mut_ptr(),
                    &order,
                    values.as_mut_ptr(),
                    work.as_mut_ptr(),
                    lwork,
                    &mut info,
                    1,
                    1,
                );
            }
            info
        },
    )?;

    if !values.is_sorted()
        || !values.iter().all(|v| v.is_finite())
        || (vectors && !matrix.iter().all(|v| v.is_finite()))
    {
        return Err(LinalgError::InvalidOutput { routine: "DSYEV" });
    }
    Ok(SymmetricEigen {
        values,
        vectors: vectors.then_some(matrix),
    })
}

/// Owned result of [`general_eigen`].
#[derive(Clone, Debug, PartialEq)]
pub struct GeneralEigen {
    /// The `n` eigenvalues, including multiplicities, in the order DGEEV
    /// finds them, which means nothing. Complex ones come in pairs of
    /// conjugates, the one with the positive imaginary part first. A real
    /// one has an imaginary part of exactly zero.
    pub values: Vec<Rcomplex>,
    /// When requested, the `n x n` right eigenvectors in column-major order.
    /// Column `i` corresponds to `values[i]` and has Euclidean norm 1. For a
    /// real eigenvalue it is real; otherwise it is scaled so that its largest
    /// component is.
    pub vectors: Option<Vec<Rcomplex>>,
}

/// Compute all eigenvalues of an `n` by `n` real matrix, symmetric or not,
/// using R's LAPACK (DGEEV). Set `vectors` to also compute the right
/// eigenvectors, the `v` with `A v = lambda v`.
///
/// `a` is column-major and is not modified. The results are complex, as a
/// real matrix can have complex eigenvalues. R's `eigen()` computes the same
/// numbers, sorts them by decreasing modulus, and returns real vectors when
/// every imaginary part is negligible.
///
/// A matrix that is not diagonalisable has linearly dependent eigenvectors,
/// up to rounding; nothing reports it. For a symmetric matrix use
/// [`symmetric_eigen`], which is faster and more accurate and gives
/// orthonormal vectors. For `n = 0` each requested buffer is empty and no
/// LAPACK routine is called.
///
/// # Errors
///
/// Returns [`LinalgError`] for invalid dimensions or length, non-finite
/// input, a workspace that is too large, failed convergence or an eigenvalue
/// that overflows. No partial results are returned.
///
/// # Panics
///
/// Off R's main thread when calling [`sys::dgeev_`].
pub fn general_eigen(n: usize, a: &[f64], vectors: bool) -> Result<GeneralEigen, LinalgError> {
    let order = blas_int("n", n)?;
    check_len("a", n, n, a)?;
    if n == 0 {
        return Ok(GeneralEigen {
            values: Vec::new(),
            vectors: vectors.then(Vec::new),
        });
    }
    if !a.iter().all(|x| x.is_finite()) {
        return Err(LinalgError::NonFiniteMatrix);
    }

    let mut matrix = a.to_vec();
    let (mut real, mut imaginary) = (vec![f64::NAN; n], vec![f64::NAN; n]);
    // The left vectors are never asked for and the right ones not always.
    // Their leading dimensions are checked all the same.
    let mut left = [0.0];
    let (jobvr, ldvr) = if vectors { (c"V", order) } else { (c"N", 1) };
    let mut right = vec![0.0; if vectors { a.len() } else { 1 }];
    with_workspace(
        "DGEEV",
        n.saturating_mul(4),
        |info| LinalgError::NonConvergence {
            routine: "DGEEV",
            info,
        },
        |work, lwork| {
            let mut info = 0;
            // SAFETY: n is positive; matrix is n x n with lda = n, real and
            // imaginary hold n doubles, left is not referenced, right is
            // n x n with ldvr = n or not referenced, and work holds lwork
            // doubles, or one for the query. The buffers are disjoint. The
            // flags are valid and have one hidden length each.
            unsafe {
                sys::dgeev_(
                    c"N".as_ptr(),
                    jobvr.as_ptr(),
                    &order,
                    matrix.as_mut_ptr(),
                    &order,
                    real.as_mut_ptr(),
                    imaginary.as_mut_ptr(),
                    left.as_mut_ptr(),
                    &1,
                    right.as_mut_ptr(),
                    &ldvr,
                    work.as_mut_ptr(),
                    lwork,
                    &mut info,
                    1,
                    1,
                );
            }
            info
        },
    )?;
    if !(real.iter().chain(&imaginary).chain(&right)).all(|v| v.is_finite()) {
        return Err(LinalgError::InvalidOutput { routine: "DGEEV" });
    }

    let values = real.iter().zip(&imaginary);
    let values = values.map(|(&r, &i)| Rcomplex { r, i }).collect();
    let vectors = vectors.then(|| {
        // A pair of conjugates shares two columns: the real parts, then the
        // imaginary parts of the first of the two vectors.
        let column = |j: usize| right[j * n..(j + 1) * n].iter().copied();
        let mut complex = Vec::with_capacity(right.len());
        for (j, &i) in imaginary.iter().enumerate() {
            if i > 0.0 {
                let parts = column(j).zip(column(j + 1));
                complex.extend(parts.map(|(r, i)| Rcomplex { r, i }));
            } else if i < 0.0 {
                let parts = column(j - 1).zip(column(j));
                complex.extend(parts.map(|(r, i)| Rcomplex { r, i: -i }));
            } else {
                complex.extend(column(j).map(|r| Rcomplex { r, i: 0.0 }));
            }
        }
        complex
    });
    Ok(GeneralEigen { values, vectors })
}
