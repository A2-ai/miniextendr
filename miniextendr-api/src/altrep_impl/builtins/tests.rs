#[test]
fn builtin_strings_share_the_owner_but_never_a_writable_cache() {
    use crate::{Altrep, IntoR, OwnedProtect, SEXP, SexpExt, sys};
    use std::{rc::Rc, sync::Arc};

    crate::tests::with_r_thread(|| unsafe {
        let values = || vec!["source".to_owned(); 1025];
        let check = |x: OwnedProtect| {
            let fresh = OwnedProtect::new(sys::Rf_duplicate(x.get()));
            assert!(fresh.get().is_altrep());
            assert_eq!(x.get().altrep_data1_raw(), fresh.get().altrep_data1_raw());
            assert!(x.get().altrep_data2_raw().is_nil());
            assert!(fresh.get().altrep_data2_raw().is_nil());
            fresh.get().set_string_elt(512, SEXP::na_string());
            assert_eq!(x.get().string_elt_str(512), Some("source"));
            let y = OwnedProtect::new(sys::Rf_shallow_duplicate(fresh.get()));
            assert!(y.get().is_altrep());
            assert_eq!(y.get().altrep_data1_raw(), x.get().altrep_data1_raw());
            assert_ne!(y.get().altrep_data2_raw(), fresh.get().altrep_data2_raw());
            assert_eq!(y.get().string_elt(512), SEXP::na_string());
            y.get().set_string_elt(512, x.get().string_elt(512));
            assert_eq!(fresh.get().string_elt(512), SEXP::na_string());
            assert_ne!(sys::DATAPTR_RO(y.get()), sys::DATAPTR_RO(fresh.get()));
            assert_eq!(y.get().string_elt_str(512), Some("source"));
            assert_eq!(fresh.get().string_elt(512), SEXP::na_string());
        };
        check(OwnedProtect::new(Altrep(values()).into_sexp()));
        check(OwnedProtect::new(
            Altrep(vec![Some("source".to_owned()); 1025]).into_sexp(),
        ));
        check(OwnedProtect::new(
            Altrep(values().into_boxed_slice()).into_sexp(),
        ));
        check(OwnedProtect::new(
            Altrep(Rc::<[String]>::from(values())).into_sexp(),
        ));
        check(OwnedProtect::new(
            Altrep(Arc::<[String]>::from(values())).into_sexp(),
        ));
    });
}

#[test]
fn builtin_bools_share_bits_but_never_logical_buffers() {
    use crate::{Altrep, IntoR, OwnedProtect, SexpExt, sys};
    use std::{rc::Rc, sync::Arc};

    static FLAGS: [bool; 3] = [true, false, true];
    crate::tests::with_r_thread(|| unsafe {
        let check = |x: OwnedProtect| {
            assert!(x.get().is_altrep());
            let y = OwnedProtect::new(sys::Rf_duplicate(x.get()));
            assert!(y.get().is_altrep());
            assert_eq!(x.get().altrep_data1_raw(), y.get().altrep_data1_raw());
            assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
            assert!(sys::DATAPTR_OR_NULL(y.get()).is_null());
            sys::SET_LOGICAL_ELT(y.get(), 2, i32::MIN);
            let z = OwnedProtect::new(sys::Rf_shallow_duplicate(y.get()));
            assert!(z.get().is_altrep());
            assert_eq!(z.get().logical_elt(2), i32::MIN);
            assert_ne!(sys::DATAPTR_RO(y.get()), sys::DATAPTR_RO(z.get()));
            sys::SET_LOGICAL_ELT(z.get(), 2, 0);
            assert_eq!(y.get().logical_elt(2), i32::MIN);
            assert_eq!(z.get().logical_elt(2), 0);
            assert_eq!(x.get().logical_elt(2), 1);
            assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        };
        check(OwnedProtect::new(IntoR::into_sexp(Altrep(&FLAGS[..]))));
        check(OwnedProtect::new(Altrep(FLAGS).into_sexp()));
        check(OwnedProtect::new(Altrep(FLAGS.to_vec()).into_sexp()));
        check(OwnedProtect::new(
            Altrep(Box::<[bool]>::from(FLAGS)).into_sexp(),
        ));
        check(OwnedProtect::new(
            Altrep(Rc::<[bool]>::from(FLAGS)).into_sexp(),
        ));
        check(OwnedProtect::new(
            Altrep(Arc::<[bool]>::from(FLAGS)).into_sexp(),
        ));
        let local = FLAGS.to_vec();
        let eager = OwnedProtect::new(IntoR::into_sexp(local.as_slice()));
        assert!(!eager.get().is_altrep());
    });
}
