//! String ALTREPs cache each element in data2, and NA there is a value, not a miss.
use crate::r_test_utils;

use std::cell::Cell;

use miniextendr_api::altrep_data::{
    AltStringData, AltrepExtract, AltrepExtractSubset, AltrepLen, altrep_values_written,
    materialized_altrep_data2,
};
use miniextendr_api::altrep_traits::{AltString, AltVec};
use miniextendr_api::{IntoR, OwnedProtect, SEXP, SexpExt, TryFromSexp, sys};

#[derive(miniextendr_api::AltrepString)]
#[altrep(manual, class = "StringStorageAudit")]
pub struct LazyStrings {
    values: Vec<Option<String>>,
    calls: Cell<usize>,
    fail_at: Cell<Option<usize>>,
}

impl AltrepLen for LazyStrings {
    fn altrep_len(&self) -> usize {
        self.values.len()
    }
}

impl AltStringData for LazyStrings {
    fn elt(&self, i: usize) -> Option<&str> {
        self.calls.set(self.calls.get() + 1);
        assert_ne!(self.fail_at.get(), Some(i), "fixture conversion failure");
        self.values[i].as_deref()
    }
}

fn lazy(values: Vec<Option<String>>) -> OwnedProtect {
    unsafe {
        OwnedProtect::new(
            LazyStrings {
                values,
                calls: Cell::new(0),
                fail_at: Cell::new(None),
            }
            .into_sexp(),
        )
    }
}

#[test]
fn registered_string_reads_use_partial_cache_across_gc_and_writes() {
    r_test_utils::with_r_thread(|| unsafe {
        let owner = lazy(vec![Some("first".into()), None, Some("last".into())]);
        let x = owner.get();
        assert_eq!(x.xlength(), 3);
        assert!(materialized_altrep_data2(x).is_none());

        // Exercise R's registered Length and Elt trampolines, not the trait
        // methods directly. Only the middle slot is filled at this point.
        assert_eq!(x.string_elt(1), SEXP::na_string());
        miniextendr_api::sys::R_gc();
        assert_eq!(x.xlength(), 3);
        assert_eq!(x.string_elt(1), SEXP::na_string());
        assert_eq!(x.string_elt_str(2), Some("last"));
        x.set_string_elt(2, SEXP::na_string());
        let replacement = OwnedProtect::new(SEXP::charsxp("changed"));
        x.set_string_elt(0, replacement.get());
        drop(replacement);
        miniextendr_api::sys::R_gc();
        assert_eq!(x.string_elt(2), SEXP::na_string());
        assert_eq!(x.string_elt_str(0), Some("changed"));
        assert_eq!(LazyStrings::with_altrep_data(x, |data| data.calls.get()), 2);
    });
}

#[test]
fn each_element_is_converted_once_and_a_failed_fill_keeps_its_progress() {
    r_test_utils::with_r_thread(|| {
        let x = lazy(vec![
            Some("first".to_owned()),
            None,
            Some("last".to_owned()),
        ]);

        // NA is cached like any other value.
        for _ in 0..2 {
            assert_eq!(
                <LazyStrings as AltString>::elt(x.get(), 1),
                SEXP::na_string()
            );
        }
        assert_eq!(
            unsafe { LazyStrings::with_altrep_data(x.get(), |data| data.calls.get()) },
            1
        );
        assert!(<LazyStrings as AltVec>::dataptr_or_null(x.get()).is_null());

        unsafe { LazyStrings::with_altrep_data(x.get(), |data| data.fail_at.set(Some(2))) };
        let failed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            <LazyStrings as AltVec>::dataptr(x.get(), false);
        }));
        assert!(failed.is_err());
        unsafe {
            sys::R_gc();
            assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
            assert!(!altrep_values_written(x.get()));
        }
        assert_eq!(
            unsafe { LazyStrings::with_altrep_data(x.get(), |data| data.calls.get()) },
            3
        );
        unsafe { LazyStrings::with_altrep_data(x.get(), |data| data.fail_at.set(None)) };

        // Only the slot the failure left unfilled is converted again.
        let pointer = <LazyStrings as AltVec>::dataptr(x.get(), false);
        assert_eq!(
            unsafe { LazyStrings::with_altrep_data(x.get(), |data| data.calls.get()) },
            4
        );
        assert!(!pointer.is_null());
        unsafe {
            sys::R_gc();
            assert_eq!(sys::DATAPTR_OR_NULL(x.get()), pointer.cast_const());
            assert_eq!(sys::DATAPTR_RO(x.get()), pointer.cast_const());
            assert!(!altrep_values_written(x.get()));
        }
        assert_eq!(
            <LazyStrings as AltString>::elt(x.get(), 1),
            SEXP::na_string()
        );
        assert_eq!(
            unsafe { LazyStrings::with_altrep_data(x.get(), |data| data.calls.get()) },
            4
        );
        assert_eq!(
            Vec::<Option<String>>::try_from_sexp(x.get()).unwrap(),
            [Some("first".to_owned()), None, Some("last".to_owned())]
        );
    });
}

#[test]
fn a_full_elt_scan_needs_no_owner_to_publish_the_pointer() {
    r_test_utils::with_r_thread(|| unsafe {
        let owner = lazy(vec![None, Some("last".into())]);
        let x = owner.get();
        assert!(sys::DATAPTR_OR_NULL(x).is_null());
        assert!(materialized_altrep_data2(x).is_none());
        assert_eq!(x.string_elt(0), SEXP::na_string());
        assert_eq!(x.string_elt_str(1), Some("last"));
        // Elt never counts slots or scans the vector to decide completeness.
        assert!(sys::DATAPTR_OR_NULL(x).is_null());
        LazyStrings::with_altrep_data_mut(x, |data| {
            let ptr = <LazyStrings as AltVec>::dataptr(x, false);
            assert_eq!(sys::DATAPTR_OR_NULL(x), ptr.cast_const());
            assert_eq!(<LazyStrings as AltVec>::dataptr(x, true), ptr);
            assert!(altrep_values_written(x));
            assert_eq!(data.calls.get(), 2);
        });
    });
}

#[test]
fn a_prior_write_survives_bulk_fill_and_later_edits_use_the_same_slots() {
    r_test_utils::with_r_thread(|| unsafe {
        let owner = lazy(vec![Some("one".into()), Some("two".into()), None]);
        let x = owner.get();
        x.set_string_elt(1, SEXP::na_string());
        assert!(sys::DATAPTR_OR_NULL(x).is_null());
        let ptr = sys::DATAPTR_RO(x).cast::<SEXP>();
        assert!(altrep_values_written(x));
        assert_eq!(*ptr.add(1), SEXP::na_string());
        assert_eq!(*ptr.add(2), SEXP::na_string());
        x.set_string_elt(0, SEXP::blank_string());
        sys::R_gc();
        assert_eq!(sys::DATAPTR_OR_NULL(x), ptr.cast());
        assert_eq!(*ptr, SEXP::blank_string());
        assert_eq!(LazyStrings::with_altrep_data(x, |data| data.calls.get()), 2);
    });
}

#[test]
fn sparse_strings_preserve_identity_na_and_edits_across_promotion() {
    r_test_utils::with_r_thread(|| unsafe {
        let owner = lazy(
            (0..4096)
                .map(|i| (i != 4000).then(|| format!("key-{i}")))
                .collect(),
        );
        let x = owner.get();
        let last = x.string_elt(4095);
        assert_eq!(x.string_elt(4000), SEXP::na_string());
        assert_eq!(x.xlength(), 4096);
        assert!(!altrep_values_written(x));
        for _ in 0..50 {
            x.set_string_elt(3999, SEXP::na_string());
        }
        x.set_string_elt(4000, SEXP::blank_string());
        sys::R_gc();
        assert_eq!(x.string_elt(4095), last);
        assert_eq!(x.string_elt(4000), SEXP::blank_string());
        assert_eq!(x.string_elt(3999), SEXP::na_string());
        assert!(altrep_values_written(x));
        assert!(materialized_altrep_data2(x).is_none());
        assert!(sys::DATAPTR_OR_NULL(x).is_null());
        assert_eq!(LazyStrings::with_altrep_data(x, |data| data.calls.get()), 2);
        for i in 0..1024 {
            let _ = x.string_elt(i);
        }
        assert_eq!(materialized_altrep_data2(x).unwrap().len(), 4096);
        assert!(sys::DATAPTR_OR_NULL(x).is_null());
        assert!(altrep_values_written(x));
        assert_eq!(x.string_elt(4095), last);
        let ptr = sys::DATAPTR_RO(x).cast::<SEXP>();
        sys::R_gc();
        assert_eq!(*ptr.add(4095), last);
        assert_eq!(*ptr.add(4000), SEXP::blank_string());
        assert_eq!(*ptr.add(3999), SEXP::na_string());
        assert_eq!(
            LazyStrings::with_altrep_data(x, |data| data.calls.get()),
            4095
        );
    });
}

#[cfg(target_pointer_width = "64")]
#[test]
fn sparse_keys_and_length_preserve_long_vector_indices() {
    #[derive(miniextendr_api::AltrepString)]
    #[altrep(manual, class = "LongSparseCharacters")]
    struct LongStrings;
    impl AltrepLen for LongStrings {
        fn altrep_len(&self) -> usize {
            (1_usize << 32) + 7
        }
    }
    impl AltStringData for LongStrings {
        fn elt(&self, i: usize) -> Option<&str> {
            Some(if i == 6 { "near" } else { "far" })
        }
    }
    r_test_utils::with_r_thread(|| unsafe {
        let owner = OwnedProtect::new(LongStrings.into_sexp());
        let x = owner.get();
        let far = (1_isize << 32) + 6;
        assert_eq!(x.string_elt_str(far), Some("far"));
        assert_eq!(x.xlength(), far + 1);
        for i in 1..=1024 {
            assert_eq!(x.string_elt_str(i * 4096), Some("far"));
        }
        assert_eq!(x.xlength(), far + 1);
        assert_eq!(x.string_elt_str(6), Some("near"));
        x.set_string_elt(6, SEXP::na_string());
        sys::R_gc();
        assert_eq!(x.string_elt_str(far), Some("far"));
        assert_eq!(x.string_elt(6), SEXP::na_string());
        assert!(materialized_altrep_data2(x).is_none());
        assert!(sys::DATAPTR_OR_NULL(x).is_null());
    });
}

#[test]
fn a_reentrant_write_and_growth_win_over_the_pending_conversion() {
    #[derive(miniextendr_api::AltrepString)]
    #[altrep(manual, class = "ReentrantStringCache")]
    struct ReentrantStrings {
        active: Cell<Option<SEXP>>,
    }
    impl AltrepLen for ReentrantStrings {
        fn altrep_len(&self) -> usize {
            512
        }
    }
    impl AltStringData for ReentrantStrings {
        fn elt(&self, _: usize) -> Option<&str> {
            if let Some(x) = self.active.take() {
                // The caller holds x rooted. Replace the requested slot,
                // grow the table and collect the obsolete storage.
                x.set_string_elt(511, SEXP::na_string());
                for i in 0..24 {
                    x.set_string_elt(i, SEXP::blank_string());
                }
                unsafe { sys::R_gc() };
            }
            Some("old")
        }
    }
    r_test_utils::with_r_thread(|| unsafe {
        let owner = OwnedProtect::new(
            ReentrantStrings {
                active: Cell::new(None),
            }
            .into_sexp(),
        );
        let x = owner.get();
        ReentrantStrings::with_altrep_data(x, |provider| provider.active.set(Some(x)));
        assert_eq!(
            <ReentrantStrings as AltString>::elt(x, 511),
            SEXP::na_string()
        );
        assert!(altrep_values_written(x));
        assert!(materialized_altrep_data2(x).is_none());
        assert_eq!(x.string_elt(511), SEXP::na_string());
        assert_eq!(x.string_elt(23), SEXP::blank_string());
        assert_eq!(x.string_elt_str(24), Some("old"));
    });
}

#[test]
fn a_returned_element_stays_reachable_from_the_vector() {
    r_test_utils::with_r_thread(|| {
        // A string no other R object holds.
        let expected = format!("only-here-{}", std::process::id());
        let x = lazy(vec![Some(expected.clone())]);
        let elt = <LazyStrings as AltString>::elt(x.get(), 0);
        let cache = unsafe { materialized_altrep_data2(x.get()) }.unwrap();
        assert_eq!(cache.string_elt(0), elt);
        unsafe { miniextendr_api::sys::R_gc() };
        assert_eq!(<LazyStrings as AltString>::elt(x.get(), 0), elt);
        assert_eq!(cache.string_elt_str(0), Some(expected.as_str()));
    });
}

#[test]
fn string_replacement_preserves_na_and_serializes_current_values() {
    r_test_utils::with_r_thread(|| {
        type Data = Vec<Option<String>>;
        let x = unsafe {
            OwnedProtect::new(
                miniextendr_api::Altrep(vec![
                    Some("before".to_owned()),
                    None,
                    Some("unchanged".to_owned()),
                ])
                .into_sexp(),
            )
        };
        // R's default ALTSTRING setter errors; the bridge must register its setter.
        const {
            assert!(<Data as AltString>::HAS_SET_ELT);
        }
        <Data as AltString>::set_elt(x.get(), 0, SEXP::na_string());
        assert_eq!(<Data as AltString>::elt(x.get(), 0), SEXP::na_string());

        let replacement = unsafe { OwnedProtect::new(SEXP::charsxp("after")) };
        <Data as AltString>::set_elt(x.get(), 1, replacement.get());
        let expected = vec![None, Some("after".to_owned()), Some("unchanged".to_owned())];
        assert_eq!(
            Vec::<Option<String>>::try_from_sexp(x.get()).unwrap(),
            expected
        );
        assert_eq!(<Data as AltString>::no_na(x.get()), 0);

        let restored = crate::roundtrip(&x);
        assert!(!restored.get().is_altrep());
        assert_eq!(
            Vec::<Option<String>>::try_from_sexp(restored.get()).unwrap(),
            expected
        );
    });
}

#[test]
fn reads_keep_the_rust_answers_until_a_write() {
    r_test_utils::with_r_thread(|| {
        type Data = Vec<Option<String>>;
        let x = unsafe {
            OwnedProtect::new(
                miniextendr_api::Altrep(vec![Some("a".to_owned()), Some("b".to_owned())])
                    .into_sexp(),
            )
        };

        // Reads fill the cache, but its values are still the Rust data's.
        let _ = <Data as AltString>::elt(x.get(), 0);
        let _ = <Data as AltVec>::dataptr(x.get(), false);
        assert!(unsafe { materialized_altrep_data2(x.get()) }.is_some());
        assert!(!unsafe { altrep_values_written(x.get()) });
        assert_eq!(<Data as AltString>::no_na(x.get()), 1);

        // A writable Dataptr hands R a pointer it may store through.
        let _ = <Data as AltVec>::dataptr(x.get(), true);
        assert!(unsafe { altrep_values_written(x.get()) });
        assert_eq!(<Data as AltString>::no_na(x.get()), 0);
    });
}

#[derive(miniextendr_api::AltrepString)]
#[altrep(manual, subset, class = "StringSubsetAudit")]
pub struct SubsetStrings {
    values: Vec<String>,
    subsets: Cell<usize>,
}

impl AltrepLen for SubsetStrings {
    fn altrep_len(&self) -> usize {
        self.values.len()
    }
}

impl AltStringData for SubsetStrings {
    fn elt(&self, i: usize) -> Option<&str> {
        Some(&self.values[i])
    }
}

impl AltrepExtractSubset for SubsetStrings {
    fn extract_subset(&self, indices: &[i32]) -> Option<SEXP> {
        self.subsets.set(self.subsets.get() + 1);
        let picked: Vec<String> = indices
            .iter()
            .map(|&i| self.values[usize::try_from(i - 1).unwrap()].clone())
            .collect();
        Some(picked.into_sexp())
    }
}

fn subset_strings(values: &[&str]) -> OwnedProtect {
    unsafe {
        OwnedProtect::new(
            SubsetStrings {
                values: values.iter().map(|&v| v.to_owned()).collect(),
                subsets: Cell::new(0),
            }
            .into_sexp(),
        )
    }
}

fn subset(x: SEXP, indices: Vec<i32>) -> Vec<String> {
    use miniextendr_api::expression::RCall;
    let indices = unsafe { OwnedProtect::new(indices.into_sexp()) };
    let result = unsafe {
        OwnedProtect::new(
            RCall::new("[")
                .arg(x)
                .arg(indices.get())
                .eval_base()
                .unwrap(),
        )
    };
    Vec::<String>::try_from_sexp(result.get()).unwrap()
}

#[test]
fn a_read_only_vector_keeps_its_own_subset() {
    r_test_utils::with_r_thread(|| {
        let x = subset_strings(&["a", "b"]);
        // A read fills the cache; the Rust data is still current.
        let _ = <SubsetStrings as AltString>::elt(x.get(), 0);
        assert!(unsafe { materialized_altrep_data2(x.get()) }.is_some());

        assert_eq!(subset(x.get(), vec![2, 1]), ["b", "a"]);
        assert_eq!(
            unsafe { SubsetStrings::with_altrep_data(x.get(), |data| data.subsets.get()) },
            1
        );
    });
}

#[test]
fn a_subset_after_a_write_reads_the_written_value() {
    r_test_utils::with_r_thread(|| {
        let x = subset_strings(&["a", "b"]);
        let replacement = unsafe { OwnedProtect::new(SEXP::charsxp("z")) };
        <SubsetStrings as AltString>::set_elt(x.get(), 0, replacement.get());

        // The class's own subset would read the stale Rust value; R subsets.
        assert_eq!(subset(x.get(), vec![1, 2]), ["z", "b"]);
        assert_eq!(
            unsafe { SubsetStrings::with_altrep_data(x.get(), |data| data.subsets.get()) },
            0
        );
    });
}
