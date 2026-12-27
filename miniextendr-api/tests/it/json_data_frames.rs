//! Data frames, `I()` and the place of an error in the R to JSON conversion.
#![cfg(feature = "serde_json")]

use crate::r_test_utils;

use miniextendr_api::OwnedProtect;
use miniextendr_api::expression::r_eval_str_global;
use miniextendr_api::serde_impl::{
    DataFrameHandling, FactorHandling, JsonOptions, JsonValue, json_from_sexp_with,
};
use serde_json::json;

/// `src` as JSON, or the reason it was refused.
fn convert(src: &str, opts: &JsonOptions) -> Result<JsonValue, String> {
    let value = unsafe {
        OwnedProtect::new(r_eval_str_global(src).unwrap_or_else(|e| panic!("`{src}` failed: {e}")))
    };
    json_from_sexp_with(value.get(), opts).map_err(|e| e.r_reason(true))
}

fn rows() -> JsonOptions {
    JsonOptions::strict().data_frame(DataFrameHandling::Rows)
}

#[test]
fn one_element_is_an_array_only_in_i_and_in_a_column() {
    r_test_utils::with_r_thread(|| {
        for (src, expected) in [
            ("5", json!(5.0)),
            ("I(5)", json!([5.0])),
            ("I(5L)", json!([5])),
            ("I('a')", json!(["a"])),
            ("I(TRUE)", json!([true])),
            ("I(factor('a'))", json!(["a"])),
            ("I(c(1, 2))", json!([1.0, 2.0])),
            ("I(list(a = 1))", json!({"a": 1.0})),
            ("list(a = I('x'), b = 'x')", json!({"a": ["x"], "b": "x"})),
            (
                "data.frame(a = 1, b = 'x')",
                json!({"a": [1.0], "b": ["x"]}),
            ),
            ("data.frame(a = integer())", json!({"a": []})),
            ("data.frame()", json!({})),
        ] {
            assert_eq!(convert(src, &JsonOptions::new()), Ok(expected), "{src}");
        }
    });
}

#[test]
fn a_data_frame_by_rows() {
    r_test_utils::with_r_thread(|| {
        for (src, expected) in [
            (
                "data.frame(id = c('a', 'b'), dose = c(1, 2))",
                json!([{"id": "a", "dose": 1.0}, {"id": "b", "dose": 2.0}]),
            ),
            ("data.frame(id = 'a')", json!([{"id": "a"}])),
            ("data.frame(id = character())", json!([])),
            ("data.frame(row.names = 1:2)", json!([{}, {}])),
            (
                "data.frame(f = factor(c('u', 'v')))",
                json!([{"f": "u"}, {"f": "v"}]),
            ),
            // Inside a list, and a list column with names of its own.
            (
                "list(arms = data.frame(n = 1:2))",
                json!({"arms": [{"n": 1}, {"n": 2}]}),
            ),
            (
                "{ d <- data.frame(n = 1:2); d$l <- list(u = 1:2, v = list(k = 'x')); d }",
                json!([{"n": 1, "l": [1, 2]}, {"n": 2, "l": {"k": "x"}}]),
            ),
            // A column that is a data frame.
            (
                "{ d <- data.frame(n = 1:2); d$inner <- data.frame(x = c('p', 'q')); d }",
                json!([{"n": 1, "inner": {"x": "p"}}, {"n": 2, "inner": {"x": "q"}}]),
            ),
        ] {
            assert_eq!(convert(src, &rows()), Ok(expected), "{src}");
        }
        for (src, column) in [
            (
                "{ d <- data.frame(n = 1:2); d$m <- matrix(1:4, 2); d }",
                "m",
            ),
            (
                "structure(list(n = 1:3, m = 1:2), class = 'data.frame', row.names = 1:3)",
                "m",
            ),
        ] {
            assert_eq!(
                convert(src, &rows()),
                Err(format!(
                    "column '{column}' does not have one value for each of the {} rows",
                    if column == "m" && src.contains("matrix") {
                        2
                    } else {
                        3
                    }
                )),
                "{src}"
            );
        }
    });
}

#[test]
fn an_error_says_where_the_value_is() {
    r_test_utils::with_r_thread(|| {
        let opts = rows().factor(FactorHandling::Error);
        for (src, reason) in [
            ("NA", "NA is not allowed"),
            ("c(1, NA)", "NA is not allowed (element 2)"),
            ("list(a = NA)", "entry 'a': NA is not allowed"),
            (
                "list(visits = list(list(dose = 1), list(dose = NA)))",
                "entry 'visits[[2]]$dose': NA is not allowed",
            ),
            (
                "list(ok = 1, subjects = data.frame(w = c(1, NA, 3, 4, NA)))",
                "entry 'subjects$w': NA is not allowed (elements 2, 5)",
            ),
            (
                "list(1, list(2, NaN))",
                "entry '[[2]][[2]]': NaN cannot be represented in JSON",
            ),
            (
                "list(a = list(b = factor('x')))",
                "entry 'a$b': a factor is not allowed",
            ),
            (
                "list(a = list(b = 1, b = 2))",
                "entry 'a': duplicate name 'b'",
            ),
            // The place of a value that did convert is not in a later error.
            (
                "list(a = list(b = 1), c = NA)",
                "entry 'c': NA is not allowed",
            ),
        ] {
            assert_eq!(convert(src, &opts), Err(reason.to_string()), "{src}");
        }
    });
}

/// An object is what this function returns, also for a data frame and with
/// `DataFrameHandling::Rows`: one value per column. The option applies to the
/// frames inside it.
#[test]
fn a_data_frame_as_an_object_has_its_columns() {
    use miniextendr_api::serde_impl::json_object_from_sexp_with;
    r_test_utils::with_r_thread(|| {
        let src = "local({
            x <- data.frame(id = c('a', 'b'), dose = c(1, 2))
            x$visit <- data.frame(day = c(1L, 8L))
            x
        })";
        let x = unsafe { OwnedProtect::new(r_eval_str_global(src).unwrap()) };
        for (options, visit) in [
            (JsonOptions::strict(), json!({"day": [1, 8]})),
            (rows(), json!([{"day": 1}, {"day": 8}])),
        ] {
            let object = json_object_from_sexp_with(x.get(), &options).unwrap();
            assert_eq!(
                JsonValue::Object(object),
                json!({"id": ["a", "b"], "dose": [1.0, 2.0], "visit": visit})
            );
        }
    });
}
