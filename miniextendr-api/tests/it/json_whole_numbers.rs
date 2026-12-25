//! The whole-number option of `JsonOptions`: a whole double as a JSON integer.
#![cfg(feature = "serde_json")]

use crate::r_test_utils;

use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::into_r::IntoR;
use miniextendr_api::serde_impl::{
    FactorHandling, JsonOptions, NaHandling, WholeNumberHandling, json_from_sexp,
    json_from_sexp_permissive, json_from_sexp_strict, json_from_sexp_with,
    json_object_from_sexp_with,
};
use miniextendr_api::{OwnedProtect, SEXP, sys};
use serde_json::json;

fn eval(src: &str) -> OwnedProtect {
    unsafe {
        OwnedProtect::new(r_eval_str_global(src).unwrap_or_else(|e| panic!("`{src}` failed: {e}")))
    }
}

fn assert_identical(value: SEXP, expected: &str) {
    let value = unsafe { OwnedProtect::new(value) };
    let expected_value = eval(expected);
    let same = unsafe { sys::R_compute_identical(value.get(), expected_value.get(), 0) };
    assert!(bool::from(same), "not identical to {expected}");
}

fn whole_numbers() -> JsonOptions {
    JsonOptions::new().whole_number(WholeNumberHandling::Integer)
}

#[test]
fn whole_doubles_are_floats_unless_the_option_says_integer() {
    r_test_utils::with_r_thread(|| {
        let source = eval(
            "list(n = 5, neg = -5, x = 2.5, v = c(1, 2.5, NA), deep = list(list(k = c(1, 2))), i = 7L)",
        );
        let floats = json!({
            "n": 5.0, "neg": -5.0, "x": 2.5, "v": [1.0, 2.5, null],
            "deep": [{"k": [1.0, 2.0]}], "i": 7,
        });
        for json in [
            json_from_sexp(source.get()),
            json_from_sexp_permissive(source.get()),
            json_from_sexp_with(source.get(), &JsonOptions::new()),
        ] {
            assert_eq!(json.unwrap(), floats);
        }
        let strict = json_from_sexp_strict(eval("c(1, 2)").get()).unwrap();
        assert_eq!(strict, json!([1.0, 2.0]));

        let integers = json!({
            "n": 5, "neg": -5, "x": 2.5, "v": [1, 2.5, null],
            "deep": [{"k": [1, 2]}], "i": 7,
        });
        assert_eq!(
            json_from_sexp_with(source.get(), &whole_numbers()).unwrap(),
            integers
        );
        assert_eq!(
            json_object_from_sexp_with(source.get(), &whole_numbers()).unwrap(),
            integers.as_object().unwrap().clone()
        );
    });
}

/// The class of a double vector is not read, with either choice.
#[test]
fn whole_numbers_in_data_frames_dates_and_times() {
    r_test_utils::with_r_thread(|| {
        let source = eval(
            "data.frame(dose = c(1, 2.5), day = as.Date(c('2024-01-01', NA)), \
             at = as.POSIXct(c(1704067200, 1704067200.5), tz = 'UTC'), \
             wait = as.difftime(c(3, 4), units = 'hours'))",
        );
        assert_eq!(
            json_from_sexp(source.get()).unwrap(),
            json!({
                "at": [1_704_067_200.0, 1_704_067_200.5], "day": [19723.0, null],
                "dose": [1.0, 2.5], "wait": [3.0, 4.0],
            })
        );
        assert_eq!(
            json_from_sexp_with(source.get(), &whole_numbers()).unwrap(),
            json!({
                "at": [1_704_067_200, 1_704_067_200.5], "day": [19723, null],
                "dose": [1, 2.5], "wait": [3, 4],
            })
        );
    });
}

/// A float comes back as a double; an integer as an R integer when one holds it.
#[test]
fn whole_numbers_change_the_storage_of_a_round_trip() {
    r_test_utils::with_r_thread(|| {
        let source = eval("list(big = 3e9, mixed = c(1, 2.5), n = 5, v = c(1, 2))");
        assert_identical(
            json_object_from_sexp_with(source.get(), &JsonOptions::new())
                .unwrap()
                .into_sexp(),
            "list(big = 3e9, mixed = c(1, 2.5), n = 5, v = c(1, 2))",
        );
        assert_identical(
            json_object_from_sexp_with(source.get(), &whole_numbers())
                .unwrap()
                .into_sexp(),
            "list(big = 3e9, mixed = c(1, 2.5), n = 5L, v = 1:2)",
        );
    });
}

#[derive(serde::Deserialize, Debug, PartialEq)]
struct Limits {
    max: u64,
}

#[derive(serde::Deserialize, Debug, PartialEq)]
struct Run {
    seed: u64,
    offset: i64,
    tries: Option<u8>,
    sizes: Vec<u32>,
    scale: f64,
    #[serde(flatten)]
    limits: Limits,
}

#[test]
fn a_struct_with_integer_fields_reads_r_doubles() {
    r_test_utils::with_r_thread(|| {
        let source =
            eval("list(seed = 42, offset = -3, tries = 2, sizes = c(10, 20), scale = 1, max = 9)");
        let json = json_from_sexp_with(source.get(), &whole_numbers()).unwrap();
        assert_eq!(
            serde_json::from_value::<Run>(json).unwrap(),
            Run {
                seed: 42,
                offset: -3,
                tries: Some(2),
                sizes: vec![10, 20],
                scale: 1.0,
                limits: Limits { max: 9 },
            }
        );
        let json = json_from_sexp(source.get()).unwrap();
        let error = serde_json::from_value::<Run>(json).unwrap_err().to_string();
        assert!(error.contains("floating point"), "{error}");
    });
}

/// The option sits beside the others and leaves them alone.
#[test]
fn whole_numbers_combine_with_the_other_options() {
    r_test_utils::with_r_thread(|| {
        let opts = whole_numbers()
            .na(NaHandling::String("NA".into()))
            .factor(FactorHandling::Index);
        let source = eval("list(f = factor(c('b', NA, 'a')), n = c(1, NA))");
        assert_eq!(
            json_from_sexp_with(source.get(), &opts).unwrap(),
            json!({"f": [2, "NA", 1], "n": [1, "NA"]})
        );
    });
}
