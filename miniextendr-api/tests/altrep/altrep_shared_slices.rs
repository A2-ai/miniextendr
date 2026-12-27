//! Shared slice ownership, pointer lifetime, duplication and current-value serialization.
use crate::r_test_utils;

use crate::roundtrip;
use miniextendr_api::altrep_data::AltrepExtract;
use miniextendr_api::altrep_traits::{AltInteger, AltLogical, AltString, AltVec};
use miniextendr_api::{Altrep, IntoR, OwnedProtect, SEXP, SexpExt, TryFromSexp};

macro_rules! shared_owner_tests {
    ($module:ident, $owner:path) => {
        mod $module {
            use super::*;
            use $owner as Owner;

            #[test]
            fn shared_reads_duplicate_cheaply_then_pointer_access_detaches() {
                r_test_utils::with_r_thread(|| unsafe {
                    let external: Owner<[i32]> = Owner::from([10, 20, 30]);
                    let x = OwnedProtect::new(Altrep(external.clone()).into_sexp());
                    let y = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
                    assert!(y.get().is_altrep());
                    assert_eq!(Owner::strong_count(&external), 3);
                    assert!(<Owner<[i32]> as AltVec>::dataptr_or_null(x.get()).is_null());
                    assert_eq!(<Owner<[i32]> as AltInteger>::elt(x.get(), 1), 20);
                    let read = <Owner<[i32]> as AltVec>::dataptr(x.get(), false).cast::<i32>();
                    assert_ne!(read.cast_const(), external.as_ptr());
                    let write = <Owner<[i32]> as AltVec>::dataptr(x.get(), true).cast::<i32>();
                    assert_eq!(read, write);
                    *write.add(1) = 77;
                    assert_eq!(<Owner<[i32]> as AltInteger>::elt(x.get(), 1), 77);
                    assert_eq!(<Owner<[i32]> as AltInteger>::elt(y.get(), 1), 20);
                    assert_eq!(external[1], 20);
                    assert_eq!(
                        <Owner<[i32]> as AltrepExtract>::with_altrep_data(x.get(), |data| data[1]),
                        77
                    );
                });
            }

            #[test]
            fn duplicate_after_exposure_never_shares_the_writable_allocation() {
                r_test_utils::with_r_thread(|| unsafe {
                    let x = OwnedProtect::new(Altrep(Owner::<[i32]>::from([1, 2])).into_sexp());
                    let pointer = <Owner<[i32]> as AltVec>::dataptr(x.get(), true).cast::<i32>();
                    *pointer = 9;
                    let y = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
                    let other = <Owner<[i32]> as AltVec>::dataptr(y.get(), true).cast::<i32>();
                    assert_ne!(pointer, other);
                    *pointer = 17;
                    *other.add(1) = 23;
                    assert_eq!(Vec::<i32>::try_from_sexp(x.get()).unwrap(), [17, 2]);
                    assert_eq!(Vec::<i32>::try_from_sexp(y.get()).unwrap(), [9, 23]);
                    assert_eq!(
                        <Owner<[i32]> as AltVec>::dataptr(x.get(), false),
                        pointer.cast()
                    );
                    let restored = roundtrip(&x);
                    assert!(!restored.get().is_altrep());
                    assert_eq!(Vec::<i32>::try_from_sexp(restored.get()).unwrap(), [17, 2]);
                });
            }

            #[test]
            fn weak_handles_are_detached_before_any_pointer_is_published() {
                r_test_utils::with_r_thread(|| unsafe {
                    let owner: Owner<[i32]> = Owner::from([3, 4]);
                    let weak = Owner::downgrade(&owner);
                    let x = OwnedProtect::new(Altrep(owner).into_sexp());
                    assert!(<Owner<[i32]> as AltVec>::dataptr_or_null(x.get()).is_null());
                    let pointer = <Owner<[i32]> as AltVec>::dataptr(x.get(), false);
                    assert!(!pointer.is_null());
                    assert!(weak.upgrade().is_none());
                    assert_eq!(<Owner<[i32]> as AltVec>::dataptr(x.get(), true), pointer);
                });
            }

            #[test]
            fn non_native_duplicates_and_serialization_use_the_written_cache() {
                r_test_utils::with_r_thread(|| unsafe {
                    let logical =
                        OwnedProtect::new(Altrep(Owner::<[bool]>::from([true, false])).into_sexp());
                    let pointer =
                        <Owner<[bool]> as AltVec>::dataptr(logical.get(), true).cast::<i32>();
                    *pointer = i32::MIN;
                    let copy = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(logical.get()));
                    assert!(copy.get().is_altrep());
                    assert_eq!(<Owner<[bool]> as AltLogical>::elt(copy.get(), 0), i32::MIN);
                    *pointer = 0;
                    assert_eq!(<Owner<[bool]> as AltLogical>::elt(copy.get(), 0), i32::MIN);
                    let restored = roundtrip(&copy);
                    assert_eq!(
                        Vec::<Option<bool>>::try_from_sexp(restored.get()).unwrap(),
                        [None, Some(false)]
                    );

                    let strings = OwnedProtect::new(
                        Altrep(Owner::<[String]>::from(["a".into(), "b".into()])).into_sexp(),
                    );
                    <Owner<[String]> as AltString>::set_elt(strings.get(), 0, SEXP::na_string());
                    let copy = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(strings.get()));
                    let replacement = OwnedProtect::new("changed".into_sexp());
                    <Owner<[String]> as AltString>::set_elt(
                        strings.get(),
                        1,
                        replacement.get().string_elt(0),
                    );
                    assert_eq!(
                        Vec::<Option<String>>::try_from_sexp(copy.get()).unwrap(),
                        [None, Some("b".into())]
                    );
                    let restored = roundtrip(&copy);
                    assert_eq!(
                        Vec::<Option<String>>::try_from_sexp(restored.get()).unwrap(),
                        [None, Some("b".into())]
                    );
                });
            }

            #[test]
            fn read_only_strings_keep_the_class_only_through_duplicate() {
                r_test_utils::with_r_thread(|| unsafe {
                    let x = OwnedProtect::new(
                        Altrep(Owner::<[String]>::from([
                            "a".into(),
                            "b".into(),
                            "c".into(),
                        ]))
                        .into_sexp(),
                    );
                    // One slot read: a partial cache, with NULL in the others.
                    assert_eq!(
                        <Owner<[String]> as AltString>::elt(x.get(), 1).r_char_str(),
                        Some("b")
                    );
                    let copy = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
                    assert!(copy.get().is_altrep());
                    let restored = roundtrip(&copy);
                    assert!(!restored.get().is_altrep());
                    assert_eq!(
                        Vec::<String>::try_from_sexp(restored.get()).unwrap(),
                        ["a", "b", "c"]
                    );

                    // A copy of a written cache is written too.
                    <Owner<[String]> as AltString>::set_elt(x.get(), 2, SEXP::na_string());
                    let written = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
                    let saved = roundtrip(&written);
                    assert_eq!(
                        Vec::<Option<String>>::try_from_sexp(saved.get()).unwrap(),
                        [Some("a".into()), Some("b".into()), None]
                    );
                });
            }

            #[test]
            fn all_native_families_and_empty_slices_keep_their_owned_allocation() {
                r_test_utils::with_r_thread(|| unsafe {
                    macro_rules! check {
                        ($elem:ty, $values:expr) => {{
                            let owner: Owner<[$elem]> = Owner::from($values);
                            let original = owner.as_ptr();
                            let x = OwnedProtect::new(Altrep(owner).into_sexp());
                            assert!(x.get().is_altrep());
                            assert_eq!(
                                <Owner<[$elem]> as AltVec>::dataptr_or_null(x.get()),
                                original.cast()
                            );
                            assert_eq!(
                                <Owner<[$elem]> as AltVec>::dataptr(x.get(), true).cast_const(),
                                original.cast()
                            );
                        }};
                    }
                    check!(i32, []);
                    check!(f64, [1.0, 2.0]);
                    check!(u8, [1, 2]);
                    check!(
                        miniextendr_api::Rcomplex,
                        [miniextendr_api::Rcomplex { r: 1.0, i: 2.0 }]
                    );
                    check!(
                        miniextendr_api::RLogical,
                        [
                            miniextendr_api::RLogical::NA,
                            miniextendr_api::RLogical::from_i32(7)
                        ]
                    );
                });
            }
        }
    };
}
shared_owner_tests!(rc, std::rc::Rc);
shared_owner_tests!(arc, std::sync::Arc);

// region: Derived snapshot fields

#[derive(miniextendr_api::Altrep)]
#[expect(
    clippy::rc_buffer,
    reason = "the producer resizes the Vec while R holds its old generation"
)]
struct Generation<T>(std::rc::Rc<Vec<T>>);

#[derive(miniextendr_api::AltrepInteger)]
struct SharedScores(std::sync::Arc<[i32]>);

#[test]
fn snapshot_pins_a_generation_not_a_borrow_or_a_growable_pointer() {
    use std::rc::Rc;
    r_test_utils::with_r_thread(|| unsafe {
        let mut producer = Rc::new(vec![10_i32, 20, 30]);
        let source = Rc::downgrade(&producer);
        let x = OwnedProtect::new(Generation(Rc::clone(&producer)).into_sexp());
        let y = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
        assert_ne!(x.get(), y.get());
        assert_eq!(x.get().altrep_data1_raw(), y.get().altrep_data1_raw());
        assert_eq!(Rc::strong_count(&producer), 2);
        Rc::make_mut(&mut producer).resize(4096, 40);
        drop(producer);
        let mut region = [0; 2];
        assert_eq!(
            <Generation<i32> as AltInteger>::get_region(y.get(), 1, 2, &mut region),
            2
        );
        assert_eq!(region, [20, 30]);
        assert!(miniextendr_api::sys::DATAPTR_OR_NULL(y.get()).is_null());
        let read = miniextendr_api::sys::DATAPTR_RO(x.get()).cast::<i32>();
        let write = <Generation<i32> as AltVec>::dataptr(x.get(), true).cast::<i32>();
        assert_eq!(read, write.cast_const());
        assert_ne!(read, source.upgrade().unwrap().as_ptr());
        *write = 7;
        let z = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
        assert_ne!(x.get().altrep_data2_raw(), z.get().altrep_data2_raw());
        *write = 9;
        assert_eq!(miniextendr_api::sys::DATAPTR_OR_NULL(x.get()), read.cast());
        assert_eq!(Vec::<i32>::try_from_sexp(y.get()).unwrap(), [10, 20, 30]);
        assert_eq!(Vec::<i32>::try_from_sexp(z.get()).unwrap(), [7, 20, 30]);
        assert_eq!(
            Vec::<i32>::try_from_sexp(roundtrip(&x).get()).unwrap(),
            [9, 20, 30]
        );
        assert_eq!(source.upgrade().unwrap().as_slice(), [10, 20, 30]);
    });
}

#[test]
fn completed_character_snapshots_duplicate_the_cache_not_the_source() {
    use miniextendr_api::sys;
    use std::rc::Rc;
    r_test_utils::with_r_thread(|| unsafe {
        let source = Rc::new(vec![String::from("left"), String::from("right")]);
        let x = OwnedProtect::new(Generation(Rc::clone(&source)).into_sexp());
        assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
        let ptr = sys::DATAPTR_RO(x.get());
        assert_eq!(sys::DATAPTR_OR_NULL(x.get()), ptr);
        let y = OwnedProtect::new(sys::Rf_duplicate(x.get()));
        let copy = sys::DATAPTR_OR_NULL(y.get());
        assert!(!copy.is_null());
        assert_ne!(ptr, copy);
        y.get()
            .set_string_elt(0, miniextendr_api::SEXP::na_string());
        sys::R_gc();
        assert!(y.get().string_elt(0).is_na_string());
        assert_eq!(x.get().string_elt_str(0), Some("left"));
        assert_eq!(source[0], "left");
    });
}

#[test]
fn r_uses_snapshot_duplicates_as_scratch_without_touching_the_producer() {
    use miniextendr_api::expression::{RCall, r_eval_str};
    use std::rc::Rc;

    r_test_utils::with_r_thread(|| unsafe {
        let source = Rc::new(vec![1_i32, 2, 3]);
        let x = OwnedProtect::new(Generation(Rc::clone(&source)).into_sexp());
        let env = OwnedProtect::new(RCall::new("new.env").eval_base().unwrap());
        miniextendr_api::sys::Rf_defineVar(
            miniextendr_api::sys::Rf_install(c"x".as_ptr()),
            x.get(),
            env.get(),
        );
        r_eval_str(
            "alias <- x; x[3:1] <- x;
             stopifnot(identical(x, 3:1), identical(alias, 1:3),
                       identical(sort.int(x, method = 'quick'), 1:3), identical(x, 3:1));
             names(alias) <- letters[1:3]; alias[1L] <- 42L;
             stopifnot(is.null(names(x)), identical(x, 3:1), alias[[1L]] == 42L)",
            env.get(),
        )
        .unwrap();
        assert_eq!(source.as_slice(), [1, 2, 3]);
    });
}

#[test]
fn last_snapshot_releases_the_generation_without_a_retirement_list() {
    use std::rc::Rc;
    r_test_utils::with_r_thread(|| unsafe {
        let producer = Rc::new(vec![1_i32, 2, 3]);
        let generation = Rc::downgrade(&producer);
        let x = OwnedProtect::new(Generation(producer).into_sexp());
        let y = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
        let read = miniextendr_api::sys::DATAPTR_RO(x.get()).cast::<i32>();
        drop(y);
        miniextendr_api::sys::R_gc();
        assert_eq!(generation.strong_count(), 1);
        assert_eq!(*read.add(1), 2);
        drop(x);
        miniextendr_api::sys::R_gc();
        assert!(generation.upgrade().is_none());
    });
}

#[test]
fn family_snapshot_never_publishes_the_shared_source() {
    use std::sync::Arc;
    r_test_utils::with_r_thread(|| unsafe {
        let source = Arc::<[i32]>::from([2, 4]);
        let x = OwnedProtect::new(SharedScores(Arc::clone(&source)).into_sexp());
        assert!(<SharedScores as AltVec>::dataptr_or_null(x.get()).is_null());
        let read = <SharedScores as AltVec>::dataptr(x.get(), false);
        assert_ne!(read.cast_const(), source.as_ptr().cast());
        let write = <SharedScores as AltVec>::dataptr(x.get(), true);
        assert_eq!(read, write);
        *write.cast::<i32>() = 6;
        assert_eq!(<SharedScores as AltInteger>::elt(x.get(), 0), 6);
        assert_eq!(source[0], 2);
    });
}
// endregion

#[test]
fn sparse_character_snapshots_copy_positions_and_edits_before_bulk_fill() {
    use miniextendr_api::{
        altrep_data::{altrep_values_written, materialized_altrep_data2},
        sys,
    };
    r_test_utils::with_r_thread(|| unsafe {
        let source = std::rc::Rc::new((0..4096).map(|i| format!("s{i}")).collect::<Vec<_>>());
        let x = OwnedProtect::new(Generation(source.clone()).into_sexp());
        let last = x.get().string_elt(4095);
        x.get().set_string_elt(1000, SEXP::na_string());
        let y = OwnedProtect::new(sys::Rf_duplicate(x.get()));
        assert_ne!(x.get().altrep_data2_raw(), y.get().altrep_data2_raw());
        assert!(altrep_values_written(y.get()));
        y.get().set_string_elt(4095, SEXP::blank_string());
        let ptr = sys::DATAPTR_RO(y.get()).cast::<SEXP>();
        sys::R_gc();
        assert_eq!(*ptr.add(1000), SEXP::na_string());
        assert_eq!(*ptr.add(4095), SEXP::blank_string());
        assert_eq!(x.get().string_elt(4095), last);
        assert!(materialized_altrep_data2(x.get()).is_none());
        assert_eq!(source[4095], "s4095");
        let saved = roundtrip(&x);
        assert!(saved.get().string_elt(1000).is_na_string());
        assert_eq!(saved.get().string_elt_str(4095), Some("s4095"));
    });
}
