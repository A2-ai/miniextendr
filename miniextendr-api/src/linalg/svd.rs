//! The singular value decomposition.

use super::{LinalgError, blas_int, check_len, elements, with_workspace};
use crate::sys;

/// Which singular vectors [`svd`] computes for an `m x n` matrix.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SingularVectors {
    /// None: only the singular values.
    None,
    /// The `min(m, n)` that belong to a singular value, which is all that
    /// `U diag(d) V'` needs.
    Thin,
    /// Complete orthogonal matrices, `m x m` and `n x n`.
    Full,
}

/// Owned result of [`svd`]: the factors of `A = U diag(d) V'`.
#[derive(Clone, Debug, PartialEq)]
pub struct Svd {
    /// The `min(m, n)` singular values `d` in descending order.
    pub values: Vec<f64>,
    /// `U` in column-major order, when requested: `m x min(m, n)`, or
    /// `m x m` for [`SingularVectors::Full`]. Column `i` corresponds to
    /// `values[i]`.
    pub u: Option<Vec<f64>>,
    /// `V'`, the transpose of `V`, in column-major order, when requested:
    /// `min(m, n) x n`, or `n x n` for [`SingularVectors::Full`]. Row `i`
    /// corresponds to `values[i]`. `La.svd()` returns this form and `svd()`
    /// its transpose.
    pub vt: Option<Vec<f64>>,
}

/// The singular value decomposition of an `m x n` matrix through R's LAPACK
/// (`dgesdd`), as `base::svd()` computes.
///
/// `a` is `A`, column-major, and is not modified. Signs, and the choice of
/// vectors for a repeated or zero singular value, may vary between LAPACK
/// implementations. With `m = 0` or `n = 0` there are no singular values and
/// LAPACK is not called; [`SingularVectors::Full`] then gives identity
/// matrices.
///
/// # Errors
///
/// [`LinalgError::NonFiniteMatrix`] when `a` contains NaN or an infinite
/// value, [`LinalgError::NonConvergence`] when DGESDD fails,
/// [`LinalgError::InvalidOutput`] when a singular value overflows,
/// [`LinalgError::InvalidWorkspace`] when the workspace exceeds R's LAPACK
/// (with vectors, `min(m, n)` above about 23000), and
/// [`LinalgError::DimensionTooLarge`], [`LinalgError::SizeOverflow`] or
/// [`LinalgError::LengthMismatch`] for dimensions that do not fit it or `a`.
///
/// # Panics
///
/// Off R's main thread (through the checked [`sys::dgesdd_`]).
pub fn svd(m: usize, n: usize, a: &[f64], vectors: SingularVectors) -> Result<Svd, LinalgError> {
    let (m_int, n_int) = (blas_int("m", m)?, blas_int("n", n)?);
    check_len("a", m, n, a)?;
    if !a.iter().all(|x| x.is_finite()) {
        return Err(LinalgError::NonFiniteMatrix);
    }
    let small = m.min(n);
    // The columns of U and the rows of V'.
    let sides = match vectors {
        SingularVectors::None => None,
        SingularVectors::Thin => Some((small, small)),
        SingularVectors::Full => Some((m, n)),
    };
    let (mut u, mut vt) = match sides {
        Some((columns, rows)) => (
            vec![0.0; elements("u", m, columns)?],
            vec![0.0; elements("vt", rows, n)?],
        ),
        // Not referenced.
        None => (vec![0.0], vec![0.0]),
    };
    let mut values = vec![f64::NAN; small];
    if small == 0 {
        if vectors == SingularVectors::Full {
            (0..m).for_each(|i| u[i + i * m] = 1.0);
            (0..n).for_each(|i| vt[i + i * n] = 1.0);
        }
        return Ok(Svd {
            values,
            u: sides.map(|_| u),
            vt: sides.map(|_| vt),
        });
    }

    let (jobz, ldu, ldvt) = match vectors {
        SingularVectors::None => (c"N", 1, 1),
        SingularVectors::Thin => (c"S", m_int, blas_int("n", small)?),
        SingularVectors::Full => (c"A", m_int, n_int),
    };
    let large = m.max(n);
    let minimum = match vectors {
        SingularVectors::None => {
            (small.saturating_mul(7).max(large)).saturating_add(small.saturating_mul(3))
        }
        _ => (small.saturating_mul(small).saturating_mul(4))
            .saturating_add(small.saturating_mul(7))
            .saturating_add(large),
    };
    let mut matrix = a.to_vec();
    let mut iwork = vec![0; 8 * small];
    with_workspace(
        "DGESDD",
        minimum,
        |info| LinalgError::NonConvergence {
            routine: "DGESDD",
            info,
        },
        |work, lwork| {
            let mut info = 0;
            // SAFETY: m and n are positive and fit c_int; matrix is m x n
            // with lda = m, values holds min(m, n) doubles, u and vt have
            // the sizes the flag asks for or are not referenced, iwork holds
            // 8 * min(m, n) integers, and work lwork doubles, or one for the
            // query. The buffers are disjoint. The flag is valid and has one
            // hidden length.
            unsafe {
                sys::dgesdd_(
                    jobz.as_ptr(),
                    &m_int,
                    &n_int,
                    matrix.as_mut_ptr(),
                    &m_int,
                    values.as_mut_ptr(),
                    u.as_mut_ptr(),
                    &ldu,
                    vt.as_mut_ptr(),
                    &ldvt,
                    work.as_mut_ptr(),
                    lwork,
                    iwork.as_mut_ptr(),
                    &mut info,
                    1,
                );
            }
            info
        },
    )?;
    if !values.is_sorted_by(|a, b| a >= b)
        || !(values.iter().chain(&u).chain(&vt)).all(|v| v.is_finite())
    {
        return Err(LinalgError::InvalidOutput { routine: "DGESDD" });
    }
    Ok(Svd {
        values,
        u: sides.map(|_| u),
        vt: sides.map(|_| vt),
    })
}
