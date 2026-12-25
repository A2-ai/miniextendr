//! Dense linear algebra through R's own BLAS and LAPACK (`blas-lapack`
//! feature).
//!
//! | Task | Function | Routines | In base R |
//! |---|---|---|---|
//! | `A B` | [`matrix_product`] | [`dgemm`](sys::dgemm_) | `%*%` |
//! | `A x`, `A' x` | [`matrix_vector_product`] | [`dgemv`](sys::dgemv_) | `%*%`, `crossprod()` |
//! | `A' A`, `A A'` | [`crossprod`], [`tcrossprod`] | [`dsyrk`](sys::dsyrk_) | `crossprod()`, `tcrossprod()` |
//! | Solve `A X = B` | [`solve`] | [`dgesv`](sys::dgesv_), [`dgecon`](sys::dgecon_) | `solve()` |
//! | Reciprocal condition number | [`reciprocal_condition`] | [`dlange`](sys::dlange_), [`dgetrf`](sys::dgetrf_), [`dgecon`](sys::dgecon_) | `rcond()` |
//! | Triangular solve | [`triangular_solve`] | [`dtrtrs`](sys::dtrtrs_) | `backsolve()`, `forwardsolve()` |
//! | Cholesky factor, solve and inverse from it | [`cholesky()`], [`cholesky_solve`], [`cholesky_inverse`] | [`dpotrf`](sys::dpotrf_), [`dpotrs`](sys::dpotrs_), [`dpotri`](sys::dpotri_) | `chol()`, `chol2inv()` |
//! | QR with column pivoting, rank, least squares | [`pivoted_qr`] | [`dgeqp3`](sys::dgeqp3_), [`dorgqr`](sys::dorgqr_), [`dormqr`](sys::dormqr_) | `qr(LAPACK = TRUE)`, `qr.Q()`, `qr.coef()` |
//! | Singular values and vectors | [`svd()`] | [`dgesdd`](sys::dgesdd_) | `svd()`, `La.svd()` |
//! | Eigenvalues and eigenvectors, symmetric | [`symmetric_eigen`] | [`dsyev`](sys::dsyev_) | `eigen(symmetric = TRUE)` |
//! | Eigenvalues and eigenvectors, general | [`general_eigen`] | [`dgeev`](sys::dgeev_) | `eigen(symmetric = FALSE)` |
//!
//! They accept column-major `f64` buffers and return owned results. Complex
//! matrices are not covered. The vector routines
//! [`ddot`](sys::ddot_), [`daxpy`](sys::daxpy_), [`dscal`](sys::dscal_) and
//! [`dnrm2`](sys::dnrm2_) have no function here: a loop over the slices does
//! the same work.
//!
//! - The inputs are borrowed and never modified. The LAPACK routines work on copies.
//! - Every dimension is checked against R's 32-bit BLAS/LAPACK INTEGER and
//!   every buffer length against its dimensions, with overflow-checked
//!   arithmetic, before any Fortran call. R's `xerbla`, which raises an R
//!   error (a longjmp) on an invalid argument, is therefore never reached.
//! - Zero-size cases are answered in Rust without calling Fortran.
//! - The factorisations refuse NaN and infinite values
//!   ([`LinalgError::NonFiniteMatrix`]): the routines behind them may return
//!   garbage, fail or not end. Products and the solves from a factor or a
//!   triangle let them through, and so does [`solve`] without its `tol`
//!   check.
//! - Nothing falls back to a pseudoinverse or a regularised problem: a
//!   singular or rank-deficient matrix is an error that says so.
//!
//! Like the raw routines, they must run on R's main thread in a process where
//! R is initialised: inside an R package, or after `miniextendr-engine` has
//! started R in a standalone binary.
//!
//! ```ignore
//! use miniextendr_api::linalg::{matrix_product, solve};
//!
//! // [1 3 5]   [1 4]   [22 49]
//! // [2 4 6] * [2 5] = [28 64]
//! //           [3 6]
//! let c = matrix_product(2, 2, 3, &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0],
//!                        &[1.0, 2.0, 3.0, 4.0, 5.0, 6.0])?;
//! assert_eq!(c, [22.0, 28.0, 49.0, 64.0]);
//!
//! // [2 1] x = [3]  =>  x = [1, 1]
//! // [1 3]     [4]
//! let x = solve(2, 1, &[2.0, 1.0, 1.0, 3.0], &[3.0, 4.0], f64::EPSILON)?;
//! ```

use std::ffi::CStr;
use std::fmt;
use std::os::raw::c_int;

use crate::{TryCoerce, sys};

mod cholesky;
mod eigen;
mod qr;
mod svd;

pub use cholesky::{cholesky, cholesky_inverse, cholesky_solve};
pub use eigen::{GeneralEigen, SymmetricEigen, general_eigen, symmetric_eigen};
pub use qr::{PivotedQr, pivoted_qr};
pub use svd::{SingularVectors, Svd, svd};

/// Which triangle of a square matrix, diagonal included, holds the data.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Triangle {
    /// The elements on and above the diagonal.
    Upper,
    /// The elements on and below the diagonal.
    Lower,
}

impl Triangle {
    /// The UPLO flag of BLAS and LAPACK.
    fn flag(self) -> &'static CStr {
        match self {
            Self::Upper => c"U",
            Self::Lower => c"L",
        }
    }

    /// The off-diagonal elements of an `n x n` column-major matrix, as pairs
    /// of the index inside this triangle and that of its mirror image.
    fn pairs(self, n: usize) -> impl Iterator<Item = (usize, usize)> {
        (0..n).flat_map(move |j| {
            (0..j).map(move |i| match self {
                Self::Upper => (i + j * n, j + i * n),
                Self::Lower => (j + i * n, i + j * n),
            })
        })
    }
}

/// Which norm a condition number is measured in.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Norm {
    /// The one norm, the largest column sum of absolute values.
    One,
    /// The infinity norm, the largest row sum of absolute values.
    Infinity,
}

/// Why a BLAS or LAPACK adapter refused its input or failed.
#[derive(Debug, Clone, PartialEq)]
pub enum LinalgError {
    /// A dimension exceeds R's 32-bit BLAS/LAPACK INTEGER (`i32::MAX`).
    DimensionTooLarge {
        /// Which dimension, by its parameter name.
        what: &'static str,
        /// The dimension given.
        value: usize,
    },
    /// The element count of a matrix overflows `usize`.
    SizeOverflow {
        /// Which matrix, by its parameter name, or `"result"`.
        what: &'static str,
    },
    /// A buffer's length does not match its dimensions.
    LengthMismatch {
        /// Which buffer, by its parameter name.
        what: &'static str,
        /// Rows times columns.
        expected: usize,
        /// The buffer's length.
        actual: usize,
    },
    /// The diagonal element `(index, index)` of a triangular matrix or factor
    /// is exactly zero: the matrix is singular and nothing was computed.
    Singular {
        /// 1-based index of the zero pivot.
        index: usize,
    },
    /// [`solve`] found the matrix singular to working precision: its
    /// reciprocal condition number is below `tol`.
    ComputationallySingular {
        /// The estimated reciprocal condition number in the one norm.
        rcond: f64,
    },
    /// The leading minor of this order is not positive, so the matrix has no
    /// Cholesky factor.
    NotPositiveDefinite {
        /// Order of the leading minor (DPOTRF's INFO).
        order: usize,
    },
    /// The columns of the matrix are linearly dependent, up to the tolerance
    /// given, so least squares has no unique solution.
    RankDeficient {
        /// The numerical rank.
        rank: usize,
        /// The number of columns.
        columns: usize,
    },
    /// The matrix contains NaN or an infinite value, which the routine
    /// cannot work with.
    NonFiniteMatrix,
    /// The two triangles of the matrix differ.
    NotSymmetric,
    /// The workspace a LAPACK routine needs exceeds R's 32-bit BLAS/LAPACK
    /// INTEGER, or its size query gave no usable answer.
    InvalidWorkspace {
        /// The routine.
        routine: &'static str,
    },
    /// An iterative routine gave up before it converged.
    NonConvergence {
        /// The routine.
        routine: &'static str,
        /// Its positive INFO, whose meaning depends on the routine.
        info: usize,
    },
    /// A routine answered finite input with NaN, infinite or unsorted
    /// numbers, most likely because a value overflowed on the way.
    InvalidOutput {
        /// The routine.
        routine: &'static str,
    },
    /// LAPACK reported argument `position` (1-based) as invalid (`INFO < 0`).
    /// Under R this is not reached: R's `xerbla` raises an R error first,
    /// and the arguments are validated before the call anyway.
    InvalidArgument {
        /// LAPACK routine that rejected the argument.
        routine: &'static str,
        /// 1-based position of the invalid argument.
        position: usize,
    },
}

impl fmt::Display for LinalgError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::DimensionTooLarge { what, value } => write!(
                f,
                "dimension `{what}` = {value} exceeds R's 32-bit BLAS/LAPACK integer"
            ),
            Self::SizeOverflow { what } => {
                write!(f, "the element count of `{what}` overflows usize")
            }
            Self::LengthMismatch {
                what,
                expected,
                actual,
            } => write!(
                f,
                "`{what}` has {actual} elements, its dimensions need {expected}"
            ),
            Self::Singular { index } => write!(
                f,
                "matrix is exactly singular: the pivot [{index},{index}] is zero"
            ),
            Self::ComputationallySingular { rcond } => write!(
                f,
                "matrix is computationally singular: reciprocal condition number = {rcond:e}"
            ),
            Self::NotPositiveDefinite { order } => write!(
                f,
                "matrix is not positive definite: its leading minor of order {order} is not positive"
            ),
            Self::RankDeficient { rank, columns } => write!(
                f,
                "matrix is rank-deficient: rank {rank} for {columns} columns"
            ),
            Self::NonFiniteMatrix => f.write_str("the matrix must contain only finite numbers"),
            Self::NotSymmetric => f.write_str("the matrix must be symmetric"),
            Self::InvalidWorkspace { routine } => write!(
                f,
                "the workspace {routine} needs does not fit R's 32-bit BLAS/LAPACK integer"
            ),
            Self::NonConvergence { routine, info } => {
                write!(f, "{routine} failed to converge (INFO = {info})")
            }
            Self::InvalidOutput { routine } => {
                write!(
                    f,
                    "{routine} returned NaN, infinite or unsorted numbers for finite input"
                )
            }
            Self::InvalidArgument { routine, position } => {
                write!(f, "{routine} reported argument {position} as invalid")
            }
        }
    }
}

impl std::error::Error for LinalgError {}

/// The dimension as R's BLAS/LAPACK INTEGER.
fn blas_int(what: &'static str, value: usize) -> Result<c_int, LinalgError> {
    c_int::try_from(value).map_err(|_| LinalgError::DimensionTooLarge { what, value })
}

/// Checks that `buf` holds exactly `rows * cols` elements.
fn check_len(what: &'static str, rows: usize, cols: usize, buf: &[f64]) -> Result<(), LinalgError> {
    let expected = elements(what, rows, cols)?;
    if buf.len() == expected {
        Ok(())
    } else {
        Err(LinalgError::LengthMismatch {
            what,
            expected,
            actual: buf.len(),
        })
    }
}

fn elements(what: &'static str, rows: usize, cols: usize) -> Result<usize, LinalgError> {
    rows.checked_mul(cols)
        .ok_or(LinalgError::SizeOverflow { what })
}

/// Turns a routine's INFO into a result. `positive` names the failure a
/// positive INFO stands for; a negative one is an invalid argument.
fn check_info(
    routine: &'static str,
    info: c_int,
    positive: impl FnOnce(usize) -> LinalgError,
) -> Result<(), LinalgError> {
    let count = usize::try_from(info.unsigned_abs()).expect("a c_int magnitude fits usize");
    match info {
        0 => Ok(()),
        1.. => Err(positive(count)),
        _ => Err(LinalgError::InvalidArgument {
            routine,
            position: count,
        }),
    }
}

/// Runs a LAPACK routine that needs a workspace. The first call is the size
/// query (`lwork = -1`), the second gets a buffer of the size asked for, and
/// at least `minimum`, the size the routine's documentation gives: a value
/// that wrapped around in the query never makes the buffer too small. `call`
/// passes WORK and LWORK on and returns INFO.
fn with_workspace(
    routine: &'static str,
    minimum: usize,
    positive: impl Fn(usize) -> LinalgError,
    mut call: impl FnMut(&mut [f64], &c_int) -> c_int,
) -> Result<(), LinalgError> {
    let invalid = LinalgError::InvalidWorkspace { routine };
    let Ok(minimum) = c_int::try_from(minimum) else {
        return Err(invalid);
    };
    let mut query = [0.0];
    check_info(routine, call(&mut query, &-1), &positive)?;
    let Ok(best): Result<c_int, _> = query[0].try_coerce() else {
        return Err(invalid);
    };
    let lwork = best.max(minimum).max(1);
    let len = usize::try_from(lwork).expect("a positive c_int fits usize");
    check_info(routine, call(&mut vec![0.0; len], &lwork), positive)
}

/// The matrix product `A B` through R's BLAS (`dgemm`).
///
/// `a` is `A`, `m x k`, and `b` is `B`, `k x n`, both column-major; the
/// result is `A B`, `m x n`, column-major. Neither input is modified.
///
/// With `m = 0` or `n = 0` the result is empty; with `k = 0` it is `m x n`
/// zeros, as for R's `%*%`. Neither case calls the BLAS.
///
/// This is DGEMM's result. With NaN or infinite inputs it can differ from
/// R's `%*%`, which checks for NA/NaN first and then uses its own loop: a
/// BLAS may skip terms whose multiplier is zero, so `0 * Inf` and `0 * NaN`
/// can vanish from a sum.
///
/// # Errors
///
/// [`LinalgError::DimensionTooLarge`] when a dimension exceeds `i32::MAX`,
/// [`LinalgError::SizeOverflow`] when an element count overflows `usize`,
/// and [`LinalgError::LengthMismatch`] when `a.len() != m * k` or
/// `b.len() != k * n`.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dgemm_`]).
pub fn matrix_product(
    m: usize,
    n: usize,
    k: usize,
    a: &[f64],
    b: &[f64],
) -> Result<Vec<f64>, LinalgError> {
    let (m_int, n_int, k_int) = (blas_int("m", m)?, blas_int("n", n)?, blas_int("k", k)?);
    check_len("a", m, k, a)?;
    check_len("b", k, n, b)?;
    let len = elements("result", m, n)?;
    if len == 0 || k == 0 {
        return Ok(vec![0.0; len]);
    }
    let mut c = vec![0.0; len];
    let (alpha, beta) = (1.0, 0.0);
    let no_trans = c"N".as_ptr();
    // SAFETY: all dimensions are positive and fit c_int; a is m x k with
    // lda = m, b is k x n with ldb = k, c is m x n with ldc = m (lengths
    // checked above); c is a fresh buffer, so it aliases neither input. The
    // flags are 'N', valid, so xerbla is not called. One hidden length per
    // flag.
    unsafe {
        sys::dgemm_(
            no_trans,
            no_trans,
            &m_int,
            &n_int,
            &k_int,
            &alpha,
            a.as_ptr(),
            &m_int,
            b.as_ptr(),
            &k_int,
            &beta,
            c.as_mut_ptr(),
            &m_int,
            1,
            1,
        );
    }
    Ok(c)
}

/// The matrix-vector product `A x`, or `A' x` with `transpose`, through R's
/// BLAS (`dgemv`).
///
/// `a` is `A`, `m x n`, column-major, and is not transposed in memory. `x`
/// has `n` elements and the result `m`; with `transpose` it is the other way
/// round. Neither input is modified. With `m = 0` or `n = 0` the result is
/// zeros, or empty, and the BLAS is not called.
///
/// NaN and infinite inputs may vanish from a sum, as for [`matrix_product`].
///
/// # Errors
///
/// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] and
/// [`LinalgError::LengthMismatch`] for dimensions that do not fit R's BLAS,
/// `a` or `x`.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dgemv_`]).
pub fn matrix_vector_product(
    m: usize,
    n: usize,
    a: &[f64],
    x: &[f64],
    transpose: bool,
) -> Result<Vec<f64>, LinalgError> {
    let (m_int, n_int) = (blas_int("m", m)?, blas_int("n", n)?);
    let (trans, inner, outer) = if transpose {
        (c"T", m, n)
    } else {
        (c"N", n, m)
    };
    check_len("a", m, n, a)?;
    check_len("x", inner, 1, x)?;
    let mut y = vec![0.0; outer];
    if m == 0 || n == 0 {
        return Ok(y);
    }
    let (alpha, beta, step) = (1.0, 0.0, 1);
    // SAFETY: both dimensions are positive and fit c_int; a is m x n with
    // lda = m, and x and the fresh y have the lengths of the two sides. The
    // flag is valid and has one hidden length.
    unsafe {
        sys::dgemv_(
            trans.as_ptr(),
            &m_int,
            &n_int,
            &alpha,
            a.as_ptr(),
            &m_int,
            x.as_ptr(),
            &step,
            &beta,
            y.as_mut_ptr(),
            &step,
            1,
        );
    }
    Ok(y)
}

/// The symmetric product `A' A` through R's BLAS (`dsyrk`), as
/// `base::crossprod()` gives.
///
/// `a` is `A`, `m x n`, column-major, and is not modified; the result is
/// `n x n`, column-major and exactly symmetric. With `n = 0` it is empty and
/// with `m = 0` it is zeros; neither case calls the BLAS.
///
/// This is about half the work of [`matrix_product`] with the transpose. As
/// there, NaN and infinite inputs may vanish from a sum: `base::crossprod()`
/// uses its own loop for them.
///
/// # Errors
///
/// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] and
/// [`LinalgError::LengthMismatch`] for dimensions that do not fit R's BLAS or
/// `a`.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dsyrk_`]).
pub fn crossprod(m: usize, n: usize, a: &[f64]) -> Result<Vec<f64>, LinalgError> {
    symmetric_product(m, n, a, true)
}

/// The symmetric product `A A'` through R's BLAS (`dsyrk`), as
/// `base::tcrossprod()` gives.
///
/// `a` is `A`, `m x n`, column-major; the result is `m x m`. Everything else
/// is as for [`crossprod`].
///
/// # Errors
///
/// As for [`crossprod`].
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dsyrk_`]).
pub fn tcrossprod(m: usize, n: usize, a: &[f64]) -> Result<Vec<f64>, LinalgError> {
    symmetric_product(m, n, a, false)
}

/// `A' A` when `transpose`, else `A A'`, for an `m x n` matrix `A`.
fn symmetric_product(
    m: usize,
    n: usize,
    a: &[f64],
    transpose: bool,
) -> Result<Vec<f64>, LinalgError> {
    let (m_int, n_int) = (blas_int("m", m)?, blas_int("n", n)?);
    check_len("a", m, n, a)?;
    let (trans, order, order_int, inner_int) = if transpose {
        (c"T", n, n_int, m_int)
    } else {
        (c"N", m, m_int, n_int)
    };
    let mut c = vec![0.0; elements("result", order, order)?];
    if m == 0 || n == 0 {
        return Ok(c);
    }
    let triangle = Triangle::Upper;
    let (alpha, beta) = (1.0, 0.0);
    // SAFETY: both dimensions are positive and fit c_int; a is m x n with
    // lda = m, and c a fresh order x order buffer with ldc = order. The
    // flags are valid and have one hidden length each.
    unsafe {
        sys::dsyrk_(
            triangle.flag().as_ptr(),
            trans.as_ptr(),
            &order_int,
            &inner_int,
            &alpha,
            a.as_ptr(),
            &m_int,
            &beta,
            c.as_mut_ptr(),
            &order_int,
            1,
            1,
        );
    }
    for (kept, other) in triangle.pairs(order) {
        c[other] = c[kept];
    }
    Ok(c)
}

/// Solve `A X = B` for a square `A` through R's LAPACK (`dgesv`, LU with
/// partial pivoting).
///
/// `a` is `A`, `n x n`, and `b` is `B`, `n x nrhs`, both column-major; the
/// result is `X`, `n x nrhs`, column-major. Neither input is modified: the
/// factorisation works on copies.
///
/// With `n = 0` or `nrhs = 0` there is nothing to solve: the result is empty
/// and LAPACK is not called, so `A` is not inspected (`base::solve()`
/// errors in both cases instead).
///
/// `tol` is the check `base::solve()` makes: an `A` whose reciprocal
/// condition number, estimated from the LU factors in the one norm (DGECON),
/// is below `tol` is refused as computationally singular. `base::solve()`'s
/// default is [`f64::EPSILON`]. With the check, `A` must be finite
/// (`base::solve()` skips the check instead). It is skipped unless
/// `tol > 0.0`: then a nearly singular `A` returns an inaccurate `X`, and
/// for NaN or infinite values in `A` DGESV returns NaN or, by some LAPACKs,
/// a zero pivot.
///
/// There is no fallback (no pseudoinverse, no regularisation).
///
/// # Errors
///
/// [`LinalgError::Singular`] when DGESV finds an exactly zero pivot,
/// [`LinalgError::ComputationallySingular`] and
/// [`LinalgError::NonFiniteMatrix`] from the `tol` check,
/// [`LinalgError::InvalidOutput`] when the norm of `A` overflows in it,
/// [`LinalgError::DimensionTooLarge`] when `n` or `nrhs` exceeds
/// `i32::MAX`, [`LinalgError::SizeOverflow`] when an element count
/// overflows `usize`, and [`LinalgError::LengthMismatch`] when
/// `a.len() != n * n` or `b.len() != n * nrhs`.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dgesv_`]).
pub fn solve(
    n: usize,
    nrhs: usize,
    a: &[f64],
    b: &[f64],
    tol: f64,
) -> Result<Vec<f64>, LinalgError> {
    let (n_int, nrhs_int) = (blas_int("n", n)?, blas_int("nrhs", nrhs)?);
    check_len("a", n, n, a)?;
    check_len("b", n, nrhs, b)?;
    if n == 0 || nrhs == 0 {
        return Ok(Vec::new());
    }
    if tol > 0.0 && !a.iter().all(|x| x.is_finite()) {
        return Err(LinalgError::NonFiniteMatrix);
    }
    let mut lu = a.to_vec();
    let mut x = b.to_vec();
    let mut ipiv: Vec<c_int> = vec![0; n];
    let mut info: c_int = 0;
    // SAFETY: n and nrhs are positive and fit c_int; lu is n x n with
    // lda = n, x is n x nrhs with ldb = n (lengths checked above), ipiv
    // holds n entries. All three are separate fresh buffers, so DGESV's
    // writes alias neither each other nor the caller's data, and valid
    // arguments mean xerbla is not called.
    unsafe {
        sys::dgesv_(
            &n_int,
            &nrhs_int,
            lu.as_mut_ptr(),
            &n_int,
            ipiv.as_mut_ptr(),
            x.as_mut_ptr(),
            &n_int,
            &mut info,
        );
    }
    check_info("DGESV", info, |index| LinalgError::Singular { index })?;
    if tol > 0.0 {
        let rcond = factored_rcond(&n_int, a, &lu, Norm::One)?;
        if rcond < tol {
            return Err(LinalgError::ComputationallySingular { rcond });
        }
    }
    Ok(x)
}

/// The reciprocal condition number of a square matrix, estimated through R's
/// LAPACK (`dlange`, `dgetrf`, `dgecon`) as `base::rcond()` does.
///
/// `a` is `n x n`, column-major. The result is near 1 for a well-conditioned
/// matrix, near [`f64::EPSILON`] or below for one that is singular to working
/// precision, and exactly 0 when the LU factorisation meets a zero pivot.
/// For `n = 0` it is 1 and LAPACK is not called.
///
/// # Errors
///
/// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] and
/// [`LinalgError::LengthMismatch`] for dimensions that don't fit R's LAPACK
/// or `a`, [`LinalgError::NonFiniteMatrix`] when `a` contains NaN or an
/// infinite value, and [`LinalgError::InvalidOutput`] when its norm
/// overflows.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dgetrf_`]).
pub fn reciprocal_condition(n: usize, a: &[f64], norm: Norm) -> Result<f64, LinalgError> {
    let order = blas_int("n", n)?;
    check_len("a", n, n, a)?;
    if n == 0 {
        return Ok(1.0);
    }
    if !a.iter().all(|x| x.is_finite()) {
        return Err(LinalgError::NonFiniteMatrix);
    }
    let mut lu = a.to_vec();
    let mut ipiv: Vec<c_int> = vec![0; n];
    let mut info: c_int = 0;
    // SAFETY: n is positive and fits c_int; lu is n x n with lda = n and ipiv
    // holds n entries, both fresh buffers.
    unsafe {
        sys::dgetrf_(
            &order,
            &order,
            lu.as_mut_ptr(),
            &order,
            ipiv.as_mut_ptr(),
            &mut info,
        );
    }
    match check_info("DGETRF", info, |index| LinalgError::Singular { index }) {
        Ok(()) => factored_rcond(&order, a, &lu, norm),
        Err(LinalgError::Singular { .. }) => Ok(0.0),
        Err(error) => Err(error),
    }
}

/// The reciprocal condition number of the finite, non-empty `order x order`
/// matrix `a` whose LU factors are `lu`.
fn factored_rcond(order: &c_int, a: &[f64], lu: &[f64], norm: Norm) -> Result<f64, LinalgError> {
    let flag = match norm {
        Norm::One => c"1",
        Norm::Infinity => c"I",
    };
    // DGECON needs 4 * n doubles and n integers, DLANGE n doubles.
    let n = usize::try_from(*order).expect("a checked dimension is not negative");
    let mut work = vec![0.0; 4 * n];
    let mut iwork: Vec<c_int> = vec![0; n];
    // SAFETY: a is order x order with lda = order; work holds more than the
    // order doubles DLANGE needs. One hidden length for the flag.
    let anorm = unsafe {
        sys::dlange_(
            flag.as_ptr(),
            order,
            order,
            a.as_ptr(),
            order,
            work.as_mut_ptr(),
            1,
        )
    };
    // The entries are finite, their sum need not be. Some LAPACK versions
    // call xerbla for a norm that is not a number.
    if !anorm.is_finite() {
        return Err(LinalgError::InvalidOutput { routine: "DLANGE" });
    }
    let (mut rcond, mut info) = (0.0, 0);
    // SAFETY: lu is order x order with lda = order, anorm is finite and not
    // negative, and the workspaces have the documented sizes. The buffers
    // are disjoint, the flag is valid and has one hidden length.
    unsafe {
        sys::dgecon_(
            flag.as_ptr(),
            order,
            lu.as_ptr(),
            order,
            &anorm,
            &mut rcond,
            work.as_mut_ptr(),
            iwork.as_mut_ptr(),
            &mut info,
            1,
        );
    }
    let invalid = LinalgError::InvalidOutput { routine: "DGECON" };
    check_info("DGECON", info, |_| invalid.clone())?;
    if rcond.is_finite() {
        Ok(rcond)
    } else {
        Err(invalid)
    }
}

/// Solve `A X = B`, or `A' X = B` with `transpose`, for a triangular `A`
/// through R's LAPACK (`dtrtrs`), as `base::backsolve()` and
/// `base::forwardsolve()` do.
///
/// `a` is `A`, `n x n`, of which only the `triangle` is read, and `b` is `B`,
/// `n x nrhs`, both column-major; the result is `X`, `n x nrhs`,
/// column-major. Neither input is modified. `backsolve()` reads
/// [`Triangle::Upper`] by default and `forwardsolve()` [`Triangle::Lower`].
///
/// With `n = 0` or `nrhs = 0` the result is empty, `A` is not inspected and
/// LAPACK is not called. NaN and infinite values are not looked for: they
/// pass into the result, but a BLAS may skip a term whose multiplier is zero.
///
/// # Errors
///
/// [`LinalgError::Singular`] when `A` has a zero on its diagonal, and
/// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] or
/// [`LinalgError::LengthMismatch`] for dimensions that do not fit R's LAPACK
/// or the buffers.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dtrtrs_`]).
#[doc(alias = "backsolve")]
#[doc(alias = "forwardsolve")]
pub fn triangular_solve(
    n: usize,
    nrhs: usize,
    a: &[f64],
    b: &[f64],
    triangle: Triangle,
    transpose: bool,
) -> Result<Vec<f64>, LinalgError> {
    let (n_int, nrhs_int) = (blas_int("n", n)?, blas_int("nrhs", nrhs)?);
    check_len("a", n, n, a)?;
    check_len("b", n, nrhs, b)?;
    if n == 0 || nrhs == 0 {
        return Ok(Vec::new());
    }
    let trans = if transpose { c"T" } else { c"N" };
    let mut x = b.to_vec();
    let mut info: c_int = 0;
    // SAFETY: n and nrhs are positive and fit c_int; a is n x n with lda = n
    // and x a fresh n x nrhs buffer with ldb = n (lengths checked above).
    // The flags are valid and have one hidden length each.
    unsafe {
        sys::dtrtrs_(
            triangle.flag().as_ptr(),
            trans.as_ptr(),
            c"N".as_ptr(),
            &n_int,
            &nrhs_int,
            a.as_ptr(),
            &n_int,
            x.as_mut_ptr(),
            &n_int,
            &mut info,
            1,
            1,
            1,
        );
    }
    check_info("DTRTRS", info, |index| LinalgError::Singular { index })?;
    Ok(x)
}

#[cfg(test)]
mod tests;
