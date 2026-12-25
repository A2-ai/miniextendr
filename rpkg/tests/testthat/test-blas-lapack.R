# Tests for R's BLAS/LAPACK through miniextendr (`blas-lapack` feature): the
# raw sys::dgemm_ / sys::dgesv_ declarations and the safe linalg adapters,
# called through .Call fixtures. The package links
# $(LAPACK_LIBS) $(BLAS_LIBS) $(FLIBS), so these are the same routines R's
# own linear algebra uses.
#
# Integer-valued matrices keep every product exact in any summation order.
# solve() runs the same DGESV on copies of the same inputs, so its results
# must be identical. The factorizations are compared with base R's and with
# what they must reconstruct.

set.seed(20261002)
A <- matrix(as.double(sample(-9:9, 15, TRUE)), 5, 3)
B <- matrix(as.double(sample(-9:9, 12, TRUE)), 3, 4)
S <- matrix(c(0, 2, -1, 3,  1, 1, 4, -2,  2, -3, 1, 1,  5, 1, 0, 2), 4, 4)
R <- matrix(rnorm(12), 4, 3)

mprod <- function(a, b) {
  matrix(blas_matrix_product(nrow(a), ncol(b), ncol(a), a, b), nrow(a), ncol(b))
}

gemm <- function(ta, tb, a, b, alpha = 1, beta = 0, c = NULL) {
  m <- if (toupper(ta) == "N") nrow(a) else ncol(a)
  k <- if (toupper(ta) == "N") ncol(a) else nrow(a)
  n <- if (toupper(tb) == "N") ncol(b) else nrow(b)
  if (is.null(c)) c <- matrix(0, m, n)
  out <- blas_dgemm_raw(ta, tb, m, n, k, alpha, a, nrow(a), b, nrow(b), beta, c)
  matrix(out, m, n)
}

test_that("blas_matrix_product matches hand-computed and %*% products", {
  skip_if_missing_feature("blas-lapack")
  a <- matrix(c(1, 2, 3, 4, 5, 6), 2, 3)
  b <- matrix(1:12 + 0, 3, 4)
  expect_identical(mprod(a, b), matrix(c(22, 28, 49, 64, 76, 100, 103, 136), 2, 4))
  expect_identical(mprod(A, B), A %*% B)
  # Matrix-vector, vector-matrix, inner and outer products.
  expect_identical(mprod(A, B[, 2, drop = FALSE]), A %*% B[, 2])
  expect_identical(mprod(A[2, , drop = FALSE], B), A[2, , drop = FALSE] %*% B)
  expect_identical(mprod(t(1:3 + 0), matrix(c(4, -5, 6))), matrix(12))
  expect_identical(mprod(matrix(c(1, 2)), t(c(3, 4, 5))), c(1, 2) %o% c(3, 4, 5))
})

test_that("blas_matrix_product agrees with %*% on real-valued matrices", {
  skip_if_missing_feature("blas-lapack")
  x <- matrix(rnorm(24), 6, 4)
  y <- matrix(rnorm(28), 4, 7)
  expect_equal(mprod(x, y), x %*% y, tolerance = 1e-13)
})

test_that("blas_matrix_product leaves its inputs unchanged", {
  skip_if_missing_feature("blas-lapack")
  a <- A + 0
  b <- B + 0
  mprod(a, b)
  expect_identical(a, A)
  expect_identical(b, B)
})

test_that("blas_matrix_product handles zero-size dimensions without the BLAS", {
  skip_if_missing_feature("blas-lapack")
  expect_identical(blas_matrix_product(0L, 4L, 3L, double(), double(12)), double())
  expect_identical(blas_matrix_product(2L, 0L, 3L, double(6), double()), double())
  # k = 0: an m x n matrix of zeros, as %*% gives.
  expect_identical(
    blas_matrix_product(2L, 3L, 0L, double(), double()),
    as.vector(matrix(0, 2, 0) %*% matrix(0, 0, 3))
  )
})

test_that("blas_matrix_product rejects mismatched lengths", {
  skip_if_missing_feature("blas-lapack")
  expect_error(blas_matrix_product(2L, 2L, 3L, double(5), double(6)),
               "`a` has 5 elements, its dimensions need 6")
  expect_error(blas_matrix_product(2L, 2L, 3L, double(6), double(7)),
               "`b` has 7 elements, its dimensions need 6")
})

test_that("raw dgemm_ honours all four transpose flags", {
  skip_if_missing_feature("blas-lapack")
  At <- t(A)
  Bt <- t(B)
  expect_identical(gemm("N", "N", A, B), A %*% B)
  expect_identical(gemm("T", "N", At, B), A %*% B)
  expect_identical(gemm("N", "T", A, Bt), A %*% B)
  expect_identical(gemm("T", "T", At, Bt), A %*% B)
  expect_identical(gemm("t", "n", At, B), A %*% B)
  # Non-square op(A) = A': a 3 x 2 crossproduct over k = 5.
  expect_identical(gemm("T", "N", A, A[, c(3, 1)]), crossprod(A, A[, c(3, 1)]))
  expect_identical(gemm("N", "T", B, B), tcrossprod(B))
})

test_that("raw dgemm_ applies alpha and beta", {
  skip_if_missing_feature("blas-lapack")
  c0 <- matrix(as.double(0:19) - 7, 5, 4)
  expect_identical(gemm("N", "N", A, B, alpha = 2, beta = -1, c = c0), 2 * (A %*% B) - c0)
})

test_that("an invalid dgemm_ argument raises R's xerbla error", {
  skip_if_missing_feature("blas-lapack")
  # Flag 'X' is argument 1; lda = 1 < m = 5 is argument 8.
  expect_error(
    blas_dgemm_raw("X", "N", 5L, 4L, 3L, 1, A, 5L, B, 3L, 0, double(20)),
    "DGEMM"
  )
  expect_error(
    blas_dgemm_raw("N", "N", 5L, 4L, 3L, 1, A, 1L, B, 3L, 0, double(20)),
    "DGEMM"
  )
  # The process carries on normally afterwards.
  expect_identical(gemm("N", "N", A, B), A %*% B)
})

test_that("blas_solve matches solve() with multiple right-hand sides and pivoting", {
  skip_if_missing_feature("blas-lapack")
  # S[1, 1] == 0 forces a row interchange.
  x <- matrix(blas_solve(4L, 3L, S, R), 4, 3)
  expect_identical(x, solve(S, R))
  expect_equal(S %*% x, R, tolerance = 1e-12)
  expect_identical(blas_solve(4L, 1L, S, R[, 2]), solve(S, R[, 2]))
  expect_identical(matrix(blas_solve(4L, 4L, S, diag(4)), 4, 4), solve(S))
  # A hand example with an exact solution.
  expect_identical(blas_solve(2L, 1L, matrix(c(2, 1, 1, 3), 2), c(3, 4)), c(1, 1))
})

test_that("blas_solve leaves its inputs unchanged", {
  skip_if_missing_feature("blas-lapack")
  s <- S + 0
  r <- R + 0
  blas_solve(4L, 3L, s, r)
  expect_identical(s, S)
  expect_identical(r, R)
})

test_that("blas_solve reports an exactly singular matrix like solve()", {
  skip_if_missing_feature("blas-lapack")
  sing <- matrix(c(1, 3, 5, 0, 0, 0, 2, 4, 6), 3)
  expect_error(blas_solve(3L, 1L, sing, c(1, 2, 3)), "exactly singular: .*pivot \\[2,2\\]")
  expect_error(solve(sing, c(1, 2, 3)), "exactly singular: U\\[2,2\\] = 0")
  expect_error(blas_solve(2L, 2L, matrix(c(1, 2, 2, 4), 2), diag(2)), "pivot \\[2,2\\]")
  expect_error(blas_solve(2L, 1L, matrix(0, 2, 2), c(1, 1)), "pivot \\[1,1\\]")
  # Raw dgesv_ returns INFO = 2 for the same matrix.
  expect_identical(blas_dgesv_info(3L, 1L, sing, 3L, c(1, 2, 3), 3L), 2L)
  expect_identical(blas_dgesv_info(4L, 3L, S, 4L, R, 4L), 0L)
})

test_that("blas_solve handles zero-size systems without LAPACK", {
  skip_if_missing_feature("blas-lapack")
  expect_identical(blas_solve(0L, 3L, double(), double()), double())
  # nrhs = 0: nothing to solve, A is not factored (solve() errors instead).
  expect_identical(blas_solve(2L, 0L, matrix(0, 2, 2), double()), double())
})

test_that("blas_solve rejects mismatched lengths", {
  skip_if_missing_feature("blas-lapack")
  expect_error(blas_solve(2L, 1L, double(3), double(2)), "`a` has 3 elements")
  expect_error(blas_solve(2L, 2L, diag(2), double(2)), "`b` has 2 elements")
})

test_that("an invalid dgesv_ argument raises R's xerbla error", {
  skip_if_missing_feature("blas-lapack")
  # lda = 1 < n = 2 is argument 4.
  expect_error(blas_dgesv_info(2L, 1L, diag(2), 1L, c(1, 1), 2L), "DGESV")
})

test_that("blas_solve refuses a computationally singular matrix like solve()", {
  skip_if_missing_feature("blas-lapack")
  hilbert <- 1 / outer(1:13, 1:13, function(i, j) i + j - 1)
  b <- rep(1, 13)
  computationally <- "computationally singular: reciprocal condition number = "
  expect_error(blas_solve(13L, 1L, hilbert, b), computationally)
  expect_error(solve(hilbert, b), computationally)
  expect_length(blas_solve(13L, 1L, hilbert, b, tol = 0), 13L)
  # The comparison is strict: rcond(diag(c(1, 2, 4))) is exactly 1 / 4.
  d <- diag(c(1, 2, 4))
  expect_identical(blas_solve(3L, 1L, d, c(1, 1, 1), tol = 0.25), solve(d, c(1, 1, 1), tol = 0.25))
  expect_error(blas_solve(3L, 1L, d, c(1, 1, 1), tol = 0.26), "number = 2.5e-1")
  expect_error(solve(d, c(1, 1, 1), tol = 0.26), "number = 0.25")
  # A matrix that is not finite has no condition number to check.
  expect_error(blas_solve(2L, 1L, matrix(c(NA, 1, 1, 1), 2), c(1, 1)), "only finite numbers")
})

test_that("blas_rcond matches rcond()", {
  skip_if_missing_feature("blas-lapack")
  expect_equal(blas_rcond(4L, S, FALSE), rcond(S, "O"), tolerance = 1e-13)
  expect_equal(blas_rcond(4L, S, TRUE), rcond(S, "I"), tolerance = 1e-13)
  expect_identical(blas_rcond(2L, matrix(c(1, 2, 2, 4), 2), FALSE), 0)
  expect_identical(blas_rcond(0L, double(), FALSE), 1)
  expect_error(blas_rcond(1L, NaN, FALSE), "only finite numbers")
})

test_that("blas_crossprod matches crossprod() and tcrossprod()", {
  skip_if_missing_feature("blas-lapack")
  expect_identical(matrix(blas_crossprod(5L, 3L, A, FALSE), 3), crossprod(A))
  expect_identical(matrix(blas_crossprod(5L, 3L, A, TRUE), 5), tcrossprod(A))
  expect_identical(blas_crossprod(0L, 2L, double(), FALSE), double(4))
  expect_identical(blas_crossprod(0L, 2L, double(), TRUE), double())
})

test_that("the Cholesky fixtures match chol() and chol2inv()", {
  skip_if_missing_feature("blas-lapack")
  p <- crossprod(matrix(rnorm(24), 6, 4)) + diag(4)
  u <- matrix(blas_cholesky(4L, p, TRUE), 4)
  l <- matrix(blas_cholesky(4L, p, FALSE), 4)
  expect_equal(u, chol(p), tolerance = 1e-13)
  expect_equal(crossprod(u), p, tolerance = 1e-13)
  expect_equal(tcrossprod(l), p, tolerance = 1e-13)
  for (upper in c(TRUE, FALSE)) {
    factor <- if (upper) u else l
    x <- matrix(blas_cholesky_solve(4L, 3L, factor, R, upper), 4)
    expect_equal(x, solve(p, R), tolerance = 1e-12)
    expect_equal(p %*% x, R, tolerance = 1e-12)
    inverse <- matrix(blas_cholesky_inverse(4L, factor, upper), 4)
    expect_equal(inverse, chol2inv(chol(p)), tolerance = 1e-12)
    expect_identical(inverse, t(inverse))
  }
})

test_that("blas_cholesky refuses what chol() refuses", {
  skip_if_missing_feature("blas-lapack")
  indefinite <- matrix(c(1, 2, 2, 1), 2)
  expect_error(blas_cholesky(2L, indefinite, TRUE), "order 2 is not positive")
  expect_error(chol(indefinite), "order 2 is not positive")
  expect_error(blas_cholesky(1L, NA_real_, TRUE), "only finite numbers")
  expect_error(blas_cholesky_solve(2L, 1L, matrix(0, 2, 2), c(1, 1), TRUE), "pivot \\[1,1\\]")
  expect_error(blas_cholesky_inverse(2L, matrix(0, 2, 2), TRUE), "pivot \\[1,1\\]")
  expect_identical(blas_cholesky(0L, double(), TRUE), double())
})

test_that("blas_triangular_solve matches backsolve() and forwardsolve()", {
  skip_if_missing_feature("blas-lapack")
  a <- matrix(c(2, 3, -1, 5, 4, 7, -2, 6, 8), 3)
  for (transpose in c(FALSE, TRUE)) {
    x <- matrix(blas_triangular_solve(3L, 4L, a, B, TRUE, transpose), 3)
    expect_equal(x, backsolve(a, B, transpose = transpose), tolerance = 1e-13)
    x <- matrix(blas_triangular_solve(3L, 4L, a, B, FALSE, transpose), 3)
    expect_equal(x, forwardsolve(a, B, transpose = transpose), tolerance = 1e-13)
  }
  diag(a)[2] <- 0
  expect_error(blas_triangular_solve(3L, 4L, a, B, TRUE, FALSE), "pivot \\[2,2\\] is zero")
  expect_error(backsolve(a, B), "First zero in diagonal \\[2\\]")
})

test_that("blas_qr matches qr(LAPACK = TRUE) and reconstructs its input", {
  skip_if_missing_feature("blas-lapack")
  x <- matrix(rnorm(24), 6, 4)
  for (a in list(x, t(x), S)) {
    m <- nrow(a)
    n <- ncol(a)
    k <- min(m, n)
    ours <- blas_qr(m, n, a, FALSE)
    theirs <- qr(a, LAPACK = TRUE)
    expect_identical(ours$pivot, theirs$pivot)
    expect_identical(ours$rank, k)
    q <- matrix(ours$q, m, k)
    r <- matrix(ours$r, k, n)
    expect_equal(q, qr.Q(theirs), tolerance = 1e-13)
    expect_equal(r, qr.R(theirs), tolerance = 1e-13)
    expect_equal(q %*% r, a[, ours$pivot], tolerance = 1e-13)
    complete <- matrix(blas_qr(m, n, a, TRUE)$q, m, m)
    expect_equal(crossprod(complete), diag(m), tolerance = 1e-13)
  }
  expect_error(blas_qr(1L, 1L, NaN, FALSE), "only finite numbers")
})

test_that("blas_least_squares matches lm.fit() and refuses dependent columns", {
  skip_if_missing_feature("blas-lapack")
  x <- cbind(1, matrix(rnorm(16), 8, 2))
  y <- matrix(rnorm(16), 8, 2)
  coef <- matrix(blas_least_squares(8L, 3L, 2L, x, y), 3)
  expect_equal(coef, unname(lm.fit(x, y)$coefficients), tolerance = 1e-12)
  expect_equal(crossprod(x, y - x %*% coef), matrix(0, 3, 2), tolerance = 1e-12)
  x[, 3] <- x[, 1] - 2 * x[, 2]
  expect_error(blas_least_squares(8L, 3L, 2L, x, y), "rank 2 for 3 columns")
  expect_identical(blas_qr(8L, 3L, x, FALSE)$rank, 2L)
})

test_that("blas_svd matches La.svd() and reconstructs its input", {
  skip_if_missing_feature("blas-lapack")
  x <- matrix(rnorm(24), 6, 4)
  for (a in list(x, t(x), S)) {
    m <- nrow(a)
    n <- ncol(a)
    k <- min(m, n)
    thin <- blas_svd(m, n, a)
    expect_equal(thin$d, La.svd(a)$d, tolerance = 1e-13)
    u <- matrix(thin$u, m, k)
    vt <- matrix(thin$vt, k, n)
    expect_equal(u, La.svd(a)$u, tolerance = 1e-13)
    expect_equal(vt, La.svd(a)$vt, tolerance = 1e-13)
    expect_equal(u %*% (thin$d * vt), a, tolerance = 1e-13)
    full <- blas_svd(m, n, a, "full")
    expect_equal(crossprod(matrix(full$u, m, m)), diag(m), tolerance = 1e-13)
    expect_equal(crossprod(matrix(full$vt, n, n)), diag(n), tolerance = 1e-13)
    none <- blas_svd(m, n, a, "none")
    expect_equal(none$d, thin$d, tolerance = 1e-13)
    expect_null(none$u)
    expect_null(none$vt)
  }
  expect_identical(blas_svd(2L, 0L, double(), "full")$u, c(1, 0, 0, 1))
  expect_error(blas_svd(1L, 1L, NA_real_), "only finite numbers")
})

test_that("blas_symmetric_eigen matches eigen(symmetric = TRUE)", {
  skip_if_missing_feature("blas-lapack")
  a <- crossprod(matrix(rnorm(24), 6, 4))
  ours <- blas_symmetric_eigen(4L, a, TRUE)
  theirs <- eigen(a, symmetric = TRUE)
  expect_equal(ours$values, rev(theirs$values), tolerance = 1e-13)
  vectors <- matrix(ours$vectors, 4)
  # eigen() calls DSYEVR, so a vector may have the other sign.
  expect_equal(abs(vectors), abs(theirs$vectors[, 4:1]), tolerance = 1e-12)
  expect_equal(vectors %*% (ours$values * t(vectors)), a, tolerance = 1e-13)
  expect_null(blas_symmetric_eigen(4L, a, FALSE)$vectors)
  expect_error(blas_symmetric_eigen(4L, S, TRUE), "must be symmetric")
})

test_that("blas_general_eigen matches eigen(symmetric = FALSE)", {
  skip_if_missing_feature("blas-lapack")
  ours <- blas_general_eigen(4L, S, TRUE)
  expect_type(ours$values, "complex")
  values <- ours$values
  vectors <- matrix(ours$vectors, 4)
  expect_equal(S %*% vectors, vectors %*% diag(values), tolerance = 1e-12)
  theirs <- eigen(S, symmetric = FALSE)$values
  key <- function(z) z[order(round(Mod(z), 8), round(Im(z), 8))]
  expect_equal(key(values), key(as.complex(theirs)), tolerance = 1e-12)
  # A rotation by a quarter turn: i and -i.
  rotation <- blas_general_eigen(2L, matrix(c(0, 1, -1, 0), 2), FALSE)
  expect_equal(rotation$values, c(1i, -1i), tolerance = 1e-15)
  expect_null(rotation$vectors)
})

test_that("blas_matrix_vector_product matches %*% and crossprod()", {
  skip_if_missing_feature("blas-lapack")
  x <- c(2, -1, 3)
  y <- c(1, 0, -2, 4, 5)
  expect_identical(blas_matrix_vector_product(5L, 3L, A, x, FALSE), as.vector(A %*% x))
  expect_identical(blas_matrix_vector_product(5L, 3L, A, y, TRUE), as.vector(crossprod(A, y)))
  expect_error(blas_matrix_vector_product(5L, 3L, A, x, TRUE), "`x` has 3 elements")
})
