use super::*;

#[test]
fn shape_product_distinguishes_empty_from_overflow() {
    assert_eq!(checked_len([3, 5, 7]), Some(105));
    assert_eq!(checked_len([usize::MAX, 2]), None);
    assert_eq!(checked_len([usize::MAX, 2, 0]), Some(0));
}

#[cfg(not(miri))]
#[test]
fn array_and_selection_share_one_root_and_not_a_data_pointer() {
    crate::tests::with_r_thread(|| unsafe {
        let x = crate::r_eval_str_global("matrix(1:12,3,4)").unwrap();
        let v = RVector::<i32>::try_from_sexp(x).unwrap();
        let m: RMatrix<_> = v.array().unwrap();
        assert_eq!(m.as_sexp(), v.as_sexp());
        drop(v);
        let other: RArray<_, 2> = m.clone();
        drop(m);
        let row = other.row(1).unwrap();
        sys::R_gc();
        assert_eq!(Vec::try_from(&row).unwrap(), [2, 5, 8, 11]);
        let copied = row.try_copy_to_r().unwrap();
        drop(other);
        sys::R_gc();
        assert!(copied.as_sexp().get_dim().is_nil());
        assert_eq!(Vec::try_from(&copied).unwrap(), [2, 5, 8, 11]);
    });
}
