//! Borrowed strings must retain uncached ALTSTRING Elt results.
use crate::r_test_utils;

use miniextendr_api::altrep_traits::{AltString, AltVec, Altrep};
use miniextendr_api::{IntoR, ProtectScope, ProtectedStrVec, R_xlen_t, SEXP, StrVec, TryFromRoot};
use std::borrow::Cow;
use std::collections::{BTreeSet, HashSet};
use std::sync::atomic::{AtomicUsize, Ordering};

#[derive(miniextendr_api::AltrepString)]
#[altrep(manual, no_lowlevel, class = "TransientBorrowStrings")]
pub struct TransientStrings;

impl Altrep for TransientStrings {
    fn length(_: SEXP) -> R_xlen_t {
        1
    }
}
impl AltVec for TransientStrings {}
impl AltString for TransientStrings {
    fn elt(_: SEXP, _: R_xlen_t) -> SEXP {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let next = NEXT.fetch_add(1, Ordering::Relaxed);
        SEXP::charsxp(&format!("borrowed-{next:08}-{}", "x".repeat(300)))
    }
}
miniextendr_api::impl_inferbase_string!(TransientStrings);

fn churn() {
    unsafe { miniextendr_api::sys::R_gc() };
    // Reuse nodes of the same size as the uncached CHARSXP.
    for i in 0..20_000 {
        SEXP::charsxp(&format!("recycled-{i:08}-{}", "z".repeat(300)));
    }
}

#[test]
fn low_level_character_data2_is_not_a_cache() {
    use miniextendr_api::{OwnedProtect, SexpExt};

    r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new(TransientStrings.into_sexp());
        let metadata = OwnedProtect::new(vec!["first", "second"].into_sexp());
        x.get().set_altrep_data2(metadata.get());
        assert_eq!(x.get().xlength(), 1);
        let first = x.get().string_elt_str(0).unwrap().to_owned();
        assert!(first.starts_with("borrowed-"));
        assert_ne!(x.get().string_elt_str(0).unwrap(), first);
    });
}

#[test]
fn scalar_reference_optional_and_cow_survive_gc() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let root = scope.protect(TransientStrings.into_sexp());
        let plain = <&str>::try_from_root(root).unwrap();
        let plain_expected = plain.to_owned();
        let optional = Option::<&str>::try_from_root(root).unwrap().unwrap();
        let optional_expected = optional.to_owned();
        let cow = Cow::<str>::try_from_root(root).unwrap();
        let cow_expected = cow.to_string();
        let optional_cow = Option::<Cow<str>>::try_from_root(root).unwrap().unwrap();
        assert!(matches!(optional_cow, Cow::Borrowed(_)));
        let optional_cow_expected = optional_cow.to_string();
        churn();
        assert_eq!(plain, plain_expected);
        assert_eq!(optional, optional_expected);
        assert_eq!(cow, cow_expected);
        assert_eq!(optional_cow, optional_cow_expected);
    });
}

#[test]
fn rooted_view_retains_each_read_including_iterators() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let root = scope.protect(TransientStrings.into_sexp());
        let view = StrVec::try_from_root(root).unwrap();
        let first = view.get_str(0).unwrap();
        let expected_first = first.to_owned();
        let second = view.iter().next().unwrap().unwrap();
        let expected_second = second.to_owned();
        let third = view.iter_cow().next().unwrap().unwrap();
        let expected_third = third.to_string();
        // Different Elt calls must remain lazy, with distinct returned values.
        assert_ne!(expected_first, expected_second);
        churn();
        assert_eq!(first, expected_first);
        assert_eq!(second, expected_second);
        assert_eq!(third, expected_third);
    });
}

#[test]
fn owned_view_retains_children_without_a_protection_scope() {
    r_test_utils::with_r_thread(|| unsafe {
        let owner = ProtectedStrVec::new(TransientStrings.into_sexp());
        let first = owner.get_str(0).unwrap();
        let expected_first = first.to_owned();
        let second = owner.as_strvec().get_cow(0).unwrap();
        let expected_second = second.to_string();
        let third = owner.iter().next().unwrap().unwrap();
        let expected_third = third.to_owned();
        churn();
        assert_eq!(first, expected_first);
        assert_eq!(second, expected_second);
        assert_eq!(third, expected_third);
    });
}

#[test]
fn scalar_rooted_strings_keep_na_null_and_validation_semantics() {
    r_test_utils::with_r_thread(|| unsafe {
        let scope = ProtectScope::new();
        let missing = scope.protect(vec![None::<&str>].into_sexp());
        assert_eq!(<&str>::try_from_root(missing).unwrap(), "");
        assert_eq!(Option::<&str>::try_from_root(missing).unwrap(), None);
        assert_eq!(Cow::<str>::try_from_root(missing).unwrap(), "");
        let null = scope.protect(SEXP::nil());
        assert_eq!(Option::<&str>::try_from_root(null).unwrap(), None);
        assert!(<&str>::try_from_root(null).is_err());
        let empty = scope.protect("".into_sexp());
        assert_eq!(Option::<&str>::try_from_root(empty).unwrap(), Some(""));
        let wrong_length = scope.protect(vec!["one", "two"].into_sexp());
        let wrong_type = scope.protect(1_i32.into_sexp());
        for root in [wrong_length, wrong_type] {
            assert!(<&str>::try_from_root(root).is_err());
            assert!(Option::<&str>::try_from_root(root).is_err());
            assert!(Cow::<str>::try_from_root(root).is_err());
        }
    });
}

#[test]
fn rstring_owns_each_transient_element_independently() {
    use miniextendr_api::{OwnedProtect, RString, RVector, SexpExt, TryFromSexp};
    r_test_utils::with_r_thread(|| unsafe {
        let (first, second) = {
            let x = OwnedProtect::new(TransientStrings.into_sexp());
            let v = RVector::<RString>::try_from_sexp(x.get()).unwrap();
            let first = v.get(0).unwrap();
            let second = RString::try_from_sexp(x.get()).unwrap();
            assert_ne!(first, second);
            (first.clone(), second)
        };
        let expected = first.to_string();
        let borrowed: &str = &first;
        assert_eq!(borrowed.as_ptr(), first.as_charsxp().r_char().cast::<u8>());
        churn();
        assert_eq!(borrowed, expected);
        assert!(second.starts_with("borrowed-"));
        let ch = first.as_charsxp();
        let out: RVector<_> = [second, first].into_iter().filter(|_| true).collect();
        assert_eq!(out.as_sexp().string_elt(1), ch);
        assert_eq!(&*out.get(1).unwrap(), expected);
    });
}

#[test]
fn scoped_reads_keep_the_original_bytes_across_gc_and_replacement() {
    use miniextendr_api::{RString, RVector, SexpExt, TryFromSexp};
    r_test_utils::with_r_thread(|| {
        let source = RVector::<RString>::try_from_sexp(TransientStrings.into_sexp()).unwrap();
        source
            .try_for_each(|s| {
                let expected = s.to_owned();
                churn();
                assert_eq!(s, expected);
                Ok(())
            })
            .unwrap();
        let words = std::iter::once(format!("inspect-{}", "z".repeat(300))).collect::<RVector<_>>();
        let x = words.as_sexp();
        let ptr = x.string_elt(0).r_char();
        words
            .try_for_each(|s| {
                assert_eq!(s.as_ptr(), ptr.cast::<u8>());
                x.set_string_elt(0, SEXP::charsxp("replaced"));
                churn();
                assert_eq!(s, format!("inspect-{}", "z".repeat(300)));
                Ok(())
            })
            .unwrap();
        assert_eq!(words.get(0).unwrap(), "replaced");
    });
}

#[test]
fn indexed_string_failures_are_batched_for_borrowed_and_owned_reads() {
    use miniextendr_api::{RVector, SexpError, TryFromSexp};
    r_test_utils::with_r_thread(|| {
        let x = RVector::<String>::try_indexed_fn(5, |i| match i {
            1 | 3 => Err("unavailable"),
            _ => Ok(format!("value {i}")),
        })
        .unwrap();
        let scope = unsafe { ProtectScope::new() };
        let root = unsafe { scope.protect(x.as_sexp()) };
        for err in [
            Vec::<String>::try_from_sexp(root.get()).unwrap_err(),
            HashSet::<String>::try_from_sexp(root.get()).unwrap_err(),
            BTreeSet::<String>::try_from_sexp(root.get()).unwrap_err(),
            Vec::<Option<String>>::try_from_sexp(root.get()).unwrap_err(),
            Vec::<&str>::try_from_root(root).unwrap_err(),
            Vec::<Option<Cow<str>>>::try_from_root(root).unwrap_err(),
        ] {
            let SexpError::Elements { error, index } = err else {
                panic!("{err}")
            };
            assert_eq!(index, [2, 4]);
            assert_eq!(error.r_reason(false), "unavailable (elements 2, 4)");
        }
        assert_eq!(x.get(4).unwrap(), "value 4");
    });
}

#[test]
fn string_sets_match_vector_semantics_for_plain_and_indexed_inputs() {
    use miniextendr_api::{RVector, TryFromSexp};
    r_test_utils::with_r_thread(|| {
        let values = [Some("é"), None, Some(""), Some("東京"), Some("é")];
        let indexed = RVector::<Option<String>>::indexed_fn(values.len(), move |i| {
            values[i].map(str::to_owned)
        })
        .unwrap();
        let scope = unsafe { ProtectScope::new() };
        let plain = unsafe { scope.protect(values.to_vec().into_sexp()) };
        for input in [plain.get(), indexed.as_sexp()] {
            let strings = Vec::<String>::try_from_sexp(input).unwrap();
            assert_eq!(strings, ["é", "", "", "東京", "é"]);
            assert_eq!(
                HashSet::<String>::try_from_sexp(input).unwrap(),
                strings.iter().cloned().collect()
            );
            assert_eq!(
                BTreeSet::<String>::try_from_sexp(input).unwrap(),
                strings.into_iter().collect()
            );
        }
    });
}

/// R's own lazy text can't refuse one element, so it is read in blocks.
#[test]
fn deferred_text_is_read_across_blocks() {
    use miniextendr_api::expression::r_eval_str;
    use miniextendr_api::{AsNumericVec, OwnedProtect, SexpExt, TryFromSexp};
    r_test_utils::with_r_thread(|| unsafe {
        let global = miniextendr_api::sys::R_GlobalEnv;
        for n in [1, 2, 255, 256, 257, 1000] {
            let text = format!("as.character(c(NA, seq_len({})))", n - 1);
            let x = OwnedProtect::new(r_eval_str(&text, global).unwrap());
            assert!(x.get().is_altrep());
            let words = Vec::<Option<String>>::try_from_sexp(x.get()).unwrap();
            let numbers = AsNumericVec::try_from_sexp(x.get()).unwrap().0;
            assert_eq!((words.len(), numbers.len()), (n, n));
            for (i, (word, number)) in words.iter().zip(&numbers).enumerate() {
                let expected = (i > 0).then(|| i.to_string());
                assert_eq!(*word, expected);
                assert_eq!(*number, expected.map(|v| v.parse().unwrap()));
            }
        }
        let x = OwnedProtect::new(r_eval_str("as.character(c(0.5, 1:999))", global).unwrap());
        let err = miniextendr_api::AsIntegerVec::try_from_sexp(x.get()).unwrap_err();
        assert!(err.to_string().contains("\"0.5\" (element 1)"), "{err}");
    });
}

/// Repeats are skipped by pointer: more distinct strings than the table has
/// slots, runs and far repeats, and a refused string that repeats.
#[test]
fn string_sets_skip_repeats_and_report_every_refused_position() {
    use miniextendr_api::expression::r_eval_str;
    use miniextendr_api::{OwnedProtect, SexpError, TryFromSexp};
    r_test_utils::with_r_thread(|| unsafe {
        let eval =
            |code| OwnedProtect::new(r_eval_str(code, miniextendr_api::sys::R_GlobalEnv).unwrap());
        for code in [
            "sprintf('n%d', rep(1:1000, 3))",
            "rep(sprintf('n%d', 1:1000), each = 3)",
            "c('b', NA, 'a', 'b', NA, '', enc2utf8('\\u00e9'), iconv('\\u00e9', 'UTF-8', 'latin1'))",
        ] {
            let x = eval(code);
            let strings = Vec::<String>::try_from_sexp(x.get()).unwrap();
            let sorted: BTreeSet<String> = strings.iter().cloned().collect();
            assert_eq!(BTreeSet::<String>::try_from_sexp(x.get()).unwrap(), sorted);
            let hashed = HashSet::<String>::try_from_sexp(x.get()).unwrap();
            assert_eq!(hashed.into_iter().collect::<BTreeSet<_>>(), sorted);
        }
        let x = eval("rep(c('a', rawToChar(as.raw(255)), 'a', 'b'), 3)");
        let err = HashSet::<String>::try_from_sexp(x.get()).unwrap_err();
        let SexpError::Elements { index, .. } = err else {
            panic!("{err}")
        };
        assert_eq!(index, [2, 6, 10]);
    });
}
