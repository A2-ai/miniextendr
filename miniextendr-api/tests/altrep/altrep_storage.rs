//! Storage consistency across direct and materialized ALTREP buffers.
use crate::r_test_utils;

use miniextendr_api::altrep_traits::{
    AltComplex, AltInteger, AltLogical, AltRaw, AltReal, AltVec, Altrep, UNKNOWN_SORTEDNESS,
};
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::{IntoR, IntoRAltrep, Rcomplex};

#[test]
fn double_sums_match_the_host_r_accumulator() {
    use miniextendr_api::{SexpExt, altrep_traits::NA_REAL, expression::RCall};
    r_test_utils::with_r_thread(|| unsafe {
        for values in [
            vec![1e16, 1.0, -1e16],
            vec![f64::MAX, f64::MAX, -f64::MAX],
            vec![1.0, NA_REAL, 3.0],
            vec![1.0, f64::from_bits(0x7ff8_0000_0000_07a2), 3.0],
            vec![1.0, f64::NAN, 3.0],
            vec![NA_REAL, f64::NAN],
            vec![f64::NAN, NA_REAL],
        ] {
            let plain = OwnedProtect::new(values.as_slice().into_sexp());
            let lazy = OwnedProtect::new(values.into_sexp_altrep());
            for na_rm in [false, true] {
                let flag = OwnedProtect::new(na_rm.into_sexp());
                let sum = |x| {
                    OwnedProtect::new(
                        RCall::new("sum")
                            .arg(x)
                            .named_arg("na.rm", flag.get())
                            .eval_base()
                            .unwrap(),
                    )
                };
                let expected = sum(plain.get());
                assert!(sum(lazy.get()).get().is_identical(expected.get()));
            }
        }
    });
}

#[test]
fn integer_sums_at_the_na_sentinel_match_base_r() {
    use miniextendr_api::{SexpExt, expression::RCall};

    r_test_utils::with_r_thread(|| unsafe {
        let class = miniextendr_api::altrep::generic_altrep_class::<&'static [i32]>(|| {
            "StorageAuditStaticInts".into()
        });
        for pair in [
            &[-i32::MAX, 0][..],
            &[-i32::MAX, -1],
            &[-i32::MAX, -2],
            &[i32::MAX, 1],
            &[i32::MIN, 2],
        ] {
            let plain = OwnedProtect::new(pair.into_sexp());
            let owned = OwnedProtect::new(pair.to_vec().into_sexp_altrep());
            let storage = miniextendr_api::ExternalPtr::new(pair);
            let data = OwnedProtect::new(storage.as_sexp());
            let borrowed =
                OwnedProtect::new(class.new_altrep(data.get(), miniextendr_api::SEXP::nil()));
            for na_rm in [false, true] {
                let flag = OwnedProtect::new(na_rm.into_sexp());
                let expected = OwnedProtect::new(
                    RCall::new("sum")
                        .arg(plain.get())
                        .named_arg("na.rm", flag.get())
                        .eval_base()
                        .unwrap(),
                );
                for input in [owned.get(), borrowed.get()] {
                    let actual = OwnedProtect::new(
                        RCall::new("sum")
                            .arg(input)
                            .named_arg("na.rm", flag.get())
                            .eval_base()
                            .unwrap(),
                    );
                    assert!(
                        actual.get().is_identical(expected.get()),
                        "{pair:?} na.rm={na_rm}: got {:?}, expected {:?}",
                        actual.get().type_of(),
                        expected.get().type_of()
                    );
                }
            }
        }
    });
}

#[test]
fn materialized_logical_writes_reach_elt() {
    r_test_utils::with_r_thread(|| {
        let x = unsafe { OwnedProtect::new(vec![true, false].into_sexp_altrep()) };
        let ptr = <Vec<bool> as AltVec>::dataptr(x.get(), true).cast::<i32>();
        unsafe { *ptr = 0 };
        assert_eq!(<Vec<bool> as AltLogical>::elt(x.get(), 0), 0);
    });
}

#[test]
fn materialized_logical_writes_reach_region() {
    r_test_utils::with_r_thread(|| {
        let x = unsafe { OwnedProtect::new(vec![true, false].into_sexp_altrep()) };
        let ptr = <Vec<bool> as AltVec>::dataptr(x.get(), true).cast::<i32>();
        unsafe { *ptr = 0 };
        let mut out = [-1; 2];
        assert_eq!(
            <Vec<bool> as AltLogical>::get_region(x.get(), 0, 2, &mut out),
            2
        );
        assert_eq!(out, [0, 0]);
    });
}

#[test]
fn materialized_serialization_uses_r_fallback() {
    r_test_utils::with_r_thread(|| {
        let x = unsafe { OwnedProtect::new(vec![true, false].into_sexp_altrep()) };
        let ptr = <Vec<bool> as AltVec>::dataptr(x.get(), true).cast::<i32>();
        unsafe { *ptr = 0 };
        use miniextendr_api::{SexpExt, TryFromSexp};
        let restored = crate::roundtrip(&x);
        assert!(!restored.get().is_altrep());
        assert_eq!(
            Vec::<bool>::try_from_sexp(restored.get()).unwrap(),
            [false, false]
        );
    });
}

#[derive(miniextendr_api::AltrepRaw)]
#[altrep(manual, class = "StorageAuditRaw")]
pub struct MaterializingRaw(Vec<u8>);

impl miniextendr_api::altrep_data::AltrepLen for MaterializingRaw {
    fn altrep_len(&self) -> usize {
        self.0.len()
    }
}

impl miniextendr_api::altrep_data::AltRawData for MaterializingRaw {
    fn elt(&self, i: usize) -> u8 {
        self.0[i]
    }
}

#[derive(miniextendr_api::AltrepComplex)]
#[altrep(manual, class = "StorageAuditComplex")]
pub struct MaterializingComplex(Vec<Rcomplex>);

impl miniextendr_api::altrep_data::AltrepLen for MaterializingComplex {
    fn altrep_len(&self) -> usize {
        self.0.len()
    }
}

impl miniextendr_api::altrep_data::AltComplexData for MaterializingComplex {
    fn elt(&self, i: usize) -> Rcomplex {
        self.0[i]
    }
}

#[test]
fn every_atomic_family_reads_its_materialized_buffer() {
    r_test_utils::with_r_thread(|| {
        macro_rules! check {
            ($ty:ty, $family:ident, $elem:ty, $source:expr, $replacement:expr) => {{
                let x = unsafe { OwnedProtect::new($source) };
                assert!(<$ty as AltVec>::dataptr_or_null(x.get()).is_null());
                let read = <$ty as AltVec>::dataptr(x.get(), false);
                assert!(!unsafe { miniextendr_api::altrep_data::altrep_values_written(x.get()) });
                let ptr = <$ty as AltVec>::dataptr(x.get(), true).cast::<$elem>();
                assert_eq!(ptr.cast(), read);
                assert!(unsafe { miniextendr_api::altrep_data::altrep_values_written(x.get()) });
                unsafe { *ptr = $replacement };
                assert_eq!(<$ty as $family>::elt(x.get(), 0), $replacement);
                let mut out = [$replacement; 2];
                assert_eq!(<$ty as $family>::get_region(x.get(), 0, 20, &mut out), 2);
                assert_eq!(out[0], $replacement);
                assert_eq!(<$ty as $family>::get_region(x.get(), 20, 2, &mut out), 0);
                assert_eq!(<$ty as AltVec>::dataptr_or_null(x.get()), ptr.cast());
                assert_eq!(<$ty as AltVec>::dataptr(x.get(), true), ptr.cast());
            }};
        }
        check!(
            std::ops::Range<i32>,
            AltInteger,
            i32,
            (1i32..4).into_sexp_altrep(),
            91
        );
        check!(
            std::ops::Range<f64>,
            AltReal,
            f64,
            (1.0..4.0).into_sexp_altrep(),
            9.5
        );
        check!(
            Vec<bool>,
            AltLogical,
            i32,
            vec![true, false].into_sexp_altrep(),
            i32::MIN
        );
        check!(
            MaterializingRaw,
            AltRaw,
            u8,
            MaterializingRaw(vec![1, 2]).into_sexp(),
            255
        );
        check!(
            MaterializingComplex,
            AltComplex,
            Rcomplex,
            MaterializingComplex(vec![Rcomplex { r: 1.0, i: 2.0 }; 2]).into_sexp(),
            Rcomplex { r: 9.0, i: -3.0 }
        );
    });
}

#[test]
fn read_only_range_cache_preserves_compact_state_and_summaries() {
    use miniextendr_api::{SexpExt, TryFromSexp, altrep_data::altrep_values_written};
    type Range = std::ops::Range<i32>;

    r_test_utils::with_r_thread(|| unsafe {
        let x = OwnedProtect::new((1i32..101).into_sexp_altrep());
        let ptr = miniextendr_api::sys::DATAPTR_RO(x.get());
        assert_eq!(<Range as AltVec>::dataptr_or_null(x.get()), ptr);
        assert!(!altrep_values_written(x.get()));
        let state = <Range as Altrep>::serialized_state(x.get());
        assert!(!state.is_null_ptr());
        let state = OwnedProtect::new(state);
        assert_eq!(Vec::<i32>::try_from_sexp(state.get()).unwrap(), [1, 101]);
        let total = OwnedProtect::new(<Range as AltInteger>::sum(x.get(), false));
        assert_eq!(total.get().integer_elt(0), 5050);
        assert_ne!(
            <Range as AltInteger>::is_sorted(x.get()),
            UNKNOWN_SORTEDNESS
        );
        assert_eq!(<Range as AltInteger>::no_na(x.get()), 1);

        let writable = <Range as AltVec>::dataptr(x.get(), true);
        assert_eq!(writable.cast_const(), ptr);
        assert!(altrep_values_written(x.get()));
        assert!(<Range as Altrep>::serialized_state(x.get()).is_null_ptr());
        assert!(<Range as AltInteger>::sum(x.get(), false).is_null_ptr());
        assert_eq!(miniextendr_api::sys::DATAPTR_RO(x.get()), ptr);
        assert!(altrep_values_written(x.get()));
    });
}

#[test]
fn materialized_metadata_requests_r_fallback() {
    r_test_utils::with_r_thread(|| {
        let x = unsafe { OwnedProtect::new((1i32..4).into_sexp_altrep()) };
        assert_ne!(
            <std::ops::Range<i32> as AltInteger>::is_sorted(x.get()),
            UNKNOWN_SORTEDNESS
        );
        let ptr = <std::ops::Range<i32> as AltVec>::dataptr(x.get(), true).cast::<i32>();
        unsafe { *ptr = i32::MIN };
        assert_eq!(
            <std::ops::Range<i32> as AltInteger>::is_sorted(x.get()),
            UNKNOWN_SORTEDNESS
        );
        assert_eq!(<std::ops::Range<i32> as AltInteger>::no_na(x.get()), 0);
        assert!(<std::ops::Range<i32> as AltInteger>::sum(x.get(), false).is_null_ptr());
        assert!(<std::ops::Range<i32> as AltInteger>::min(x.get(), false).is_null_ptr());
        assert!(<std::ops::Range<i32> as AltInteger>::max(x.get(), false).is_null_ptr());
    });
}

#[test]
fn vec_callbacks_follow_replaced_allocation() {
    r_test_utils::with_r_thread(|| {
        let x = unsafe { OwnedProtect::new(vec![10i32, 20].into_sexp_altrep()) };
        let old_ptr = <Vec<i32> as AltVec>::dataptr_or_null(x.get());
        // Allocate the replacement while the original allocation is still live,
        // forcing a different address. No old pointer is dereferenced afterwards.
        let replacement = vec![30i32, 40, 50, 60];
        unsafe {
            <Vec<i32> as miniextendr_api::altrep_data::AltrepExtract>::with_altrep_data_mut(
                x.get(),
                |data| *data = replacement,
            );
        }
        let current_ptr = <Vec<i32> as AltVec>::dataptr_or_null(x.get());
        assert_ne!(old_ptr, current_ptr);
        assert_eq!(<Vec<i32> as Altrep>::length(x.get()), 4);
        assert_eq!(<Vec<i32> as AltInteger>::elt(x.get(), 3), 60);
        // A caller already holding old_ptr must reacquire it. Callback dispatch
        // follows the current Vec, but cannot repair an escaped C pointer.
    });
}

#[test]
fn materialized_length_tracks_the_r_buffer() {
    r_test_utils::with_r_thread(|| {
        let x = unsafe { OwnedProtect::new(vec![true, false].into_sexp_altrep()) };
        <Vec<bool> as AltVec>::dataptr(x.get(), false);
        unsafe {
            <Vec<bool> as miniextendr_api::altrep_data::AltrepExtract>::with_altrep_data_mut(
                x.get(),
                |data| data.push(true),
            );
        }
        assert_eq!(<Vec<bool> as Altrep>::length(x.get()), 2);
    });
}

#[test]
fn integer_range_sort_keeps_missing_values_at_the_requested_end() {
    use miniextendr_api::{SexpExt, expression::RCall};

    r_test_utils::with_r_thread(|| unsafe {
        let start = i64::from(i32::MIN);
        let x = OwnedProtect::new((start..start + 3).into_sexp_altrep());
        let ordinary = OwnedProtect::new(vec![i32::MIN, i32::MIN + 1, i32::MIN + 2].into_sexp());
        for na_last in [true, false] {
            let flag = OwnedProtect::new(na_last.into_sexp());
            let sort = |input| {
                OwnedProtect::new(
                    RCall::new("sort")
                        .arg(input)
                        .named_arg("na.last", flag.get())
                        .eval_base()
                        .unwrap(),
                )
            };
            let expected = sort(ordinary.get());
            let actual = sort(x.get());
            assert!(
                actual.get().is_identical(expected.get()),
                "na.last={na_last}"
            );
        }
    });
}

#[test]
fn wide_integer_range_summaries_match_r_values_types_and_warnings() {
    use miniextendr_api::{
        TryFromSexp,
        expression::{r_eval_str, r_eval_str_global},
        sys,
    };
    r_test_utils::with_r_thread(|| unsafe {
        let env = OwnedProtect::new(r_eval_str_global("new.env()").unwrap());
        let lo = i64::from(i32::MIN);
        let hi = i64::from(i32::MAX);
        for range in [
            lo - 2..lo + 4,
            hi - 3..hi + 4,
            lo - 3..lo + 1,
            hi + 1..hi + 4,
            lo..lo,
            0..5,
            hi..hi + 2,
        ] {
            let ordinary = OwnedProtect::new(
                range
                    .clone()
                    .map(|n| i32::try_from(n).unwrap_or(i32::MIN))
                    .collect::<Vec<_>>()
                    .into_sexp(),
            );
            let lazy = OwnedProtect::new(range.clone().into_sexp_altrep());
            sys::Rf_defineVar(sys::Rf_install(c"x".as_ptr()), lazy.get(), env.get());
            sys::Rf_defineVar(sys::Rf_install(c"y".as_ptr()), ordinary.get(), env.get());
            let equal = OwnedProtect::new(
                r_eval_str(
                    r#"
                summarize <- function(z) {
                    warnings <- character()
                    result <- withCallingHandlers(
                        list(sum(z), min(z), max(z), sum(z, na.rm=TRUE),
                             min(z, na.rm=TRUE), max(z, na.rm=TRUE)),
                        warning = function(w) {
                            warnings <<- c(warnings, conditionMessage(w))
                            invokeRestart("muffleWarning")
                        })
                    list(result, warnings)
                }
                identical(summarize(x), summarize(y))
            "#,
                    env.get(),
                )
                .unwrap(),
            );
            assert!(bool::try_from_sexp(equal.get()).unwrap(), "{range:?}");
            assert!(sys::DATAPTR_OR_NULL(lazy.get()).is_null());
        }
    });
}

#[test]
fn real_range_sums_use_the_same_slots_and_accumulator_as_r() {
    use miniextendr_api::{AltRealData, AltrepLen, SexpExt, expression::RCall, sys};
    r_test_utils::with_r_thread(|| unsafe {
        let boundary = 2.0_f64.powi(53);
        for range in [
            -1.0 + f64::EPSILON / 2.0..2.0,
            0.1..7.1,
            -1.1..1023.9,
            boundary - 8.0..boundary + 8.0,
            boundary..boundary + 1024.0,
            -500.0..501.0,
        ] {
            let values: Vec<_> = (0..range.altrep_len()).map(|i| range.elt(i)).collect();
            let plain = OwnedProtect::new(values.as_slice().into_sexp());
            let lazy = OwnedProtect::new(range.clone().into_sexp_altrep());
            let sum = |x| OwnedProtect::new(RCall::new("sum").arg(x).eval_base().unwrap());
            let expected = sum(plain.get());
            assert!(
                sum(lazy.get()).get().is_identical(expected.get()),
                "{range:?}"
            );
            assert!(sys::DATAPTR_OR_NULL(lazy.get()).is_null());
        }
    });
}

#[test]
fn compact_ranges_round_trip_in_all_r_serialization_modes() {
    use miniextendr_api::{
        TryFromSexp,
        expression::{r_eval_str, r_eval_str_global},
        sys,
    };
    r_test_utils::with_r_thread(|| unsafe {
        let env = OwnedProtect::new(r_eval_str_global("new.env()").unwrap());
        let sources: [fn() -> miniextendr_api::SEXP; 4] = [
            || (-7i64..-2).into_sexp_altrep(),
            || (-3i64..4).into_sexp_altrep(),
            || (0.12345678901234567f64..4.0).into_sexp_altrep(),
            || (i32::MIN..i32::MIN + 4).into_sexp_altrep(),
        ];
        for create in sources {
            let source = OwnedProtect::new(create());
            sys::Rf_defineVar(sys::Rf_install(c"x".as_ptr()), source.get(), env.get());
            for mode in ["FALSE", "TRUE", "NA"] {
                let code = format!("unserialize(serialize(x, NULL, ascii={mode}, version=3))");
                let y = OwnedProtect::new(r_eval_str(&code, env.get()).unwrap());
                assert!(sys::DATAPTR_OR_NULL(y.get()).is_null());
                sys::Rf_defineVar(sys::Rf_install(c"y".as_ptr()), y.get(), env.get());
                let equal = OwnedProtect::new(
                    r_eval_str("identical(x,y,num.eq=FALSE)", env.get()).unwrap(),
                );
                assert!(bool::try_from_sexp(equal.get()).unwrap(), "ascii={mode}");
            }
        }
    });
}

#[test]
fn wide_range_state_is_exact_little_endian_and_fixed_length() {
    use miniextendr_api::{TryFromSexp, altrep_data::AltrepSerialize};
    use std::ops::Range;
    r_test_utils::with_r_thread(|| unsafe {
        let start = (1_i64 << 53) + 1;
        let wide = start..start + 2;
        let state = OwnedProtect::new(AltrepSerialize::serialized_state(&wide));
        assert_eq!(
            <[u8; 16]>::try_from_sexp(state.get()).unwrap(),
            [1, 0, 0, 0, 0, 0, 32, 0, 3, 0, 0, 0, 0, 0, 32, 0]
        );
        assert_eq!(
            <Range<i64> as AltrepSerialize>::unserialize(state.get()),
            Some(wide)
        );
        let huge = OwnedProtect::new(AltrepSerialize::serialized_state(&(i64::MIN..i64::MAX)));
        assert!(<Range<i64> as AltrepSerialize>::unserialize(huge.get()).is_none());
        let huge = OwnedProtect::new(AltrepSerialize::serialized_state(&(0.0..f64::MAX)));
        assert!(<Range<f64> as AltrepSerialize>::unserialize(huge.get()).is_none());
        for len in [0, 15, 17] {
            let short = OwnedProtect::new(vec![0u8; len].into_sexp());
            assert!(<Range<i64> as AltrepSerialize>::unserialize(short.get()).is_none());
            assert!(<Range<f64> as AltrepSerialize>::unserialize(short.get()).is_none());
        }
    });
}

#[test]
fn range_duplicates_keep_endpoints_until_writable_access() {
    use miniextendr_api::{SexpExt, sys};
    r_test_utils::with_r_thread(|| unsafe {
        let sources: [fn() -> miniextendr_api::SEXP; 3] = [
            || (1i32..101).into_sexp_altrep(),
            || (1i64..101).into_sexp_altrep(),
            || (1.0..101.0).into_sexp_altrep(),
        ];
        for create in sources {
            for deep in [false, true] {
                let x = OwnedProtect::new(create());
                let duplicate = |v: miniextendr_api::SEXP| {
                    OwnedProtect::new(if deep {
                        v.duplicate()
                    } else {
                        v.shallow_duplicate()
                    })
                };
                let cold = duplicate(x.get());
                assert!(sys::DATAPTR_OR_NULL(x.get()).is_null());
                assert!(sys::DATAPTR_OR_NULL(cold.get()).is_null());
                let read = sys::DATAPTR_RO(x.get());
                let warm = duplicate(x.get());
                assert!(sys::DATAPTR_OR_NULL(warm.get()).is_null());
                assert_eq!(sys::DATAPTR_OR_NULL(x.get()), read);
                assert!(cold.get().is_identical(warm.get()));
                if x.get().type_of() == miniextendr_api::SEXPTYPE::REALSXP {
                    x.get().set_real_elt(0, 42.0);
                    let edited = duplicate(x.get());
                    x.get().set_real_elt(0, 99.0);
                    assert_eq!(edited.get().real_elt(0), 42.0);
                    assert_eq!(warm.get().real_elt(0), 1.0);
                } else {
                    x.get().set_integer_elt(0, 42);
                    let edited = duplicate(x.get());
                    x.get().set_integer_elt(0, 99);
                    assert_eq!(edited.get().integer_elt(0), 42);
                    assert_eq!(warm.get().integer_elt(0), 1);
                }
            }
        }
    });
}
