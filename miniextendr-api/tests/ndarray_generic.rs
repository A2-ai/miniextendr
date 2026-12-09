mod r_test_utils;

#[cfg(feature = "ndarray")]
use miniextendr_api::from_r::TryFromSexp;
#[cfg(feature = "ndarray")]
use miniextendr_api::into_r::IntoR;
#[cfg(feature = "ndarray")]
use miniextendr_api::{Array0, Array1, Array2, Array3, ArrayD};

#[cfg(feature = "ndarray")]
#[test]
fn array1_i32_blanket_impl() {
    // Verify blanket impl works for i32
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::SEXPTYPE;
        use miniextendr_api::prelude::SexpExt;
        use miniextendr_api::sys::{Rf_allocVector, Rf_protect, Rf_unprotect};

        unsafe {
            let sexp = Rf_protect(Rf_allocVector(SEXPTYPE::INTSXP, 4));
            let slice: &mut [i32] = sexp.as_mut_slice();
            slice[0] = 1;
            slice[1] = 2;
            slice[2] = 3;
            slice[3] = 4;

            let arr: Array1<i32> = TryFromSexp::try_from_sexp(sexp).unwrap();
            assert_eq!(arr.len(), 4);
            assert_eq!(arr[0], 1);
            assert_eq!(arr[1], 2);
            assert_eq!(arr[2], 3);
            assert_eq!(arr[3], 4);

            Rf_unprotect(1);
        }
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn array1_u8_blanket_impl() {
    // Verify blanket impl works for u8 (raw)
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::SEXPTYPE;
        use miniextendr_api::prelude::SexpExt;
        use miniextendr_api::sys::{Rf_allocVector, Rf_protect, Rf_unprotect};

        unsafe {
            let sexp = Rf_protect(Rf_allocVector(SEXPTYPE::RAWSXP, 3));
            let slice: &mut [u8] = sexp.as_mut_slice();
            slice[0] = 10;
            slice[1] = 20;
            slice[2] = 30;

            let arr: Array1<u8> = TryFromSexp::try_from_sexp(sexp).unwrap();
            assert_eq!(arr.len(), 3);
            assert_eq!(arr[0], 10);
            assert_eq!(arr[1], 20);
            assert_eq!(arr[2], 30);

            Rf_unprotect(1);
        }
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn array2_i32_blanket_impl() {
    // Verify blanket impl works for i32 matrices
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::SEXPTYPE;
        use miniextendr_api::prelude::SexpExt;
        use miniextendr_api::sys::{Rf_allocMatrix, Rf_protect, Rf_unprotect};

        unsafe {
            // Create 2x3 matrix
            let sexp = Rf_protect(Rf_allocMatrix(SEXPTYPE::INTSXP, 2, 3));
            let slice: &mut [i32] = sexp.as_mut_slice();
            // Column-major layout
            for (i, slot) in slice.iter_mut().enumerate() {
                *slot = i as i32 + 1;
            }

            let arr: Array2<i32> = TryFromSexp::try_from_sexp(sexp).unwrap();
            assert_eq!(arr.nrows(), 2);
            assert_eq!(arr.ncols(), 3);
            // Verify column-major layout preserved
            assert_eq!(arr[[0, 0]], 1);
            assert_eq!(arr[[1, 0]], 2);
            assert_eq!(arr[[0, 1]], 3);

            Rf_unprotect(1);
        }
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn array3_i32_blanket_impl() {
    // Verify blanket impl works for 3D arrays
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::SEXPTYPE;
        use miniextendr_api::prelude::SexpExt;
        use miniextendr_api::sys::{Rf_allocVector, Rf_protect, Rf_unprotect};

        unsafe {
            // Create 2x3x2 = 12 element 3D array
            let sexp = Rf_protect(Rf_allocVector(SEXPTYPE::INTSXP, 12));
            let data: &mut [i32] = sexp.as_mut_slice();
            for (i, slot) in data.iter_mut().enumerate() {
                *slot = i as i32 + 1;
            }

            // Set dimensions
            let dims = Rf_protect(Rf_allocVector(SEXPTYPE::INTSXP, 3));
            let dims_data: &mut [i32] = dims.as_mut_slice();
            dims_data[0] = 2;
            dims_data[1] = 3;
            dims_data[2] = 2;
            sexp.set_dim(dims);

            let arr: Array3<i32> = TryFromSexp::try_from_sexp(sexp).unwrap();
            assert_eq!(arr.shape(), &[2, 3, 2]);
            // Column-major: arr[[row, col, slice]]
            assert_eq!(arr[[0, 0, 0]], 1);
            assert_eq!(arr[[1, 0, 0]], 2);
            assert_eq!(arr[[0, 1, 0]], 3);

            Rf_unprotect(2);
        }
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn array0_scalar_blanket_impl() {
    // Verify Array0 (scalar) blanket impl works
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::prelude::SEXP;

        let sexp = SEXP::scalar_integer(42);
        let arr: Array0<i32> = TryFromSexp::try_from_sexp(sexp).unwrap();
        assert_eq!(arr[()], 42);
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn array1_f64_roundtrip() {
    r_test_utils::with_r_thread(|| {
        use ndarray::Array1;

        let arr = Array1::from_vec(vec![1.5, 2.5, 3.5]);
        let sexp = arr.clone().into_sexp();
        let back: Array1<f64> = TryFromSexp::try_from_sexp(sexp).unwrap();

        assert_eq!(back.len(), 3);
        assert_eq!(back[0], 1.5);
        assert_eq!(back[1], 2.5);
        assert_eq!(back[2], 3.5);
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn empty_arrays_report_unrepresentable_ndarray_shapes() {
    use miniextendr_api::preserved::Preserved;
    use miniextendr_api::{SexpExt, ndarray_impl::from_r_array};
    use ndarray::Array4;

    r_test_utils::with_r_thread(|| {
        let numbers = Preserved::new(Vec::<f64>::new());
        let strings = Preserved::new(Vec::<String>::new());
        let dims = Preserved::new(vec![i32::MAX, i32::MAX, 5, 0]);
        numbers.as_sexp().set_dim(dims.as_sexp());
        strings.as_sexp().set_dim(dims.as_sexp());
        // SAFETY: the double vector is rooted for the lifetime of the view.
        let view = unsafe { from_r_array::<f64>(numbers.as_sexp()) };
        for error in [
            ArrayD::<f64>::try_from_sexp(numbers.as_sexp()).unwrap_err(),
            Array4::<f32>::try_from_sexp(numbers.as_sexp()).unwrap_err(),
            ArrayD::<String>::try_from_sexp(strings.as_sexp()).unwrap_err(),
            view.unwrap_err(),
        ] {
            assert!(error.to_string().contains("overflow"), "{error}");
        }

        let small = Preserved::new(vec![2_i32, 0]);
        numbers.as_sexp().set_dim(small.as_sexp());
        assert_eq!(
            ArrayD::<f64>::try_from_sexp(numbers.as_sexp())
                .unwrap()
                .shape(),
            &[2, 0]
        );
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn arrayd_dynamic_dims() {
    // Test ArrayD with dynamic number of dimensions
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::SEXPTYPE;
        use miniextendr_api::prelude::SexpExt;
        use miniextendr_api::sys::{Rf_allocVector, Rf_protect, Rf_unprotect};

        unsafe {
            // Create 3D array: 2x3x2
            let sexp = Rf_protect(Rf_allocVector(SEXPTYPE::INTSXP, 12));
            let data: &mut [i32] = sexp.as_mut_slice();
            for (i, slot) in data.iter_mut().enumerate() {
                *slot = i as i32;
            }

            // Set dimensions
            let dims = Rf_protect(Rf_allocVector(SEXPTYPE::INTSXP, 3));
            let dims_data: &mut [i32] = dims.as_mut_slice();
            dims_data[0] = 2; // dim[0]
            dims_data[1] = 3; // dim[1]
            dims_data[2] = 2; // dim[2]

            sexp.set_dim(dims);

            let arr: ArrayD<i32> = TryFromSexp::try_from_sexp(sexp).unwrap();
            assert_eq!(arr.ndim(), 3);
            assert_eq!(arr.shape(), &[2, 3, 2]);
            assert_eq!(arr[[0, 0, 0]], 0);
            assert_eq!(arr[[1, 0, 0]], 1);

            Rf_unprotect(2);
        }
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn array_blanket_coverage_all_rnative_types() {
    // Verify blanket impl works for all RNativeType: i32, f64, u8, RLogical
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::sys::{Rf_allocVector, Rf_protect, Rf_unprotect};
        use miniextendr_api::{RLogical, SEXPTYPE};
        use ndarray::Array1;

        unsafe {
            // i32
            let sexp_int = Rf_protect(Rf_allocVector(SEXPTYPE::INTSXP, 2));
            let arr_i32: Array1<i32> = TryFromSexp::try_from_sexp(sexp_int).unwrap();
            assert_eq!(arr_i32.len(), 2);

            // f64
            let sexp_real = Rf_protect(Rf_allocVector(SEXPTYPE::REALSXP, 2));
            let arr_f64: Array1<f64> = TryFromSexp::try_from_sexp(sexp_real).unwrap();
            assert_eq!(arr_f64.len(), 2);

            // u8
            let sexp_raw = Rf_protect(Rf_allocVector(SEXPTYPE::RAWSXP, 2));
            let arr_u8: Array1<u8> = TryFromSexp::try_from_sexp(sexp_raw).unwrap();
            assert_eq!(arr_u8.len(), 2);

            // RLogical
            let sexp_lgl = Rf_protect(Rf_allocVector(SEXPTYPE::LGLSXP, 2));
            let arr_lgl: Array1<RLogical> = TryFromSexp::try_from_sexp(sexp_lgl).unwrap();
            assert_eq!(arr_lgl.len(), 2);

            Rf_unprotect(4);
        }
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn owned_vector_uses_its_logical_slice() {
    r_test_utils::with_r_thread(|| {
        let v = ndarray::array![10_i32, 20, 30, 40, 50].slice_move(ndarray::s![1..;2]);
        let result = v.try_into_sexp().unwrap();
        assert_eq!(Vec::<i32>::try_from_sexp(result).unwrap(), [20, 40]);
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn dynamic_numeric_arrays_preserve_empty_axes_and_scalars() {
    r_test_utils::with_r_thread(|| {
        use miniextendr_api::{IxDyn, SexpExt};
        for shape in [&[0, 3][..], &[2, 0, 3], &[2, 3, 0, 1]] {
            let array = ArrayD::<i32>::zeros(IxDyn(shape));
            let result = array.view().try_into_sexp().unwrap();
            assert_eq!(result.len(), 0);
            let dim = Vec::<i32>::try_from_sexp(result.get_dim()).unwrap();
            assert_eq!(
                dim,
                shape
                    .iter()
                    .map(|&n| i32::try_from(n).unwrap())
                    .collect::<Vec<_>>()
            );
            let owned = array.try_into_sexp().unwrap();
            assert_eq!(owned.len(), 0);
        }
        let scalar = ndarray::arr0(42_i32).into_dyn().try_into_sexp().unwrap();
        assert_eq!(scalar.get_dim(), miniextendr_api::SEXP::nil());
        assert_eq!(Vec::<i32>::try_from_sexp(scalar).unwrap(), [42]);
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn oversized_numeric_and_character_axes_return_errors() {
    r_test_utils::with_r_thread(|| {
        let shape = (i32::MAX as usize + 1, 0);
        let numeric = Array2::<i32>::zeros(shape);
        assert!(numeric.view().try_into_sexp().is_err());
        assert!(numeric.try_into_sexp().is_err());
        assert!(Array2::<String>::default(shape).try_into_sexp().is_err());
        assert!(
            Array2::<Option<String>>::default(shape)
                .try_into_sexp()
                .is_err()
        );
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn strided_matrix_is_written_in_r_column_order() {
    r_test_utils::with_r_thread(|| unsafe {
        use miniextendr_api::expression::r_eval_str_global;
        use miniextendr_api::{OwnedProtect, SexpExt};
        let matrix = ndarray::array![[1_i32, 2, 3], [4, 5, 6]];
        let view = matrix.slice(ndarray::s![..;-1, ..;2]);
        r_eval_str_global("gctorture(TRUE)").unwrap();
        let result = OwnedProtect::new(view.try_into_sexp().unwrap());
        r_eval_str_global("gctorture(FALSE)").unwrap();
        assert_eq!(Vec::<i32>::try_from_sexp(result.get_dim()).unwrap(), [2, 2]);
        assert_eq!(
            Vec::<i32>::try_from_sexp(result.get()).unwrap(),
            [4, 1, 6, 3]
        );
    });
}
