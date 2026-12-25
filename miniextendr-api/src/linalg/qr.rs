//! QR factorisation with column pivoting, and least squares from it.

use std::os::raw::c_int;

use super::{LinalgError, Triangle, blas_int, check_info, check_len, elements, with_workspace};
use crate::sys;

/// The QR factorisation `A P = Q R` with column pivoting that [`pivoted_qr`]
/// computes.
///
/// It keeps LAPACK's compact form, in which `Q` is a product of reflectors.
/// [`q`](Self::q) builds the matrix; [`multiply_q`](Self::multiply_q) and
/// [`least_squares`](Self::least_squares) work without it.
///
/// ```ignore
/// use miniextendr_api::linalg::pivoted_qr;
///
/// // y = 1 + 2 x, observed at x = 0, 1, 2.
/// let qr = pivoted_qr(3, 2, &[1.0, 1.0, 1.0, 0.0, 1.0, 2.0])?;
/// let coefficients = qr.least_squares(1, &[1.0, 3.0, 5.0], 1e-7)?;
/// // [1.0, 2.0], up to rounding
/// ```
#[derive(Clone, Debug, PartialEq)]
pub struct PivotedQr {
    m: usize,
    n: usize,
    /// DGEQP3's output, `m x n`: `R` on and above the diagonal, the
    /// reflectors below it.
    factors: Vec<f64>,
    /// The scalar factors of the `min(m, n)` reflectors.
    tau: Vec<f64>,
    pivot: Vec<i32>,
}

/// The QR factorisation with column pivoting of an `m x n` matrix through R's
/// LAPACK (`dgeqp3`), as `base::qr(LAPACK = TRUE)` computes.
///
/// `a` is `A`, column-major, and is not modified. The factors come from the
/// returned [`PivotedQr`]. Wide matrices (`m < n`) are fine. With `m = 0` or
/// `n = 0` LAPACK is not called.
///
/// # Errors
///
/// [`LinalgError::NonFiniteMatrix`] when `a` contains NaN or an infinite
/// value, which would make the column order meaningless,
/// [`LinalgError::InvalidOutput`] when a column norm overflows,
/// [`LinalgError::InvalidWorkspace`] when the workspace exceeds R's LAPACK,
/// and [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] or
/// [`LinalgError::LengthMismatch`] for dimensions that do not fit it or `a`.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dgeqp3_`]).
pub fn pivoted_qr(m: usize, n: usize, a: &[f64]) -> Result<PivotedQr, LinalgError> {
    let (m_int, n_int) = (blas_int("m", m)?, blas_int("n", n)?);
    check_len("a", m, n, a)?;
    if !a.iter().all(|x| x.is_finite()) {
        return Err(LinalgError::NonFiniteMatrix);
    }
    let mut factors = a.to_vec();
    let mut tau = vec![0.0; m.min(n)];
    if tau.is_empty() {
        return Ok(PivotedQr {
            m,
            n,
            factors,
            tau,
            pivot: (1..=n_int).collect(),
        });
    }
    // 0 leaves every column free to move.
    let mut pivot: Vec<c_int> = vec![0; n];
    let invalid = LinalgError::InvalidOutput { routine: "DGEQP3" };
    with_workspace(
        "DGEQP3",
        n.saturating_mul(3).saturating_add(1),
        |_| invalid.clone(),
        |work, lwork| {
            let mut info = 0;
            // SAFETY: m and n are positive and fit c_int; factors is m x n
            // with lda = m, pivot holds n and tau min(m, n) elements, and
            // work holds lwork doubles, or one for the query.
            unsafe {
                sys::dgeqp3_(
                    &m_int,
                    &n_int,
                    factors.as_mut_ptr(),
                    &m_int,
                    pivot.as_mut_ptr(),
                    tau.as_mut_ptr(),
                    work.as_mut_ptr(),
                    lwork,
                    &mut info,
                );
            }
            info
        },
    )?;
    if !factors.iter().chain(&tau).all(|x| x.is_finite()) {
        return Err(invalid);
    }
    Ok(PivotedQr {
        m,
        n,
        factors,
        tau,
        pivot,
    })
}

impl PivotedQr {
    /// The column order: column `j` of `Q R` is column `pivot()[j]` of `A`.
    ///
    /// The `n` indices count from 1, as `qr()$pivot` in R, so they can go
    /// back to R and index a matrix there.
    pub fn pivot(&self) -> &[i32] {
        &self.pivot
    }

    /// `R`, `min(m, n) x n`, column-major, zero below the diagonal. The
    /// absolute values on its diagonal do not increase, up to rounding.
    pub fn r(&self) -> Vec<f64> {
        let rows = self.tau.len();
        let mut r = vec![0.0; rows * self.n];
        for j in 0..self.n {
            for i in 0..rows.min(j + 1) {
                r[i + j * rows] = self.factors[i + j * self.m];
            }
        }
        r
    }

    /// `Q` through R's LAPACK (`dorgqr`), column-major with orthonormal
    /// columns: the first `min(m, n)` of them, or all `m` when `complete`,
    /// as for `qr.Q()`. Only the first are needed for `Q R`; the others span
    /// what the columns of `A` do not reach.
    ///
    /// # Errors
    ///
    /// [`LinalgError::SizeOverflow`] when `m * m` elements overflow `usize`
    /// and [`LinalgError::InvalidWorkspace`] when the workspace exceeds R's
    /// LAPACK.
    ///
    /// # Panics
    ///
    /// Off R's main thread (through the checked [`sys::dorgqr_`]).
    pub fn q(&self, complete: bool) -> Result<Vec<f64>, LinalgError> {
        let reflectors = self.tau.len();
        let columns = if complete { self.m } else { reflectors };
        let mut q = vec![0.0; elements("result", self.m, columns)?];
        if reflectors == 0 {
            for j in 0..columns {
                q[j + j * self.m] = 1.0;
            }
            return Ok(q);
        }
        let (m_int, columns_int) = (blas_int("m", self.m)?, blas_int("n", columns)?);
        let reflectors_int = blas_int("k", reflectors)?;
        let used = self.m * reflectors;
        q[..used].copy_from_slice(&self.factors[..used]);
        with_workspace(
            "DORGQR",
            columns,
            |_| LinalgError::InvalidOutput { routine: "DORGQR" },
            |work, lwork| {
                let mut info = 0;
                // SAFETY: 0 < reflectors <= columns <= m; q is m x columns
                // with lda = m, its first columns hold the reflectors and
                // tau their factors. work holds lwork doubles, or one for
                // the query.
                unsafe {
                    sys::dorgqr_(
                        &m_int,
                        &columns_int,
                        &reflectors_int,
                        q.as_mut_ptr(),
                        &m_int,
                        self.tau.as_ptr(),
                        work.as_mut_ptr(),
                        lwork,
                        &mut info,
                    );
                }
                info
            },
        )?;
        Ok(q)
    }

    /// `Q B`, or `Q' B` with `transpose`, for the complete `m x m` `Q`,
    /// through R's LAPACK (`dormqr`), as `qr.qy()` and `qr.qty()` give.
    ///
    /// `b` is `B`, `m x columns`, column-major, and is not modified; the
    /// result has the same shape.
    ///
    /// # Errors
    ///
    /// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] and
    /// [`LinalgError::LengthMismatch`] for a `columns` that does not fit R's
    /// LAPACK or `b`, and [`LinalgError::InvalidWorkspace`] when the
    /// workspace exceeds it.
    ///
    /// # Panics
    ///
    /// Off R's main thread (through the checked [`sys::dormqr_`]).
    #[doc(alias = "qr.qy")]
    #[doc(alias = "qr.qty")]
    pub fn multiply_q(
        &self,
        columns: usize,
        b: &[f64],
        transpose: bool,
    ) -> Result<Vec<f64>, LinalgError> {
        let (m_int, columns_int) = (blas_int("m", self.m)?, blas_int("columns", columns)?);
        check_len("b", self.m, columns, b)?;
        let mut c = b.to_vec();
        // Without reflectors Q is the identity.
        if c.is_empty() || self.tau.is_empty() {
            return Ok(c);
        }
        let reflectors_int = blas_int("k", self.tau.len())?;
        // LAPACK before 3.12.1 (R 4.4 has one) sets each reflector's diagonal
        // element to 1 while it applies it. Another thread may read `self`.
        let mut reflectors = self.factors[..self.m * self.tau.len()].to_vec();
        let trans = if transpose { c"T" } else { c"N" };
        with_workspace(
            "DORMQR",
            columns,
            |_| LinalgError::InvalidOutput { routine: "DORMQR" },
            |work, lwork| {
                let mut info = 0;
                // SAFETY: all dimensions are positive and fit c_int; the
                // private copy of the reflectors has lda = m and tau holds
                // their factors, c is m x columns with ldc = m, and work
                // holds lwork doubles, or one for the query. The flags are
                // valid and have one hidden length each.
                unsafe {
                    sys::dormqr_(
                        c"L".as_ptr(),
                        trans.as_ptr(),
                        &m_int,
                        &columns_int,
                        &reflectors_int,
                        reflectors.as_mut_ptr(),
                        &m_int,
                        self.tau.as_ptr(),
                        c.as_mut_ptr(),
                        &m_int,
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
        Ok(c)
    }

    /// The numerical rank of `A`: how many diagonal elements of `R` exceed
    /// `tol` times the first one in absolute value.
    ///
    /// The columns `pivot()[..rank]` of `A` are then linearly independent
    /// and the others nearly depend on them. `base::qr()` uses `tol = 1e-7`
    /// in its own (LINPACK) factorisation. With `tol = 0.0` only exact zeros
    /// lower the rank.
    pub fn rank(&self, tol: f64) -> usize {
        let diagonal = |i: usize| self.factors[i + i * self.m].abs();
        (0..self.tau.len())
            .take_while(|&i| diagonal(i) > tol * diagonal(0))
            .count()
    }

    /// The least squares solution of `A X = B`, the `X` that minimises the
    /// norm of each column of `B - A X`, through R's LAPACK (`dormqr`,
    /// `dtrtrs`).
    ///
    /// `b` is `B`, `m x nrhs`, column-major, and is not modified; the result
    /// is `X`, `n x nrhs`, column-major, in the column order of `A`. For a
    /// square `A` it solves the system. With `n = 0` or `nrhs = 0` it is
    /// empty. NaN and infinite values in `b` pass into the result.
    ///
    /// `A` must have full column rank by [`rank`](Self::rank)`(tol)`, so
    /// `m >= n`. A deficient one is refused, with no pseudoinverse and no
    /// silent choice of columns: `pivot()[..rank]` names a set of
    /// independent columns to fit instead. `qr.coef()` checks nothing for a
    /// factorisation with `LAPACK = TRUE`.
    ///
    /// # Errors
    ///
    /// [`LinalgError::RankDeficient`] as described, the errors of
    /// [`multiply_q`](Self::multiply_q) for `nrhs` and `b`, and
    /// [`LinalgError::Singular`] for a zero on the diagonal of `R` that a
    /// negative `tol` let through.
    ///
    /// # Panics
    ///
    /// Off R's main thread (through the checked [`sys::dormqr_`]).
    #[doc(alias = "qr.coef")]
    pub fn least_squares(&self, nrhs: usize, b: &[f64], tol: f64) -> Result<Vec<f64>, LinalgError> {
        let (n_int, nrhs_int) = (blas_int("n", self.n)?, blas_int("nrhs", nrhs)?);
        check_len("b", self.m, nrhs, b)?;
        if self.n == 0 || nrhs == 0 {
            return Ok(Vec::new());
        }
        let rank = self.rank(tol);
        if rank < self.n {
            return Err(LinalgError::RankDeficient {
                rank,
                columns: self.n,
            });
        }
        let mut y = self.multiply_q(nrhs, b, true)?;
        let m_int = blas_int("m", self.m)?;
        let mut info: c_int = 0;
        // SAFETY: rank = n > 0 implies m >= n; factors holds R in the upper
        // triangle of its first n rows with lda = m, and y is m x nrhs with
        // ldb = m. The flags are valid and have one hidden length each.
        unsafe {
            sys::dtrtrs_(
                Triangle::Upper.flag().as_ptr(),
                c"N".as_ptr(),
                c"N".as_ptr(),
                &n_int,
                &nrhs_int,
                self.factors.as_ptr(),
                &m_int,
                y.as_mut_ptr(),
                &m_int,
                &mut info,
                1,
                1,
                1,
            );
        }
        check_info("DTRTRS", info, |index| LinalgError::Singular { index })?;
        // The rows of the solution follow the pivoted columns.
        let mut x = vec![0.0; elements("result", self.n, nrhs)?];
        for (solution, y) in x.chunks_exact_mut(self.n).zip(y.chunks_exact(self.m)) {
            for (&column, &value) in self.pivot.iter().zip(y) {
                let column = usize::try_from(column).expect("a pivot counts from 1");
                solution[column - 1] = value;
            }
        }
        Ok(x)
    }
}
