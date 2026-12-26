//! Deserialized ALTREP backing values must outlive R's temporary state.
use crate::r_test_utils;

use miniextendr_api::altrep_data::AltrepSerialize;
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::{IntoR, Rcomplex, sys};
use std::borrow::Cow;

#[test]
fn unserialized_native_cows_own_their_storage() {
    r_test_utils::with_r_thread(|| {
        macro_rules! check {
            ($ty:ty, $values:expr) => {{
                let expected: Vec<$ty> = $values;
                let state = unsafe { OwnedProtect::new(expected.clone().into_sexp()) };
                let value =
                    <Cow<'static, [$ty]> as AltrepSerialize>::unserialize(state.get()).unwrap();
                assert!(
                    matches!(value, Cow::Owned(_)),
                    "ALTREP must own decoded storage"
                );
                drop(state);
                unsafe { sys::R_gc() };
                assert_eq!(&*value, expected.as_slice());
            }};
        }
        check!(i32, vec![11, 22]);
        check!(f64, vec![1.5, 2.5]);
        check!(u8, vec![0, 255]);
        check!(Rcomplex, vec![Rcomplex { r: 1.0, i: 2.0 }]);
    });
}

#[test]
fn unserialized_string_cows_own_each_element_and_preserve_na() {
    r_test_utils::with_r_thread(|| {
        let expected = vec!["alpha".to_owned(), "beta".to_owned()];
        let state = unsafe { OwnedProtect::new(expected.clone().into_sexp()) };
        let values = <Vec<Cow<'static, str>> as AltrepSerialize>::unserialize(state.get()).unwrap();
        assert!(values.iter().all(|value| matches!(value, Cow::Owned(_))));
        drop(state);
        unsafe { sys::R_gc() };
        assert_eq!(values, expected);

        let expected = vec![Some("alpha".to_owned()), None, Some(String::new())];
        let state = unsafe { OwnedProtect::new(expected.clone().into_sexp()) };
        let values =
            <Vec<Option<Cow<'static, str>>> as AltrepSerialize>::unserialize(state.get()).unwrap();
        assert!(
            values
                .iter()
                .flatten()
                .all(|value| matches!(value, Cow::Owned(_)))
        );
        drop(state);
        unsafe { sys::R_gc() };
        assert_eq!(
            values
                .into_iter()
                .map(|v| v.map(Cow::into_owned))
                .collect::<Vec<_>>(),
            expected
        );
    });
}

#[test]
fn checked_handles_retain_the_owner_until_the_last_root_drops() {
    use miniextendr_api::{Altrep, AltrepSexp, TryFromSexp};
    use std::rc::Rc;

    r_test_utils::with_r_thread(|| unsafe {
        let owner: Rc<[i32]> = Rc::from([3, 5, 7]);
        let observer = Rc::downgrade(&owner);
        let first = AltrepSexp::try_from(Altrep(owner)).unwrap();
        sys::R_gc();
        assert_eq!(observer.strong_count(), 1);
        let original = first.as_sexp();
        let second = AltrepSexp::try_from_sexp(original).unwrap();
        drop(first);
        sys::R_gc();
        assert_eq!(observer.strong_count(), 1);
        assert_eq!(second.as_sexp(), original);
        assert_eq!(second.len(), 3);
        drop(second);
        sys::R_gc();
        assert_eq!(observer.strong_count(), 0);
    });
}

#[test]
fn checked_handles_preserve_deferred_children_and_return_the_original_object() {
    use miniextendr_api::{Altrep, AltrepSexp, SexpExt, TryFromSexp};
    use std::collections::BTreeMap;

    r_test_utils::with_r_thread(|| unsafe {
        let child: AltrepSexp = Altrep(vec![Some(3), None, Some(i32::MIN)])
            .try_into()
            .unwrap();
        let original = child.as_sexp();
        let parent = Altrep(BTreeMap::from([("x".to_owned(), child)]));
        let list = OwnedProtect::new(parent.into_sexp());
        sys::R_gc();
        let x = list.get().vector_elt(0);
        assert_eq!(x, original);
        assert!(sys::DATAPTR_OR_NULL(x).is_null());
        let held = AltrepSexp::try_from_sexp(x).unwrap();
        drop(list);
        sys::R_gc();
        assert_eq!(held.materialize(), original);
        sys::R_gc();
        assert_eq!(held.materialize_real()[2], f64::from(i32::MIN));
        assert_eq!(held.into_sexp(), original);
    });
}

#[test]
fn checked_handles_reject_an_ordinary_result_without_panicking() {
    use miniextendr_api::{Altrep, AltrepSexp, IntoRAltrep, SEXP, TryFromSexp};
    struct Ordinary;
    impl IntoRAltrep for Ordinary {
        fn into_sexp_altrep(self) -> SEXP {
            vec![1_i32].into_sexp()
        }
    }
    r_test_utils::with_r_thread(|| {
        let from_r = AltrepSexp::try_from_sexp(Ordinary.into_sexp_altrep()).unwrap_err();
        let from_owner = AltrepSexp::try_from(Altrep(Ordinary)).unwrap_err();
        assert_eq!(from_r.to_string(), from_owner.to_string());
        assert!(from_r.to_string().contains("expected an ALTREP vector"));
    });
}
