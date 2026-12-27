//! Fixtures for R's BLAS/LAPACK (`blas-lapack` feature): the raw
//! `sys::dgemm_` / `sys::dgesv_` declarations and the safe
//! `miniextendr_api::linalg` adapters, called through `.Call`.
//!
//! The package build links `$(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS)` (configure
//! adds them when the feature is on), so these resolve against the libraries
//! R itself uses, as in a downstream package. The matrices arrive as
//! column-major `&[f64]` borrowed from R, so the testthat suite can check
//! that R's objects are left unchanged. The raw fixtures pass their arguments
//! through without validation: an invalid one reaches R's `xerbla`, whose R
//! error the `#[miniextendr]` body catches.

use miniextendr_api::linalg::{
    Norm, SingularVectors, Triangle, cholesky, cholesky_inverse, cholesky_solve, crossprod,
    general_eigen, matrix_product, matrix_vector_product, pivoted_qr, reciprocal_condition, solve,
    svd, symmetric_eigen, tcrossprod, triangular_solve,
};
use miniextendr_api::sys::{dgemm_, dgesv_};
use miniextendr_api::{IntoList, PreferList, Rcomplex, miniextendr};
use std::os::raw::{c_char, c_int};

/// Dimensions arrive as R integers; negative ones are refused here.
fn dim(name: &str, value: i32) -> Result<usize, String> {
    usize::try_from(value).map_err(|_| format!("`{name}` must be non-negative, got {value}"))
}

fn triangle(upper: bool) -> Triangle {
    if upper {
        Triangle::Upper
    } else {
        Triangle::Lower
    }
}

/// The first byte of a flag string, as a Fortran CHARACTER.
fn flag(s: &str) -> c_char {
    let byte = *s
        .as_bytes()
        .first()
        .expect("a transpose flag must not be empty");
    c_char::from_ne_bytes([byte])
}

/// The product `A B` through `linalg::matrix_product` (DGEMM).
/// @param m Integer: rows of `A` and of the result (of `op(A)` for `blas_dgemm_raw`).
/// @param n Integer: columns of `B` and of the result; the order of `A` for
///   `blas_solve` / `blas_dgesv_info`.
/// @param k Integer: columns of `A` and rows of `B` (of `op(A)` / `op(B)` for
///   `blas_dgemm_raw`).
/// @param a Double vector: `A`, column-major.
/// @param b Double vector: `B`, column-major.
/// @return Double vector: `A B`, column-major, length `m * n`.
#[miniextendr]
pub fn blas_matrix_product(
    m: i32,
    n: i32,
    k: i32,
    a: &[f64],
    b: &[f64],
) -> Result<Vec<f64>, String> {
    matrix_product(dim("m", m)?, dim("n", n)?, dim("k", k)?, a, b).map_err(|e| e.to_string())
}

/// The product `A x` or `A' x` through `linalg::matrix_vector_product`
/// (DGEMV).
/// @param m Integer: rows of `A`.
/// @param n Integer: columns of `A`.
/// @param a Double vector: `A`, column-major.
/// @param x Double vector: `x`, of length `n`, or `m` with `transpose`.
/// @param transpose Logical scalar: multiply by `A'`.
/// @return Double vector: the product.
#[miniextendr]
pub fn blas_matrix_vector_product(
    m: i32,
    n: i32,
    a: &[f64],
    x: &[f64],
    transpose: bool,
) -> Result<Vec<f64>, String> {
    matrix_vector_product(dim("m", m)?, dim("n", n)?, a, x, transpose).map_err(|e| e.to_string())
}

/// The solution `X` of `A X = B` through `linalg::solve` (DGESV).
/// @param n Integer: columns of `B` and of the result; the order of `A` for
///   `blas_solve` / `blas_dgesv_info`.
/// @param nrhs Integer: columns of `B` (right-hand sides).
/// @param a Double vector: `A`, column-major.
/// @param b Double vector: `B`, column-major.
/// @param tol Double scalar: refuse `A` when its reciprocal condition number
///   is below this, as `solve()` does. 0 skips the check.
/// @return Double vector: `X`, column-major, length `n * nrhs`.
#[miniextendr]
pub fn blas_solve(
    n: i32,
    nrhs: i32,
    a: &[f64],
    b: &[f64],
    #[miniextendr(default = ".Machine$double.eps")] tol: f64,
) -> Result<Vec<f64>, String> {
    solve(dim("n", n)?, dim("nrhs", nrhs)?, a, b, tol).map_err(|e| e.to_string())
}

/// The reciprocal condition number of a square matrix through
/// `linalg::reciprocal_condition` (DLANGE, DGETRF, DGECON).
/// @param n Integer: order of `A`.
/// @param a Double vector: `A`, column-major.
/// @param infinity Logical scalar: use the infinity norm instead of the one
///   norm.
/// @return Double scalar, as `rcond()` gives.
#[miniextendr]
pub fn blas_rcond(n: i32, a: &[f64], infinity: bool) -> Result<f64, String> {
    let norm = if infinity { Norm::Infinity } else { Norm::One };
    reciprocal_condition(dim("n", n)?, a, norm).map_err(|e| e.to_string())
}

/// The symmetric product `A' A` or `A A'` through `linalg::crossprod` and
/// `linalg::tcrossprod` (DSYRK).
/// @param m Integer: rows of `A`.
/// @param n Integer: columns of `A`.
/// @param a Double vector: `A`, column-major.
/// @param outer Logical scalar: `A A'` instead of `A' A`.
/// @return Double vector: the square product, column-major.
#[miniextendr]
pub fn blas_crossprod(m: i32, n: i32, a: &[f64], outer: bool) -> Result<Vec<f64>, String> {
    let product = if outer { tcrossprod } else { crossprod };
    product(dim("m", m)?, dim("n", n)?, a).map_err(|e| e.to_string())
}

/// The Cholesky factor through `linalg::cholesky` (DPOTRF).
/// @param n Integer: order of the matrix.
/// @param a Double vector: the symmetric positive definite matrix `A`,
///   column-major.
/// @param upper Logical scalar: read the upper triangle and return `U` with
///   `A = U' U` as `chol()` does, else the lower one and `L` with `A = L L'`.
/// @return Double vector: the factor, column-major, zero in the other triangle.
#[miniextendr]
pub fn blas_cholesky(n: i32, a: &[f64], upper: bool) -> Result<Vec<f64>, String> {
    cholesky(dim("n", n)?, a, triangle(upper)).map_err(|e| e.to_string())
}

/// The solution of `A X = B` from the Cholesky factor of `A` through
/// `linalg::cholesky_solve` (DPOTRS).
/// @param n Integer: order of `A`.
/// @param nrhs Integer: columns of `B` (right-hand sides).
/// @param factor Double vector: the factor from `blas_cholesky()`.
/// @param b Double vector: `B`, column-major.
/// @param upper Logical scalar: whether `factor` is the upper factor.
/// @return Double vector: `X`, column-major, length `n * nrhs`.
#[miniextendr]
pub fn blas_cholesky_solve(
    n: i32,
    nrhs: i32,
    factor: &[f64],
    b: &[f64],
    upper: bool,
) -> Result<Vec<f64>, String> {
    cholesky_solve(dim("n", n)?, dim("nrhs", nrhs)?, factor, b, triangle(upper))
        .map_err(|e| e.to_string())
}

/// The inverse of a matrix from its Cholesky factor through
/// `linalg::cholesky_inverse` (DPOTRI).
/// @param n Integer: order of the matrix.
/// @param factor Double vector: the factor from `blas_cholesky()`.
/// @param upper Logical scalar: whether `factor` is the upper factor.
/// @return Double vector: the inverse, column-major, as `chol2inv()` gives.
#[miniextendr]
pub fn blas_cholesky_inverse(n: i32, factor: &[f64], upper: bool) -> Result<Vec<f64>, String> {
    cholesky_inverse(dim("n", n)?, factor, triangle(upper)).map_err(|e| e.to_string())
}

/// The solution of a triangular system through `linalg::triangular_solve`
/// (DTRTRS).
/// @param n Integer: order of `A`.
/// @param nrhs Integer: columns of `B` (right-hand sides).
/// @param a Double vector: `A`, column-major, of which one triangle is read.
/// @param b Double vector: `B`, column-major.
/// @param upper Logical scalar: read the upper triangle, as `backsolve()`
///   does, else the lower one, as `forwardsolve()` does.
/// @param transpose Logical scalar: solve `A' X = B`.
/// @return Double vector: `X`, column-major, length `n * nrhs`.
#[miniextendr]
pub fn blas_triangular_solve(
    n: i32,
    nrhs: i32,
    a: &[f64],
    b: &[f64],
    upper: bool,
    transpose: bool,
) -> Result<Vec<f64>, String> {
    let (n, nrhs) = (dim("n", n)?, dim("nrhs", nrhs)?);
    triangular_solve(n, nrhs, a, b, triangle(upper), transpose).map_err(|e| e.to_string())
}

/// The parts of a pivoted QR factorization, as an R list.
#[derive(IntoList, PreferList)]
pub struct BlasQr {
    pub q: Vec<f64>,
    pub r: Vec<f64>,
    pub pivot: Vec<i32>,
    pub rank: i32,
}

/// The QR factorization with column pivoting through `linalg::pivoted_qr`
/// (DGEQP3, DORGQR).
/// @param m Integer: rows of `A`.
/// @param n Integer: columns of `A`.
/// @param a Double vector: `A`, column-major.
/// @param complete Logical scalar: return the whole `m x m` `Q` instead of
///   its first `min(m, n)` columns.
/// @param tol Double scalar: the tolerance of `rank`.
/// @return List of `q`, `r` (`min(m, n) x n`), `pivot` (from 1) and `rank`.
#[miniextendr]
pub fn blas_qr(
    m: i32,
    n: i32,
    a: &[f64],
    complete: bool,
    #[miniextendr(default = "1e-7")] tol: f64,
) -> Result<BlasQr, String> {
    let qr = pivoted_qr(dim("m", m)?, dim("n", n)?, a).map_err(|e| e.to_string())?;
    Ok(BlasQr {
        q: qr.q(complete).map_err(|e| e.to_string())?,
        r: qr.r(),
        pivot: qr.pivot().to_vec(),
        rank: i32::try_from(qr.rank(tol)).expect("a rank is at most min(m, n)"),
    })
}

/// The least squares solution of `A X = B` through
/// `linalg::PivotedQr::least_squares` (DGEQP3, DORMQR, DTRTRS).
/// @param m Integer: rows of `A` and `B`.
/// @param n Integer: columns of `A`.
/// @param nrhs Integer: columns of `B` (right-hand sides).
/// @param a Double vector: `A`, column-major.
/// @param b Double vector: `B`, column-major.
/// @param tol Double scalar: refuse `A` when its rank by this tolerance is
///   below `n`.
/// @return Double vector: `X`, column-major, length `n * nrhs`.
#[miniextendr]
pub fn blas_least_squares(
    m: i32,
    n: i32,
    nrhs: i32,
    a: &[f64],
    b: &[f64],
    #[miniextendr(default = "1e-7")] tol: f64,
) -> Result<Vec<f64>, String> {
    let nrhs = dim("nrhs", nrhs)?;
    pivoted_qr(dim("m", m)?, dim("n", n)?, a)
        .and_then(|qr| qr.least_squares(nrhs, b, tol))
        .map_err(|e| e.to_string())
}

/// The parts of a singular value decomposition, as an R list like
/// `La.svd()`'s.
#[derive(IntoList, PreferList)]
pub struct BlasSvd {
    pub d: Vec<f64>,
    pub u: Option<Vec<f64>>,
    pub vt: Option<Vec<f64>>,
}

/// The singular value decomposition through `linalg::svd` (DGESDD).
/// @param m Integer: rows of `A`.
/// @param n Integer: columns of `A`.
/// @param a Double vector: `A`, column-major.
/// @param vectors Character scalar: `"none"`, `"thin"` for the first
///   `min(m, n)` singular vectors, or `"full"` for all of them.
/// @return List of `d`, `u` and `vt`, the last two `NULL` for `"none"`.
#[miniextendr]
pub fn blas_svd(
    m: i32,
    n: i32,
    a: &[f64],
    #[miniextendr(choices("thin", "full", "none"))] vectors: &str,
) -> Result<BlasSvd, String> {
    let vectors = match vectors {
        "none" => SingularVectors::None,
        "full" => SingularVectors::Full,
        _ => SingularVectors::Thin,
    };
    let svd = svd(dim("m", m)?, dim("n", n)?, a, vectors).map_err(|e| e.to_string())?;
    Ok(BlasSvd {
        d: svd.values,
        u: svd.u,
        vt: svd.vt,
    })
}

/// The eigenvalues and eigenvectors of a symmetric matrix, as an R list.
#[derive(IntoList, PreferList)]
pub struct BlasSymmetricEigen {
    pub values: Vec<f64>,
    pub vectors: Option<Vec<f64>>,
}

/// The eigendecomposition of a symmetric matrix through
/// `linalg::symmetric_eigen` (DSYEV).
/// @param n Integer: order of the matrix.
/// @param a Double vector: the symmetric matrix, column-major.
/// @param vectors Logical scalar: also compute the eigenvectors.
/// @return List of `values`, ascending where `eigen()` is descending, and
///   `vectors` (or `NULL`).
#[miniextendr]
pub fn blas_symmetric_eigen(
    n: i32,
    a: &[f64],
    vectors: bool,
) -> Result<BlasSymmetricEigen, String> {
    let eigen = symmetric_eigen(dim("n", n)?, a, vectors).map_err(|e| e.to_string())?;
    Ok(BlasSymmetricEigen {
        values: eigen.values,
        vectors: eigen.vectors,
    })
}

/// The eigenvalues and eigenvectors of a general matrix, as an R list.
#[derive(IntoList, PreferList)]
pub struct BlasEigen {
    pub values: Vec<Rcomplex>,
    pub vectors: Option<Vec<Rcomplex>>,
}

/// The eigendecomposition of a general matrix through
/// `linalg::general_eigen` (DGEEV).
/// @param n Integer: order of the matrix.
/// @param a Double vector: the matrix, column-major.
/// @param vectors Logical scalar: also compute the right eigenvectors.
/// @return List of complex `values`, in no particular order, and complex
///   `vectors` (or `NULL`).
#[miniextendr]
pub fn blas_general_eigen(n: i32, a: &[f64], vectors: bool) -> Result<BlasEigen, String> {
    let eigen = general_eigen(dim("n", n)?, a, vectors).map_err(|e| e.to_string())?;
    Ok(BlasEigen {
        values: eigen.values,
        vectors: eigen.vectors,
    })
}

/// Raw `dgemm_`: `alpha * op(A) * op(B) + beta * C`, with every argument
/// passed through unchecked (an invalid one reaches R's `xerbla`).
/// @param transa Character scalar: `"N"` or `"T"` for `op(A)` (only the
///   first character is passed, with a hidden length of 1).
/// @param transb Character scalar: `"N"` or `"T"` for `op(B)`.
/// @param m Integer: rows of `A` and of the result (of `op(A)` for `blas_dgemm_raw`).
/// @param n Integer: columns of `B` and of the result; the order of `A` for
///   `blas_solve` / `blas_dgesv_info`.
/// @param k Integer: columns of `A` and rows of `B` (of `op(A)` / `op(B)` for
///   `blas_dgemm_raw`).
/// @param alpha Double scalar multiplying `op(A) op(B)`.
/// @param a Double vector: `A`, column-major.
/// @param lda Integer: leading dimension of `A`.
/// @param b Double vector: `B`, column-major.
/// @param ldb Integer: leading dimension of `B`.
/// @param beta Double scalar multiplying `C`.
/// @param c Double vector: `C`, `m x n` (leading dimension `m`).
/// @return Double vector: the updated `C`.
#[miniextendr]
#[allow(clippy::too_many_arguments)]
pub fn blas_dgemm_raw(
    transa: &str,
    transb: &str,
    m: i32,
    n: i32,
    k: i32,
    alpha: f64,
    a: &[f64],
    lda: i32,
    b: &[f64],
    ldb: i32,
    beta: f64,
    c: &[f64],
) -> Vec<f64> {
    let (ta, tb) = (flag(transa), flag(transb));
    let mut out = c.to_vec();
    // SAFETY: the R test passes buffers that match the dimensions, except
    // in the xerbla cases, where DGEMM checks the arguments and calls
    // xerbla (an R error, caught by the #[miniextendr] body) before reading
    // any matrix. One hidden length per flag.
    unsafe {
        dgemm_(
            &ta,
            &tb,
            &m,
            &n,
            &k,
            &alpha,
            a.as_ptr(),
            &lda,
            b.as_ptr(),
            &ldb,
            &beta,
            out.as_mut_ptr(),
            &m,
            1,
            1,
        );
    }
    out
}

/// Raw `dgesv_` with every argument passed through unchecked: returns
/// DGESV's `INFO` (an invalid argument reaches R's `xerbla` instead).
/// @param n Integer: columns of `B` and of the result; the order of `A` for
///   `blas_solve` / `blas_dgesv_info`.
/// @param nrhs Integer: columns of `B` (right-hand sides).
/// @param a Double vector: `A`, column-major.
/// @param lda Integer: leading dimension of `A`.
/// @param b Double vector: `B`, column-major.
/// @param ldb Integer: leading dimension of `B`.
/// @return Integer: `INFO` (0, or the 1-based index of a zero pivot).
#[miniextendr]
pub fn blas_dgesv_info(n: i32, nrhs: i32, a: &[f64], lda: i32, b: &[f64], ldb: i32) -> i32 {
    let mut lu = a.to_vec();
    let mut x = b.to_vec();
    let mut ipiv: Vec<c_int> = vec![0; a.len().max(1)];
    let mut info: c_int = 0;
    // SAFETY: as for blas_dgemm_raw; ipiv has at least n entries whenever
    // DGESV gets past its argument checks (a holds lda * n >= n values).
    unsafe {
        dgesv_(
            &n,
            &nrhs,
            lu.as_mut_ptr(),
            &lda,
            ipiv.as_mut_ptr(),
            x.as_mut_ptr(),
            &ldb,
            &mut info,
        );
    }
    info
}
