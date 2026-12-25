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
