//! The Cholesky factor of a symmetric positive definite matrix, and linear
//! solves and the inverse from it.

use std::os::raw::c_int;

use super::{LinalgError, Triangle, blas_int, check_info, check_len};
use crate::sys;

/// The Cholesky factor of a symmetric positive definite matrix through R's
/// LAPACK (`dpotrf`).
///
/// `a` is `A`, `n x n`, column-major. [`Triangle::Upper`] gives `U` with
/// `A = U' U`, as `base::chol()` does, and [`Triangle::Lower`] gives `L` with
/// `A = L L'`. The factor is `n x n`, column-major, with zeros in the other
/// triangle. `a` is not modified.
///
/// Only the `triangle` of `a` is read: the other one may hold anything and is
/// not checked for symmetry (`base::chol()` reads the upper triangle in the
/// same way). For `n = 0` the factor is empty and LAPACK is not called.
///
/// # Errors
///
/// [`LinalgError::NotPositiveDefinite`] when `A` is not positive definite,
/// singular matrices included, [`LinalgError::NonFiniteMatrix`] when the
/// triangle contains NaN or an infinite value, and
/// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] or
/// [`LinalgError::LengthMismatch`] for an `n` that does not fit R's LAPACK or
/// `a`.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dpotrf_`]).
#[doc(alias = "chol")]
pub fn cholesky(n: usize, a: &[f64], triangle: Triangle) -> Result<Vec<f64>, LinalgError> {
    let order = blas_int("n", n)?;
    check_len("a", n, n, a)?;
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut factor = a.to_vec();
    for (_, other) in triangle.pairs(n) {
        factor[other] = 0.0;
    }
    if !factor.iter().all(|x| x.is_finite()) {
        return Err(LinalgError::NonFiniteMatrix);
    }
    let mut info: c_int = 0;
    // SAFETY: n is positive and fits c_int, and factor is a fresh n x n
    // buffer with lda = n. The flag is valid and has one hidden length.
    unsafe {
        sys::dpotrf_(
            triangle.flag().as_ptr(),
            &order,
            factor.as_mut_ptr(),
            &order,
            &mut info,
            1,
        );
    }
    check_info("DPOTRF", info, |order| LinalgError::NotPositiveDefinite {
        order,
    })?;
    Ok(factor)
}

/// Solve `A X = B` from the Cholesky factor of `A` through R's LAPACK
/// (`dpotrs`).
///
/// `factor` is the result of [`cholesky`] for the same `triangle`, `n x n`,
/// and `b` is `B`, `n x nrhs`, both column-major; the result is `X`,
/// `n x nrhs`, column-major. Neither input is modified, and only the
/// `triangle` of `factor` is read.
///
/// With `n = 0` or `nrhs = 0` the result is empty and LAPACK is not called.
/// NaN and infinite values are not looked for: they pass into the result, but
/// a BLAS may skip a term whose multiplier is zero.
///
/// # Errors
///
/// [`LinalgError::Singular`] when the factor has a zero on its diagonal, and
/// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] or
/// [`LinalgError::LengthMismatch`] for dimensions that do not fit R's LAPACK
/// or the buffers.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dpotrs_`]).
pub fn cholesky_solve(
    n: usize,
    nrhs: usize,
    factor: &[f64],
    b: &[f64],
    triangle: Triangle,
) -> Result<Vec<f64>, LinalgError> {
    let (n_int, nrhs_int) = (blas_int("n", n)?, blas_int("nrhs", nrhs)?);
    check_len("factor", n, n, factor)?;
    check_len("b", n, nrhs, b)?;
    if n == 0 || nrhs == 0 {
        return Ok(Vec::new());
    }
    // DPOTRS divides by the diagonal without looking at it.
    if let Some(i) = (0..n).find(|i| factor[i + i * n] == 0.0) {
        return Err(LinalgError::Singular { index: i + 1 });
    }
    let mut x = b.to_vec();
    let mut info: c_int = 0;
    // SAFETY: n and nrhs are positive and fit c_int; factor is n x n with
    // lda = n and x a fresh n x nrhs buffer with ldb = n (lengths checked
    // above). The flag is valid and has one hidden length.
    unsafe {
        sys::dpotrs_(
            triangle.flag().as_ptr(),
            &n_int,
            &nrhs_int,
            factor.as_ptr(),
            &n_int,
            x.as_mut_ptr(),
            &n_int,
            &mut info,
            1,
        );
    }
    check_info("DPOTRS", info, |index| LinalgError::Singular { index })?;
    Ok(x)
}

/// The inverse of a symmetric positive definite matrix from its Cholesky
/// factor, through R's LAPACK (`dpotri`), as `base::chol2inv()` gives.
///
/// `factor` is the result of [`cholesky`] for the same `triangle`, `n x n`,
/// column-major, and is not modified. The result is the whole inverse,
/// `n x n`, exactly symmetric.
///
/// To solve a system use [`cholesky_solve`], which is faster and more
/// accurate than a product with the inverse.
///
/// For `n = 0` the result is empty and LAPACK is not called. NaN and
/// infinite values are not looked for, as in [`cholesky_solve`].
///
/// # Errors
///
/// [`LinalgError::Singular`] when the factor has a zero on its diagonal, and
/// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] or
/// [`LinalgError::LengthMismatch`] for an `n` that does not fit R's LAPACK or
/// `factor`.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dpotri_`]).
#[doc(alias = "chol2inv")]
pub fn cholesky_inverse(
    n: usize,
    factor: &[f64],
    triangle: Triangle,
) -> Result<Vec<f64>, LinalgError> {
    let order = blas_int("n", n)?;
    check_len("factor", n, n, factor)?;
    if n == 0 {
        return Ok(Vec::new());
    }
    let mut inverse = factor.to_vec();
    let mut info: c_int = 0;
    // SAFETY: n is positive and fits c_int, and inverse is a fresh n x n
    // buffer with lda = n. The flag is valid and has one hidden length.
    unsafe {
        sys::dpotri_(
            triangle.flag().as_ptr(),
            &order,
            inverse.as_mut_ptr(),
            &order,
            &mut info,
            1,
        );
    }
    check_info("DPOTRI", info, |index| LinalgError::Singular { index })?;
    for (kept, other) in triangle.pairs(n) {
        inverse[other] = inverse[kept];
    }
    Ok(inverse)
}
