//! Integration tests for the `R_ext/BLAS.h` / `R_ext/Lapack.h` declarations
//! in `miniextendr_api::sys` and the safe adapters in
//! `miniextendr_api::linalg`, against R's BLAS/LAPACK in an embedded R.
//!
//! Products are checked three ways: against products worked out by hand,
//! against a naive Rust triple loop (integer-valued inputs, so every
//! summation order gives the exact same doubles), and against R's own `%*%`
//! on matrices built in R and read back. Where a base R function calls the
//! same routine on copies of the same inputs (`solve()` and DGESV), the
//! results must be bit-identical. Every routine is also checked against an
//! identity that uses none of R's results, such as `A X = B`. The raw calls
//! cover each value of the CHARACTER flags on non-square shapes, which is
//! where the hidden length arguments (`FC_LEN_T`) sit, and a wrong leading
//! dimension would show. No case passes an invalid argument: R's `xerbla`
//! would raise an R error (a longjmp); that path is exercised through
//! `.Call` in the rpkg testthat suite.

#![cfg(feature = "blas-lapack")]

#[path = "common/r_test_utils.rs"]
mod r_test_utils;

use miniextendr_api::from_r::TryFromSexp;
use miniextendr_api::linalg::{
    LinalgError, Norm, SingularVectors, Triangle, cholesky, cholesky_inverse, cholesky_solve,
    crossprod, general_eigen, matrix_product, matrix_vector_product, pivoted_qr,
    reciprocal_condition, solve, svd, symmetric_eigen, tcrossprod, triangular_solve,
};
use miniextendr_api::sys::{
    daxpy_, ddot_, dgecon_, dgeev_, dgemm_, dgemv_, dgeqp3_, dgesdd_, dgesv_, dgetrf_, dlange_,
    dnrm2_, dorgqr_, dormqr_, dpotrf_, dscal_, dsyev_, dsyevr_, dsyrk_, dtrsm_, dtrtrs_,
};
use miniextendr_api::{Rcomplex, r_str};
use std::os::raw::{c_char, c_int};

const TRIANGLES: [Triangle; 2] = [Triangle::Upper, Triangle::Lower];

#[test]
fn blas_lapack_suite() {
    r_test_utils::with_r_thread(|| {
        define_inputs();
        dgemm_all_transpose_flags();
        dgemm_alpha_beta();
        matrix_product_hand_example();
        matrix_product_matches_r();
        matrix_product_vector_shapes();
        matrix_product_zero_sizes();
        matrix_product_rejects_bad_input();
        level_one_routines();
        dgemv_flags_alpha_beta();
        matrix_vector_product_matches_r();
        dsyrk_flags_alpha_beta();
        crossprod_matches_r();
        crossprod_edge_cases();
        dgesv_raw_reports_pivots_and_zero_pivot();
        solve_hand_example();
        solve_matches_r_with_pivoting();
        solve_singular();
        solve_zero_sizes();
        solve_tol_matches_r();
        solve_rejects_bad_input();
        dlange_all_norms();
        dgecon_from_dgetrf_factors();
        reciprocal_condition_matches_r();
        reciprocal_condition_edge_cases();
        dtrsm_and_dtrtrs_all_flags();
        triangular_solve_matches_r();
        triangular_solve_edge_cases();
        dpotrf_leaves_the_other_triangle_alone();
        cholesky_matches_r();
        cholesky_solve_and_inverse_match_r();
        cholesky_refuses_unsuitable_matrices();
        cholesky_edge_cases();
        dgeqp3_dormqr_dorgqr_raw();
        pivoted_qr_matches_r();
        pivoted_qr_reconstructs_every_shape();
        least_squares_matches_r();
        least_squares_refuses_dependent_columns();
        pivoted_qr_edge_cases();
        dsyev_reads_the_selected_triangle();
        symmetric_eigen_matches_r();
        dsyevr_ranges();
        symmetric_eigen_edge_cases();
        dgeev_left_vectors();
        general_eigen_matches_r();
        general_eigen_satisfies_its_equation();
        general_eigen_edge_cases();
        dgesdd_all_jobs();
        svd_matches_r();
        svd_reconstructs_every_shape();
        svd_edge_cases();
    });
}

// region: helpers

/// Evaluate R code that returns a double vector and copy it out.
fn r_reals(code: &str) -> Vec<f64> {
    let sexp = r_str!(code).unwrap_or_else(|e| panic!("R failed on `{code}`: {e}"));
    Vec::<f64>::try_from_sexp(sexp).unwrap_or_else(|e| panic!("`{code}` is not double: {e:?}"))
}

/// Element `(i, j)` of `op(X)`, where `X` is stored column-major with
/// leading dimension `ld` and `trans` says whether `op` transposes.
fn op_elt(x: &[f64], ld: usize, trans: bool, i: usize, j: usize) -> f64 {
    if trans { x[j + i * ld] } else { x[i + j * ld] }
}

/// `alpha * op(A) * op(B) + beta * C` by the textbook triple loop.
#[allow(clippy::too_many_arguments)]
fn naive_gemm(
    (ta, tb): (bool, bool),
    (m, n, k): (usize, usize, usize),
    alpha: f64,
    a: &[f64],
    lda: usize,
    b: &[f64],
    ldb: usize,
    beta: f64,
    c: &[f64],
) -> Vec<f64> {
    let mut out = vec![0.0; m * n];
    for j in 0..n {
        for i in 0..m {
            let dot: f64 = (0..k)
                .map(|l| op_elt(a, lda, ta, i, l) * op_elt(b, ldb, tb, l, j))
                .sum();
            out[i + j * m] = alpha * dot + beta * c[i + j * m];
        }
    }
    out
}

/// Transpose of the column-major `rows x cols` matrix `x`.
fn transpose(x: &[f64], rows: usize, cols: usize) -> Vec<f64> {
    let mut t = vec![0.0; x.len()];
    for j in 0..cols {
        for i in 0..rows {
            t[j + i * cols] = x[i + j * rows];
        }
    }
    t
}

/// Asserts that two buffers agree element by element within `tol`, relative
/// to the larger of 1 and the wanted value.
#[track_caller]
fn assert_close(got: &[f64], want: &[f64], tol: f64) {
    assert_eq!(got.len(), want.len());
    for (i, (g, w)) in got.iter().zip(want).enumerate() {
        assert!(
            (g - w).abs() <= tol * w.abs().max(1.0),
            "element {i}: {g} is not within {tol} of {w}"
        );
    }
}

fn to_c_int(x: usize) -> c_int {
    c_int::try_from(x).expect("test dimension fits c_int")
}

/// Raw `dgemm_` with ASCII flags and `ld = rows of the stored matrix`.
#[allow(clippy::too_many_arguments)]
fn raw_gemm(
    (ta, tb): (u8, u8),
    (m, n, k): (usize, usize, usize),
    alpha: f64,
    a: &[f64],
    lda: usize,
    b: &[f64],
    ldb: usize,
    beta: f64,
    c: &mut [f64],
) {
    let (transa, transb) = (c_char::from_ne_bytes([ta]), c_char::from_ne_bytes([tb]));
    let (m, n, k) = (to_c_int(m), to_c_int(n), to_c_int(k));
    let (lda, ldb, ldc) = (to_c_int(lda), to_c_int(ldb), m);
    unsafe {
        dgemm_(
            &transa,
            &transb,
            &m,
            &n,
            &k,
            &alpha,
            a.as_ptr(),
            &lda,
            b.as_ptr(),
            &ldb,
            &beta,
            c.as_mut_ptr(),
            &ldc,
            1,
            1,
        );
    }
}

/// Build the R-side inputs. Integer-valued entries keep every product
/// exact in any summation order.
///
/// `.mx_A` (5 x 3), `.mx_B` (3 x 4): integer-valued, non-square.
/// `.mx_X` (6 x 4), `.mx_Y` (4 x 7): real-valued (`rnorm`).
/// `.mx_S` (4 x 4, `[1, 1]` is zero so DGESV must pivot), `.mx_R` (4 x 3).
/// `.mx_P` (4 x 4): symmetric positive definite.
fn define_inputs() {
    r_str!(
        "set.seed(20261002); \
         .mx_A <- matrix(as.double(sample(-9:9, 15, TRUE)), 5, 3); \
         .mx_B <- matrix(as.double(sample(-9:9, 12, TRUE)), 3, 4); \
         .mx_X <- matrix(rnorm(24), 6, 4); \
         .mx_Y <- matrix(rnorm(28), 4, 7); \
         .mx_S <- matrix(c(0, 2, -1, 3,  1, 1, 4, -2,  2, -3, 1, 1,  5, 1, 0, 2), 4, 4); \
         .mx_R <- matrix(rnorm(12), 4, 3); \
         .mx_P <- crossprod(.mx_X) + diag(4)"
    )
    .expect("define inputs");
}

// endregion

// region: raw dgemm_

fn dgemm_all_transpose_flags() {
    let a = r_reals(".mx_A"); // 5 x 3
    let b = r_reals(".mx_B"); // 3 x 4
    let want = r_reals(".mx_A %*% .mx_B"); // 5 x 4
    let (m, n, k) = (5, 4, 3);
    let at = transpose(&a, 5, 3); // stored 3 x 5
    let bt = transpose(&b, 3, 4); // stored 4 x 3

    for (flags, sa, lda, sb, ldb) in [
        ((b'N', b'N'), &a, 5, &b, 3),
        ((b'T', b'N'), &at, 3, &b, 3),
        ((b'N', b'T'), &a, 5, &bt, 4),
        ((b'T', b'T'), &at, 3, &bt, 4),
        // Lower-case flags mean the same (LSAME is case-insensitive).
        ((b't', b'n'), &at, 3, &b, 3),
    ] {
        let mut c = vec![f64::NAN; m * n]; // beta = 0: C is never read
        raw_gemm(flags, (m, n, k), 1.0, sa, lda, sb, ldb, 0.0, &mut c);
        let ta = flags.0.eq_ignore_ascii_case(&b'T');
        let tb = flags.1.eq_ignore_ascii_case(&b'T');
        let naive = naive_gemm((ta, tb), (m, n, k), 1.0, sa, lda, sb, ldb, 0.0, &c);
        let shown = (char::from(flags.0), char::from(flags.1));
        assert_eq!(c, want, "dgemm {shown:?} vs R's %*%");
        assert_eq!(c, naive, "dgemm {shown:?} vs the triple loop");
    }

    // op(A) = A' with a 3 x 5 result: crossprod(A, A2) style, k = 5.
    let a2 = r_reals(".mx_A[, c(3, 1)]"); // 5 x 2
    let want = r_reals("crossprod(.mx_A, .mx_A[, c(3, 1)])"); // 3 x 2
    let mut c = vec![0.0; 6];
    raw_gemm((b'T', b'N'), (3, 2, 5), 1.0, &a, 5, &a2, 5, 0.0, &mut c);
    assert_eq!(c, want, "dgemm T,N with k = 5");
}

fn dgemm_alpha_beta() {
    // C := 2 * A B - C on integer values, exact.
    let a = r_reals(".mx_A");
    let b = r_reals(".mx_B");
    let c0: Vec<f64> = (0..20).map(|i| f64::from(i) - 7.0).collect();
    let mut c = c0.clone();
    raw_gemm((b'N', b'N'), (5, 4, 3), 2.0, &a, 5, &b, 3, -1.0, &mut c);
    let naive = naive_gemm((false, false), (5, 4, 3), 2.0, &a, 5, &b, 3, -1.0, &c0);
    assert_eq!(c, naive);
}

// endregion

// region: matrix_product

fn matrix_product_hand_example() {
    // [1 3 5]   [1 4]   [22 49]
    // [2 4 6] * [2 5] = [28 64]
    //           [3 6]
    let a = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let b = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let c = matrix_product(2, 2, 3, &a, &b).unwrap();
    assert_eq!(c, [22.0, 28.0, 49.0, 64.0]);

    // Non-square 2 x 3 times 3 x 4.
    let b = [
        1.0, 2.0, 3.0, 4.0, 5.0, 6.0, 7.0, 8.0, 9.0, 10.0, 11.0, 12.0,
    ];
    let c = matrix_product(2, 4, 3, &a, &b).unwrap();
    assert_eq!(c, [22.0, 28.0, 49.0, 64.0, 76.0, 100.0, 103.0, 136.0]);
}

fn matrix_product_matches_r() {
    let a = r_reals(".mx_A");
    let b = r_reals(".mx_B");
    let (a_before, b_before) = (a.clone(), b.clone());
    let c = matrix_product(5, 4, 3, &a, &b).unwrap();
    assert_eq!(c, r_reals(".mx_A %*% .mx_B"));
    assert_eq!((a, b), (a_before, b_before), "inputs unchanged");

    // Real-valued: R's %*% calls the same DGEMM here (no NaN, both
    // dimensions > 1), but allow for reassociation in an optimised BLAS.
    let x = r_reals(".mx_X");
    let y = r_reals(".mx_Y");
    let got = matrix_product(6, 7, 4, &x, &y).unwrap();
    assert_close(&got, &r_reals(".mx_X %*% .mx_Y"), 1e-13);
}

fn matrix_product_vector_shapes() {
    let a = r_reals(".mx_A");
    // Matrix-vector (n = 1) and vector-matrix (m = 1).
    let v = r_reals(".mx_B[, 2]");
    assert_eq!(
        matrix_product(5, 1, 3, &a, &v).unwrap(),
        r_reals(".mx_A %*% .mx_B[, 2]")
    );
    let row = r_reals(".mx_A[2, ]");
    assert_eq!(
        matrix_product(1, 4, 3, &row, &r_reals(".mx_B")).unwrap(),
        r_reals(".mx_A[2, , drop = FALSE] %*% .mx_B")
    );
    // Inner product (1 x 1) and outer product (k = 1).
    assert_eq!(
        matrix_product(1, 1, 3, &[1.0, 2.0, 3.0], &[4.0, -5.0, 6.0]).unwrap(),
        [12.0]
    );
    assert_eq!(
        matrix_product(2, 3, 1, &[1.0, 2.0], &[3.0, 4.0, 5.0]).unwrap(),
        [3.0, 6.0, 4.0, 8.0, 5.0, 10.0]
    );
}

fn matrix_product_zero_sizes() {
    assert_eq!(
        matrix_product(0, 4, 3, &[], &[0.0; 12]).unwrap(),
        Vec::<f64>::new()
    );
    assert_eq!(
        matrix_product(2, 0, 3, &[0.0; 6], &[]).unwrap(),
        Vec::<f64>::new()
    );
    assert_eq!(
        matrix_product(0, 0, 0, &[], &[]).unwrap(),
        Vec::<f64>::new()
    );
    // k = 0: an m x n matrix of zeros, as R's %*% gives.
    assert_eq!(matrix_product(2, 3, 0, &[], &[]).unwrap(), [0.0; 6]);
    assert_eq!(
        matrix_product(2, 3, 0, &[], &[]).unwrap(),
        r_reals("matrix(0, 2, 0) %*% matrix(0, 0, 3)")
    );
}

fn matrix_product_rejects_bad_input() {
    assert_eq!(
        matrix_product(2, 2, 3, &[0.0; 5], &[0.0; 6]),
        Err(LinalgError::LengthMismatch {
            what: "a",
            expected: 6,
            actual: 5
        })
    );
    assert_eq!(
        matrix_product(2, 2, 3, &[0.0; 6], &[0.0; 7]),
        Err(LinalgError::LengthMismatch {
            what: "b",
            expected: 6,
            actual: 7
        })
    );
    let too_big = usize::try_from(c_int::MAX).unwrap() + 1;
    assert_eq!(
        matrix_product(too_big, 0, 0, &[], &[]),
        Err(LinalgError::DimensionTooLarge {
            what: "m",
            value: too_big
        })
    );
    assert_eq!(
        matrix_product(0, 1, too_big, &[], &[]),
        Err(LinalgError::DimensionTooLarge {
            what: "k",
            value: too_big
        })
    );
}

// endregion

// region: vectors

fn level_one_routines() {
    // Integer-valued, so exact. Steps of 1, 2 and -1.
    let x = [1.0, 2.0, 3.0, 4.0, 5.0, 6.0];
    let y = [7.0, -1.0, 2.0];
    // SAFETY: every vector holds 1 + (n - 1) * |step| elements.
    unsafe {
        assert_eq!(ddot_(&3, x.as_ptr(), &1, y.as_ptr(), &1), 11.0);
        assert_eq!(ddot_(&3, x.as_ptr(), &2, y.as_ptr(), &1), 14.0);
        assert_eq!(ddot_(&3, x.as_ptr(), &1, y.as_ptr(), &-1), 21.0);
        assert_eq!(ddot_(&0, x.as_ptr(), &1, y.as_ptr(), &1), 0.0);

        let mut out = y;
        daxpy_(&3, &2.0, x.as_ptr(), &2, out.as_mut_ptr(), &1);
        assert_eq!(out, [9.0, 5.0, 12.0]);

        let mut out = x;
        dscal_(&3, &-2.0, out.as_mut_ptr(), &2);
        assert_eq!(out, [-2.0, 2.0, -6.0, 4.0, -10.0, 6.0]);

        assert_eq!(dnrm2_(&2, [3.0, 4.0].as_ptr(), &1), 5.0);
        assert_eq!(dnrm2_(&2, [3.0, 9.0, 4.0].as_ptr(), &2), 5.0);
        assert_eq!(dnrm2_(&0, x.as_ptr(), &1), 0.0);
        // The squares of these overflow, the norm does not.
        let big = dnrm2_(&2, [3e200, 4e200].as_ptr(), &1);
        assert!((big / 5e200 - 1.0).abs() < 1e-15, "{big}");
    }
}

fn dgemv_flags_alpha_beta() {
    // y := 2 op(A) x - y, on integers, with a step of 2 in x and -1 in y.
    let a = r_reals(".mx_A"); // 5 x 3
    for (trans, rows, columns) in [(c"N", 5, 3), (c"T", 3, 5), (c"C", 3, 5)] {
        let x: Vec<f64> = (1..=columns).map(|i| f64::from(i) - 2.5).collect();
        let spread: Vec<f64> = x.iter().flat_map(|&x| [x, f64::NAN]).collect();
        let mut y: Vec<f64> = (0..rows).map(f64::from).collect();
        // SAFETY: a is 5 x 3 with lda = 5, spread holds 2 * columns and y
        // rows elements.
        unsafe {
            dgemv_(
                trans.as_ptr(),
                &5,
                &3,
                &2.0,
                a.as_ptr(),
                &5,
                spread.as_ptr(),
                &2,
                &-1.0,
                y.as_mut_ptr(),
                &-1,
                1,
            );
        }
        let rows = usize::try_from(rows).unwrap();
        let want: Vec<f64> = (0..rows)
            .map(|i| {
                let dot: f64 = (x.iter().enumerate())
                    .map(|(l, x)| op_elt(&a, 5, trans != c"N", i, l) * x)
                    .sum();
                2.0 * dot - f64::from(u8::try_from(rows - 1 - i).unwrap())
            })
            .collect();
        y.reverse();
        assert_eq!(y, want, "{trans:?}");
    }
}

fn matrix_vector_product_matches_r() {
    let a = r_reals(".mx_A"); // 5 x 3
    let (short, long) = ([2.0, -1.0, 3.0], [1.0, 0.0, -2.0, 4.0, 5.0]);
    let ax = matrix_vector_product(5, 3, &a, &short, false).unwrap();
    assert_eq!(ax, r_reals("as.vector(.mx_A %*% c(2, -1, 3))"));
    assert_eq!(ax, matrix_product(5, 1, 3, &a, &short).unwrap());
    let atx = matrix_vector_product(5, 3, &a, &long, true).unwrap();
    assert_eq!(
        atx,
        r_reals("as.vector(crossprod(.mx_A, c(1, 0, -2, 4, 5)))")
    );
    let t = transpose(&a, 5, 3);
    assert_eq!(atx, matrix_product(3, 1, 5, &t, &long).unwrap());
    assert_eq!(a, r_reals(".mx_A"), "input unchanged");

    // No terms to add: zeros. No rows: empty.
    assert_eq!(
        matrix_vector_product(2, 0, &[], &[], false),
        Ok(vec![0.0; 2])
    );
    assert_eq!(
        matrix_vector_product(2, 0, &[], &short[..2], true),
        Ok(vec![])
    );
    assert_eq!(
        matrix_vector_product(0, 2, &[], &short[..2], false),
        Ok(vec![])
    );
    assert_eq!(
        matrix_vector_product(0, 2, &[], &[], true),
        Ok(vec![0.0; 2])
    );

    for (transpose, expected) in [(false, 3), (true, 5)] {
        assert_eq!(
            matrix_vector_product(5, 3, &a, &[0.0; 4], transpose),
            Err(LinalgError::LengthMismatch {
                what: "x",
                expected,
                actual: 4
            })
        );
        assert!(matches!(
            matrix_vector_product(5, 3, &a[1..], &short, transpose),
            Err(LinalgError::LengthMismatch { what: "a", .. })
        ));
        assert!(matches!(
            matrix_vector_product(usize::MAX, 0, &[], &[], transpose),
            Err(LinalgError::DimensionTooLarge { what: "m", .. })
        ));
    }
}

// endregion

// region: dsyrk_ and crossprod

fn dsyrk_flags_alpha_beta() {
    // C := 2 op(A) - C in one triangle, the other left alone. Integer-valued,
    // so exact.
    let a = r_reals(".mx_A"); // 5 x 3
    for (trans, order, inner) in [(b'N', 5, 3), (b'T', 3, 5), (b'C', 3, 5), (b't', 3, 5)] {
        let transposed = trans != b'N';
        let c0: Vec<f64> = (0..order * order)
            .map(|i| f64::from(u8::try_from(i).unwrap()) - 7.0)
            .collect();
        let full = naive_gemm(
            (transposed, !transposed),
            (order, order, inner),
            2.0,
            &a,
            5,
            &a,
            5,
            -1.0,
            &c0,
        );
        for uplo in *b"UL" {
            let mut c = c0.clone();
            let flags = [uplo, trans].map(|flag| c_char::from_ne_bytes([flag]));
            // SAFETY: a is 5 x 3 with lda = 5 and c order x order.
            unsafe {
                dsyrk_(
                    &flags[0],
                    &flags[1],
                    &to_c_int(order),
                    &to_c_int(inner),
                    &2.0,
                    a.as_ptr(),
                    &5,
                    &-1.0,
                    c.as_mut_ptr(),
                    &to_c_int(order),
                    1,
                    1,
                );
            }
            for j in 0..order {
                for i in 0..order {
                    let at = i + j * order;
                    let inside = if uplo == b'U' { i <= j } else { i >= j };
                    let want = if inside { full[at] } else { c0[at] };
                    assert_eq!(c[at], want, "{uplo} {trans} [{i}, {j}]");
                }
            }
        }
    }
}

fn crossprod_matches_r() {
    let a = r_reals(".mx_A"); // 5 x 3, integer-valued
    let before = a.clone();
    let inner = crossprod(5, 3, &a).unwrap();
    let outer = tcrossprod(5, 3, &a).unwrap();
    assert_eq!(inner, r_reals("crossprod(.mx_A)"));
    assert_eq!(outer, r_reals("tcrossprod(.mx_A)"));
    assert_eq!(a, before, "input unchanged");
    // Without R's results: the transpose first, then the plain product.
    let t = transpose(&a, 5, 3);
    assert_eq!(inner, matrix_product(3, 3, 5, &t, &a).unwrap());
    assert_eq!(outer, matrix_product(5, 5, 3, &a, &t).unwrap());
    // A wide matrix swaps the two roles.
    assert_eq!(crossprod(3, 5, &t).unwrap(), outer);
    assert_eq!(tcrossprod(3, 5, &t).unwrap(), inner);

    let x = r_reals(".mx_X"); // 6 x 4
    let got = crossprod(6, 4, &x).unwrap();
    assert_close(&got, &r_reals("crossprod(.mx_X)"), 1e-13);
    assert_eq!(got, transpose(&got, 4, 4), "exactly symmetric");
    let got = tcrossprod(6, 4, &x).unwrap();
    assert_close(&got, &r_reals("tcrossprod(.mx_X)"), 1e-13);
    assert_eq!(got, transpose(&got, 6, 6), "exactly symmetric");
}

fn crossprod_edge_cases() {
    // No columns: an empty result; no rows: zeros, as in R.
    assert_eq!(crossprod(3, 0, &[]), Ok(vec![]));
    assert_eq!(crossprod(0, 2, &[]), Ok(vec![0.0; 4]));
    assert_eq!(tcrossprod(3, 0, &[]), Ok(vec![0.0; 9]));
    assert_eq!(tcrossprod(0, 2, &[]), Ok(vec![]));
    assert_eq!(crossprod(0, 0, &[]), Ok(vec![]));
    assert_eq!(crossprod(1, 1, &[-3.0]), Ok(vec![9.0]));
    let too_big = usize::try_from(c_int::MAX).unwrap() + 1;
    for product in [crossprod, tcrossprod] {
        assert_eq!(
            product(2, 2, &[0.0; 3]),
            Err(LinalgError::LengthMismatch {
                what: "a",
                expected: 4,
                actual: 3
            })
        );
        assert_eq!(
            product(0, too_big, &[]),
            Err(LinalgError::DimensionTooLarge {
                what: "n",
                value: too_big
            })
        );
    }
}

// endregion

// region: dgesv_ and solve

fn dgesv_raw_reports_pivots_and_zero_pivot() {
    // [0 1] x = [2]: a zero leading entry, so row 2 is the first pivot.
    // [1 0]     [3]
    let mut a = [0.0, 1.0, 1.0, 0.0];
    let mut b = [2.0, 3.0];
    let mut ipiv: [c_int; 2] = [0; 2];
    let (n, nrhs) = (2, 1);
    let mut info: c_int = -99;
    unsafe {
        dgesv_(
            &n,
            &nrhs,
            a.as_mut_ptr(),
            &n,
            ipiv.as_mut_ptr(),
            b.as_mut_ptr(),
            &n,
            &mut info,
        );
    }
    assert_eq!(info, 0);
    assert_eq!(ipiv, [2, 2]);
    assert_eq!(b, [3.0, 2.0]);

    // Second column zero: U(2, 2) is exactly zero, INFO = 2.
    let mut a = [1.0, 2.0, 0.0, 0.0];
    let mut b = [1.0, 1.0];
    info = -99;
    unsafe {
        dgesv_(
            &n,
            &nrhs,
            a.as_mut_ptr(),
            &n,
            ipiv.as_mut_ptr(),
            b.as_mut_ptr(),
            &n,
            &mut info,
        );
    }
    assert_eq!(info, 2);
}

fn solve_hand_example() {
    // [2 1] X = [3 1]  =>  X = [1 0.2]
    // [1 3]     [4 2]           [1 0.6]
    // The first column is exact; 0.2 and 0.6 are not binary fractions.
    let a = [2.0, 1.0, 1.0, 3.0];
    let b = [3.0, 4.0, 1.0, 2.0];
    let x = solve(2, 2, &a, &b, f64::EPSILON).unwrap();
    assert_eq!(&x[..2], [1.0, 1.0]);
    assert!(
        (x[2] - 0.2).abs() < 1e-15 && (x[3] - 0.6).abs() < 1e-15,
        "{x:?}"
    );
}

fn solve_matches_r_with_pivoting() {
    let s = r_reals(".mx_S");
    let r = r_reals(".mx_R");
    let (s_before, r_before) = (s.clone(), r.clone());
    // Multiple right-hand sides; .mx_S[1, 1] == 0 forces a row interchange.
    let x = solve(4, 3, &s, &r, f64::EPSILON).unwrap();
    assert_eq!(
        x,
        r_reals("solve(.mx_S, .mx_R)"),
        "bit-identical to solve()"
    );
    assert_eq!((s, r), (s_before, r_before), "inputs unchanged");

    // Independent check: the residual S X - R is small.
    let sx = matrix_product(4, 3, 4, &r_reals(".mx_S"), &x).unwrap();
    assert_close(&sx, &r_reals(".mx_R"), 1e-12);

    // A single right-hand side and the identity (B = I gives the inverse).
    let one = r_reals(".mx_R[, 2]");
    assert_eq!(
        solve(4, 1, &r_reals(".mx_S"), &one, f64::EPSILON).unwrap(),
        r_reals("solve(.mx_S, .mx_R[, 2])")
    );
    assert_eq!(
        solve(4, 4, &r_reals(".mx_S"), &r_reals("diag(4)"), 0.0).unwrap(),
        r_reals("solve(.mx_S)")
    );
}

fn solve_singular() {
    // A zero column: U(2, 2) is exactly zero after elimination.
    let a = [1.0, 3.0, 5.0, 0.0, 0.0, 0.0, 2.0, 4.0, 6.0];
    let b = [1.0, 2.0, 3.0];
    let (a_before, b_before) = (a, b);
    for tol in [0.0, f64::EPSILON] {
        assert_eq!(
            solve(3, 1, &a, &b, tol),
            Err(LinalgError::Singular { index: 2 })
        );
    }
    assert_eq!((a, b), (a_before, b_before), "inputs unchanged");
    // R's solve() reports the same pivot.
    let msg = r_str!(
        "tryCatch(solve(matrix(c(1, 3, 5, 0, 0, 0, 2, 4, 6), 3), c(1, 2, 3)), \
         error = function(e) conditionMessage(e))"
    )
    .expect("R solve()");
    let msg = String::try_from_sexp(msg).unwrap();
    assert!(msg.contains("U[2,2] = 0"), "R said: {msg}");

    // Rows that are exact power-of-two multiples: 2 - 0.5 * 4 == 0 exactly.
    assert_eq!(
        solve(2, 2, &[1.0, 2.0, 2.0, 4.0], &[1.0, 0.0, 0.0, 1.0], 0.0),
        Err(LinalgError::Singular { index: 2 })
    );
    // The zero matrix fails at the first pivot.
    assert_eq!(
        solve(2, 1, &[0.0; 4], &[1.0, 1.0], 0.0),
        Err(LinalgError::Singular { index: 1 })
    );
    let shown = LinalgError::Singular { index: 2 }.to_string();
    assert!(shown.contains("pivot [2,2]"), "{shown}");
}

fn solve_zero_sizes() {
    for tol in [0.0, f64::EPSILON] {
        assert_eq!(solve(0, 3, &[], &[], tol).unwrap(), Vec::<f64>::new());
        assert_eq!(solve(0, 0, &[], &[], tol).unwrap(), Vec::<f64>::new());
        // nrhs = 0: nothing to solve, A is not factored (so not inspected).
        assert_eq!(solve(2, 0, &[0.0; 4], &[], tol).unwrap(), Vec::<f64>::new());
    }
}

fn solve_tol_matches_r() {
    // The Hilbert matrix of order 13 has no zero pivot, but a condition
    // number beyond double precision.
    r_str!(".mx_H <- 1 / outer(1:13, 1:13, function(i, j) i + j - 1)").unwrap();
    let h = r_reals(".mx_H");
    let b = vec![1.0; 13];
    let Err(LinalgError::ComputationallySingular { rcond }) = solve(13, 1, &h, &b, f64::EPSILON)
    else {
        panic!("a Hilbert matrix of order 13 must be refused");
    };
    let estimate = r_reals("rcond(.mx_H)")[0];
    assert!(
        rcond > 0.0 && rcond < f64::EPSILON && (rcond / estimate - 1.0).abs() < 0.5,
        "{rcond} vs R's {estimate}"
    );
    let msg = r_str!("tryCatch(solve(.mx_H, rep(1, 13)), error = function(e) conditionMessage(e))")
        .expect("R solve()");
    let msg = String::try_from_sexp(msg).unwrap();
    assert!(msg.contains("computationally singular"), "R said: {msg}");
    let shown = LinalgError::ComputationallySingular { rcond }.to_string();
    assert!(
        shown.contains("computationally singular: reciprocal condition number = "),
        "{shown}"
    );
    // Without the check, or with a tol below the estimate, it is solved.
    for tol in [0.0, rcond / 4.0] {
        assert!(
            solve(13, 1, &h, &b, tol)
                .unwrap()
                .iter()
                .all(|x| x.is_finite())
        );
    }

    // The reciprocal condition number of diag(1, 2, 4) is exactly 1 / 4. A
    // tol of the same size passes: the comparison is strict, as in R.
    let d = [1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 4.0];
    let b = [1.0, 1.0, 1.0];
    assert_eq!(solve(3, 1, &d, &b, 0.25), Ok(vec![1.0, 0.5, 0.25]));
    assert_eq!(
        solve(3, 1, &d, &b, 0.26),
        Err(LinalgError::ComputationallySingular { rcond: 0.25 })
    );
    // A tol that is not positive skips the check.
    for tol in [-1.0, f64::NAN] {
        assert_eq!(solve(3, 1, &d, &b, tol), Ok(vec![1.0, 0.5, 0.25]));
    }

    // The check needs a finite matrix; without it DGESV sees the NaN.
    let nan = [f64::NAN, 1.0, 1.0, 1.0];
    assert_eq!(
        solve(2, 1, &nan, &[1.0, 1.0], f64::EPSILON),
        Err(LinalgError::NonFiniteMatrix)
    );
    // OpenBLAS calls a NaN pivot zero.
    match solve(2, 1, &nan, &[1.0, 1.0], 0.0) {
        Ok(x) => assert!(x.iter().all(|v| v.is_nan()), "{x:?}"),
        Err(error) => assert!(matches!(error, LinalgError::Singular { .. }), "{error}"),
    }
    // A non-finite right-hand side is not the matrix's problem.
    let x = solve(2, 1, &[1.0, 0.0, 0.0, 1.0], &[f64::NAN, 1.0], f64::EPSILON).unwrap();
    assert!(x[0].is_nan(), "{x:?}");
    // Finite entries whose sum overflows leave nothing to measure.
    assert_eq!(
        solve(
            2,
            1,
            &[1e308, 1e308, 1e308, -1e308],
            &[1.0, 1.0],
            f64::EPSILON
        ),
        Err(LinalgError::InvalidOutput { routine: "DLANGE" })
    );
}

fn solve_rejects_bad_input() {
    assert_eq!(
        solve(2, 1, &[0.0; 3], &[0.0; 2], 0.0),
        Err(LinalgError::LengthMismatch {
            what: "a",
            expected: 4,
            actual: 3
        })
    );
    assert_eq!(
        solve(2, 2, &[1.0, 0.0, 0.0, 1.0], &[0.0; 2], 0.0),
        Err(LinalgError::LengthMismatch {
            what: "b",
            expected: 4,
            actual: 2
        })
    );
    let too_big = usize::try_from(c_int::MAX).unwrap() + 1;
    assert_eq!(
        solve(0, too_big, &[], &[], 0.0),
        Err(LinalgError::DimensionTooLarge {
            what: "nrhs",
            value: too_big
        })
    );
}

// endregion

// region: norms and condition numbers

fn dlange_all_norms() {
    let x = r_reals(".mx_X"); // 6 x 4
    let mut work = [0.0; 6];
    for (flag, r_type) in [
        (c"M", "M"),
        (c"1", "O"),
        (c"O", "O"),
        (c"o", "O"),
        (c"I", "I"),
        (c"F", "F"),
        (c"E", "F"),
    ] {
        // SAFETY: x is 6 x 4 with lda = 6 and work holds the 6 doubles the
        // infinity norm needs. One hidden length for the flag.
        let norm = unsafe { dlange_(flag.as_ptr(), &6, &4, x.as_ptr(), &6, work.as_mut_ptr(), 1) };
        assert_eq!(
            norm,
            r_reals(&format!("norm(.mx_X, '{r_type}')"))[0],
            "{flag:?}"
        );
    }
}

fn dgecon_from_dgetrf_factors() {
    // diag(1, 2, 4): both norms are 4 and those of the inverse 1, so the
    // reciprocal condition number is exactly 1 / 4.
    let mut a = [1.0, 0.0, 0.0, 0.0, 2.0, 0.0, 0.0, 0.0, 4.0];
    let mut ipiv: [c_int; 3] = [0; 3];
    let mut info = -99;
    // SAFETY: a is 3 x 3 with lda = 3 and ipiv holds 3 integers.
    unsafe {
        dgetrf_(&3, &3, a.as_mut_ptr(), &3, ipiv.as_mut_ptr(), &mut info);
    }
    assert_eq!((info, ipiv), (0, [1, 2, 3]));
    for flag in [c"1", c"O", c"I"] {
        let (mut rcond, mut work, mut iwork) = (-1.0, [0.0; 12], [0; 3]);
        // SAFETY: a holds the factors, work 4 * 3 doubles, iwork 3 integers.
        unsafe {
            dgecon_(
                flag.as_ptr(),
                &3,
                a.as_ptr(),
                &3,
                &4.0,
                &mut rcond,
                work.as_mut_ptr(),
                iwork.as_mut_ptr(),
                &mut info,
                1,
            );
        }
        assert_eq!((info, rcond), (0, 0.25), "{flag:?}");
    }

    // A wide matrix has min(m, n) pivots.
    let mut a = [0.0, 2.0, 1.0, 1.0, 3.0, 5.0];
    let mut ipiv: [c_int; 2] = [0; 2];
    // SAFETY: a is 2 x 3 with lda = 2 and ipiv holds min(2, 3) integers.
    unsafe {
        dgetrf_(&2, &3, a.as_mut_ptr(), &2, ipiv.as_mut_ptr(), &mut info);
    }
    assert_eq!((info, ipiv), (0, [2, 2]));
    assert_eq!(a, [2.0, 0.0, 1.0, 1.0, 5.0, 3.0]);
}

fn reciprocal_condition_matches_r() {
    let s = r_reals(".mx_S");
    let before = s.clone();
    for (norm, r_norm) in [(Norm::One, "O"), (Norm::Infinity, "I")] {
        let got = reciprocal_condition(4, &s, norm).unwrap();
        let want = r_reals(&format!("rcond(.mx_S, '{r_norm}')"));
        assert_close(&[got], &want, 1e-13);
        // The exact value from the explicit inverse. The estimate may exceed
        // it a little, never fall below it by more than rounding.
        let exact = r_reals(&format!(
            "1 / (norm(.mx_S, '{r_norm}') * norm(solve(.mx_S), '{r_norm}'))"
        ))[0];
        assert!(
            got >= exact * (1.0 - 1e-12) && got <= 3.0 * exact,
            "{got} vs {exact}"
        );
    }
    assert_eq!(s, before, "input unchanged");
}

fn reciprocal_condition_edge_cases() {
    for norm in [Norm::One, Norm::Infinity] {
        assert_eq!(reciprocal_condition(0, &[], norm), Ok(1.0));
        assert_eq!(reciprocal_condition(1, &[-3.0], norm), Ok(1.0));
        // An exact zero pivot, and the zero matrix.
        assert_eq!(
            reciprocal_condition(2, &[1.0, 2.0, 2.0, 4.0], norm),
            Ok(0.0)
        );
        assert_eq!(reciprocal_condition(2, &[0.0; 4], norm), Ok(0.0));
        for bad in [f64::NAN, f64::INFINITY, f64::NEG_INFINITY] {
            assert_eq!(
                reciprocal_condition(2, &[1.0, bad, 0.0, 1.0], norm),
                Err(LinalgError::NonFiniteMatrix)
            );
        }
        assert_eq!(
            reciprocal_condition(2, &[1e308, 1e308, 1e308, -1e308], norm),
            Err(LinalgError::InvalidOutput { routine: "DLANGE" })
        );
    }
    assert!(matches!(
        reciprocal_condition(2, &[0.0; 3], Norm::One),
        Err(LinalgError::LengthMismatch { what: "a", .. })
    ));
    assert!(matches!(
        reciprocal_condition(usize::MAX, &[], Norm::One),
        Err(LinalgError::DimensionTooLarge { what: "n", .. })
    ));
}

// endregion

// region: triangular solves

/// The matrix `op(A)` that DTRSM and DTRTRS see for the given flags.
fn seen_by_flags(n: usize, a: &[f64], upper: bool, transpose_a: bool, unit: bool) -> Vec<f64> {
    let mut seen = a.to_vec();
    for j in 0..n {
        for i in 0..n {
            let at = i + j * n;
            if (upper && i > j) || (!upper && i < j) {
                seen[at] = 0.0;
            } else if unit && i == j {
                seen[at] = 1.0;
            }
        }
    }
    if transpose_a {
        transpose(&seen, n, n)
    } else {
        seen
    }
}

fn dtrsm_and_dtrtrs_all_flags() {
    // A 3 x 3 matrix with nothing zero, so a wrong triangle shows. The
    // right-hand side is 3 x 4 for A on the left and 4 x 3 on the right.
    let a = [2.0, 3.0, -1.0, 5.0, 4.0, 7.0, -2.0, 6.0, 8.0];
    let b = r_reals(".mx_B"); // 3 x 4
    for uplo in [c"U", c"L"] {
        for trans in [c"N", c"T", c"C"] {
            for diag in [c"N", c"U"] {
                let op = seen_by_flags(3, &a, uplo == c"U", trans != c"N", diag == c"U");
                for (side, m, n) in [(c"L", 3, 4), (c"R", 4, 3)] {
                    let mut x = b.clone();
                    // SAFETY: a is 3 x 3 with lda = 3 and x is m x n with
                    // ldb = m, where the side's dimension is 3.
                    unsafe {
                        dtrsm_(
                            side.as_ptr(),
                            uplo.as_ptr(),
                            trans.as_ptr(),
                            diag.as_ptr(),
                            &to_c_int(m),
                            &to_c_int(n),
                            &2.0,
                            a.as_ptr(),
                            &3,
                            x.as_mut_ptr(),
                            &to_c_int(m),
                            1,
                            1,
                            1,
                            1,
                        );
                    }
                    let back = if side == c"L" {
                        matrix_product(m, n, 3, &op, &x)
                    } else {
                        matrix_product(m, n, 3, &x, &op)
                    };
                    let want: Vec<f64> = b.iter().map(|v| 2.0 * v).collect();
                    assert_close(&back.unwrap(), &want, 1e-12);
                }

                let (mut x, mut info) = (b.clone(), -99);
                // SAFETY: a is 3 x 3 and x 3 x 4, both with leading
                // dimension 3.
                unsafe {
                    dtrtrs_(
                        uplo.as_ptr(),
                        trans.as_ptr(),
                        diag.as_ptr(),
                        &3,
                        &4,
                        a.as_ptr(),
                        &3,
                        x.as_mut_ptr(),
                        &3,
                        &mut info,
                        1,
                        1,
                        1,
                    );
                }
                assert_eq!(info, 0);
                assert_close(&matrix_product(3, 4, 3, &op, &x).unwrap(), &b, 1e-12);
            }
        }
    }
}

fn triangular_solve_matches_r() {
    let a = r_reals(".mx_P"); // full, so both triangles hold numbers
    let b = r_reals(".mx_R"); // 4 x 3
    let (a_before, b_before) = (a.clone(), b.clone());
    for (triangle, upper) in [(Triangle::Upper, true), (Triangle::Lower, false)] {
        for transpose in [false, true] {
            let x = triangular_solve(4, 3, &a, &b, triangle, transpose).unwrap();
            let [r_upper, r_transpose] =
                [upper, transpose].map(|x| if x { "TRUE" } else { "FALSE" });
            let want = r_reals(&format!(
                "backsolve(.mx_P, .mx_R, upper.tri = {r_upper}, transpose = {r_transpose})"
            ));
            assert_close(&x, &want, 1e-13);
            let op = seen_by_flags(4, &a, upper, transpose, false);
            assert_close(&matrix_product(4, 3, 4, &op, &x).unwrap(), &b, 1e-13);
        }
    }
    assert_eq!((a, b), (a_before, b_before), "inputs unchanged");
}

fn triangular_solve_edge_cases() {
    for triangle in TRIANGLES {
        for transpose in [false, true] {
            let solve = |n, nrhs, a: &[f64], b: &[f64]| {
                triangular_solve(n, nrhs, a, b, triangle, transpose)
            };
            assert_eq!(solve(0, 3, &[], &[]), Ok(vec![]));
            assert_eq!(solve(2, 0, &[0.0; 4], &[]), Ok(vec![]));
            assert_eq!(solve(1, 2, &[4.0], &[2.0, -8.0]), Ok(vec![0.5, -2.0]));
            // Every zero on the diagonal counts, the first is reported.
            assert_eq!(
                solve(
                    3,
                    1,
                    &[1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 1.0, 1.0, 0.0],
                    &[1.0; 3]
                ),
                Err(LinalgError::Singular { index: 2 })
            );
            let x = solve(2, 1, &[1.0, 0.0, 0.0, 2.0], &[f64::NAN, 1.0]).unwrap();
            assert!(x[0].is_nan(), "{x:?}");
            assert!(matches!(
                solve(2, 1, &[0.0; 3], &[0.0; 2]),
                Err(LinalgError::LengthMismatch { what: "a", .. })
            ));
            assert!(matches!(
                solve(2, 1, &[1.0; 4], &[0.0; 4]),
                Err(LinalgError::LengthMismatch { what: "b", .. })
            ));
            assert!(matches!(
                solve(0, usize::MAX, &[], &[]),
                Err(LinalgError::DimensionTooLarge { what: "nrhs", .. })
            ));
        }
    }
    let msg = r_str!(
        "tryCatch(backsolve(diag(c(1, 0)), c(1, 1)), error = function(e) conditionMessage(e))"
    )
    .expect("R backsolve()");
    let msg = String::try_from_sexp(msg).unwrap();
    assert!(msg.contains("First zero in diagonal [2]"), "R said: {msg}");
}

// endregion

// region: Cholesky

/// `A' A` of the `n x n` matrix for an upper factor, `A A'` for a lower one.
fn from_factor(n: usize, factor: &[f64], triangle: Triangle) -> Vec<f64> {
    let t = transpose(factor, n, n);
    match triangle {
        Triangle::Upper => matrix_product(n, n, n, &t, factor),
        Triangle::Lower => matrix_product(n, n, n, factor, &t),
    }
    .unwrap()
}

fn dpotrf_leaves_the_other_triangle_alone() {
    // [4 2; 2 10] = U'U with U = [2 1; 0 3].
    for (uplo, mut a, want) in [
        (c"U", [4.0, 99.0, 2.0, 10.0], [2.0, 99.0, 1.0, 3.0]),
        (c"L", [4.0, 2.0, 99.0, 10.0], [2.0, 1.0, 99.0, 3.0]),
    ] {
        let mut info = -99;
        // SAFETY: a is 2 x 2 with lda = 2; one hidden length for the flag.
        unsafe { dpotrf_(uplo.as_ptr(), &2, a.as_mut_ptr(), &2, &mut info, 1) };
        assert_eq!((info, a), (0, want), "{uplo:?}");
    }
}

fn cholesky_matches_r() {
    let p = r_reals(".mx_P");
    let before = p.clone();
    let upper = cholesky(4, &p, Triangle::Upper).unwrap();
    let lower = cholesky(4, &p, Triangle::Lower).unwrap();
    assert_eq!(p, before, "input unchanged");
    assert_close(&upper, &r_reals("chol(.mx_P)"), 1e-13);
    assert_close(&lower, &r_reals("t(chol(.mx_P))"), 1e-13);
    for (factor, triangle) in [(&upper, TRIANGLES[0]), (&lower, TRIANGLES[1])] {
        assert_close(&from_factor(4, factor, triangle), &p, 1e-13);
        // The other triangle is zero, and the diagonal positive.
        for j in 0..4 {
            assert!(factor[j + j * 4] > 0.0);
            for i in 0..j {
                let other = match triangle {
                    Triangle::Upper => factor[j + i * 4],
                    Triangle::Lower => factor[i + j * 4],
                };
                assert_eq!(other.to_bits(), 0);
            }
        }
    }
}

fn cholesky_solve_and_inverse_match_r() {
    let (p, b) = (r_reals(".mx_P"), r_reals(".mx_R")); // 4 x 4 and 4 x 3
    for triangle in TRIANGLES {
        let factor = cholesky(4, &p, triangle).unwrap();
        let (factor_before, b_before) = (factor.clone(), b.clone());
        let x = cholesky_solve(4, 3, &factor, &b, triangle).unwrap();
        assert_close(&x, &r_reals("solve(.mx_P, .mx_R)"), 1e-12);
        assert_close(&matrix_product(4, 3, 4, &p, &x).unwrap(), &b, 1e-12);

        let inverse = cholesky_inverse(4, &factor, triangle).unwrap();
        assert_close(&inverse, &r_reals("chol2inv(chol(.mx_P))"), 1e-13);
        assert_eq!(inverse, transpose(&inverse, 4, 4), "exactly symmetric");
        let identity = matrix_product(4, 4, 4, &p, &inverse).unwrap();
        assert_close(&identity, &r_reals("diag(4)"), 1e-12);
        assert_eq!((factor, &b), (factor_before, &b_before), "inputs unchanged");

        // Only the named triangle of the factor counts.
        let mut factor = cholesky(4, &p, triangle).unwrap();
        for j in 0..4 {
            for i in 0..j {
                match triangle {
                    Triangle::Upper => factor[j + i * 4] = f64::NAN,
                    Triangle::Lower => factor[i + j * 4] = f64::NAN,
                }
            }
        }
        assert_eq!(cholesky_solve(4, 3, &factor, &b, triangle).unwrap(), x);
        assert_eq!(cholesky_inverse(4, &factor, triangle).unwrap(), inverse);
    }
}

fn cholesky_refuses_unsuitable_matrices() {
    // R's chol() names the same minor.
    let msg =
        r_str!("tryCatch(chol(matrix(c(1, 2, 2, 1), 2)), error = function(e) conditionMessage(e))")
            .expect("R chol()");
    let msg = String::try_from_sexp(msg).unwrap();
    assert!(msg.contains("order 2 is not positive"), "R said: {msg}");
    for triangle in TRIANGLES {
        for (a, order) in [
            ([1.0, 2.0, 2.0, 1.0], 2),     // indefinite
            ([1.0, 2.0, 2.0, 4.0], 2),     // singular
            ([-1.0, 0.0, 0.0, 1.0], 1),    // negative
            ([0.0, 0.0, 0.0, 0.0], 1),     // zero
            ([1.0, 1e200, 1e200, 1.0], 2), // overflows on the way
        ] {
            let error = cholesky(2, &a, triangle).unwrap_err();
            assert_eq!(error, LinalgError::NotPositiveDefinite { order });
            assert!(
                error
                    .to_string()
                    .contains(&format!("order {order} is not positive")),
                "{error}"
            );
        }
        for bad in [f64::NAN, f64::INFINITY] {
            assert_eq!(
                cholesky(2, &[2.0, bad, bad, 2.0], triangle),
                Err(LinalgError::NonFiniteMatrix)
            );
            assert_eq!(
                cholesky(2, &[2.0, 0.0, 0.0, bad], triangle),
                Err(LinalgError::NonFiniteMatrix)
            );
        }
        // A zero on the diagonal of a factor.
        let factor = [1.0, 0.0, 0.0, 0.0];
        assert_eq!(
            cholesky_solve(2, 1, &factor, &[1.0, 1.0], triangle),
            Err(LinalgError::Singular { index: 2 })
        );
        assert_eq!(
            cholesky_inverse(2, &factor, triangle),
            Err(LinalgError::Singular { index: 2 })
        );
    }
    // The other triangle is not read, so not checked either.
    let a = [4.0, f64::NAN, 2.0, 10.0];
    assert_eq!(
        cholesky(2, &a, Triangle::Upper),
        Ok(vec![2.0, 0.0, 1.0, 3.0])
    );
    assert_eq!(
        cholesky(2, &a, Triangle::Lower),
        Err(LinalgError::NonFiniteMatrix)
    );
}

fn cholesky_edge_cases() {
    let short = |what, expected, actual| {
        Err(LinalgError::LengthMismatch {
            what,
            expected,
            actual,
        })
    };
    for triangle in TRIANGLES {
        assert_eq!(cholesky(0, &[], triangle), Ok(vec![]));
        assert_eq!(cholesky_solve(0, 3, &[], &[], triangle), Ok(vec![]));
        assert_eq!(cholesky_solve(2, 0, &[0.0; 4], &[], triangle), Ok(vec![]));
        assert_eq!(cholesky_inverse(0, &[], triangle), Ok(vec![]));
        assert_eq!(cholesky(1, &[9.0], triangle), Ok(vec![3.0]));
        assert_eq!(
            cholesky_solve(1, 1, &[3.0], &[18.0], triangle),
            Ok(vec![2.0])
        );
        assert_eq!(cholesky_inverse(1, &[2.0], triangle), Ok(vec![0.25]));

        assert_eq!(cholesky(2, &[0.0; 3], triangle), short("a", 4, 3));
        assert_eq!(
            cholesky_solve(2, 1, &[0.0; 3], &[0.0; 2], triangle),
            short("factor", 4, 3)
        );
        assert_eq!(
            cholesky_solve(2, 1, &[1.0; 4], &[0.0; 3], triangle),
            short("b", 2, 3)
        );
        assert_eq!(
            cholesky_inverse(2, &[0.0; 5], triangle),
            short("factor", 4, 5)
        );
        assert!(matches!(
            cholesky(usize::MAX, &[], triangle),
            Err(LinalgError::DimensionTooLarge { what: "n", .. })
        ));
    }
}

// endregion

// region: QR with column pivoting

/// Asserts that the `cols` columns of `q` are orthonormal.
#[track_caller]
fn assert_orthonormal(rows: usize, cols: usize, q: &[f64]) {
    let gram = matrix_product(cols, cols, rows, &transpose(q, rows, cols), q).unwrap();
    let identity: Vec<f64> = (0..cols * cols)
        .map(|at| f64::from(at % cols == at / cols))
        .collect();
    assert_close(&gram, &identity, 1e-13);
}

/// The columns of the `rows x _` matrix `a` in the order `pivot` (from 1).
fn permute_columns(rows: usize, a: &[f64], pivot: &[i32]) -> Vec<f64> {
    let columns = pivot.iter().map(|&j| usize::try_from(j).unwrap() - 1);
    columns
        .flat_map(|j| a[j * rows..(j + 1) * rows].to_vec())
        .collect()
}

fn dgeqp3_dormqr_dorgqr_raw() {
    let x = r_reals(".mx_X"); // 6 x 4
    // Column 3 is fixed at the front, the others are free.
    let (mut qr, mut jpvt, mut tau) = (x.clone(), [0, 0, 1, 0], [0.0; 4]);
    let (mut work, mut info) = ([0.0; 64], -99);
    // SAFETY: qr is 6 x 4 with lda = 6, jpvt and tau hold 4 elements, and
    // work holds 64 >= 3 * 4 + 1 doubles.
    unsafe {
        dgeqp3_(
            &6,
            &4,
            qr.as_mut_ptr(),
            &6,
            jpvt.as_mut_ptr(),
            tau.as_mut_ptr(),
            work.as_mut_ptr(),
            &64,
            &mut info,
        );
    }
    assert_eq!((info, jpvt[0]), (0, 3));
    let mut sorted = jpvt;
    sorted.sort_unstable();
    assert_eq!(sorted, [1, 2, 3, 4]);

    // The whole 6 x 6 Q from its 4 reflectors.
    let mut q = qr.clone();
    q.resize(36, 0.0);
    // SAFETY: q is 6 x 6 with lda = 6; 4 <= 6 <= 6; work holds 64 >= 6.
    unsafe {
        dorgqr_(
            &6,
            &6,
            &4,
            q.as_mut_ptr(),
            &6,
            tau.as_ptr(),
            work.as_mut_ptr(),
            &64,
            &mut info,
        );
    }
    assert_eq!(info, 0);
    assert_orthonormal(6, 6, &q);

    // Q applied from either side, plain and transposed, against that Q.
    let left = r_reals(".mx_X[, 1:2]"); // 6 x 2
    let right = transpose(&left, 6, 2); // 2 x 6
    for (trans, op_q) in [(c"N", q.clone()), (c"T", transpose(&q, 6, 6))] {
        for (side, c, m, n) in [(c"L", &left, 6, 2), (c"R", &right, 2, 6)] {
            let mut got = c.clone();
            // SAFETY: Q has order 6 = lda on the chosen side; got is m x n
            // with ldc = m; work holds 64 >= max(m, n).
            unsafe {
                dormqr_(
                    side.as_ptr(),
                    trans.as_ptr(),
                    &to_c_int(m),
                    &to_c_int(n),
                    &4,
                    qr.as_mut_ptr(),
                    &6,
                    tau.as_ptr(),
                    got.as_mut_ptr(),
                    &to_c_int(m),
                    work.as_mut_ptr(),
                    &64,
                    &mut info,
                    1,
                    1,
                );
            }
            assert_eq!(info, 0);
            let want = if side == c"L" {
                matrix_product(6, 2, 6, &op_q, c)
            } else {
                matrix_product(2, 6, 6, c, &op_q)
            };
            assert_close(&got, &want.unwrap(), 1e-13);
        }
    }
}

fn pivoted_qr_matches_r() {
    // The same DGEQP3 on the same numbers: signs included.
    for (name, m, n) in [(".mx_X", 6, 4), (".mx_Y", 4, 7), (".mx_S", 4, 4)] {
        r_str!(&format!(".mx_qr <- qr({name}, LAPACK = TRUE)")).unwrap();
        let a = r_reals(name);
        let qr = pivoted_qr(m, n, &a).unwrap();
        assert_eq!(a, r_reals(name), "input unchanged");
        let pivot: Vec<f64> = qr.pivot().iter().map(|&j| f64::from(j)).collect();
        assert_eq!(pivot, r_reals("as.double(.mx_qr$pivot)"), "{name}");
        assert_close(&qr.r(), &r_reals("unname(qr.R(.mx_qr))"), 1e-13);
        assert_close(&qr.q(false).unwrap(), &r_reals("qr.Q(.mx_qr)"), 1e-13);
        let complete = r_reals("qr.Q(.mx_qr, complete = TRUE)");
        assert_close(&qr.q(true).unwrap(), &complete, 1e-13);
        let y = r_reals(&format!("{name}[, 2:1]"));
        for (transpose, r_name) in [(false, "qr.qy"), (true, "qr.qty")] {
            let got = qr.multiply_q(2, &y, transpose).unwrap();
            let want = r_reals(&format!("{r_name}(.mx_qr, {name}[, 2:1])"));
            assert_close(&got, &want, 1e-13);
        }
    }
}

fn pivoted_qr_reconstructs_every_shape() {
    // Tall, wide, square, single row, single column, rank one, zero, and
    // values near both ends of the double range.
    let ramp = |len: i32| (0..len).map(|i| f64::from((i * 7) % 11) - 4.0).collect();
    let rank_one = [1.0, 2.0, 3.0, 2.0, 4.0, 6.0, -1.0, -2.0, -3.0].to_vec();
    let tiny: Vec<f64> = rank_one.iter().map(|x| x * 1e-300).collect();
    let cases: [(usize, usize, Vec<f64>, f64); 9] = [
        (5, 3, ramp(15), 1.0),
        (3, 5, ramp(15), 1.0),
        (4, 4, ramp(16), 1.0),
        (1, 4, ramp(4), 1.0),
        (4, 1, ramp(4), 1.0),
        (3, 3, rank_one, 1.0),
        (3, 2, vec![0.0; 6], 1.0),
        (3, 3, tiny, 1e-300),
        (2, 2, vec![1e300, 2e300, -3e300, 1e300], 1e300),
    ];
    for (m, n, a, scale) in cases {
        let k = m.min(n);
        let qr = pivoted_qr(m, n, &a).unwrap();
        let (q, r) = (qr.q(false).unwrap(), qr.r());
        assert_eq!((q.len(), r.len()), (m * k, k * n));
        assert_orthonormal(m, k, &q);
        assert_orthonormal(m, m, &qr.q(true).unwrap());
        let back = matrix_product(m, n, k, &q, &r).unwrap();
        let scaled = |x: Vec<f64>| x.iter().map(|x| x / scale).collect::<Vec<_>>();
        assert_close(
            &scaled(back),
            &scaled(permute_columns(m, &a, qr.pivot())),
            1e-13,
        );
        // R is upper trapezoidal with a diagonal that never increases.
        for j in 0..n {
            for i in j + 1..k {
                assert_eq!(r[i + j * k], 0.0);
            }
        }
        let diagonal: Vec<f64> = (0..k).map(|i| r[i + i * k].abs()).collect();
        let slack = 1e-13 * diagonal[0];
        assert!(
            diagonal.is_sorted_by(|a, b| a + slack >= *b),
            "{diagonal:?}"
        );
    }
}

fn least_squares_matches_r() {
    let (x, y) = (r_reals(".mx_X"), r_reals(".mx_X %*% .mx_Y[, 1:2] + 1:12"));
    let qr = pivoted_qr(6, 4, &x).unwrap();
    assert_eq!(qr.rank(1e-7), 4);
    let coef = qr.least_squares(2, &y, 1e-7).unwrap();
    let want = "qr.coef(qr(.mx_X, LAPACK = TRUE), .mx_X %*% .mx_Y[, 1:2] + 1:12)";
    assert_close(&coef, &r_reals(want), 1e-12);
    let want = "unname(lm.fit(.mx_X, .mx_X %*% .mx_Y[, 1:2] + 1:12)$coefficients)";
    assert_close(&coef, &r_reals(want), 1e-12);
    // The residuals are orthogonal to the columns of X.
    let fitted = matrix_product(6, 2, 4, &x, &coef).unwrap();
    let residuals: Vec<f64> = y.iter().zip(&fitted).map(|(y, f)| y - f).collect();
    assert!(residuals.iter().any(|r| r.abs() > 0.1), "{residuals:?}");
    let normal = matrix_product(4, 2, 6, &transpose(&x, 6, 4), &residuals).unwrap();
    assert_close(&normal, &[0.0; 8], 1e-12);

    // A square matrix: the same as solve().
    let (s, b) = (r_reals(".mx_S"), r_reals(".mx_R"));
    let got = pivoted_qr(4, 4, &s).unwrap().least_squares(3, &b, 1e-7);
    assert_close(
        &got.unwrap(),
        &solve(4, 3, &s, &b, f64::EPSILON).unwrap(),
        1e-12,
    );
}

fn least_squares_refuses_dependent_columns() {
    // The third column is the sum of the first two.
    let a = [1.0, 1.0, 1.0, 1.0, 0.0, 1.0, 2.0, 5.0, 1.0, 2.0, 3.0, 6.0];
    let b = [1.0, 2.0, 3.0, 4.0];
    let qr = pivoted_qr(4, 3, &a).unwrap();
    assert_eq!(qr.rank(1e-7), 2);
    let error = qr.least_squares(1, &b, 1e-7).unwrap_err();
    assert_eq!(
        error,
        LinalgError::RankDeficient {
            rank: 2,
            columns: 3
        }
    );
    assert!(
        error.to_string().contains("rank 2 for 3 columns"),
        "{error}"
    );
    // The columns the pivots name are independent, and fit as well as R's
    // choice.
    let columns = permute_columns(4, &a, &qr.pivot()[..2]);
    let smaller = pivoted_qr(4, 2, &columns).unwrap();
    let coef = smaller.least_squares(1, &b, 1e-7).unwrap();
    let fitted = matrix_product(4, 1, 2, &columns, &coef).unwrap();
    let want = r_reals(
        "lm.fit(matrix(c(1, 1, 1, 1, 0, 1, 2, 5, 1, 2, 3, 6), 4), c(1, 2, 3, 4))$fitted.values",
    );
    assert_close(&fitted, &want, 1e-12);

    // A wide matrix never has full column rank.
    let wide = pivoted_qr(2, 3, &[1.0, 0.0, 0.0, 1.0, 1.0, 1.0]).unwrap();
    assert_eq!(
        wide.least_squares(1, &[1.0, 1.0], 0.0),
        Err(LinalgError::RankDeficient {
            rank: 2,
            columns: 3
        })
    );
    // The zero matrix has rank 0 for every tol, and a negative tol lets the
    // zero through to the division, where it is caught.
    let zero = pivoted_qr(2, 2, &[0.0; 4]).unwrap();
    for tol in [0.0, 1e-7, f64::NAN] {
        assert_eq!(
            zero.least_squares(1, &[1.0, 1.0], tol),
            Err(LinalgError::RankDeficient {
                rank: 0,
                columns: 2
            })
        );
    }
    let column = pivoted_qr(2, 1, &[3.0, 4.0]).unwrap();
    assert_eq!(column.rank(0.0), 1);
    assert_eq!(column.rank(2.0), 0, "a tol of 1 or more refuses even that");
}

fn pivoted_qr_edge_cases() {
    // Without columns Q is the identity, or empty.
    let qr = pivoted_qr(2, 0, &[]).unwrap();
    assert_eq!((qr.r(), qr.pivot()), (vec![], &[][..]));
    assert_eq!(qr.q(false), Ok(vec![]));
    assert_eq!(qr.q(true), Ok(vec![1.0, 0.0, 0.0, 1.0]));
    assert_eq!(qr.rank(0.0), 0);
    assert_eq!(qr.multiply_q(1, &[3.0, 4.0], true), Ok(vec![3.0, 4.0]));
    assert_eq!(qr.least_squares(1, &[3.0, 4.0], 0.0), Ok(vec![]));
    // Without rows R has none either, but the columns keep their order.
    let qr = pivoted_qr(0, 3, &[]).unwrap();
    assert_eq!((qr.r(), qr.pivot()), (vec![], &[1, 2, 3][..]));
    assert_eq!((qr.q(false), qr.q(true)), (Ok(vec![]), Ok(vec![])));
    assert_eq!(
        qr.least_squares(1, &[], 0.0),
        Err(LinalgError::RankDeficient {
            rank: 0,
            columns: 3
        })
    );
    assert_eq!(pivoted_qr(0, 0, &[]).unwrap().q(true), Ok(vec![]));

    let qr = pivoted_qr(2, 1, &[3.0, 4.0]).unwrap();
    assert_eq!(qr.least_squares(0, &[], 0.0), Ok(vec![]));
    assert_eq!(qr.multiply_q(0, &[], false), Ok(vec![]));
    let x = qr.least_squares(1, &[f64::NAN, 1.0], 0.0).unwrap();
    assert!(x[0].is_nan(), "{x:?}");
    let short = Err(LinalgError::LengthMismatch {
        what: "b",
        expected: 2,
        actual: 3,
    });
    assert_eq!(qr.least_squares(1, &[0.0; 3], 0.0), short);
    assert_eq!(qr.multiply_q(1, &[0.0; 3], false), short);
    assert!(matches!(
        qr.multiply_q(usize::MAX, &[], false),
        Err(LinalgError::DimensionTooLarge {
            what: "columns",
            ..
        })
    ));

    for bad in [f64::NAN, f64::INFINITY] {
        assert_eq!(
            pivoted_qr(2, 1, &[1.0, bad]),
            Err(LinalgError::NonFiniteMatrix)
        );
    }
    // A column whose norm is beyond the largest double.
    assert_eq!(
        pivoted_qr(2, 1, &[f64::MAX, f64::MAX]),
        Err(LinalgError::InvalidOutput { routine: "DGEQP3" })
    );
    assert!(matches!(
        pivoted_qr(2, 2, &[0.0; 3]),
        Err(LinalgError::LengthMismatch { what: "a", .. })
    ));
    assert!(matches!(
        pivoted_qr(0, usize::MAX, &[]),
        Err(LinalgError::DimensionTooLarge { what: "n", .. })
    ));
}

// endregion

// region: symmetric eigenproblems

fn dsyev_reads_the_selected_triangle() {
    for (triangle, mut a) in [(c"U", [2., 90., 1., 2.]), (c"L", [2., 1., 90., 2.])] {
        let mut values = [0.; 2];
        let mut work = [0.; 5];
        let mut info = -1;
        // SAFETY: n = lda = 2 and work holds 3*n-1 doubles. Both flags
        // are valid and each has a hidden length of one.
        unsafe {
            dsyev_(
                c"N".as_ptr(),
                triangle.as_ptr(),
                &2,
                a.as_mut_ptr(),
                &2,
                values.as_mut_ptr(),
                work.as_mut_ptr(),
                &5,
                &mut info,
                1,
                1,
            );
        }
        assert_eq!(info, 0);
        assert!((values[0] - 1.).abs() < 1e-14);
        assert!((values[1] - 3.).abs() < 1e-14);
    }
}

fn symmetric_eigen_matches_r() {
    // The second matrix has a repeated eigenvalue. Compare the reconstructed
    // matrix and orthogonality instead of fixing signs or a particular basis.
    for expr in [
        "matrix(c(2,1,-1, 1,3,2, -1,2,4), 3)",
        "diag(3) + matrix(1, 3, 3)",
    ] {
        let a = r_reals(expr);
        let before = a.clone();
        let expected = r_reals(&format!("rev(eigen({expr}, symmetric = TRUE)$values)"));
        for vectors in [false, true] {
            let result = symmetric_eigen(3, &a, vectors).unwrap();
            assert_eq!(a, before);
            assert_eq!(result.values.len(), 3);
            for (value, want) in result.values.iter().zip(&expected) {
                assert!((value - want).abs() < 1e-12);
            }
            assert_eq!(result.vectors.is_some(), vectors);
            if let Some(q) = result.vectors {
                assert_eq!(q.len(), 9);
                for i in 0..3 {
                    for j in 0..3 {
                        let dot: f64 = (0..3).map(|k| q[k + i * 3] * q[k + j * 3]).sum();
                        let entry: f64 = (0..3)
                            .map(|k| q[i + k * 3] * result.values[k] * q[j + k * 3])
                            .sum();
                        assert!((dot - f64::from(i == j)).abs() < 1e-12);
                        assert!((entry - a[i + j * 3]).abs() < 1e-12);
                    }
                }
            }
        }
    }
}

fn dsyevr_ranges() {
    // Eigenvalues 1, 2 and 4, eigenvectors the axes.
    let a = [4.0, 0.0, 0.0, 0.0, 1.0, 0.0, 0.0, 0.0, 2.0];
    for (range, uplo, want) in [
        (c"A", c"L", &[1.0, 2.0, 4.0][..]),
        (c"V", c"U", &[2.0, 4.0][..]), // in (1.5, 5]
        (c"I", c"L", &[2.0][..]),      // the second
    ] {
        let (mut m, mut w, mut z) = (0, [0.0; 3], [0.0; 9]);
        let (mut work, mut iwork, mut support) = ([0.0; 200], [0; 40], [0; 6]);
        let mut info = -99;
        // SAFETY: n = lda = ldz = 3; w, z and support have their full sizes,
        // work holds 200 >= 26 * 3 doubles, iwork 40 >= 10 * 3 integers.
        unsafe {
            dsyevr_(
                c"V".as_ptr(),
                range.as_ptr(),
                uplo.as_ptr(),
                &3,
                a.clone().as_mut_ptr(),
                &3,
                &1.5,
                &5.0,
                &2,
                &2,
                &0.0,
                &mut m,
                w.as_mut_ptr(),
                z.as_mut_ptr(),
                &3,
                support.as_mut_ptr(),
                work.as_mut_ptr(),
                &200,
                iwork.as_mut_ptr(),
                &40,
                &mut info,
                1,
                1,
                1,
            );
        }
        let found = usize::try_from(m).unwrap();
        assert_eq!((info, found), (0, want.len()), "{range:?}");
        assert_close(&w[..found], want, 1e-14);
        for (j, value) in want.iter().enumerate() {
            let vector = &z[j * 3..(j + 1) * 3];
            let axis = [1.0, 2.0, 4.0].iter().position(|v| v == value).unwrap();
            let axis = [1, 2, 0][axis];
            assert!((vector[axis].abs() - 1.0).abs() < 1e-14, "{z:?}");
        }
    }
}

fn symmetric_eigen_edge_cases() {
    for vectors in [false, true] {
        let empty = symmetric_eigen(0, &[], vectors).unwrap();
        assert!(empty.values.is_empty());
        assert_eq!(empty.vectors, vectors.then(Vec::new));
    }
    let scalar = symmetric_eigen(1, &[-1e200], true).unwrap();
    assert_eq!(scalar.values, [-1e200]);
    assert_eq!(scalar.vectors, Some(vec![1.]));
    assert_eq!(
        symmetric_eigen(2, &[1., 1., 0., 2.], true),
        Err(LinalgError::NotSymmetric)
    );
    for bad in [f64::INFINITY, f64::NEG_INFINITY, f64::NAN] {
        assert_eq!(
            symmetric_eigen(2, &[1., bad, bad, 1.], false),
            Err(LinalgError::NonFiniteMatrix)
        );
    }
    assert!(matches!(
        symmetric_eigen(2, &[0.; 3], false),
        Err(LinalgError::LengthMismatch { .. })
    ));
    assert!(matches!(
        symmetric_eigen(usize::MAX, &[], false),
        Err(LinalgError::DimensionTooLarge { .. })
    ));
}

// endregion

// region: general eigenproblems

/// The real and the imaginary parts of complex numbers.
fn parts(x: &[Rcomplex]) -> (Vec<f64>, Vec<f64>) {
    x.iter().map(|x| (x.r, x.i)).unzip()
}

/// The largest distance of `A v` from `lambda v` over all elements.
fn eigen_residual(n: usize, a: &[f64], values: &[Rcomplex], vectors: &[Rcomplex]) -> f64 {
    let (re, im) = parts(vectors);
    let a_re = matrix_product(n, n, n, a, &re).unwrap();
    let a_im = matrix_product(n, n, n, a, &im).unwrap();
    let mut worst = 0.0_f64;
    for (j, value) in values.iter().enumerate() {
        for i in j * n..(j + 1) * n {
            let (r, im) = (vectors[i].r, vectors[i].i);
            worst = worst
                .max((a_re[i] - (value.r * r - value.i * im)).abs())
                .max((a_im[i] - (value.r * im + value.i * r)).abs());
        }
    }
    worst
}

fn dgeev_left_vectors() {
    // [2 1; 0 3]: eigenvalues 2 and 3. A left eigenvector u has
    // u' A = lambda u'.
    let a = [2.0, 0.0, 1.0, 3.0];
    let (mut wr, mut wi) = ([0.0; 2], [-1.0; 2]);
    let (mut vl, mut vr) = ([0.0; 4], [0.0; 4]);
    let (mut work, mut info) = ([0.0; 64], -99);
    // SAFETY: n and every leading dimension are 2, work holds 64 >= 4 * 2.
    unsafe {
        dgeev_(
            c"V".as_ptr(),
            c"V".as_ptr(),
            &2,
            a.clone().as_mut_ptr(),
            &2,
            wr.as_mut_ptr(),
            wi.as_mut_ptr(),
            vl.as_mut_ptr(),
            &2,
            vr.as_mut_ptr(),
            &2,
            work.as_mut_ptr(),
            &64,
            &mut info,
            1,
            1,
        );
    }
    assert_eq!((info, wi), (0, [0.0; 2]));
    for j in 0..2 {
        let (u, v) = (&vl[j * 2..(j + 1) * 2], &vr[j * 2..(j + 1) * 2]);
        let scaled = |x: &[f64]| [wr[j] * x[0], wr[j] * x[1]];
        assert_close(&matrix_product(1, 2, 2, u, &a).unwrap(), &scaled(u), 1e-14);
        assert_close(&matrix_product(2, 1, 2, &a, v).unwrap(), &scaled(v), 1e-14);
    }
}

fn general_eigen_matches_r() {
    // One matrix with real eigenvalues, one with a complex pair, both with
    // distinct moduli, so R's order is the only one.
    for (expr, complex) in [
        ("matrix(c(4, 1, 0, 2, 3, 1, 1, 0, 9), 3)", false),
        ("matrix(c(0, 1, 0, -1, 0, 0, 1, 1, 5), 3)", true),
    ] {
        r_str!(&format!(".mx_e <- eigen({expr}, symmetric = FALSE)")).unwrap();
        let a = r_reals(expr);
        let before = a.clone();
        let result = general_eigen(3, &a, true).unwrap();
        assert_eq!(a, before, "input unchanged");
        assert_eq!(result.values.iter().any(|v| v.i != 0.0), complex);
        // R sorts by decreasing modulus and keeps the order of a pair.
        let modulus = |v: &Rcomplex| v.r.hypot(v.i);
        let mut order = [0, 1, 2];
        order.sort_by(|&i, &j| {
            let (i, j) = (modulus(&result.values[i]), modulus(&result.values[j]));
            if (i - j).abs() < 1e-12 {
                std::cmp::Ordering::Equal
            } else {
                j.total_cmp(&i)
            }
        });
        let (mut values, mut vectors) = (Vec::new(), Vec::new());
        for j in order {
            values.push(result.values[j]);
            vectors.extend_from_slice(&result.vectors.as_ref().unwrap()[j * 3..(j + 1) * 3]);
        }
        for (got, name) in [(&values, "values"), (&vectors, "vectors")] {
            let (re, im) = parts(got);
            assert_close(
                &re,
                &r_reals(&format!("as.vector(Re(.mx_e${name}))")),
                1e-13,
            );
            assert_close(
                &im,
                &r_reals(&format!("as.vector(Im(.mx_e${name}))")),
                1e-13,
            );
        }
        let only_values = general_eigen(3, &a, false).unwrap();
        assert_eq!(only_values.vectors, None);
        let (re, _) = parts(&only_values.values);
        let sum: f64 = re.iter().sum();
        assert!(
            (sum - (a[0] + a[4] + a[8])).abs() < 1e-12,
            "the trace: {sum}"
        );
    }
}

fn general_eigen_satisfies_its_equation() {
    let random = r_reals("as.vector(tcrossprod(.mx_X, .mx_X[6:1, ]))"); // 6 x 6
    let rotation = vec![0.0, 1.0, -1.0, 0.0];
    let defective = vec![1.0, 0.0, 1.0, 1.0];
    let companion = r_reals("rbind(c(0, 0, 0, -1), cbind(diag(3), 0))"); // x^4 + 1
    let empty_row = vec![0.0, 0.0, 1.0, 2.0];
    for (n, a) in [
        (6, random),
        (2, rotation),
        (2, defective),
        (4, companion),
        (2, empty_row),
    ] {
        let result = general_eigen(n, &a, true).unwrap();
        let (values, vectors) = (result.values, result.vectors.unwrap());
        assert_eq!((values.len(), vectors.len()), (n, n * n));
        let residual = eigen_residual(n, &a, &values, &vectors);
        assert!(residual < 1e-13 * 100.0, "{residual} for {a:?}");
        for vector in vectors.chunks_exact(n) {
            let norm: f64 = vector.iter().map(|v| v.r * v.r + v.i * v.i).sum();
            assert!((norm - 1.0).abs() < 1e-13, "{norm}");
        }
        // Conjugates are adjacent, the positive imaginary part first.
        let mut j = 0;
        while j < n {
            if values[j].i == 0.0 {
                j += 1;
                continue;
            }
            assert!(values[j].i > 0.0);
            for (first, second) in std::iter::once((&values[j], &values[j + 1])).chain(
                vectors[j * n..(j + 1) * n]
                    .iter()
                    .zip(&vectors[(j + 1) * n..(j + 2) * n]),
            ) {
                assert_eq!((first.r, first.i), (second.r, -second.i));
            }
            j += 2;
        }
    }
}

fn general_eigen_edge_cases() {
    for vectors in [false, true] {
        let empty = general_eigen(0, &[], vectors).unwrap();
        assert!(empty.values.is_empty());
        assert_eq!(empty.vectors, vectors.then(Vec::new));
        for bad in [f64::INFINITY, f64::NAN] {
            assert_eq!(
                general_eigen(2, &[1.0, bad, 0.0, 1.0], vectors),
                Err(LinalgError::NonFiniteMatrix)
            );
        }
        // The larger eigenvalue is twice the largest double.
        assert_eq!(
            general_eigen(2, &[f64::MAX; 4], vectors),
            Err(LinalgError::InvalidOutput { routine: "DGEEV" })
        );
    }
    let scalar = general_eigen(1, &[-3.0], true).unwrap();
    assert_eq!(scalar.values, [Rcomplex { r: -3.0, i: 0.0 }]);
    assert_eq!(scalar.vectors, Some(vec![Rcomplex { r: 1.0, i: 0.0 }]));
    assert!(matches!(
        general_eigen(2, &[0.0; 3], false),
        Err(LinalgError::LengthMismatch { what: "a", .. })
    ));
    assert!(matches!(
        general_eigen(usize::MAX, &[], false),
        Err(LinalgError::DimensionTooLarge { what: "n", .. })
    ));
}

// endregion

// region: singular value decomposition

/// `U diag(d) V'` from the first `min(m, n)` vectors.
fn from_svd(m: usize, n: usize, d: &[f64], u: &[f64], vt: &[f64], ldvt: usize) -> Vec<f64> {
    let k = d.len();
    let scaled: Vec<f64> = (0..m * k).map(|at| u[at] * d[at / m]).collect();
    let rows: Vec<f64> = (0..k * n).map(|at| vt[at % k + at / k * ldvt]).collect();
    matrix_product(m, n, k, &scaled, &rows).unwrap()
}

fn dgesdd_all_jobs() {
    let tall = r_reals(".mx_A"); // 5 x 3
    let wide = transpose(&tall, 5, 3);
    for (a, m, n) in [(&tall, 5, 3), (&wide, 3, 5)] {
        for jobz in [c"N", c"S", c"A", c"O"] {
            let (mut over, mut d) = (a.clone(), [0.0; 3]);
            let (mut u, mut vt) = ([0.0; 25], [0.0; 25]);
            let (mut work, mut iwork) = ([0.0; 512], [0; 24]);
            let ldvt = if jobz == c"S" { 3 } else { n };
            let mut info = -99;
            // SAFETY: over is m x n with lda = m; u and vt have room for the
            // complete matrices with ldu = m and ldvt = n (3 rows for 'S');
            // work holds 512 doubles, more than 5 * 9 + 7 * 3 + 5, and iwork
            // 8 * 3 integers.
            unsafe {
                dgesdd_(
                    jobz.as_ptr(),
                    &to_c_int(m),
                    &to_c_int(n),
                    over.as_mut_ptr(),
                    &to_c_int(m),
                    d.as_mut_ptr(),
                    u.as_mut_ptr(),
                    &to_c_int(m),
                    vt.as_mut_ptr(),
                    &to_c_int(ldvt),
                    work.as_mut_ptr(),
                    &512,
                    iwork.as_mut_ptr(),
                    &mut info,
                    1,
                );
            }
            assert_eq!(info, 0, "{jobz:?}");
            assert_close(&d, &r_reals("svd(.mx_A)$d"), 1e-13);
            let back = match (jobz == c"N", jobz == c"O", m >= n) {
                (true, ..) => continue,
                // The longer side's vectors are written over the input.
                (_, true, true) => from_svd(m, n, &d, &over, &vt, ldvt),
                (_, true, false) => from_svd(m, n, &d, &u, &over, m),
                _ => from_svd(m, n, &d, &u, &vt, ldvt),
            };
            assert_close(&back, a, 1e-13);
        }
    }
}

fn svd_matches_r() {
    for (name, m, n) in [(".mx_X", 6, 4), (".mx_Y", 4, 7), (".mx_S", 4, 4)] {
        let a = r_reals(name);
        // La.svd() returns V' like DGESDD; the same call, so the same signs.
        r_str!(&format!(".mx_svd <- La.svd({name})")).unwrap();
        let thin = svd(m, n, &a, SingularVectors::Thin).unwrap();
        assert_eq!(a, r_reals(name), "input unchanged");
        assert_close(&thin.values, &r_reals(".mx_svd$d"), 1e-13);
        assert_close(&thin.u.unwrap(), &r_reals(".mx_svd$u"), 1e-13);
        assert_close(&thin.vt.unwrap(), &r_reals(".mx_svd$vt"), 1e-13);

        r_str!(&format!(".mx_svd <- La.svd({name}, nu = {m}, nv = {n})")).unwrap();
        let full = svd(m, n, &a, SingularVectors::Full).unwrap();
        assert_close(&full.u.unwrap(), &r_reals(".mx_svd$u"), 1e-13);
        assert_close(&full.vt.unwrap(), &r_reals(".mx_svd$vt"), 1e-13);

        let none = svd(m, n, &a, SingularVectors::None).unwrap();
        assert_close(&none.values, &full.values, 1e-13);
        assert_eq!((none.u, none.vt), (None, None));
    }
}

fn svd_reconstructs_every_shape() {
    let ramp = |len: i32| (0..len).map(|i| f64::from((i * 7) % 11) - 4.0).collect();
    let rank_one = [1.0, 2.0, 3.0, 2.0, 4.0, 6.0, -1.0, -2.0, -3.0].to_vec();
    let tiny: Vec<f64> = rank_one.iter().map(|x| x * 1e-300).collect();
    let cases: [(usize, usize, Vec<f64>, f64); 10] = [
        (5, 3, ramp(15), 1.0),
        (3, 5, ramp(15), 1.0),
        (9, 2, ramp(18), 1.0), // tall enough for DGESDD's QR path
        (2, 9, ramp(18), 1.0),
        (1, 4, ramp(4), 1.0),
        (4, 1, ramp(4), 1.0),
        (3, 3, rank_one, 1.0),
        (3, 2, vec![0.0; 6], 1.0),
        (3, 3, tiny, 1e-300),
        (2, 2, vec![1e300, 2e300, -3e300, 1e300], 1e300),
    ];
    for (m, n, a, scale) in cases {
        let k = m.min(n);
        let want: Vec<f64> = a.iter().map(|x| x / scale).collect();
        for vectors in [SingularVectors::Thin, SingularVectors::Full] {
            let result = svd(m, n, &a, vectors).unwrap();
            let (u, vt) = (result.u.unwrap(), result.vt.unwrap());
            let (columns, rows) = match vectors {
                SingularVectors::Full => (m, n),
                _ => (k, k),
            };
            assert_eq!((u.len(), vt.len()), (m * columns, rows * n));
            assert_orthonormal(m, columns, &u);
            assert_orthonormal(n, rows, &transpose(&vt, rows, n));
            let d: Vec<f64> = result.values.iter().map(|x| x / scale).collect();
            assert!(d.iter().all(|x| *x >= 0.0) && d.is_sorted_by(|a, b| a >= b));
            assert_close(&from_svd(m, n, &d, &u, &vt, rows), &want, 1e-13);
        }
    }
    let result = svd(3, 3, &r_reals("tcrossprod(1:3 + 0)"), SingularVectors::None).unwrap();
    assert_close(&result.values, &[14.0, 0.0, 0.0], 1e-13);
}

fn svd_edge_cases() {
    use SingularVectors::{Full, Thin};
    let none = SingularVectors::None;
    for (m, n) in [(0, 0), (0, 2), (2, 0)] {
        let empty = svd(m, n, &[], none).unwrap();
        assert_eq!((empty.values, empty.u, empty.vt), (vec![], None, None));
        let empty = svd(m, n, &[], Thin).unwrap();
        assert_eq!((empty.u, empty.vt), (Some(vec![]), Some(vec![])));
        let empty = svd(m, n, &[], Full).unwrap();
        let identity = |n| {
            if n == 0 {
                vec![]
            } else {
                vec![1.0, 0.0, 0.0, 1.0]
            }
        };
        assert_eq!((empty.u, empty.vt), (Some(identity(m)), Some(identity(n))));
    }
    for vectors in [none, Thin, Full] {
        assert_eq!(svd(1, 1, &[-3.0], vectors).unwrap().values, [3.0]);
        for bad in [f64::INFINITY, f64::NAN] {
            assert_eq!(
                svd(1, 2, &[1.0, bad], vectors),
                Err(LinalgError::NonFiniteMatrix)
            );
        }
        // The singular value is twice the largest double.
        assert_eq!(
            svd(2, 2, &[f64::MAX; 4], vectors),
            Err(LinalgError::InvalidOutput { routine: "DGESDD" })
        );
        assert!(matches!(
            svd(2, 2, &[0.0; 3], vectors),
            Err(LinalgError::LengthMismatch { what: "a", .. })
        ));
        assert!(matches!(
            svd(usize::MAX, 0, &[], vectors),
            Err(LinalgError::DimensionTooLarge { what: "m", .. })
        ));
    }
}

// endregion
