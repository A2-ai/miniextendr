//! R memory behind nalgebra and ndarray handles, reached through the storage
//! types themselves: `RVecStorage`, `RDVector`, `RDMatrix`, `RndVec` and
//! `RndMat`.
#![cfg(all(feature = "nalgebra", feature = "ndarray"))]

use crate::r_test_utils;
use miniextendr_api::from_r::TryFromSexp;
use miniextendr_api::nalgebra_impl::{RDMatrix, RDVector, RVecStorage};
use miniextendr_api::ndarray_impl::{RndMat, RndVec};
use miniextendr_api::{IntoR, OwnedProtect, SexpExt};

#[test]
fn storage_checks_type_and_size_before_wrapping() {
    r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new((1..=6).map(f64::from).collect::<Vec<_>>().into_sexp());

        let columns =
            RDMatrix::from_data(RVecStorage::<f64>::from_sexp_matrix(x.get(), 2, 3).unwrap());
        assert_eq!(columns.shape(), (2, 3));
        assert_eq!(columns[(1, 2)], 6.0);
        // The same cells as a vector: no copy was made.
        let vector =
            RDVector::from_data(RVecStorage::<f64, _, _>::from_sexp_vector(x.get()).unwrap());
        assert_eq!(vector.as_ptr(), columns.as_ptr());
        assert_eq!(vector.sum(), 21.0);

        let size = RVecStorage::<f64>::from_sexp_matrix(x.get(), 2, 2)
            .err()
            .unwrap();
        assert_eq!(size.to_string(), "length mismatch: expected 4, got 6");
        let overflow = RVecStorage::<f64>::from_sexp_matrix(x.get(), usize::MAX, 2)
            .err()
            .unwrap();
        assert!(overflow.to_string().contains("overflow"), "{overflow}");
        let ty = RVecStorage::<i32, _, _>::from_sexp_vector(x.get())
            .err()
            .unwrap();
        assert!(ty.to_string().contains("REALSXP"), "{ty}");
    });
}

#[test]
fn a_handle_gives_back_the_vector_it_wraps() {
    r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new(vec![1.0, 2.0].into_sexp());
        let storage = RVecStorage::<f64, _, _>::from_sexp_vector(x.get()).unwrap();
        assert_eq!(storage.as_sexp(), x.get());
        assert_eq!(storage.into_sexp_unprotected(), x.get());

        let vector = RndVec::<f64>::try_from_sexp(x.get()).unwrap();
        assert_eq!(vector.view().sum(), 3.0);
        assert_eq!(vector.into_sexp_unprotected(), x.get());

        let dim = OwnedProtect::new(vec![1, 2].into_sexp());
        x.get().set_dim(dim.get());
        let matrix = RndMat::<f64>::try_from_sexp(x.get()).unwrap();
        assert_eq!(matrix.view().dim(), (1, 2));
        assert_eq!(matrix.view()[[0, 1]], 2.0);
        assert_eq!(matrix.into_sexp_unprotected(), x.get());
    });
}
