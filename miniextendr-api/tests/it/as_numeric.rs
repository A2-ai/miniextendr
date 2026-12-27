//! `AsNumeric` / `AsNumericVec` against a real R runtime: every accepted input
//! type, `NA` of every type, factor labels (not codes), R's string parsing via
//! `R_strtod`, and the batched `non-numeric value(s)` error. Also the
//! `AsFromStr` / `AsFromStrVec` NA and quoting behaviour, and each marker's
//! `IntoR` value read back by its `TryFromSexp`.

use crate::r_test_utils;

use std::net::IpAddr;

use miniextendr_api::from_r::{SexpError, TryFromSexp};
use miniextendr_api::gc_protect::OwnedProtect;
use miniextendr_api::{
    AsFromStr, AsFromStrVec, AsNumeric, AsNumericVec, IntoR, SEXP, SEXPTYPE, SexpExt, r_str,
};

/// Evaluate `src` and convert the result right away (conversion allocates no
/// R memory, so the unprotected result stays valid).
fn vec_of(src: &str) -> Result<Vec<Option<f64>>, SexpError> {
    let sexp: SEXP = r_str!(src).expect("R source should evaluate");
    AsNumericVec::try_from_sexp(sexp).map(|v| v.0)
}

fn scalar_of(src: &str) -> Result<Option<f64>, SexpError> {
    let sexp: SEXP = r_str!(src).expect("R source should evaluate");
    AsNumeric::try_from_sexp(sexp).map(|v| v.0)
}

/// `value` to R and back, the way a trait's View hands an argument to the
/// implementing method: the R value's type, and the value read back from it.
fn round_trip<
    T: IntoR + TryFromSexp<Error = SexpError, Access: miniextendr_api::from_r::access::RawReadable>,
>(
    value: T,
) -> (SEXPTYPE, T) {
    let sexp = unsafe { OwnedProtect::new(value.into_sexp()) };
    let back = T::try_from_sexp(sexp.get()).expect("a marker reads its own R value back");
    (sexp.get().type_of(), back)
}

fn invalid_message(err: SexpError) -> String {
    match err {
        SexpError::Elements { error, .. } => error.r_reason(false),
        SexpError::InvalidValue(msg) => msg,
        other => panic!("expected InvalidValue, got {other:?}"),
    }
}

#[test]
fn as_numeric_suite() {
    r_test_utils::with_r_thread(|| {
        doubles_pass_through();
        integers_and_logicals_widen();
        character_parses_like_as_numeric();
        factors_read_their_labels();
        failures_are_batched();
        other_types_are_refused();
        scalar_checks_length();
        from_str_reports_na_and_quotes_values();
        markers_round_trip();
    });
}

fn doubles_pass_through() {
    let v = vec_of("c(1.5, NA, NaN, -Inf)").unwrap();
    assert_eq!(v[0], Some(1.5));
    assert_eq!(v[1], None);
    assert!(v[2].is_some_and(f64::is_nan), "plain NaN stays Some(NaN)");
    assert_eq!(v[3], Some(f64::NEG_INFINITY));
    // A computed NA has a different bit pattern from `NA_real_`; R still
    // reads it as NA, and so must the marker.
    assert_eq!(vec_of("c(1, NA) * 2").unwrap(), vec![Some(2.0), None]);
    assert_eq!(vec_of("double(0)").unwrap(), Vec::<Option<f64>>::new());
}

fn integers_and_logicals_widen() {
    assert_eq!(
        vec_of("c(1L, NA, -3L)").unwrap(),
        vec![Some(1.0), None, Some(-3.0)]
    );
    assert_eq!(
        vec_of("c(TRUE, NA, FALSE)").unwrap(),
        vec![Some(1.0), None, Some(0.0)]
    );
}

fn character_parses_like_as_numeric() {
    let v = vec_of(
        r#"c(" 1.5 ", "Inf", "-inf", "1e3", "0x1A", "0x1p3", "+3", "5.", "NA", " NA ", "", "   ", NA)"#,
    )
    .unwrap();
    assert_eq!(
        v,
        vec![
            Some(1.5),
            Some(f64::INFINITY),
            Some(f64::NEG_INFINITY),
            Some(1000.0),
            Some(26.0),
            Some(8.0),
            Some(3.0),
            Some(5.0),
            None,
            None,
            None,
            None,
            None,
        ]
    );
    let nan = vec_of(r#""NaN""#).unwrap();
    assert!(nan[0].is_some_and(f64::is_nan));
}

fn factors_read_their_labels() {
    assert_eq!(
        vec_of(r#"factor(c("10", "2", NA, "10"))"#).unwrap(),
        vec![Some(10.0), Some(2.0), None, Some(10.0)]
    );
    // A bad label is reported at every element that uses it.
    let msg = invalid_message(vec_of(r#"factor(c("1", "n/a", "n/a"))"#).unwrap_err());
    assert_eq!(msg, r#"non-numeric value(s): "n/a", "n/a" (elements 2, 3)"#);
    // Codes outside the levels: a malformed factor.
    let msg = invalid_message(
        vec_of(r#"structure(c(1L, 3L), levels = c("1", "2"), class = "factor")"#).unwrap_err(),
    );
    assert!(msg.contains("malformed factor"), "{msg}");
}

#[test]
fn factor_keeps_the_original_levels_through_reentrant_code_reads() {
    use miniextendr_api::{RVector, sys};
    use std::rc::{Rc, Weak};

    r_test_utils::with_r_thread(|| {
        let class = unsafe { OwnedProtect::new("factor".into_sexp()) };
        let owner = Rc::new(17);
        let alive = Rc::downgrade(&owner);
        let levels = RVector::<String>::indexed_fn(1, move |_| owner.to_string()).unwrap();
        let codes = Rc::new_cyclic(|this: &Weak<RVector<i32>>| {
            let factor = this.clone();
            let original = alive.clone();
            RVector::indexed_fn(1, move |_| {
                factor.upgrade().unwrap().as_sexp().set_levels(SEXP::nil());
                // SAFETY: this callback runs on the R thread. Run finalizers
                // before observing the old provider, not after reading it.
                unsafe { sys::R_gc() };
                // If the root regresses, fail without dereferencing a stale level.
                if original.upgrade().is_some() {
                    1
                } else {
                    i32::MIN
                }
            })
            .unwrap()
        });
        let x = codes.as_sexp();
        x.set_levels(levels.as_sexp());
        x.set_class(class.get());
        drop(levels);
        assert_eq!(AsNumericVec::try_from_sexp(x).unwrap().0, [Some(17.0)]);
        assert!(x.get_levels().is_nil());
        unsafe { sys::R_gc() };
        assert!(alive.upgrade().is_none());
    });
}

#[test]
fn ordinary_factor_tables_are_optional_across_code_regions() {
    use miniextendr_api::{AsIntegerVec, RVector};
    r_test_utils::with_r_thread(|| {
        let class = unsafe { OwnedProtect::new("factor".into_sexp()) };
        let levels = unsafe { OwnedProtect::new(r_str!("sprintf('%d', 1:1026)").unwrap()) };
        assert!(!levels.get().is_altrep());
        for rows in [0, 1, 1025, 1026, 1027] {
            let codes = RVector::<i32>::indexed_fn(rows, |i| match i % 3 {
                0 => 1026,
                1 => i32::MIN,
                _ => 1,
            })
            .unwrap();
            let x = codes.as_sexp();
            x.set_levels(levels.get());
            x.set_class(class.get());
            let expected: Vec<_> = [Some(1026), None, Some(1)]
                .into_iter()
                .cycle()
                .take(rows)
                .collect();
            assert_eq!(AsIntegerVec::try_from_sexp(x).unwrap().0, expected);
            let doubles: Vec<_> = expected.into_iter().map(|x| x.map(f64::from)).collect();
            assert_eq!(AsNumericVec::try_from_sexp(x).unwrap().0, doubles);
        }
        let err = vec_of(
            r#"structure(c(2L, 1L, 2L), levels = c("42", "bad", "x", "y"), class = "factor")"#,
        )
        .unwrap_err();
        assert_eq!(
            invalid_message(err),
            r#"non-numeric value(s): "bad", "bad" (elements 1, 3)"#
        );
    });
}

#[test]
fn only_referenced_altrep_levels_are_read() {
    use miniextendr_api::{AsDenseNumericVec, AsIntegerVec, RVector};
    use std::{cell::Cell, rc::Rc};

    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let count = reads.clone();
        let levels = RVector::<String>::try_indexed_fn(10_000, move |i| {
            count.set(count.get() + 1);
            match i {
                9999 => Ok("1e2".to_owned()),
                7 => Ok("oops".to_owned()),
                _ => Err("unreferenced level"),
            }
        })
        .unwrap();
        let class = unsafe { OwnedProtect::new("factor".into_sexp()) };
        let factor = |codes: RVector<i32>| {
            codes.as_sexp().set_levels(levels.as_sexp());
            codes.as_sexp().set_class(class.get());
            codes
        };
        for n in [0, 3] {
            let x = factor(RVector::indexed_fn(n, |_| i32::MIN).unwrap());
            assert_eq!(
                AsIntegerVec::try_from_sexp(x.as_sexp()).unwrap().0,
                vec![None; n]
            );
            assert_eq!(
                AsNumericVec::try_from_sexp(x.as_sexp()).unwrap().0,
                vec![None; n]
            );
        }
        assert_eq!(reads.get(), 0);
        let x = factor(RVector::indexed_fn(1025, |_| 10_000).unwrap());
        assert_eq!(
            AsIntegerVec::try_from_sexp(x.as_sexp()).unwrap().0,
            vec![Some(100); 1025]
        );
        assert_eq!(
            AsDenseNumericVec::try_from_sexp(x.as_sexp()).unwrap().0,
            vec![100.0; 1025]
        );
        assert_eq!(reads.get(), 1);
        let x = factor(
            RVector::indexed_fn(1025, |i| if i == 0 || i == 1024 { 8 } else { 10_000 }).unwrap(),
        );
        let msg = invalid_message(AsNumericVec::try_from_sexp(x.as_sexp()).unwrap_err());
        assert_eq!(
            msg,
            r#"non-numeric value(s): "oops", "oops" (elements 1, 1025)"#
        );
        assert_eq!(reads.get(), 2);
    });
}

#[test]
fn factor_errors_keep_all_row_positions() {
    use miniextendr_api::{AsIntegerVec, RVector};
    use std::{cell::Cell, rc::Rc};

    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let count = reads.clone();
        let labels = RVector::<String>::try_indexed_fn(3, move |i| {
            count.set(count.get() + 1);
            match i {
                0 => Ok("42".to_owned()),
                1 => Err("unreadable level"),
                _ => Ok("bad".to_owned()),
            }
        })
        .unwrap();
        let class = unsafe { OwnedProtect::new("factor".into_sexp()) };
        let x = RVector::indexed_fn(1026, |i| match i {
            0 | 1024 => 2,
            2 => 4,
            3 | 1025 => 3,
            _ => 1,
        })
        .unwrap();
        x.as_sexp().set_levels(labels.as_sexp());
        x.as_sexp().set_class(class.get());
        let err = AsIntegerVec::try_from_sexp(x.as_sexp()).unwrap_err();
        let SexpError::Elements { error, index } = err else {
            panic!("{err}")
        };
        assert_eq!(index, [1, 3, 4, 1025, 1026]);
        let msg = error.r_reason(false);
        assert!(msg.contains("unreadable level (elements 1, 1025)"), "{msg}");
        assert!(msg.contains("malformed factor: code 4"), "{msg}");
        assert!(
            msg.contains(r#"non-integer value(s): "bad" (elements 4, 1026)"#),
            "{msg}"
        );
        assert_eq!(reads.get(), 3);
        assert_eq!(labels.get(0).unwrap(), "42");

        let err =
            vec_of(r#"structure(c(4L, 2L, 0L, 1L, 2L), levels = c("1", "bad"), class = "factor")"#)
                .unwrap_err();
        let SexpError::Elements { index, .. } = err else {
            panic!("{err}")
        };
        assert_eq!(index, [1, 2, 3, 5]);
    });
}

#[test]
fn mixed_altstring_failures_are_bounded_and_keep_all_indices() {
    use miniextendr_api::RVector;
    r_test_utils::with_r_thread(|| {
        let x = RVector::<String>::try_indexed_fn(1026, |i| match i {
            0 | 1024 => Err("unavailable"),
            1 | 1025 => Ok("oops".to_owned()),
            _ => Ok("42".to_owned()),
        })
        .unwrap();
        let err = AsNumericVec::try_from_sexp(x.as_sexp()).unwrap_err();
        let SexpError::Elements { error, index } = err else {
            panic!("{err}")
        };
        assert_eq!(index, [1, 2, 1025, 1026]);
        let msg = error.r_reason(false);
        assert!(msg.contains("unavailable (elements 1, 1025)"), "{msg}");
        assert!(
            msg.contains(r#"non-numeric value(s): "oops" (elements 2, 1026)"#),
            "{msg}"
        );
        assert_eq!(x.get(1023).unwrap(), "42");

        let x = RVector::<String>::try_indexed_fn(25, |i| {
            if i % 2 == 0 {
                Ok(format!("bad{i}"))
            } else {
                Err("unavailable")
            }
        })
        .unwrap();
        let err = AsNumericVec::try_from_sexp(x.as_sexp()).unwrap_err();
        let SexpError::Elements { error, index } = err else {
            panic!("{err}")
        };
        assert_eq!(index, (1..=25).collect::<Vec<_>>());
        let msg = error.r_reason(false);
        assert!(msg.ends_with("; and 15 more"), "{msg}");
        assert!(!msg.contains("bad10"), "{msg}");
    });
}

fn failures_are_batched() {
    let msg = invalid_message(vec_of(r#"c("1", "n/a", "3", "4", "<0.1")"#).unwrap_err());
    assert_eq!(
        msg,
        r#"non-numeric value(s): "n/a", "<0.1" (elements 2, 5)"#
    );

    let msg = invalid_message(vec_of(r#"c(paste0("x", 1:12), "7")"#).unwrap_err());
    assert!(
        msg.ends_with(r#""x10" (elements 1, 2, 3, 4, 5, 6, 7, 8, 9, 10); and 2 more"#),
        "{msg}"
    );
}

fn other_types_are_refused() {
    for src in ["list(1)", "as.raw(1)", "1i", "NULL"] {
        let err = vec_of(src).unwrap_err();
        assert!(matches!(err, SexpError::Type(_)), "{src}: {err:?}");
    }
}

fn scalar_checks_length() {
    assert_eq!(scalar_of("2L").unwrap(), Some(2.0));
    assert_eq!(scalar_of(r#"factor("10")"#).unwrap(), Some(10.0));
    assert_eq!(scalar_of("NA_character_").unwrap(), None);
    assert!(matches!(
        scalar_of("c(1, 2)").unwrap_err(),
        SexpError::Length(_)
    ));
    assert!(matches!(
        scalar_of("list(1)").unwrap_err(),
        SexpError::Type(_)
    ));
    let msg = invalid_message(scalar_of(r#""n/a""#).unwrap_err());
    assert_eq!(msg, r#"non-numeric value(s): "n/a" (element 1)"#);

    // `Option<AsNumeric>`: NULL is `None`, anything else goes through the marker.
    let sexp = r_str!("NULL").unwrap();
    assert_eq!(Option::<AsNumeric>::try_from_sexp(sexp).unwrap(), None);
    let sexp = r_str!(r#""4""#).unwrap();
    assert_eq!(
        Option::<AsNumeric>::try_from_sexp(sexp).unwrap(),
        Some(AsNumeric(Some(4.0)))
    );
}

fn from_str_reports_na_and_quotes_values() {
    let sexp = r_str!("NA_character_").unwrap();
    let err = AsFromStr::<i32>::try_from_sexp(sexp).unwrap_err();
    assert!(matches!(err, SexpError::Na(_)), "{err:?}");

    let sexp = r_str!(r#""n/a""#).unwrap();
    let msg = invalid_message(AsFromStr::<i32>::try_from_sexp(sexp).unwrap_err());
    assert_eq!(msg, r#""n/a": invalid digit found in string"#);

    let sexp = r_str!(r#"c("1", "n/a", NA)"#).unwrap();
    let msg = invalid_message(AsFromStrVec::<i32>::try_from_sexp(sexp).unwrap_err());
    assert_eq!(
        msg,
        r#""n/a": invalid digit found in string (element 2); NA is not allowed (element 3)"#
    );
}

fn markers_round_trip() {
    // `Some(marker(None))` is `NA`, not `NULL`, so it comes back as itself.
    assert_eq!(
        round_trip(Some(AsNumeric(None))),
        (SEXPTYPE::REALSXP, Some(AsNumeric(None)))
    );
    assert_eq!(round_trip(None::<AsNumeric>), (SEXPTYPE::NILSXP, None));
    let v = AsNumericVec(vec![Some(1.5), None]);
    assert_eq!(round_trip(Some(v.clone())), (SEXPTYPE::REALSXP, Some(v)));
    assert_eq!(round_trip(None::<AsNumericVec>), (SEXPTYPE::NILSXP, None));

    // `-0.0` keeps its sign, and a NaN made in Rust stays `Some(NaN)`.
    let (_, back) = round_trip(AsNumeric(Some(-0.0)));
    assert_eq!(back.0.map(f64::to_bits), Some((-0.0_f64).to_bits()));
    let (_, back) = round_trip(AsNumeric(Some(f64::NAN)));
    assert!(
        back.0.is_some_and(f64::is_nan),
        "a Rust NaN stays Some(NaN)"
    );
    // A NaN carrying R's NA payload (what a plain `f64` argument holds for
    // `NA_real_`) is NA to R, so it reads back as `None`.
    let na_payload = f64::from_bits(0x7FF0_0000_0000_07A2);
    assert_eq!(
        round_trip(AsNumeric(Some(na_payload))),
        (SEXPTYPE::REALSXP, AsNumeric(None))
    );
    assert_eq!(
        round_trip(AsNumericVec(vec![])),
        (SEXPTYPE::REALSXP, AsNumericVec(vec![]))
    );

    // `AsFromStr` crosses as its `Display` text, not as `.0`.
    let (ty, back) = round_trip(AsFromStr(2.5_f64));
    assert_eq!((ty, back.0), (SEXPTYPE::STRSXP, 2.5));
    let addr: IpAddr = "::1".parse().unwrap();
    let (ty, back) = round_trip(AsFromStrVec(vec![addr]));
    assert_eq!((ty, back.0), (SEXPTYPE::STRSXP, vec![addr]));
    let (ty, back) = round_trip(AsFromStrVec::<IpAddr>(vec![]));
    assert_eq!((ty, back.0), (SEXPTYPE::STRSXP, vec![]));
}

#[test]
fn lazy_parse_matches_eager_values_and_storage() {
    use miniextendr_api::{AsIntegerVec, RObject};
    r_test_utils::with_r_thread(|| {
        for expr in [
            "character()",
            "1:4",
            "c(NA_integer_, 0L)",
            "c(TRUE, NA, FALSE)",
            "c(NA_real_, NaN, -0, 7)",
            "c(' 1 ', '', 'NA', '0x10', '2e2', 'NaN', NA_character_)",
            "factor(c('10', '2', 'NA', NA), levels=c('2', '10', 'NA', 'oops'))",
            "structure(c(1,2), names=c('a','b'))",
            "matrix(c(1L,NA), nrow=2)",
        ] {
            let x = RObject::try_from_sexp(r_str!(expr).unwrap()).unwrap();
            let numeric = x.parse_numeric().unwrap();
            let integer = x.parse_integer().unwrap();
            assert_eq!(numeric.as_sexp().type_of(), SEXPTYPE::REALSXP);
            assert_eq!(integer.as_sexp().type_of(), SEXPTYPE::INTSXP);
            assert!(!numeric.as_sexp().has_attributes());
            assert!(!integer.as_sexp().has_attributes());
            let expected = AsNumericVec::try_from_sexp(x.as_sexp()).unwrap().0;
            let bits = |v: Vec<Option<f64>>| {
                v.into_iter()
                    .map(|x| x.map(f64::to_bits))
                    .collect::<Vec<_>>()
            };
            assert_eq!(
                bits(numeric.try_copy(..).unwrap()),
                bits(expected),
                "{expr}"
            );
            assert_eq!(
                integer.try_copy(..).unwrap(),
                AsIntegerVec::try_from_sexp(x.as_sexp()).unwrap().0,
                "{expr}"
            );
        }
        for expr in ["as.raw(1)", "list(1)", "NULL"] {
            let x = RObject::try_from_sexp(r_str!(expr).unwrap()).unwrap();
            assert!(x.parse_numeric().is_err());
            assert!(x.parse_integer().is_err());
        }
        for expr in [
            "c(1, -2147483648, NaN, 2.5)",
            "c('1','-2147483648','NaN','2.5')",
        ] {
            let x = RObject::try_from_sexp(r_str!(expr).unwrap()).unwrap();
            let integer = x.parse_integer().unwrap();
            assert_eq!(integer.get(2).unwrap(), None);
            let err = integer.try_copy(..).unwrap_err().to_string();
            assert!(
                err.contains("element 2")
                    && err.contains("element 4")
                    && err.contains("non-integer"),
                "{err}"
            );
            assert_eq!(integer.get(0).unwrap(), Some(1));
            assert_eq!(
                x.parse_numeric().unwrap().get(1).unwrap(),
                Some(-2147483648.)
            );
        }
    });
}

#[test]
fn lazy_parse_sparse_text_and_factor_reads() {
    use miniextendr_api::{RObject, RVector, sys};
    use std::{cell::Cell, rc::Rc};
    r_test_utils::with_r_thread(|| {
        let reads = Rc::new(Cell::new(0));
        let source = || {
            let counter = reads.clone();
            let text = RVector::<String>::try_indexed_fn(1_000_000, move |i| {
                counter.set(counter.get() + 1);
                match i {
                    5 => Err("unavailable"),
                    256 => Ok("oops".into()),
                    _ => Ok("0x10".into()),
                }
            })
            .unwrap();
            RObject::from(text)
        };
        let text = source();
        let parsed = text.parse_numeric().unwrap();
        assert_eq!(reads.get(), 0);
        assert_eq!(parsed.get(999_999).unwrap(), Some(16.));
        assert_eq!(reads.get(), 1);
        let msg = parsed.try_copy(0..520).unwrap_err().to_string();
        for expected in ["unavailable", "element 6", "oops", "element 257"] {
            assert!(msg.contains(expected), "{msg}");
        }
        assert_eq!(parsed.get(0).unwrap(), Some(16.));
        let text = source();
        let codes = RVector::indexed_fn(1_000_000, |i| match i {
            0 => i32::MIN,
            1 => 6,
            2 => 257,
            3 => -1,
            _ => 1_000_000,
        })
        .unwrap();
        let class = unsafe { OwnedProtect::new("factor".into_sexp()) };
        codes.as_sexp().set_levels(text.as_sexp());
        codes.as_sexp().set_class(class.get());
        let factor = RObject::from(codes);
        reads.set(0);
        let parsed = factor.parse_integer().unwrap();
        factor.as_sexp().set_levels(SEXP::nil());
        drop(factor);
        drop(text);
        unsafe { sys::R_gc() };
        assert_eq!(parsed.get(0).unwrap(), None);
        assert_eq!(reads.get(), 0);
        assert_eq!(parsed.get(999_999).unwrap(), Some(16));
        assert_eq!(reads.get(), 1);
        let msg = parsed.try_copy(1..5).unwrap_err().to_string();
        for expected in [
            "unavailable",
            "element 2",
            "oops",
            "element 3",
            "malformed factor",
            "element 4",
        ] {
            assert!(msg.contains(expected), "{msg}");
        }
        assert_eq!(parsed.get(4).unwrap(), Some(16));
        assert!(unsafe { sys::DATAPTR_OR_NULL(parsed.as_sexp()) }.is_null());
    });
}

#[test]
fn lazy_parse_under_gc() {
    use miniextendr_api::{RObject, sys};
    r_test_utils::with_r_thread(|| {
        let source = RObject::try_from_sexp(
            r_str!("structure(c(3L, NA_integer_, 1L), levels=as.character(41:44), class='factor')")
                .unwrap(),
        )
        .unwrap();
        let doubles = source.parse_numeric().unwrap();
        let integers = source.parse_integer().unwrap();
        drop(source);
        unsafe { sys::R_gc() };
        r_str!("gctorture(TRUE)").unwrap();
        let a = doubles.try_copy(..);
        let b = integers.try_copy(..);
        r_str!("gctorture(FALSE)").unwrap();
        assert_eq!(a.unwrap(), [Some(43.0), None, Some(41.0)]);
        assert_eq!(b.unwrap(), [Some(43), None, Some(41)]);
    });
}

#[test]
fn lazy_parse_does_not_cache_levels_across_reads() {
    use miniextendr_api::{RObject, sys};
    r_test_utils::with_r_thread(|| {
        let source = RObject::try_from_sexp(r_str!("factor(rep('42', 520))").unwrap()).unwrap();
        let parsed = source.parse_integer().unwrap();
        assert_eq!(parsed.try_copy(..).unwrap(), vec![Some(42); 520]);
        let levels = source.as_sexp().get_levels();
        // Simulate a provider changing the contents of the same levels object.
        unsafe { sys::SET_STRING_ELT(levels, 0, SEXP::charsxp("73")) };
        assert_eq!(parsed.get(519).unwrap(), Some(73));
        let replacement = unsafe { OwnedProtect::new("bad".into_sexp()) };
        source.as_sexp().set_levels(replacement.get());
        assert_eq!(parsed.get(0).unwrap(), Some(73));
        assert!(source.parse_integer().unwrap().get(0).is_err());
    });
}
