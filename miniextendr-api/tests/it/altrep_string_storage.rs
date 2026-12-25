//! String ALTREPs cache each element in data2, and NA there is a value, not a miss.
use crate::r_test_utils;

use std::cell::Cell;

use miniextendr_api::altrep_data::{
    AltStringData, AltrepExtract, AltrepExtractSubset, AltrepLen, altrep_values_written,
    materialized_altrep_data2,
};
use miniextendr_api::altrep_traits::{AltString, AltVec};
use miniextendr_api::{IntoR, OwnedProtect, SEXP, SexpExt, TryFromSexp};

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
        assert_eq!(<LazyStrings as AltVec>::dataptr(x.get(), false), pointer);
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
