//! `serde_json::Map<String, Value>` as an argument and a return value.
#![cfg(feature = "serde_json")]

use crate::r_test_utils;

use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::from_r::access::RawReadable;
use miniextendr_api::from_r::{SexpError, TryFromSexp};
use miniextendr_api::into_r::IntoR;
use miniextendr_api::prelude::SexpExt as _;
use miniextendr_api::serde_impl::{JsonOptions, JsonValue, NaHandling, json_object_from_sexp_with};
use miniextendr_api::{OwnedProtect, SEXP, sys};
use serde_json::json;

type Object = serde_json::Map<String, JsonValue>;

fn eval(src: &str) -> OwnedProtect {
    unsafe {
        OwnedProtect::new(r_eval_str_global(src).unwrap_or_else(|e| panic!("`{src}` failed: {e}")))
    }
}

fn read<T: TryFromSexp<Error = SexpError, Access: RawReadable>>(src: &str) -> Result<T, String> {
    T::try_from_sexp(eval(src).get()).map_err(|e| e.r_reason(false))
}

fn assert_identical(value: SEXP, expected: &str) {
    let value = unsafe { OwnedProtect::new(value) };
    let expected_value = eval(expected);
    let same = unsafe { sys::R_compute_identical(value.get(), expected_value.get(), 0) };
    assert!(bool::from(same), "not identical to {expected}");
}

fn object(value: JsonValue) -> Object {
    match value {
        JsonValue::Object(map) => map,
        other => panic!("not an object: {other}"),
    }
}

#[test]
fn a_named_list_is_an_object() {
    r_test_utils::with_r_thread(|| {
        for (src, expected) in [
            ("list(a = 1L)", json!({"a": 1})),
            (
                "list(b = 'x', a = c(TRUE, NA), z = NULL, l = list(1L, 'y'), n = list(k = 2.5))",
                json!({"a": [true, null], "b": "x", "l": [1, "y"], "n": {"k": 2.5}, "z": null}),
            ),
            (
                "list('\\u00e5rgang' = 1L, '\\u6570' = list('\\U1F600' = 'ok'))",
                json!({"\u{e5}rgang": 1, "\u{6570}": {"\u{1f600}": "ok"}}),
            ),
            (
                "data.frame(x = 1:2, y = c('p', NA))",
                json!({"x": [1, 2], "y": ["p", null]}),
            ),
            ("list()", json!({})),
            ("structure(list(), names = character())", json!({})),
        ] {
            assert_eq!(read::<Object>(src), Ok(object(expected)), "{src}");
        }
        // Only an empty list differs from what `JsonValue` makes of the input.
        assert_eq!(read::<JsonValue>("list()"), Ok(json!([])));
        assert_eq!(
            read::<JsonValue>("structure(list(), names = character())"),
            Ok(json!({}))
        );
    });
}

#[test]
fn an_object_refuses_everything_else() {
    r_test_utils::with_r_thread(|| {
        for (src, reason) in [
            ("NULL", "expected a named list, got NULL"),
            ("c(a = 1)", "expected a named list, got numeric"),
            ("c(a = 'x')", "expected a named list, got character"),
            ("factor('a')", "expected a named list, got integer"),
            ("pairlist(a = 1)", "expected a named list, got pairlist"),
            ("list(1, 2)", "got a list without names"),
            ("list(1, b = 2, 3)", "the name is missing (elements 1, 3)"),
            ("setNames(list(1), '')", "the name is missing (element 1)"),
            (
                "setNames(list(1, 2), c('a', NA))",
                "the name is missing (element 2)",
            ),
            ("list(a = 1, b = 2, a = 3)", "duplicate name 'a'"),
            (
                "list(a = list(b = 1, b = 2))",
                "entry 'a': duplicate name 'b'",
            ),
            (
                "list(a = NaN)",
                "entry 'a': NaN cannot be represented in JSON",
            ),
            (
                "list(a = quote(x))",
                "entry 'a': unsupported R type for JSON conversion: SYMSXP",
            ),
        ] {
            assert_eq!(read::<Object>(src), Err(reason.to_string()), "{src}");
        }
    });
}

#[test]
fn objects_read_in_every_shape() {
    r_test_utils::with_r_thread(|| {
        let a = || object(json!({"a": 1}));
        assert_eq!(read::<Option<Object>>("NULL"), Ok(None));
        assert_eq!(read::<Option<Object>>("list(a = 1L)"), Ok(Some(a())));
        assert_eq!(
            read::<Option<Object>>("list(1L)"),
            Err("got a list without names".into())
        );

        assert_eq!(read::<Vec<Object>>("list()"), Ok(vec![]));
        assert_eq!(
            read::<Vec<Object>>("list(list(a = 1L), list())"),
            Ok(vec![a(), Object::new()])
        );
        assert_eq!(
            read::<Vec<Object>>("list(list(a = 1L), NULL, list(1, b = 2), 'x', NULL)"),
            Err("expected a named list, got NULL (elements 2, 5); \
                 the name is missing (element 1) (element 3); \
                 expected a named list, got character (element 4)"
                .into())
        );

        assert_eq!(
            read::<Vec<Option<Object>>>("list(NULL, list(a = 1L))"),
            Ok(vec![None, Some(a())])
        );
        assert_eq!(
            read::<Vec<Option<Object>>>("list(NULL, 1)"),
            Err("expected a named list, got numeric (element 2)".into())
        );
    });
}

#[test]
fn objects_return_as_named_lists() {
    r_test_utils::with_r_thread(|| {
        let value = json!({
            "a": [1, 2],
            "b": {"\u{e5}": [1, 2.5]},
            "c": null,
            "d": [1, "x"],
            "e": {},
            "f": 3_000_000_000_i64,
        });
        let expected = "list(a = 1:2, b = list('\\u00e5' = c(1, 2.5)), c = NULL, d = list(1L, 'x'), \
                        e = structure(list(), names = character()), f = 3e9)";
        assert_identical(value.clone().into_sexp(), expected);
        assert_identical(object(value).into_sexp(), expected);

        let empty = "structure(list(), names = character())";
        assert_identical(json!({}).into_sexp(), empty);
        assert_identical(Object::new().into_sexp(), empty);

        let a = || object(json!({"a": 1}));
        assert_identical(Some(a()).into_sexp(), "list(a = 1L)");
        assert_identical(None::<Object>.into_sexp(), "NULL");
        assert_identical(
            vec![a(), Object::new()].into_sexp(),
            "list(list(a = 1L), structure(list(), names = character()))",
        );
        assert_identical(
            vec![Some(a()), None].into_sexp(),
            "list(list(a = 1L), NULL)",
        );
    });
}

/// The elements survive a round trip whatever the order of the names. The
/// order itself is serde_json's: sorted, or the list's with `preserve_order`.
#[test]
fn a_round_trip_keeps_every_element_with_its_name() {
    r_test_utils::with_r_thread(|| {
        let source = eval("list(b = 1, B = 'x', a = c(1.5, NA), '\\u00e5' = TRUE)");
        let map = Object::try_from_sexp(source.get()).unwrap();
        let sorted = map.keys().is_sorted();
        let back = unsafe { OwnedProtect::new(map.into_sexp()) };
        let names: Vec<String> = TryFromSexp::try_from_sexp(back.get().get_names()).unwrap();
        if sorted {
            assert_eq!(names, ["B", "a", "b", "\u{e5}"]);
        } else {
            assert_eq!(names, ["b", "B", "a", "\u{e5}"]);
        }
        assert_eq!(
            Object::try_from_sexp(source.get()).unwrap(),
            Object::try_from_sexp(back.get()).unwrap()
        );
    });
}

#[test]
fn an_object_reads_with_options() {
    r_test_utils::with_r_thread(|| {
        let source = eval("list(a = NA, b = list(c = NaN))");
        assert_eq!(
            json_object_from_sexp_with(
                source.get(),
                &JsonOptions::permissive().na(NaHandling::String("NA".into())),
            )
            .unwrap(),
            object(json!({"a": "NA", "b": {"c": null}}))
        );
        assert!(json_object_from_sexp_with(source.get(), &JsonOptions::strict()).is_err());
    });
}
