//! String ALTREPs cache each element in data2, and NA there is a value, not a miss.
use crate::r_test_utils;

use std::cell::Cell;

use miniextendr_api::altrep_data::{
    AltStringData, AltrepExtract, AltrepExtractSubset, AltrepLen, altrep_values_written,
    materialized_altrep_data2,
};
use miniextendr_api::altrep_traits::{AltString, AltVec};
use miniextendr_api::{IntoR, OwnedProtect, SEXP, SexpExt, TryFromSexp, sys};

#[derive(Clone, miniextendr_api::AltrepString)]
#[altrep(manual, duplicate = "clone", class = "StringStorageAudit")]
pub struct LazyStrings {
    len: usize,
    values: Vec<Option<String>>,
    calls: Cell<usize>,
    fail_at: Cell<Option<usize>>,
}

impl AltrepLen for LazyStrings {
    fn altrep_len(&self) -> usize {
        self.len
    }
}

impl AltStringData for LazyStrings {
    fn elt(&self, i: usize) -> Option<&str> {
        self.calls.set(self.calls.get() + 1);
        assert_ne!(self.fail_at.get(), Some(i), "fixture conversion failure");
        self.values[i % self.values.len()].as_deref()
    }
}

fn lazy(values: Vec<Option<String>>) -> OwnedProtect {
    unsafe {
        OwnedProtect::new(
            LazyStrings {
                len: values.len(),
                values,
                calls: Cell::new(0),
                fail_at: Cell::new(None),
            }
            .into_sexp(),
        )
    }
}

#[test]
fn sparse_strings_preserve_cached_positions_through_clone_and_promotion() {
    r_test_utils::with_r_thread(|| unsafe {
        let len = 512 * 512 + 3;
        let x = OwnedProtect::new(
            LazyStrings {
                len,
                values: vec![Some("left".into()), None, Some("right".into())],
                calls: Cell::new(0),
                fail_at: Cell::new(None),
            }
            .into_sexp(),
        );
        let positions = [0, 511, 512, 262143, 262144, 262146];
        let expected = positions.map(|i| x.get().string_elt(i));
        assert_eq!(expected[1], SEXP::na_string());
        assert!(materialized_altrep_data2(x.get()).is_none());
        assert!(!altrep_values_written(x.get()));
        let y = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
        miniextendr_api::sys::R_gc();
        assert_ne!(x.get().altrep_data2_raw(), y.get().altrep_data2_raw());
        assert_eq!(positions.map(|i| y.get().string_elt(i)), expected);
        assert_eq!(
            LazyStrings::with_altrep_data(y.get(), |d| d.calls.get()),
            positions.len()
        );
        y.get().set_string_elt(512, SEXP::na_string());
        assert!(altrep_values_written(y.get()));
        assert!(!altrep_values_written(x.get()));
        assert_eq!(x.get().string_elt(512), expected[2]);
        assert_eq!(y.get().string_elt(512), SEXP::na_string());
        assert_eq!(y.get().string_elt(262146), expected[5]);
        assert!(materialized_altrep_data2(y.get()).is_none());
        assert_eq!(
            LazyStrings::with_altrep_data(y.get(), |d| d.calls.get()),
            positions.len()
        );
        assert!(!miniextendr_api::sys::DATAPTR_RO(x.get()).is_null());
        assert_eq!(positions.map(|i| x.get().string_elt(i)), expected);
        assert_eq!(
            LazyStrings::with_altrep_data(x.get(), |d| d.calls.get()),
            len
        );
    });
}

#[cfg(target_pointer_width = "64")]
#[test]
fn sparse_strings_keep_long_offsets_and_do_not_allocate_the_prefix() {
    r_test_utils::with_r_thread(|| unsafe {
        let len = (1usize << 40) + 2;
        let x = OwnedProtect::new(
            LazyStrings {
                len,
                values: vec![Some("even".into()), None],
                calls: Cell::new(0),
                fail_at: Cell::new(None),
            }
            .into_sexp(),
        );
        for i in [1isize << 40, 1 << 31, 0] {
            assert_eq!(x.get().string_elt_str(i), Some("even"));
            assert_eq!(x.get().string_elt(i + 1), SEXP::na_string());
        }
        assert_eq!(LazyStrings::with_altrep_data(x.get(), |d| d.calls.get()), 6);
        assert!(x.get().altrep_data2_raw().xlength() <= 512);
        let copy = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
        assert!(copy.get().is_altrep());
        assert_eq!(copy.get().string_elt_str(1 << 40), Some("even"));
        copy.get().set_string_elt(1 << 40, SEXP::na_string());
        assert!(altrep_values_written(copy.get()));
        assert!(materialized_altrep_data2(copy.get()).is_none());
        assert_eq!(copy.get().string_elt(1 << 40), SEXP::na_string());
        assert_eq!(x.get().string_elt_str(1 << 40), Some("even"));
        assert_eq!(
            LazyStrings::with_altrep_data(copy.get(), |d| d.calls.get()),
            6
        );
    });
}

#[test]
fn sparse_string_edits_survive_duplicate_serialization_and_pointer_promotion() {
    type Data = std::rc::Rc<[String]>;
    r_test_utils::with_r_thread(|| unsafe {
        let values = Data::from((0..1025).map(|i| i.to_string()).collect::<Vec<_>>());
        let x = OwnedProtect::new(miniextendr_api::Altrep(values).into_sexp());
        x.get().set_string_elt(512, SEXP::na_string());
        assert_eq!(<Data as AltString>::no_na(x.get()), 0);
        assert!(materialized_altrep_data2(x.get()).is_none());
        let y = OwnedProtect::new(miniextendr_api::sys::Rf_duplicate(x.get()));
        assert!(y.get().is_altrep());
        assert!(altrep_values_written(y.get()));
        assert!(materialized_altrep_data2(y.get()).is_none());
        y.get().set_string_elt(1024, SEXP::na_string());
        let restored = crate::roundtrip(&y);
        assert_eq!(restored.get().string_elt(512), SEXP::na_string());
        assert_eq!(restored.get().string_elt(1024), SEXP::na_string());
        assert_eq!(restored.get().string_elt_str(511), Some("511"));
        let ptr = miniextendr_api::sys::DATAPTR_RO(x.get());
        assert!(!ptr.is_null());
        assert!(altrep_values_written(x.get()));
        assert_eq!(x.get().string_elt(512), SEXP::na_string());
        assert_eq!(x.get().string_elt_str(1024), Some("1024"));
        assert_eq!(<Data as AltString>::no_na(x.get()), 0);
    });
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

#[test]
fn frame_admission_and_positional_reads_skip_lazy_names() {
    use miniextendr_api::{DataFrame, NamedListBuilder, RVector};
    r_test_utils::with_r_thread(|| unsafe {
        let mut columns = NamedListBuilder::new();
        columns.push("first", vec![1_i32]);
        columns.push("second", vec![2_i32]);
        let frame = columns.into_data_frame().unwrap();
        let names = lazy(vec![Some("x".into()), Some("x".into())]);
        frame.as_sexp().set_names(names.get());
        assert_eq!(frame.as_sexp().get_names(), names.get());
        let calls = || LazyStrings::with_altrep_data(names.get(), |data| data.calls.get());
        let df = DataFrame::from_sexp(frame.as_sexp()).unwrap();
        assert_eq!(calls(), 0);
        assert_eq!(df.column_index::<i32>(1).unwrap(), Some(2));
        assert_eq!(df.column_index::<i32>(usize::MAX).unwrap(), None);
        assert!(df.column_index::<String>(1).is_err());
        assert!(!df.contains_column(""));
        assert_eq!(calls(), 0);
        // If a lookup scans past the first match, the second name fails.
        LazyStrings::with_altrep_data(names.get(), |data| data.fail_at.set(Some(1)));
        assert!(df.contains_column("x"));
        assert_eq!(df.column_raw("x"), Some(frame.as_sexp().vector_elt(0)));
        assert_eq!(df.column::<i32>("x").unwrap(), Some(1));
        assert!(df.column::<RVector<String>>("x").is_err());
        assert_eq!(calls(), 1);
        LazyStrings::with_altrep_data(names.get(), |data| data.fail_at.set(None));
        assert_eq!(df.column::<String>("absent").unwrap(), None);
        assert_eq!(calls(), 2);
    });
}

#[test]
fn string_iterator_saves_a_stable_prefix_and_restores_owned_text() {
    use miniextendr_api::altrep_data::{AltrepSerialize, IterStringData};
    use miniextendr_api::expression::r_eval_str_global;
    type Restored = IterStringData<std::iter::Empty<String>>;
    r_test_utils::with_r_thread(|| unsafe {
        for n in [0, 1, 2, 3, 7, 8, 9, 511, 512, 513] {
            let data = IterStringData::from_exact_iter((0..n).map(|i| format!("π{i}")));
            let first = data.elt(0);
            let saved = OwnedProtect::new(data.serialized_state());
            assert_eq!(saved.get().len(), n);
            assert_eq!(first, (n != 0).then_some("π0"));
            let restored = Restored::unserialize(saved.get()).unwrap();
            drop(saved);
            miniextendr_api::sys::R_gc();
            let again = OwnedProtect::new(restored.serialized_state());
            for i in 0..n {
                assert_eq!(data.elt(i), restored.elt(i));
                assert_eq!(
                    again.get().string_elt(isize::try_from(i).unwrap()),
                    SEXP::charsxp(data.elt(i).unwrap())
                );
            }
        }
        let short = IterStringData::from_iter(std::iter::once("ok".to_owned()), usize::MAX);
        assert_eq!(short.serialized_state(), SEXP::null());
        assert_eq!(short.elt(0), Some("ok"));
        let na = OwnedProtect::new(vec![None, Some("text")].into_sexp());
        assert_eq!(Restored::unserialize(na.get()).unwrap().elt(0), Some(""));
        assert!(Restored::unserialize(SEXP::nil()).is_none());
        let bytes = OwnedProtect::new(
            r_eval_str_global(
                r#"local({x <- rawToChar(as.raw(255)); Encoding(x) <- 'bytes'; c('ok', x)})"#,
            )
            .unwrap(),
        );
        assert!(Restored::unserialize(bytes.get()).is_none());
    });
}
