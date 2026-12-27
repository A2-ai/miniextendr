//! A size R can't hold, asked of a function that has no `Result` to return,
//! raises the R condition a failed conversion gives (#2455). No case touches
//! memory of the size it asks for: the bytes of the long string are zero pages
//! nothing reads, and the wide arrays have a zero extent.

use crate::r_test_utils;

use miniextendr_api::condition::catch_condition;
use miniextendr_api::error_value::make_rust_condition_value;
use miniextendr_api::into_r_error::IntoRError;
use miniextendr_api::{IntoR, OwnedProtect, ProtectPool, ProtectScope, SEXP, SEXPTYPE, SexpExt};

/// One byte more than an R string can have.
const TOO_LONG: usize = 2_147_483_648;

fn too_long() -> String {
    // SAFETY: NUL bytes are valid UTF-8.
    unsafe { String::from_utf8_unchecked(vec![0; TOO_LONG]) }
}

/// The message of the condition `f` raises. An unstructured panic passes
/// through and fails the test.
fn raised<T>(f: impl FnOnce() -> T) -> String {
    match catch_condition(f) {
        Ok(_) => panic!("nothing was raised"),
        Err(condition) => condition.message,
    }
}

const VECTOR_LIMIT: &str = "collection length 18446744073709551615 overflows R vector capacity";

#[test]
fn a_string_over_the_byte_limit() {
    r_test_utils::with_r_thread(|| {
        let limit = "string byte length 2147483648 exceeds R's i32 limit (2147483647)";
        let text = too_long();
        assert_eq!(raised(|| SEXP::charsxp(&text)), limit);
        assert_eq!(raised(|| text.as_str().into_sexp()), limit);
        // The elements of a character vector convert without a `Result`.
        assert_eq!(raised(|| [text.as_str()].as_slice().into_sexp()), limit);
        let scope = unsafe { ProtectScope::new() };
        assert_eq!(raised(|| unsafe { scope.mkchar(&text) }.get()), limit);

        for converted in [
            text.as_str().try_into_sexp(),
            unsafe { text.as_str().try_into_sexp_unchecked() },
            unsafe { Some(text.as_str()).try_into_sexp_unchecked() },
            unsafe { std::borrow::Cow::Borrowed(text.as_str()).try_into_sexp_unchecked() },
            unsafe { too_long().try_into_sexp_unchecked() },
            unsafe { too_long().into_boxed_str().try_into_sexp_unchecked() },
            unsafe { Some(too_long()).try_into_sexp_unchecked() },
        ] {
            assert!(matches!(converted, Err(IntoRError::StringTooLong { len }) if len == TOO_LONG));
        }
    });
}

/// Building a condition never raises another one: text R can't hold gives way
/// to a placeholder.
#[test]
fn condition_text_that_r_cannot_hold_is_replaced() {
    r_test_utils::with_r_thread(|| {
        let long = too_long();
        for (message, class) in [("a\0b", "c\0d"), (long.as_str(), long.as_str())] {
            let value = unsafe {
                OwnedProtect::new(make_rust_condition_value(
                    message,
                    "error",
                    Some(class),
                    None,
                ))
            };
            let text = |slot| value.vector_elt(slot).string_elt_str(0).unwrap().to_owned();
            assert_eq!(text(0), "<invalid error message>");
            assert_eq!(text(1), "error");
            assert_eq!(text(2), "rust_condition");
        }
    });
}

#[test]
fn a_vector_over_the_length_limit() {
    r_test_utils::with_r_thread(|| unsafe {
        let n = usize::MAX;
        let scope = ProtectScope::new();
        assert_eq!(raised(|| scope.alloc_integer(n).get()), VECTOR_LIMIT);
        assert_eq!(raised(|| scope.alloc_real(n).get()), VECTOR_LIMIT);
        assert_eq!(raised(|| scope.alloc_logical(n).get()), VECTOR_LIMIT);
        assert_eq!(raised(|| scope.alloc_raw(n).get()), VECTOR_LIMIT);
        assert_eq!(raised(|| scope.alloc_complex(n).get()), VECTOR_LIMIT);
        assert_eq!(raised(|| scope.alloc_character(n).get()), VECTOR_LIMIT);
        assert_eq!(raised(|| scope.alloc_strsxp(n).get()), VECTOR_LIMIT);
        assert_eq!(raised(|| scope.alloc_vecsxp(n).get()), VECTOR_LIMIT);
        assert_eq!(
            raised(|| scope.alloc_vecsxp_unchecked(n).get()),
            VECTOR_LIMIT
        );
        assert_eq!(
            raised(|| scope.alloc_character_unchecked(n).get()),
            VECTOR_LIMIT
        );
        assert_eq!(raised(|| ProtectPool::with_capacity(n)), VECTOR_LIMIT);

        // The limit is R's 2^52, below `isize::MAX`.
        assert_eq!(
            raised(|| scope.alloc_integer((1 << 52) + 1).get()),
            "collection length 4503599627370497 overflows R vector capacity"
        );
        assert_eq!(scope.alloc_integer(0).get().type_of(), SEXPTYPE::INTSXP);
    });
}

#[cfg(feature = "ndarray")]
#[test]
fn ndarray_sizes() {
    use miniextendr_api::ndarray_impl::{
        Array2, ArrayD, IxDyn, RNdArrayOps, RNdIndex, RNdSlice2D, RndMat, RndVec,
    };
    r_test_utils::with_r_thread(|| {
        let wide = Array2::<f64>::zeros((0, TOO_LONG));
        assert_eq!(RNdArrayOps::shape(&wide), [0, TOO_LONG]);
        assert_eq!(RNdSlice2D::ncols(&wide), TOO_LONG);
        assert_eq!(
            RNdSlice2D::ncols(&Array2::<i32>::zeros((0, TOO_LONG))),
            TOO_LONG
        );
        // R gets a double vector once one extent needs it.
        let shape = unsafe { OwnedProtect::new(RNdArrayOps::shape(&wide).into_sexp()) };
        assert_eq!(unsafe { shape.as_slice::<f64>() }, [0.0, 2_147_483_648.0]);
        let nd = ArrayD::<f64>::zeros(IxDyn(&[TOO_LONG, 0, 2]));
        assert_eq!(RNdIndex::shape_nd(&nd), [TOO_LONG, 0, 2]);
        assert_eq!((RNdIndex::ndim(&nd), RNdIndex::len_nd(&nd)), (3, 0));

        let limit = "array dimension 2147483648 exceeds R's i32 limit (2147483647)";
        unsafe {
            assert_eq!(raised(|| RndMat::<f64>::new(TOO_LONG, 0, |_| ())), limit);
            assert_eq!(raised(|| RndMat::<f64>::new(0, TOO_LONG, |_| ())), limit);
            assert_eq!(
                raised(|| RndVec::<f64>::new(usize::MAX, |_| ())),
                VECTOR_LIMIT
            );
        }
    });
}

#[cfg(feature = "nalgebra")]
#[test]
fn nalgebra_sizes() {
    use miniextendr_api::nalgebra_impl::{DMatrix, DVector, RMatrixOps, RVecStorage, RVectorOps};
    r_test_utils::with_r_thread(|| {
        let wide = DMatrix::<f64>::zeros(0, TOO_LONG);
        assert_eq!(RMatrixOps::ncols(&wide), TOO_LONG);
        assert_eq!(RMatrixOps::shape(&wide), (0, TOO_LONG));
        assert_eq!(RVectorOps::len(&DVector::from_vec(vec![1.0; 3])), 3);

        unsafe {
            assert_eq!(
                raised(|| RVecStorage::<f64, _, _>::new_vector(usize::MAX, |_| ())),
                VECTOR_LIMIT
            );
            // A product over `usize::MAX` is over R's limit too.
            assert_eq!(
                raised(|| RVecStorage::<f64, _, _>::new_matrix(
                    TOO_LONG << 8,
                    TOO_LONG << 8,
                    |_| ()
                )),
                VECTOR_LIMIT
            );
        }
    });
}

#[cfg(feature = "rayon")]
#[test]
fn rayon_sizes() {
    use miniextendr_api::rayon_bridge::{with_r_array, with_r_matrix, with_r_vec, with_r_vec_map};
    r_test_utils::with_r_thread(|| {
        let n = usize::MAX;
        assert_eq!(raised(|| with_r_vec::<f64, _>(n, |_, _| ())), VECTOR_LIMIT);
        assert_eq!(raised(|| with_r_vec_map(n, |_| 0i32)), VECTOR_LIMIT);

        let limit = "array dimension 2147483648 exceeds R's i32 limit (2147483647)";
        assert_eq!(
            raised(|| with_r_matrix::<f64, _>(TOO_LONG, 0, |_, _| ())),
            limit
        );
        assert_eq!(
            raised(|| with_r_matrix::<f64, _>(0, TOO_LONG, |_, _| ())),
            limit
        );
        assert_eq!(
            raised(|| with_r_array::<f64, 2, _>([0, TOO_LONG], |_, _| ())),
            limit
        );

        // Every extent fits an integer; their product is over the vector limit.
        let m = TOO_LONG - 1;
        let too_many = "collection length 4611686014132420609 overflows R vector capacity";
        assert_eq!(
            raised(|| with_r_matrix::<f64, _>(m, m, |_, _| ())),
            too_many
        );
        assert_eq!(
            raised(|| with_r_array::<f64, 2, _>([m, m], |_, _| ())),
            too_many
        );
        assert_eq!(
            raised(|| with_r_array::<f64, 3, _>([m, m, m], |_, _| ())),
            VECTOR_LIMIT
        );
    });
}
