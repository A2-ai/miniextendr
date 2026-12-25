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

#[test]
fn static_native_slices_borrow_reads_and_detach_writes() {
    use crate::{Altrep, IntoR, OwnedProtect, RLogical, Rcomplex, SexpExt, sys};

    crate::tests::with_r_thread(|| unsafe {
        macro_rules! check {
            ($ty:ty, $values:expr, $ptr:ident, $elt:ident) => {{
                static SOURCE: [$ty; 2] = $values;
                let x = OwnedProtect::new(IntoR::into_sexp(Altrep(&SOURCE[..])));
                assert!(x.get().is_altrep());
                let p = SOURCE.as_ptr().cast();
                assert_eq!(sys::DATAPTR_OR_NULL(x.get()), p);
                assert_eq!(sys::DATAPTR_RO(x.get()), p);
                let y = OwnedProtect::new(sys::Rf_duplicate(x.get()));
                assert_eq!(sys::DATAPTR_RO(y.get()), p);
                let writable = sys::$ptr(y.get()).cast::<std::ffi::c_void>();
                assert_ne!(writable.cast_const(), p);
                writable.cast::<$ty>().write(SOURCE[1]);
                assert_eq!(sys::$ptr(y.get()).cast::<std::ffi::c_void>(), writable);
                assert_eq!(sys::DATAPTR_OR_NULL(y.get()), writable.cast_const());
                assert_eq!(y.get().$elt(0), x.get().$elt(1));
                assert_ne!(y.get().$elt(0), x.get().$elt(0));
                let z = OwnedProtect::new(sys::Rf_shallow_duplicate(y.get()));
                assert_eq!(z.get().$elt(0), y.get().$elt(0));
                assert_ne!(sys::DATAPTR_RO(z.get()), writable.cast_const());
                assert_eq!(sys::DATAPTR_RO(x.get()), p);
                assert_eq!(SOURCE, $values);
            }};
        }
        check!(i32, [1, i32::MIN], INTEGER, integer_elt);
        check!(f64, [-1.25, 2.5], REAL, real_elt);
        check!(u8, [0, 255], RAW, raw_elt);
        check!(
            RLogical,
            [RLogical::TRUE, RLogical::NA],
            LOGICAL,
            logical_elt
        );
        check!(
            Rcomplex,
            [Rcomplex { r: 1., i: -2. }, Rcomplex { r: 3., i: 4. }],
            COMPLEX,
            complex_elt
        );
    });
}

#[test]
fn static_slice_regions_and_summaries_observe_edits() {
    use crate::altrep_traits::AltInteger;
    use crate::{Altrep, IntoR, OwnedProtect, sys};
    static VALUES: &[i32] = &[1, 2, 3, 4];
    crate::tests::with_r_thread(|| unsafe {
        let x = OwnedProtect::new(IntoR::into_sexp(Altrep(VALUES)));
        let mut buf = [0; 4];
        assert_eq!(sys::INTEGER_GET_REGION(x.get(), 0, 4, buf.as_mut_ptr()), 4);
        assert_eq!(buf, VALUES);
        assert!(x.get().altrep_data2_raw().is_nil());
        sys::SET_INTEGER_ELT(x.get(), 1, i32::MIN);
        assert_eq!(sys::INTEGER_GET_REGION(x.get(), 0, 4, buf.as_mut_ptr()), 4);
        assert_eq!(buf, [1, i32::MIN, 3, 4]);
        assert_eq!(<&'static [i32] as AltInteger>::no_na(x.get()), 0);
        assert_eq!(VALUES, &[1, 2, 3, 4]);
    });
}
